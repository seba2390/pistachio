//! [`ChildEnv`]: the login shell's environment for the processes the app starts.

use std::convert::Infallible;
use std::ffi::{OsStr, OsString};
use std::sync::{Arc, OnceLock};

use crate::Vars;

/// Extra environment for child processes: the login shell's (see [`crate::login_shell_env`]),
/// probed in the background at startup. Until then it is not [`ready`](Self::ready), and a pi
/// process that starts waits for it; the UI never does.
#[derive(Clone)]
pub struct ChildEnv(Arc<ChildEnvInner>);

struct ChildEnvInner {
    vars: OnceLock<Vars>,
    /// Closes when the probe has finished (or could not run).
    probed: async_channel::Receiver<Infallible>,
}

/// The variables a terminal's shell gets: enough to find programs. It reads the user's startup
/// files itself, and some of those skip what their variables say was done already.
const TERMINAL_VARS: &[&str] = &[
    "PATH",
    "NVM_DIR",
    "NODE_PATH",
    "VOLTA_HOME",
    "FNM_DIR",
    "LANG",
];

impl ChildEnv {
    /// Starts probing the login shell on a background thread.
    pub fn probe() -> Self {
        Self::resolve(crate::login_shell_env)
    }

    /// Runs `probe` on a background thread (tests give one of their own). Without its
    /// variables (the thread could not start, or panicked) there are none.
    pub fn resolve(probe: impl FnOnce() -> Vars + Send + 'static) -> Self {
        // Closes when the thread drops the sender, however it ends.
        let (sender, probed) = async_channel::bounded(1);
        let env = Self(Arc::new(ChildEnvInner {
            vars: OnceLock::new(),
            probed,
        }));
        let inner = Arc::clone(&env.0);
        let spawned = std::thread::Builder::new()
            .name("login-shell-env".into())
            .spawn(move || {
                let _ = inner.vars.set(probe());
                drop(sender);
            });
        if let Err(error) = spawned {
            log::warn!("could not probe the login shell: {error}");
        }
        env
    }

    /// The variables, or `None` while the probe is still running. Never blocks.
    pub fn ready(&self) -> Option<&[(OsString, OsString)]> {
        self.0
            .probed
            .is_closed()
            .then(|| self.0.vars.get().map_or_default(Vec::as_slice))
    }

    /// Resolves once the variables are [`ready`](Self::ready).
    pub async fn wait(&self) {
        let _ = self.0.probed.recv().await;
    }

    /// The variables, waiting for the probe if it is still running (which takes seconds with
    /// a slow shell): for background threads only.
    pub fn vars(&self) -> &[(OsString, OsString)] {
        let _ = self.0.probed.recv_blocking();
        self.ready().unwrap_or_default()
    }

    /// The variables for a terminal's shell ([`TERMINAL_VARS`]). Never blocks: none of them
    /// while the probe is still running.
    pub fn terminal_vars(&self) -> impl Iterator<Item = &(OsString, OsString)> {
        self.ready()
            .unwrap_or_default()
            .iter()
            .filter(|(key, _)| TERMINAL_VARS.iter().any(|name| key == name))
    }

    /// What child processes see as `key`: the login shell's value or else the app's own.
    /// Waits like [`vars`](Self::vars).
    pub fn var(&self, key: &str) -> Option<OsString> {
        self.vars()
            .iter()
            .find(|(name, _)| name == OsStr::new(key))
            .map(|(_, value)| value.clone())
            .or_else(|| std::env::var_os(key))
    }
}

impl Default for ChildEnv {
    /// No variables, ready right away.
    fn default() -> Self {
        Vars::new().into()
    }
}

impl From<Vars> for ChildEnv {
    /// Ready right away.
    fn from(vars: Vars) -> Self {
        Self(Arc::new(ChildEnvInner {
            vars: OnceLock::from(vars),
            probed: async_channel::bounded(1).1,
        }))
    }
}

/// The names only: the values hold API keys and other secrets.
impl std::fmt::Debug for ChildEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.ready() {
            Some(vars) => {
                let names: Vec<_> = vars.iter().map(|(name, _)| name).collect();
                f.debug_tuple("ChildEnv").field(&names).finish()
            }
            None => f.write_str("ChildEnv(probing)"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ChildEnv;

    #[test]
    fn the_environment_is_ready_once_probed() {
        let (release, held) = std::sync::mpsc::channel::<()>();
        let env = ChildEnv::resolve(move || {
            let _ = held.recv();
            vec![("API_KEY".into(), "secret".into())]
        });
        assert_eq!(env.ready(), None);
        assert_eq!(env.terminal_vars().count(), 0);
        assert_eq!(format!("{env:?}"), "ChildEnv(probing)");
        release.send(()).unwrap();
        futures::executor::block_on(env.wait());
        assert_eq!(
            env.ready(),
            Some(&[("API_KEY".into(), "secret".into())][..])
        );
        assert_eq!(env.vars().len(), 1);
        assert_eq!(env.var("API_KEY"), Some("secret".into()));
    }

    #[test]
    fn a_probe_that_fails_leaves_no_variables() {
        let env = ChildEnv::resolve(|| std::panic::resume_unwind(Box::new(())));
        assert_eq!(env.vars(), []);
        assert_eq!(ChildEnv::default().ready(), Some(&[][..]));
    }

    #[test]
    fn terminals_get_only_what_finds_programs() {
        let env: ChildEnv = vec![
            ("PATH".into(), "/bin".into()),
            ("API_KEY".into(), "secret".into()),
        ]
        .into();
        let names: Vec<_> = env.terminal_vars().map(|(name, _)| name).collect();
        assert_eq!(names, ["PATH"]);
    }
}

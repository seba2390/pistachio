//! Process-wide configuration, resolved once at startup.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::Global;

use shell_env::ChildEnv;

#[derive(Debug, Clone)]
pub struct AppConfig {
    /// The `pi` executable. Override with `PISTACHIO_PI_BIN`.
    pub pi_program: PathBuf,
    /// Extra environment for child processes (login-shell `PATH`, …).
    pub child_env: ChildEnv,
    /// pi's session directory, if it could be determined.
    pub sessions_dir: Option<PathBuf>,
    pub home: Option<PathBuf>,
    /// The folder chat-mode sessions run in (see [`pi_sessions::Mode`]).
    pub chat_dir: PathBuf,
    /// Deep search's settings, research instructions and pi extension (see [`deepsearch`]).
    pub deepsearch_dir: PathBuf,
    /// Document parsing's settings, parsers and pi extension (see [`documents`]).
    pub documents_dir: PathBuf,
    /// The pi extension of chats' `python` tool (see [`python_tool`]).
    pub python_dir: PathBuf,
    /// Settings → Tools: the probe extension and the texts written for the model there
    /// (see [`pi_config::tools`]).
    pub tools_dir: PathBuf,
    /// The settings of MCP servers and their pi extension (see [`mcp_servers`]).
    pub mcp_dir: PathBuf,
    /// The sandbox's settings and pi extension (see [`sandbox`]).
    pub sandbox_dir: PathBuf,
    /// Image generation's models, engine, settings and pi extension (see [`image_gen`]).
    pub images_dir: PathBuf,
    /// Local models suggested for this computer: engines, models, setups (see [`local_models`]).
    pub local_models_dir: PathBuf,
    /// Where the skills that come with the app are written (see [`crate::skills::builtin`]).
    pub builtin_skills_dir: PathBuf,
    /// This executable, which runs deep search's web tools for pi and reads documents.
    pub exe: Option<PathBuf>,
    /// Panels to open at startup (`PISTACHIO_OPEN=terminal,diff,files`), for scripted
    /// screenshots and responsiveness checks.
    pub open_at_startup: Vec<String>,
    /// The storyboard to play (`PISTACHIO_DEMO=<file.toml>`, see [`crate::demo`]).
    pub demo: Option<Arc<crate::demo::Storyboard>>,
}

impl Global for AppConfig {}

/// Recently used working folders (newest first), kept current by the sidebar's session scan
/// so the composer's folder menu opens instantly without touching the disk.
#[derive(Debug, Clone, Default)]
pub struct RecentFolders(pub Vec<PathBuf>);

impl Global for RecentFolders {}

/// How many recent folders the folder menu offers.
pub const RECENT_FOLDERS: usize = 8;

impl AppConfig {
    /// The mode of a session running in `cwd`.
    pub fn mode_of(&self, cwd: &std::path::Path) -> pi_sessions::Mode {
        pi_sessions::Mode::of(cwd, &self.chat_dir)
    }

    /// A config for tests: no login-shell environment, temp-dir folders.
    #[cfg(test)]
    pub fn for_tests(pi_program: PathBuf) -> Self {
        Self {
            pi_program,
            child_env: ChildEnv::default(),
            sessions_dir: None,
            home: None,
            chat_dir: std::env::temp_dir().join("pistachio-test-chat"),
            deepsearch_dir: std::env::temp_dir().join("pistachio-test-deepsearch"),
            documents_dir: std::env::temp_dir().join("pistachio-test-documents"),
            python_dir: std::env::temp_dir().join("pistachio-test-python"),
            tools_dir: std::env::temp_dir().join("pistachio-test-tools"),
            mcp_dir: std::env::temp_dir().join("pistachio-test-mcp"),
            sandbox_dir: std::env::temp_dir().join("pistachio-test-sandbox"),
            images_dir: std::env::temp_dir().join("pistachio-test-images"),
            local_models_dir: std::env::temp_dir().join("pistachio-test-local-models"),
            builtin_skills_dir: std::env::temp_dir().join("pistachio-test-skills"),
            exe: Some(PathBuf::from("/app/pistachio")),
            open_at_startup: Vec::new(),
            demo: None,
        }
    }

    /// `child_env` comes from [`ChildEnv::probe`].
    pub fn detect(child_env: ChildEnv) -> Self {
        let home = dirs_home();
        Self {
            pi_program: std::env::var_os("PISTACHIO_PI_BIN")
                .map_or_else(default_pi_program, PathBuf::from),
            child_env,
            sessions_dir: pi_sessions::sessions_dir(),
            home,
            chat_dir: pi_sessions::chat_dir()
                .unwrap_or_else(|| std::env::temp_dir().join("pistachio-chat")),
            deepsearch_dir: deepsearch::config::default_dir()
                .unwrap_or_else(|| std::env::temp_dir().join("pistachio-deepsearch")),
            documents_dir: documents::config::default_dir()
                .unwrap_or_else(|| std::env::temp_dir().join("pistachio-documents")),
            python_dir: pi_sessions::app_dir().map_or_else(
                || std::env::temp_dir().join("pistachio-python"),
                |dir| dir.join("python"),
            ),
            tools_dir: pi_sessions::app_dir().map_or_else(
                || std::env::temp_dir().join("pistachio-tools"),
                |dir| dir.join("tools"),
            ),
            mcp_dir: pi_sessions::app_dir().map_or_else(
                || std::env::temp_dir().join("pistachio-mcp"),
                |dir| dir.join("mcp"),
            ),
            sandbox_dir: sandbox::default_dir(),
            images_dir: image_gen::default_dir(pi_sessions::app_dir()),
            local_models_dir: pi_sessions::app_dir().map_or_else(
                || std::env::temp_dir().join("pistachio-local-models"),
                |dir| dir.join("local-models"),
            ),
            builtin_skills_dir: pi_sessions::app_dir().map_or_else(
                || std::env::temp_dir().join("pistachio-skills"),
                |dir| dir.join("skills"),
            ),
            exe: std::env::current_exe().ok(),
            open_at_startup: std::env::var("PISTACHIO_OPEN").map_or_default(|value| {
                value
                    .split(',')
                    .map(str::trim)
                    .filter(|panel| !panel.is_empty())
                    .map(str::to_owned)
                    .collect()
            }),
            demo: demo_storyboard(),
        }
        .with_bench()
    }

    /// The navigation benchmark needs marked controls and no reopened session.
    fn with_bench(mut self) -> Self {
        if crate::app::perf::bench_requested() {
            widgets::marks::enable();
            self.open_at_startup.push("bench".to_owned());
        }
        self
    }

    /// Whether the app runs scripted (`PISTACHIO_OPEN` or a demo): no session reopened at
    /// start and no update check.
    pub fn scripted(&self) -> bool {
        !self.open_at_startup.is_empty() || self.demo.is_some()
    }
}

/// The storyboard named by `PISTACHIO_DEMO`. A broken one ends the app: a recording must not
/// start without it.
fn demo_storyboard() -> Option<Arc<crate::demo::Storyboard>> {
    let path = PathBuf::from(std::env::var_os("PISTACHIO_DEMO")?);
    match crate::demo::Storyboard::load(&path) {
        Ok(storyboard) => {
            widgets::marks::enable();
            Some(Arc::new(storyboard))
        }
        Err(error) => {
            log::error!("PISTACHIO_DEMO: {error:#}");
            std::process::exit(2);
        }
    }
}

/// `pi` from `PATH`. On Windows npm installs it as `pi.cmd`, which `Command` only finds (and
/// runs through `cmd.exe`) when given its full path, so it is looked up here.
pub(crate) fn default_pi_program() -> PathBuf {
    if cfg!(windows)
        && let Some(path) = std::env::var_os("PATH")
    {
        for dir in std::env::split_paths(&path) {
            for name in ["pi.exe", "pi.cmd", "pi.bat"] {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }
    PathBuf::from("pi")
}

fn dirs_home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::AppConfig;

    #[test]
    fn debug_shows_no_values() {
        let mut config = AppConfig::for_tests("pi".into());
        config.child_env = vec![("API_KEY".into(), "secret".into())].into();
        let shown = format!("{config:?}");
        assert!(shown.contains("API_KEY") && !shown.contains("secret"));
    }
}

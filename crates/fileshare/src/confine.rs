//! The server confines itself with the app's sandbox (the `sandbox` crate): it may write only
//! its own folder and the temporary folder, and read nothing else in the home folder (keys,
//! logins, the owner's files). It keeps the network: that is how members reach it.
//!
//! - Linux: Landlock, which an unprivileged process applies to itself (Linux 5.13 or later).
//! - macOS: Seatbelt: the server starts itself again under `sandbox-exec` with the profile.
//! - Windows: a restricted token (see `sandbox::windows`).
//!
//! This is the second wall: the first is that every file is opened through a handle to the
//! project's folder ([`crate::store`]).

use std::path::{Path, PathBuf};

use sandbox::{Network, Policy};

/// Set in the server started again under the sandbox.
pub const CONFINED_ENV: &str = "PISTACHIO_FILESHARE_CONFINED";

/// The rules for a server whose folder is `dir`.
pub fn policy(dir: &Path) -> Policy {
    let resolve = |path: &Path| sandbox::paths::resolve(path);
    let dir = resolve(dir);
    let home = sandbox::paths::home().map(|home| resolve(&home));
    let mut writable = vec![dir.clone(), resolve(&std::env::temp_dir())];
    writable.dedup();
    Policy {
        project: dir,
        private: home.into_iter().collect(),
        readable: Vec::new(),
        writable,
        hidden: Vec::new(),
        network: Network::On,
        proxy: None,
    }
}

/// What confining did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confined {
    /// The server now runs confined, by this sandbox.
    Yes(&'static str),
    /// It couldn't be, and why: the server runs anyway, with only the first wall.
    No(String),
}

/// Confines this process to `dir`. On macOS this starts the server again under Seatbelt (with
/// the same arguments) and doesn't return unless that fails.
pub fn confine(dir: &Path) -> Confined {
    let policy = policy(dir);
    confine_with(&policy)
}

#[cfg(target_os = "linux")]
fn confine_with(policy: &Policy) -> Confined {
    match sandbox::landlock::apply(policy) {
        Ok(_) => Confined::Yes("Landlock"),
        Err(error) => Confined::No(error),
    }
}

#[cfg(target_os = "macos")]
fn confine_with(policy: &Policy) -> Confined {
    use std::os::unix::process::CommandExt as _;

    if std::env::var_os(CONFINED_ENV).is_some() {
        return Confined::Yes("Seatbelt");
    }
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(error) => return Confined::No(error.to_string()),
    };
    let error = std::process::Command::new(sandbox::seatbelt::SANDBOX_EXEC)
        .arg("-p")
        .arg(sandbox::seatbelt::profile(policy))
        .arg(exe)
        .args(std::env::args_os().skip(1))
        .env(CONFINED_ENV, "1")
        .exec();
    Confined::No(format!("starting under sandbox-exec: {error}"))
}

#[cfg(windows)]
fn confine_with(policy: &Policy) -> Confined {
    if std::env::var_os(CONFINED_ENV).is_some() {
        return Confined::Yes("Windows' sandbox");
    }
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(error) => return Confined::No(error.to_string()),
    };
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let env = [(CONFINED_ENV, "1")];
    // This process stays, holding the job that ends the server with it. A server that can't
    // run with the restricted token (it ends at once) runs at low integrity only: it then
    // can't change anything outside its folder, but can read what the user may.
    let started = std::time::Instant::now();
    let code = match sandbox::windows::run_confined(policy, &exe, &args, &env, true) {
        Ok(code) if code == 0 || started.elapsed() > std::time::Duration::from_secs(20) => {
            std::process::exit(code)
        }
        Ok(code) => format!("it ended with {code}"),
        Err(error) => error,
    };
    log::warn!("the restricted token didn't work ({code}); low integrity only");
    match sandbox::windows::run_confined(policy, &exe, &args, &env, false) {
        Ok(code) => std::process::exit(code),
        Err(error) => Confined::No(error),
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn confine_with(_policy: &Policy) -> Confined {
    Confined::No("this system has no sandbox Pistachio can use".into())
}

/// Where the server's things are, in its folder.
pub fn paths(dir: &Path) -> (PathBuf, PathBuf) {
    (dir.join("key"), dir.join("serve.lock"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_only_its_folder_and_reads_nothing_else_at_home() {
        let Some(home) = sandbox::paths::home() else {
            return;
        };
        let home = sandbox::paths::resolve(&home);
        let dir = home.join(".pistachio/fileshare/data");
        let policy = policy(&dir);
        assert!(policy.may_write(&dir.join("projects/x/files/a.txt")));
        assert!(!policy.may_write(&home.join("notes.txt")));
        assert!(!policy.may_read(&home.join(".ssh/id_ed25519")));
        assert!(!policy.may_read(&home.join("Documents/tax.pdf")));
        assert!(policy.may_read(&dir.join("key")));
        assert!(policy.may_read(Path::new("/etc/resolv.conf")));
        assert_eq!(policy.network, Network::On);
    }
}

//! The Windows sandbox for real: commands at low integrity may change the project and read the
//! system and the user's files, but not change anything else, nor read what is hidden.
//!
//! The command lines have no quotes: `cmd` reads its own (not as other programs do), and the
//! test folders have no spaces.
#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::process::Command;

use sandbox::settings::Network;
use sandbox::{Policy, windows};

/// A home folder of its own inside the user's temporary folder, which only the user, the
/// system and administrators may open (like the real home folder).
struct World {
    _root: tempfile::TempDir,
    project: PathBuf,
    outside: PathBuf,
    open: PathBuf,
    sandbox_dir: PathBuf,
}

impl World {
    fn new() -> Self {
        let root = tempfile::tempdir().expect("temp dir");
        let base = sandbox::paths::resolve(root.path());
        let (project, outside, open, sandbox_dir) = (
            base.join("project"),
            base.join("outside"),
            base.join("open"),
            base.join("sandbox"),
        );
        for dir in [&project, &outside, &open.join(".ssh"), &sandbox_dir] {
            std::fs::create_dir_all(dir).expect("mkdir");
        }
        std::fs::write(outside.join("secret.txt"), "secret").expect("write");
        std::fs::write(open.join("notes.txt"), "notes").expect("write");
        std::fs::write(open.join(".ssh").join("id_ed25519"), "key").expect("write");
        Self {
            _root: root,
            project,
            outside,
            open,
            sandbox_dir,
        }
    }

    fn policy(&self) -> Policy {
        Policy {
            project: self.project.clone(),
            private: vec![self.project.parent().expect("parent").to_path_buf()],
            readable: vec![self.open.clone()],
            writable: vec![self.project.clone()],
            hidden: vec![self.open.join(".ssh")],
            network: Network::On,
            proxy: None,
        }
    }

    /// `cmd /c <line>` in the project, in the sandbox: its exit code.
    fn cmd(&self, policy: &Policy, line: &str) -> i32 {
        let mut command = Command::new(system32("cmd.exe"));
        command.args(["/d", "/c", line]).current_dir(&self.project);
        windows::run(&command, policy, &self.sandbox_dir)
    }
}

fn system32(program: &str) -> PathBuf {
    let root =
        std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    root.join("System32").join(program)
}

fn show(path: &Path) -> String {
    let text = path.display().to_string();
    assert!(!text.contains(' '), "a test folder with a space: {text}");
    text
}

#[test]
fn low_integrity_works_here() {
    windows::works().expect("commands run at low integrity");
}

#[test]
fn commands_change_the_project_and_nothing_else() {
    let world = World::new();
    let policy = world.policy();
    assert_eq!(world.cmd(&policy, "echo made> made.txt"), 0);
    assert_eq!(
        std::fs::read_to_string(world.project.join("made.txt"))
            .expect("made")
            .trim(),
        "made"
    );
    let outside = show(&world.outside.join("new.txt"));
    assert_ne!(world.cmd(&policy, &format!("echo no> {outside}")), 0);
    assert!(
        !world.outside.join("new.txt").exists(),
        "wrote outside the project"
    );
}

#[test]
fn keys_stay_hidden_and_the_rest_can_be_read() {
    let world = World::new();
    let policy = world.policy();
    // Low integrity reads what the user may: only hidden paths are kept from it.
    let secret = show(&world.outside.join("secret.txt"));
    assert_eq!(world.cmd(&policy, &format!("type {secret}")), 0);
    let notes = show(&world.open.join("notes.txt"));
    assert_eq!(world.cmd(&policy, &format!("type {notes}")), 0);
    let key = show(&world.open.join(".ssh").join("id_ed25519"));
    assert_ne!(
        world.cmd(&policy, &format!("type {key}")),
        0,
        "read a hidden file"
    );
    assert_ne!(
        world.cmd(&policy, &format!("echo x> {key}")),
        0,
        "changed a hidden file"
    );
    // Still readable by the user, outside the sandbox.
    assert_eq!(
        std::fs::read_to_string(world.open.join(".ssh").join("id_ed25519")).expect("key"),
        "key"
    );
}

#[test]
fn the_system_can_be_read() {
    let world = World::new();
    let win_ini = show(
        &std::env::var_os("SystemRoot")
            .map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from)
            .join("win.ini"),
    );
    assert_eq!(
        world.cmd(&world.policy(), &format!("type {win_ini} > nul")),
        0
    );
}

#[test]
fn a_folder_no_longer_open_is_closed_again() {
    let world = World::new();
    let mut policy = world.policy();
    policy.writable.push(world.open.clone());
    let made = show(&world.open.join("made.txt"));
    assert_eq!(world.cmd(&policy, &format!("echo one> {made}")), 0);
    policy.writable.pop();
    assert_ne!(
        world.cmd(&policy, &format!("echo two> {made}")),
        0,
        "still open"
    );
    assert_eq!(
        std::fs::read_to_string(world.open.join("made.txt"))
            .expect("made")
            .trim(),
        "one"
    );
}

#[test]
fn commands_get_a_temporary_folder_of_their_own() {
    let world = World::new();
    let policy = world.policy();
    assert_eq!(
        world.cmd(&policy, "echo t> %TEMP%\\t.txt && type %TEMP%\\t.txt"),
        0
    );
    assert!(
        windows::temp_dir(&world.sandbox_dir, &world.project)
            .join("t.txt")
            .exists()
    );
}

#[test]
fn git_bash_runs_in_the_sandbox() {
    let bash = PathBuf::from(r"C:\Program Files\Git\bin\bash.exe");
    if !bash.exists() {
        eprintln!("skipped: no Git Bash here");
        return;
    }
    let world = World::new();
    let policy = world.policy();
    let key = world
        .open
        .join(".ssh")
        .join("id_ed25519")
        .display()
        .to_string()
        .replace('\\', "/");
    let mut command = Command::new(&bash);
    command
        .args([
            "-c",
            &format!("echo hi > bash.txt && git --version && ! cat '{key}' 2>/dev/null"),
        ])
        .current_dir(&world.project);
    assert_eq!(windows::run(&command, &policy, &world.sandbox_dir), 0);
    assert!(world.project.join("bash.txt").exists());
}

/// `cmd /c <line>` run by [`windows::run_confined`], strict or not: its exit code.
fn confined(policy: &Policy, line: &str, strict: bool) -> i32 {
    let args = ["/d", "/c", line].map(std::ffi::OsString::from);
    windows::run_confined(policy, &system32("cmd.exe"), &args, &[], strict)
        .expect("the confined program starts")
}

/// The file server's sandbox: a restricted token at low integrity. It changes its own folder,
/// can't read or change the user's files (the home folder is open only to the user, the system
/// and administrators), and keeps the network.
#[test]
fn a_confined_server_keeps_to_its_folder() {
    let world = World::new();
    let policy = Policy {
        project: world.project.clone(),
        private: Vec::new(),
        readable: Vec::new(),
        writable: vec![world.project.clone()],
        hidden: Vec::new(),
        network: Network::On,
        proxy: None,
    };
    let made = show(&world.project.join("made.txt"));
    assert_eq!(confined(&policy, &format!("echo made> {made}"), true), 0);
    assert!(world.project.join("made.txt").exists());
    assert_eq!(
        confined(&policy, "echo t> %TEMP%\\t.txt && type %TEMP%\\t.txt", true),
        0
    );
    let secret = show(&world.outside.join("secret.txt"));
    assert_ne!(
        confined(&policy, &format!("type {secret}"), true),
        0,
        "read the user's file"
    );
    let planted = show(&world.outside.join("planted.txt"));
    assert_ne!(confined(&policy, &format!("echo x> {planted}"), true), 0);
    assert!(!world.outside.join("planted.txt").exists());
    // Without `strict`, only low integrity: it reads what the user may.
    assert_eq!(confined(&policy, &format!("type {secret}"), false), 0);
    // The system is readable, and the Internet reachable (names and connections). Plain HTTP:
    // Windows' own TLS (Schannel) needs the user's registry, which the token can't read; the
    // file server brings its own TLS.
    let curl = show(&system32("curl.exe"));
    assert_eq!(
        confined(
            &policy,
            &format!("{curl} -sS -o NUL --max-time 30 http://example.com"),
            true
        ),
        0,
        "no network in the restricted token"
    );
}

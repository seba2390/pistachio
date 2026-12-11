//! The Windows sandbox for real: commands in a restricted token may change the project and read
//! the system, but not read or change the rest of the home folder, nor what is hidden.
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
    path.display().to_string()
}

#[test]
fn restricted_tokens_work_here() {
    windows::works().expect("a command runs in a restricted token");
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
    assert_ne!(world.cmd(&policy, &format!("echo no> \"{outside}\"")), 0);
    assert!(
        !world.outside.join("new.txt").exists(),
        "wrote outside the project"
    );
}

#[test]
fn the_home_folder_stays_private_except_what_is_open() {
    let world = World::new();
    let policy = world.policy();
    let secret = show(&world.outside.join("secret.txt"));
    assert_ne!(
        world.cmd(&policy, &format!("type \"{secret}\"")),
        0,
        "read a private file"
    );
    let notes = show(&world.open.join("notes.txt"));
    assert_eq!(
        world.cmd(&policy, &format!("type \"{notes}\"")),
        0,
        "could not read an open file"
    );
    let key = show(&world.open.join(".ssh").join("id_ed25519"));
    assert_ne!(
        world.cmd(&policy, &format!("type \"{key}\"")),
        0,
        "read a hidden file"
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
        world.cmd(&world.policy(), &format!("type \"{win_ini}\" > nul")),
        0
    );
}

#[test]
fn a_folder_no_longer_open_is_closed_again() {
    let world = World::new();
    let mut policy = world.policy();
    let notes = show(&world.open.join("notes.txt"));
    assert_eq!(world.cmd(&policy, &format!("type \"{notes}\"")), 0);
    policy.readable.clear();
    assert_ne!(
        world.cmd(&policy, &format!("type \"{notes}\"")),
        0,
        "still open"
    );
}

#[test]
fn commands_get_a_temporary_folder_of_their_own() {
    let world = World::new();
    let policy = world.policy();
    assert_eq!(
        world.cmd(
            &policy,
            "echo t> \"%TEMP%\\t.txt\" && type \"%TEMP%\\t.txt\""
        ),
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
    let secret = world
        .outside
        .join("secret.txt")
        .display()
        .to_string()
        .replace('\\', "/");
    let mut command = Command::new(&bash);
    command
        .args([
            "-c",
            &format!("echo hi > bash.txt && git --version && ! cat '{secret}' 2>/dev/null"),
        ])
        .current_dir(&world.project);
    assert_eq!(windows::run(&command, &policy, &world.sandbox_dir), 0);
    assert!(world.project.join("bash.txt").exists());
}

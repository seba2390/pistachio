//! The server on this device: the app runs it itself (`pistachio --fileshare serve`, see
//! [`crate::cli`]), in the background, apart from the app, so it keeps answering when the app
//! is closed. Laid out as over SSH (`install-fileshare.sh`): `data-dir` in the base folder
//! (`~/.pistachio/fileshare`) names the data folder, and `serve.log` is what it says. It starts
//! again when one logs in where that is asked for: a launch agent on macOS, a crontab `@reboot`
//! line on Linux, a scheduled task at log-on on Windows.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use serde::Deserialize;

use crate::cli::PID_FILE;
use crate::confine;

/// How to run the server's commands: a program, and the words before the command.
#[derive(Debug, Clone)]
pub struct Program {
    pub exe: PathBuf,
    pub prefix: Vec<OsString>,
}

impl Program {
    /// The app itself (`pistachio --fileshare …`).
    pub fn this_app() -> std::io::Result<Self> {
        Ok(Self {
            exe: std::env::current_exe()?,
            prefix: vec![crate::cli::FLAG.into()],
        })
    }

    fn command(&self, args: &[&std::ffi::OsStr]) -> Command {
        let mut command = platform::command(&self.exe);
        command.args(&self.prefix).args(args);
        command
    }

    /// Runs `args` and returns what it printed.
    fn output(&self, args: &[&std::ffi::OsStr]) -> anyhow::Result<String> {
        let output = self
            .command(args)
            .stdin(Stdio::null())
            .output()
            .with_context(|| format!("starting {}", self.exe.display()))?;
        if !output.status.success() {
            bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

/// How the device's owner wants it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setup {
    /// The data folder.
    pub folder: PathBuf,
    /// Whether it starts again at log-in; `None` leaves that as it is.
    pub autostart: Option<bool>,
    pub max_file: Option<u64>,
    pub trash_days: Option<u64>,
}

/// How it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// Its key (hex).
    pub id: Option<String>,
    pub folder: PathBuf,
    pub running: bool,
    pub autostart: bool,
    pub max_file: u64,
    pub trash_days: u64,
}

#[derive(Deserialize)]
struct StatusReply {
    id: Option<String>,
    running: bool,
    max_file: u64,
    trash_days: u64,
}

#[derive(Deserialize)]
struct InitReply {
    id: String,
    #[serde(default)]
    changed: bool,
}

/// `~/.pistachio/fileshare`.
pub fn base_dir() -> Option<PathBuf> {
    sandbox::paths::home().map(|home| home.join(".pistachio").join("fileshare"))
}

/// The data folder kept in `base`, if the server was set up.
fn data_dir(base: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(base.join("data-dir")).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| PathBuf::from(text))
}

/// How the server set up in `base` is, or `None` when it wasn't.
pub fn status(program: &Program, base: &Path) -> anyhow::Result<Option<Status>> {
    let Some(folder) = data_dir(base) else {
        return Ok(None);
    };
    let out = program.output(&["status".as_ref(), "--dir".as_ref(), folder.as_os_str()])?;
    let reply: StatusReply = serde_json::from_str(out.trim()).context("reading its status")?;
    Ok(Some(Status {
        id: reply.id,
        folder,
        running: reply.running,
        autostart: autostart::is_on(),
        max_file: reply.max_file,
        trash_days: reply.trash_days,
    }))
}

/// Sets the server up in `base` as `setup` says, lets `owner` make projects, and starts it
/// (again, when it ran with other settings). Returns its key once it runs.
pub fn install(
    program: &Program,
    base: &Path,
    owner: &str,
    setup: &Setup,
) -> anyhow::Result<String> {
    std::fs::create_dir_all(base)?;
    std::fs::create_dir_all(&setup.folder)
        .with_context(|| format!("making {}", setup.folder.display()))?;
    let folder = setup.folder.canonicalize()?;
    let old = data_dir(base);
    std::fs::write(base.join("data-dir"), format!("{}\n", folder.display()))?;
    let mut args: Vec<OsString> = vec![
        "init".into(),
        "--dir".into(),
        folder.clone().into(),
        "--owner".into(),
        owner.into(),
    ];
    if let Some(bytes) = setup.max_file {
        args.extend(["--max-file".into(), bytes.to_string().into()]);
    }
    if let Some(days) = setup.trash_days {
        args.extend(["--trash-days".into(), days.to_string().into()]);
    }
    let args: Vec<&std::ffi::OsStr> = args.iter().map(OsString::as_os_str).collect();
    let init: InitReply =
        serde_json::from_str(program.output(&args)?.trim()).context("reading what it said")?;
    let moved = old.as_ref().is_some_and(|old| *old != folder);
    if let Some(old) = old.as_ref().filter(|_| moved) {
        stop(old);
    }
    if init.changed || moved || !running(&folder) {
        stop(&folder);
        start(program, base, &folder)?;
    }
    if let Some(on) = setup.autostart {
        autostart::set(on, program, &folder, base)?;
    }
    let started = Instant::now();
    while !running(&folder) {
        if started.elapsed() > Duration::from_secs(20) {
            let log = std::fs::read_to_string(base.join("serve.log")).unwrap_or_default();
            let tail: Vec<&str> = log.lines().rev().take(5).collect();
            bail!(
                "file sharing didn't start. {}",
                tail.into_iter().rev().collect::<Vec<_>>().join("\n")
            );
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(init.id)
}

/// Stops the server set up in `base`, if one runs.
pub fn stop_server(base: &Path) {
    if let Some(folder) = data_dir(base) {
        stop(&folder);
    }
}

/// Starts the server set up in `base` again, unless it runs, and waits until it does.
pub fn start_server(program: &Program, base: &Path) -> anyhow::Result<()> {
    let folder = data_dir(base).context("file sharing isn't set up here")?;
    if !running(&folder) {
        start(program, base, &folder)?;
    }
    let started = Instant::now();
    while !running(&folder) {
        if started.elapsed() > Duration::from_secs(20) {
            bail!("file sharing didn't start");
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

/// Starts the server set up in `base` again when one logs in (`on`), or not.
pub fn set_autostart(program: &Program, base: &Path, on: bool) -> anyhow::Result<()> {
    let folder = data_dir(base).context("file sharing isn't set up here")?;
    autostart::set(on, program, &folder, base)
}

/// Takes file sharing off this device: stops the server, no longer starts it at log-in, and
/// deletes `base` with the program, its key and (kept there unless another was chosen) its
/// data folder. A data folder outside `base` is kept, and returned.
pub fn uninstall(program: &Program, base: &Path) -> anyhow::Result<Option<PathBuf>> {
    let folder = data_dir(base);
    if let Some(folder) = &folder {
        stop(folder);
        autostart::set(false, program, folder, base)?;
    }
    if base.exists() {
        std::fs::remove_dir_all(base).with_context(|| format!("deleting {}", base.display()))?;
    }
    Ok(folder.filter(|folder| !folder.starts_with(base)))
}

/// Whether a server runs in `folder` (it holds the lock).
pub fn running(folder: &Path) -> bool {
    let (_, lock) = confine::paths(folder);
    std::fs::File::options()
        .read(true)
        .write(true)
        .open(lock)
        .is_ok_and(|file| file.try_lock().is_err())
}

/// Starts the server in `folder`, on its own, writing to `serve.log` in `base`.
fn start(program: &Program, base: &Path, folder: &Path) -> anyhow::Result<()> {
    let log = std::fs::File::options()
        .create(true)
        .append(true)
        .open(base.join("serve.log"))?;
    let mut command = program.command(&["serve".as_ref(), "--dir".as_ref(), folder.as_os_str()]);
    command
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        // Its own group: it isn't ended with the app's.
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
    command.spawn().context("starting file sharing")?;
    Ok(())
}

/// Stops the server in `folder`, if one runs, and waits for it to end.
pub fn stop(folder: &Path) {
    if !running(folder) {
        return;
    }
    let Some(pid) = std::fs::read_to_string(folder.join(PID_FILE))
        .ok()
        .and_then(|pid| pid.trim().parse::<u32>().ok())
    else {
        return;
    };
    let pid = pid.to_string();
    #[cfg(unix)]
    let _ = Command::new("kill").arg(&pid).status();
    #[cfg(windows)]
    let _ = platform::command("taskkill")
        .args(["/f", "/t", "/pid", &pid])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let started = Instant::now();
    while running(folder) && started.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Starting the server again at log-in.
mod autostart {
    use super::*;

    #[cfg(target_os = "macos")]
    const LABEL: &str = "io.github.seba2390.pistachio.fileshare";

    #[cfg(target_os = "macos")]
    fn plist() -> Option<PathBuf> {
        sandbox::paths::home().map(|home| {
            home.join("Library/LaunchAgents")
                .join(format!("{LABEL}.plist"))
        })
    }

    #[cfg(target_os = "macos")]
    pub fn is_on() -> bool {
        plist().is_some_and(|plist| plist.exists())
    }

    /// A launch agent, loaded at the next log-in (the server runs already).
    #[cfg(target_os = "macos")]
    pub fn set(on: bool, program: &Program, folder: &Path, base: &Path) -> anyhow::Result<()> {
        let Some(plist) = plist() else {
            bail!("no home folder");
        };
        if !on {
            let _ = std::fs::remove_file(&plist);
            return Ok(());
        }
        let escape = |text: &str| {
            text.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        };
        let mut words: Vec<String> = vec![program.exe.display().to_string()];
        words.extend(
            program
                .prefix
                .iter()
                .map(|word| word.to_string_lossy().into_owned()),
        );
        words.extend(["serve".into(), "--dir".into(), folder.display().to_string()]);
        let arguments = words.iter().fold(String::new(), |mut text, word| {
            use std::fmt::Write as _;
            let _ = writeln!(text, "    <string>{}</string>", escape(word));
            text
        });
        let log = escape(&base.join("serve.log").display().to_string());
        let text = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
             \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\">\n<dict>\n  <key>Label</key>\n  <string>{LABEL}</string>\n  \
             <key>ProgramArguments</key>\n  <array>\n{arguments}  </array>\n  \
             <key>RunAtLoad</key>\n  <true/>\n  <key>StandardOutPath</key>\n  \
             <string>{log}</string>\n  <key>StandardErrorPath</key>\n  <string>{log}</string>\n\
             </dict>\n</plist>\n"
        );
        if let Some(dir) = plist.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&plist, text)?;
        Ok(())
    }

    #[cfg(target_os = "linux")]
    const MARK: &str = "# pistachio-fileshare";

    #[cfg(target_os = "linux")]
    fn crontab() -> String {
        Command::new("crontab")
            .arg("-l")
            .stderr(Stdio::null())
            .output()
            .map_or_default(|out| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    #[cfg(target_os = "linux")]
    pub fn is_on() -> bool {
        crontab().lines().any(|line| line.ends_with(MARK))
    }

    /// A crontab `@reboot` line.
    #[cfg(target_os = "linux")]
    pub fn set(on: bool, program: &Program, folder: &Path, base: &Path) -> anyhow::Result<()> {
        use std::io::Write as _;
        let quote = |text: &str| format!("'{}'", text.replace('\'', r"'\''"));
        let mut lines: Vec<String> = crontab()
            .lines()
            .filter(|line| !line.ends_with(MARK))
            .map(str::to_owned)
            .collect();
        if on {
            let mut words = vec![quote(&program.exe.display().to_string())];
            words.extend(
                program
                    .prefix
                    .iter()
                    .map(|word| quote(&word.to_string_lossy())),
            );
            words.extend([
                "serve".to_owned(),
                "--dir".to_owned(),
                quote(&folder.display().to_string()),
            ]);
            lines.push(format!(
                "@reboot {} >> {} 2>&1 {MARK}",
                words.join(" "),
                quote(&base.join("serve.log").display().to_string())
            ));
        } else if !is_on() {
            return Ok(());
        }
        let mut child = Command::new("crontab")
            .arg("-")
            .stdin(Stdio::piped())
            .spawn()
            .context("crontab")?;
        if let Some(stdin) = child.stdin.as_mut() {
            for line in &lines {
                writeln!(stdin, "{line}")?;
            }
        }
        if !child.wait()?.success() {
            bail!("crontab refused the change");
        }
        Ok(())
    }

    #[cfg(windows)]
    const TASK: &str = "PistachioFileshare";

    #[cfg(windows)]
    pub fn is_on() -> bool {
        platform::command("schtasks")
            .args(["/query", "/tn", TASK])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    /// A scheduled task at log-on.
    #[cfg(windows)]
    pub fn set(on: bool, program: &Program, folder: &Path, _base: &Path) -> anyhow::Result<()> {
        if !on {
            if is_on() {
                let _ = platform::command("schtasks")
                    .args(["/delete", "/f", "/tn", TASK])
                    .stdout(Stdio::null())
                    .status();
            }
            return Ok(());
        }
        let mut words = vec![format!("\"{}\"", program.exe.display())];
        words.extend(
            program
                .prefix
                .iter()
                .map(|word| word.to_string_lossy().into_owned()),
        );
        words.extend([
            "serve".to_owned(),
            "--dir".to_owned(),
            format!("\"{}\"", folder.display()),
        ]);
        let status = platform::command("schtasks")
            .args(["/create", "/f", "/tn", TASK, "/sc", "onlogon", "/tr"])
            .arg(words.join(" "))
            .stdout(Stdio::null())
            .status()?;
        if !status.success() {
            bail!("Windows didn't make the log-on task");
        }
        Ok(())
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    pub fn is_on() -> bool {
        false
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    pub fn set(_: bool, _: &Program, _: &Path, _: &Path) -> anyhow::Result<()> {
        bail!("starting at log-in isn't supported here")
    }
}

//! Installing Pistachio's file server for shared projects on a host, and asking how it is
//! (see the `fileshare` crate). Everything goes into `~/.pistachio/fileshare`, without root.

use std::time::Duration;

use serde::Deserialize;

use crate::RemoteError;
use crate::process;
use crate::ssh::{Ssh, script_result, sh_quote};

const INSTALL_SCRIPT: &str = include_str!("scripts/install-fileshare.sh");
const CONTROL_SCRIPT: &str = include_str!("scripts/control-fileshare.sh");

/// What [`Ssh::control_fileshare`] does to the file server on a host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileshareAction {
    Stop,
    Start,
    /// Start it again when the device starts (`true`), or not.
    Autostart(bool),
    /// Stop it and delete it, with its data folder when that is its own.
    Remove,
}

impl FileshareAction {
    fn word(self) -> &'static str {
        match self {
            Self::Stop => "stop",
            Self::Start => "start",
            Self::Autostart(true) => "autostart-on",
            Self::Autostart(false) => "autostart-off",
            Self::Remove => "remove",
        }
    }
}

/// The data folder a removal kept (one chosen outside `~/.pistachio/fileshare`), from what
/// [`CONTROL_SCRIPT`] printed.
fn kept_folder(out: &str) -> Option<String> {
    out.lines()
        .find_map(|line| line.strip_prefix("PISTACHIO_KEPT="))
        .map(|folder| folder.trim().to_owned())
        .filter(|folder| !folder.is_empty())
}

/// Downloads can be slow; give up after this long.
const INSTALL_TIMEOUT: Duration = Duration::from_mins(10);

/// The folder on the host, relative to its home folder.
pub const FILESHARE_DIR: &str = ".pistachio/fileshare";

/// Where an uploaded server goes until the installer puts it in place.
const UPLOAD: &str = ".pistachio/fileshare/bin/pistachio-fileshare.upload";

/// How the server is set up: what the device's owner chooses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileshareSettings {
    /// Where its projects are kept (`~/` for the home folder); empty keeps the folder it has,
    /// else `~/.pistachio/fileshare/data`.
    pub folder: String,
    /// Whether it starts again when the device does.
    pub autostart: bool,
    /// The largest file a member may put, in bytes (`None`: unchanged).
    pub max_file: Option<u64>,
    /// How many days deleted files are kept (`None`: unchanged).
    pub trash_days: Option<u64>,
}

/// The installed server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fileshare {
    /// Its key (hex): what the app reaches it by.
    pub id: String,
    pub version: String,
    /// Whether it starts again when the host does.
    pub autostart: bool,
    /// Whether it was running when the installer finished.
    pub running: bool,
}

#[derive(Deserialize)]
struct Init {
    id: String,
    #[serde(default)]
    version: String,
}

/// What `pistachio-fileshare status` says, and how it is set up.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FileshareStatus {
    pub id: Option<String>,
    pub running: bool,
    pub version: String,
    #[serde(default)]
    pub max_file: Option<u64>,
    #[serde(default)]
    pub trash_days: Option<u64>,
    /// Where its projects are kept.
    #[serde(default)]
    pub folder: String,
    /// Whether it starts again when the device does.
    #[serde(default)]
    pub autostart: bool,
}

/// The installer with its arguments.
pub fn fileshare_script(version: &str, owner: &str, settings: &FileshareSettings) -> String {
    let number = |value: Option<u64>| value.map_or_else(String::new, |value| value.to_string());
    format!(
        "set -- {} {} {} {} {} {}\n{INSTALL_SCRIPT}",
        sh_quote(version),
        sh_quote(owner),
        sh_quote(&settings.folder),
        if settings.autostart { "yes" } else { "no" },
        sh_quote(&number(settings.max_file)),
        sh_quote(&number(settings.trash_days)),
    )
}

/// Tells how the server installed on the host is: the home folder, its folder, whether it
/// starts with the device, then `status`'s JSON.
const STATUS_SCRIPT: &str = r#"printf 'PISTACHIO_HOME=%s\n' "$HOME"
D=$HOME/.pistachio/fileshare
B=$D/bin/pistachio-fileshare
[ -x "$B" ] || B=$B.exe
[ -x "$B" ] || exit 0
DATA=$D/data
[ -f "$D/data-dir" ] && DATA=$(cat "$D/data-dir")
printf 'PISTACHIO_DATA=%s\n' "$DATA"
if crontab -l 2>/dev/null | grep -q '# pistachio-fileshare$' \
  || schtasks //query //tn PistachioFileshare >/dev/null 2>&1; then
  printf 'PISTACHIO_AUTOSTART=yes\n'
fi
"$B" status --dir "$DATA""#;

/// `folder` with the home folder `home` as `~`.
fn tilde(folder: &str, home: &str) -> String {
    match folder.strip_prefix(home) {
        Some(rest) if !home.is_empty() && (rest.is_empty() || rest.starts_with('/')) => {
            format!("~{rest}")
        }
        _ => folder.to_owned(),
    }
}

/// What [`STATUS_SCRIPT`] printed.
fn parse_status(out: &str) -> Option<FileshareStatus> {
    let value = |name: &str| {
        out.lines()
            .find_map(|line| line.strip_prefix(name))
            .map(|value| value.trim().to_owned())
    };
    let line = out
        .lines()
        .rev()
        .find(|line| line.trim_start().starts_with('{'))?;
    let mut status: FileshareStatus = serde_json::from_str(line).ok()?;
    let home = value("PISTACHIO_HOME=").unwrap_or_default();
    status.folder = tilde(&value("PISTACHIO_DATA=").unwrap_or_default(), &home);
    status.autostart = value("PISTACHIO_AUTOSTART=").as_deref() == Some("yes");
    Some(status)
}

impl Ssh {
    /// Installs the file server of `version` on the host and starts it, letting `owner` (this
    /// Pistachio's key) make projects there. `binary`: a server built for the host to send
    /// instead of downloading the release's (for builds that aren't released). `on_step`
    /// hears short progress messages.
    pub fn install_fileshare(
        &self,
        version: &str,
        owner: &str,
        settings: &FileshareSettings,
        binary: Option<Vec<u8>>,
        mut on_step: impl FnMut(&str),
    ) -> Result<Fileshare, RemoteError> {
        if let Some(binary) = binary {
            on_step("Sending file sharing");
            self.write_file(UPLOAD, binary, false)?;
        }
        let script = format!(
            "{{\n{}\n}} 2>&1",
            fileshare_script(version, owner, settings)
        );
        let mut init = None;
        let (mut autostart, mut running) = (false, false);
        let mut log: Vec<String> = Vec::new();
        let output =
            process::run_streaming(self.script_command(&script)?, INSTALL_TIMEOUT, |line| {
                if let Some(step) = line.strip_prefix("PISTACHIO_STEP=") {
                    on_step(step);
                } else if let Some(json) = line.strip_prefix("PISTACHIO_FILESHARE=") {
                    init = serde_json::from_str::<Init>(json.trim()).ok();
                } else if let Some(value) = line.strip_prefix("PISTACHIO_AUTOSTART=") {
                    autostart = value.trim() == "yes";
                } else if let Some(value) = line.strip_prefix("PISTACHIO_RUNNING=") {
                    running = value.trim() == "yes";
                } else if !line.trim().is_empty() {
                    log.push(line.to_owned());
                }
            })?;
        let tail = log
            .iter()
            .rev()
            .take(8)
            .rev()
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        match script_result(output) {
            Ok(_) => {
                let init = init.ok_or_else(|| {
                    RemoteError::Failed(format!("The installer did not finish.\n{tail}"))
                })?;
                Ok(Fileshare {
                    id: init.id,
                    version: init.version,
                    autostart,
                    running,
                })
            }
            Err(RemoteError::Failed(stderr)) => Err(RemoteError::Failed(if tail.is_empty() {
                stderr
            } else {
                tail
            })),
            Err(error) => Err(error),
        }
    }

    /// Stops, starts or removes the file server on the host. A removal returns the data folder
    /// it kept, if one was chosen outside `~/.pistachio/fileshare`.
    pub fn control_fileshare(
        &self,
        action: FileshareAction,
    ) -> Result<Option<String>, RemoteError> {
        let out = self.exec(&format!("set -- {}\n{CONTROL_SCRIPT}", action.word()))?;
        Ok(kept_folder(&out))
    }

    /// How the file server on the host is, or `None` when it isn't installed.
    pub fn fileshare_status(&self) -> Result<Option<FileshareStatus>, RemoteError> {
        Ok(parse_status(&self.exec(STATUS_SCRIPT)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> FileshareSettings {
        FileshareSettings {
            folder: "~/Shared files".into(),
            autostart: true,
            max_file: Some(1 << 30),
            trash_days: None,
        }
    }

    #[test]
    fn a_removal_says_which_folder_it_kept() {
        assert_eq!(
            super::kept_folder("PISTACHIO_KEPT=/home/ann/Shared\n").as_deref(),
            Some("/home/ann/Shared")
        );
        assert_eq!(super::kept_folder(""), None);
    }

    #[test]
    fn reads_how_the_server_is() {
        let out = "PISTACHIO_HOME=/home/ann\nPISTACHIO_DATA=/home/ann/.pistachio/fileshare/data\n\
                   PISTACHIO_AUTOSTART=yes\n\
                   {\"id\":\"ab\",\"running\":true,\"version\":\"0.7.9\",\"max_file\":5,\"trash_days\":30}\n";
        let status = parse_status(out).unwrap();
        assert_eq!(status.folder, "~/.pistachio/fileshare/data");
        assert!(status.autostart && status.running);
        assert_eq!((status.max_file, status.trash_days), (Some(5), Some(30)));
        assert_eq!(tilde("/home/annie/x", "/home/ann"), "/home/annie/x");
        assert_eq!(parse_status(""), None);
    }

    #[test]
    fn script_is_valid_sh() {
        let script = fileshare_script("0.7.9", &"ab".repeat(32), &settings());
        let status = std::process::Command::new("/bin/sh")
            .args(["-n", "-c", &script])
            .status()
            .unwrap();
        assert!(status.success());
        assert!(script.starts_with("set -- ") && script.contains("0.7.9"));
    }

    #[test]
    fn reads_the_status() {
        let status: FileshareStatus =
            serde_json::from_str(r#"{"id":"ab","running":true,"version":"0.7.9"}"#).unwrap();
        assert!(status.running);
        assert_eq!(status.id.as_deref(), Some("ab"));
    }

    /// Runs the installer for real in a scratch home folder with a server built here (sent as
    /// if uploaded): it starts, says its key, and `status` sees it running.
    #[test]
    #[ignore = "needs the pistachio-fileshare binary built (cargo build -p fileshare)"]
    fn installs_and_starts_in_a_scratch_home() {
        let home = tempfile::tempdir().unwrap();
        let built = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/debug/pistachio-fileshare");
        let upload = home.path().join(UPLOAD);
        std::fs::create_dir_all(upload.parent().unwrap()).unwrap();
        std::fs::copy(&built, &upload).unwrap();
        let owner = "ab".repeat(32);
        let out = std::process::Command::new("/bin/sh")
            .args(["-c", &fileshare_script("0.7.8", &owner, &settings())])
            .env("HOME", home.path())
            .env("PISTACHIO_FILESHARE_NO_AUTOSTART", "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        eprintln!("{stdout}\n{}", String::from_utf8_lossy(&out.stderr));
        let bin = home
            .path()
            .join(".pistachio/fileshare/bin/pistachio-fileshare");
        let _ = std::process::Command::new("pkill")
            .args(["-f", &format!("{} serve", bin.display())])
            .status();
        assert!(out.status.success());
        assert!(stdout.contains("PISTACHIO_FILESHARE={\"id\":"));
        assert!(stdout.contains("PISTACHIO_RUNNING=yes"));
        assert!(home.path().join("Shared files/server.json").exists());
        let status = std::process::Command::new("/bin/sh")
            .args(["-c", STATUS_SCRIPT])
            .env("HOME", home.path())
            .output()
            .unwrap();
        let status = parse_status(&String::from_utf8_lossy(&status.stdout)).unwrap();
        assert_eq!(status.folder, "~/Shared files");
        assert_eq!(status.max_file, Some(1 << 30));
    }
}

//! Installing Pistachio's file server for shared projects on a host, and asking how it is
//! (see the `fileshare` crate). Everything goes into `~/.pistachio/fileshare`, without root.

use std::time::Duration;

use serde::Deserialize;

use crate::RemoteError;
use crate::process;
use crate::ssh::{Ssh, script_result, sh_quote};

const INSTALL_SCRIPT: &str = include_str!("scripts/install-fileshare.sh");

/// Downloads can be slow; give up after this long.
const INSTALL_TIMEOUT: Duration = Duration::from_mins(10);

/// The folder on the host, relative to its home folder.
pub const FILESHARE_DIR: &str = ".pistachio/fileshare";

/// Where an uploaded server goes until the installer puts it in place.
const UPLOAD: &str = ".pistachio/fileshare/bin/pistachio-fileshare.upload";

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

/// What `pistachio-fileshare status` says.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FileshareStatus {
    pub id: Option<String>,
    pub running: bool,
    pub version: String,
}

/// The installer with its arguments.
pub fn fileshare_script(version: &str, owner: &str) -> String {
    format!(
        "set -- {} {}\n{INSTALL_SCRIPT}",
        sh_quote(version),
        sh_quote(owner)
    )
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
        binary: Option<Vec<u8>>,
        mut on_step: impl FnMut(&str),
    ) -> Result<Fileshare, RemoteError> {
        if let Some(binary) = binary {
            on_step("Sending file sharing");
            self.write_file(UPLOAD, binary, false)?;
        }
        let script = format!("{{\n{}\n}} 2>&1", fileshare_script(version, owner));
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

    /// How the file server on the host is, or `None` when it isn't installed.
    pub fn fileshare_status(&self) -> Result<Option<FileshareStatus>, RemoteError> {
        let script = format!(
            "D=$HOME/{FILESHARE_DIR}; B=$D/bin/pistachio-fileshare; [ -x \"$B\" ] || B=$B.exe; \
             if [ -x \"$B\" ]; then \"$B\" status --dir \"$D/data\"; fi"
        );
        let out = self.exec(&script)?;
        let line = out
            .lines()
            .rev()
            .find(|line| line.trim_start().starts_with('{'));
        Ok(line.and_then(|line| serde_json::from_str(line).ok()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_is_valid_sh() {
        let script = fileshare_script("0.7.9", &"ab".repeat(32));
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
            .args(["-c", &fileshare_script("0.7.8", &owner)])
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
    }
}

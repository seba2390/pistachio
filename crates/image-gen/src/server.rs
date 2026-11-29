//! The engine's server, kept running by the app while the tool may be used, so the model stays
//! loaded between pictures: loading it is most of the time (9 of 17 s on a CPU for tier 1).
//!
//! It listens on a free port of this computer only and wants a random key (from a file, so it
//! doesn't show in the process list). The model's weights are loaded at the first picture and
//! dropped again after [`IDLE_RELEASE`] without one, so a server nobody uses holds little
//! memory. What the tool needs to reach it goes in [`STATUS_FILE`].

use std::collections::VecDeque;
use std::fs;
use std::io::{BufRead as _, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::catalog::ImageModel;

/// What the tool reads to reach the server, in the images folder.
pub const STATUS_FILE: &str = "server.json";
/// Seconds without a picture after which the weights are dropped.
const IDLE_RELEASE: u32 = 300;
/// The server starts in moments: the weights load with the first picture.
const START_TIMEOUT: Duration = Duration::from_secs(60);
const LOG_LINES: usize = 20;

/// A running server; dropping it stops it.
#[derive(Debug)]
pub struct Server {
    child: Child,
    pub port: u16,
    pub model: &'static str,
    run_dir: PathBuf,
    status_file: PathBuf,
}

impl Server {
    /// Starts `bin`'s server with `model`, whose files are in `model_dir`, and waits until it
    /// answers. `images` is the images folder. Blocks for up to a minute.
    pub fn start(
        bin: &Path,
        model: &'static ImageModel,
        model_dir: &Path,
        images: &Path,
    ) -> Result<Self, String> {
        let run_dir = images.join("run");
        fs::create_dir_all(run_dir.join("output")).map_err(|e| e.to_string())?;
        let key = format!("{:016x}{:016x}", fastrand::u64(..), fastrand::u64(..));
        let key_file = run_dir.join("key");
        write_private(&key_file, &key).map_err(|e| format!("writing its key: {e}"))?;
        let port = free_port().ok_or("no free port on this computer")?;
        let mut command = platform::command(crate::engine::server_program(bin));
        command
            .args(["--listen-ip", "127.0.0.1", "--listen-port"])
            .arg(port.to_string())
            .arg("--api-key-file")
            .arg(&key_file)
            .arg("--model-dir")
            .arg(model_dir)
            .arg("--output-dir")
            .arg(run_dir.join("output"))
            .args(["--weight-residency-ttl", &IDLE_RELEASE.to_string()])
            .args(model_args(model, model_dir))
            .current_dir(&run_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        // Its own process group, so stopping it stops all of it.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command
            .spawn()
            .map_err(|e| format!("could not start the engine: {e}"))?;
        let pid_file = run_dir.join("server.pid");
        let _ = fs::write(&pid_file, format!("{} {}", child.id(), std::process::id()));
        let log = keep_log(&mut child);
        let deadline = Instant::now() + START_TIMEOUT;
        loop {
            if let Ok(Some(status)) = child.try_wait() {
                let _ = fs::remove_file(&pid_file);
                return Err(format!(
                    "the engine stopped ({status}):\n{}",
                    lines(&log).trim()
                ));
            }
            if answers(port, &key) {
                break;
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                let _ = fs::remove_file(&pid_file);
                return Err(format!(
                    "the engine did not answer within a minute:\n{}",
                    lines(&log).trim()
                ));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let status_file = images.join(STATUS_FILE);
        let status = json!({
            "port": port,
            "key": key,
            "model": {
                "id": model.id,
                "name": model.label(),
                "dimensions": {
                    "square": model.dimensions(crate::catalog::Shape::Square),
                    "portrait": model.dimensions(crate::catalog::Shape::Portrait),
                    "landscape": model.dimensions(crate::catalog::Shape::Landscape),
                },
                "steps": model.recipe.steps,
                "cfg": model.recipe.cfg,
                "sampler": model.recipe.sampler,
                "flow_shift": model.recipe.flow_shift,
                "preview": model.recipe.preview,
            },
        });
        write_private(&status_file, &format!("{status:#}\n"))
            .map_err(|e| format!("writing {}: {e}", status_file.display()))?;
        Ok(Self {
            child,
            port,
            model: model.id,
            run_dir,
            status_file,
        })
    }

    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.status_file);
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_file(self.run_dir.join("server.pid"));
    }
}

/// The engine options that load `model` from `dir`.
pub fn model_args(model: &ImageModel, dir: &Path) -> Vec<String> {
    let mut args = Vec::new();
    for file in model.files {
        args.push(file.role.option().to_owned());
        args.push(dir.join(file.name).to_string_lossy().into_owned());
    }
    args.extend(model.load_args.iter().map(|&arg| arg.to_owned()));
    args
}

/// Removes the status file a server left (the app ended without stopping it), so the tool doesn't
/// try a server that is gone. Leftover processes are stopped by `local_models::stop_orphans`.
pub fn forget_leftover(images: &Path) {
    let _ = fs::remove_file(images.join(STATUS_FILE));
}

/// Whether the server answers with `key`.
fn answers(port: u16, key: &str) -> bool {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(2)))
        .http_status_as_error(false)
        .build()
        .new_agent();
    agent
        .get(format!("http://127.0.0.1:{port}/sdcpp/v1/models/status"))
        .header("Authorization", format!("Bearer {key}"))
        .call()
        .is_ok_and(|response| response.status().is_success())
}

fn free_port() -> Option<u16> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).ok()?;
    listener.local_addr().ok().map(|address| address.port())
}

/// Writes `text` readable by this user only.
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    fs::write(path, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// The last lines of what the engine writes, for errors.
fn keep_log(child: &mut Child) -> Arc<Mutex<VecDeque<String>>> {
    let log = Arc::new(Mutex::new(VecDeque::new()));
    if let Some(stderr) = child.stderr.take() {
        let log = log.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                let mut log = log.lock().unwrap_or_else(PoisonError::into_inner);
                if log.len() == LOG_LINES {
                    log.pop_front();
                }
                log.push_back(line);
            }
        });
    }
    log
}

fn lines(log: &Mutex<VecDeque<String>>) -> String {
    log.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .cloned()
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::model_args;
    use crate::catalog::MODELS;

    #[test]
    fn models_load_from_their_folder() {
        let args = model_args(&MODELS[0], Path::new("/m"));
        assert_eq!(
            args,
            [
                "--model",
                "/m/sd_turbo.safetensors",
                "--taesd",
                "/m/taesd.safetensors",
                "--type",
                "q8_0"
            ]
        );
        let klein = model_args(&MODELS[1], Path::new("/m"));
        assert_eq!(klein[0], "--diffusion-model");
        assert_eq!(klein[2], "--llm");
        assert_eq!(klein[4], "--vae");
    }
}

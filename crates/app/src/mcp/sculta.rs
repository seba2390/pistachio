//! Downloading Sculta: what it is, the question before it, how far it is, and removing it.

use i18n::tr;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::*;
use mcp_servers::catalog::Computer;
use mcp_servers::sculta::{self, Download, InstallError, Progress};
use widgets::AppIcon;

use super::{Changed, Mcp, mcp};
use crate::ui::download::{self, Details, Part};

/// A download that runs.
pub(super) struct Running {
    progress: Progress,
    cancel: Arc<AtomicBool>,
    _task: Task<()>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

enum Step {
    Progress(Progress),
    Done(Result<(), InstallError>),
}

impl Mcp {
    /// What there is to download for Sculta; `None` where it can't run.
    pub fn sculta_download(&self) -> Option<Download> {
        self.computer.sculta_download()
    }

    /// How far the download of Sculta is, while there is one.
    pub fn sculta_progress(&self) -> Option<Progress> {
        self.sculta.as_ref().map(|running| running.progress)
    }

    /// Why Sculta could not be downloaded.
    pub fn sculta_error(&self) -> Option<&SharedString> {
        self.sculta_error.as_ref()
    }

    pub fn download_sculta(&mut self, cx: &mut Context<Self>) {
        let Some(download) = self.sculta_download().filter(|_| self.sculta.is_none()) else {
            return;
        };
        self.sculta_error = None;
        let cancel = Arc::new(AtomicBool::new(false));
        let (steps, received) = async_channel::unbounded();
        let (root, stop) = (sculta_dir(&self.dir), cancel.clone());
        let started = std::thread::Builder::new()
            .name("sculta-download".into())
            .spawn(move || {
                let done = sculta::install(&root, download, &stop, &|progress| {
                    let _ = steps.send_blocking(Step::Progress(progress));
                });
                let _ = steps.send_blocking(Step::Done(done));
            });
        if let Err(error) = started {
            self.sculta_error = Some(tr!("Could not start the download: {error}").into());
            cx.notify();
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            while let Ok(step) = received.recv().await {
                let done = matches!(step, Step::Done(_));
                let _ = this.update(cx, |this, cx| this.sculta_step(step, cx));
                if done {
                    break;
                }
            }
        });
        self.sculta = Some(Running {
            // Nothing arrived yet.
            progress: Progress {
                what: "Sculta",
                done: 0,
                total: 0,
            },
            cancel,
            _task: task,
        });
        cx.notify();
    }

    fn sculta_step(&mut self, step: Step, cx: &mut Context<Self>) {
        match step {
            Step::Progress(progress) => {
                if let Some(running) = &mut self.sculta {
                    running.progress = progress;
                }
                cx.notify();
            }
            Step::Done(done) => {
                self.sculta = None;
                if let Err(InstallError::Failed(error)) = done {
                    self.sculta_error = Some(error.into());
                }
                self.reload(cx);
            }
        }
    }

    /// Stops the download. It counts as running until its thread is done with its files.
    pub fn cancel_sculta(&self) {
        if let Some(running) = &self.sculta {
            running.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Whether removing Sculta deletes a download of it.
    pub fn has_downloaded_sculta(&self) -> bool {
        self.computer.has_downloaded_sculta()
    }

    /// Deletes the downloaded Sculta: it can be downloaded again.
    pub(super) fn delete_sculta(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let deleted = sculta::remove(&sculta_dir(&self.dir))
            .map_err(|error| tr!("Could not delete Sculta: {error}"));
        self.update();
        cx.emit(Changed);
        cx.notify();
        deleted
    }
}

/// Where Sculta is downloaded to, in the settings' folder `dir`.
pub(super) fn sculta_dir(dir: &std::path::Path) -> std::path::PathBuf {
    dir.join("sculta")
}

/// The programs of this computer, on `path`.
pub(super) fn computer(
    path: Option<&std::ffi::OsStr>,
    home: Option<&std::path::Path>,
    dir: &std::path::Path,
) -> Computer {
    Computer::new(path, home, sculta_dir(dir), super::zword::zword_dir(dir))
}

fn details(download: Download) -> Details {
    let mut parts = vec![Part {
        icon: AppIcon::Cone.into(),
        name: format!("Sculta {}", sculta::VERSION),
        note: tr!("The 3D modeling program and its MCP server").into(),
        size: sculta::SIZE,
        link: Some("https://github.com/wrong-nebula/sculta".into()),
    }];
    if let Some(node) = download.node {
        parts.push(Part {
            icon: AppIcon::CodeXml.into(),
            name: format!("Node.js {}", sculta::NODE_VERSION),
            note: tr!("Runs Sculta; only Sculta uses this copy").into(),
            size: node.size,
            link: Some("https://nodejs.org".into()),
        });
    }
    Details {
        intro: tr!("Lets the model make 3D models in Code sessions.").into(),
        parts,
        size: download.size(),
        disk_size: download.disk_size(),
        note: tr!(
            "It goes into Pistachio's own folder, and you can remove it at any time. \
               License: GPL-3.0"
        )
        .into(),
        on: None,
    }
}

/// Asks whether to download Sculta, showing what that is.
pub fn ask_to_download(window: &mut Window, cx: &mut App) {
    let Some(download) = mcp(cx).read(cx).sculta_download() else {
        return;
    };
    download::ask_to_download(
        "Sculta",
        details(download),
        |cx| mcp(cx).update(cx, Mcp::download_sculta),
        window,
        cx,
    );
}

/// How far the download is, while there is one.
pub fn progress(mcp: &Entity<Mcp>, cx: &App) -> Option<Div> {
    let Progress { what, done, total } = mcp.read(cx).sculta_progress()?;
    let mcp = mcp.clone();
    Some(download::transfer(
        "sculta",
        tr!("Downloading {what}"),
        done,
        total,
        Some(Rc::new(move |_, cx| mcp.read(cx).cancel_sculta())),
        cx,
    ))
}

#[cfg(test)]
mod tests {
    use super::{Download, details};

    #[test]
    fn the_details_are_all_that_is_downloaded() {
        for has_node in [true, false] {
            let details = details(Download::new(has_node).unwrap());
            details.assert_adds_up();
            assert_eq!(details.parts.len(), if has_node { 1 } else { 2 });
        }
    }
}

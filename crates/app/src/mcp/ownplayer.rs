//! Downloading OwnPlayer: what it is, the question before it, how far it is, and removing it.

use i18n::tr;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::*;
use mcp_servers::ownplayer::{self, Download, InstallError, Progress, Release};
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
    /// What there is to download for OwnPlayer; `None` where there is no build of it.
    pub fn ownplayer_download(&self) -> Option<Download> {
        Download::new()
    }

    /// How far the download of OwnPlayer is, while there is one.
    pub fn ownplayer_progress(&self) -> Option<Progress> {
        self.ownplayer.as_ref().map(|running| running.progress)
    }

    /// Why OwnPlayer could not be downloaded.
    pub fn ownplayer_error(&self) -> Option<&SharedString> {
        self.ownplayer_error.as_ref()
    }

    pub fn ownplayer_checking(&self) -> bool {
        self.ownplayer_checking
    }

    fn download_ownplayer(&mut self, download: Download, release: Release, cx: &mut Context<Self>) {
        if self.ownplayer.is_some() {
            return;
        }
        self.ownplayer_error = None;
        let cancel = Arc::new(AtomicBool::new(false));
        let (steps, received) = async_channel::unbounded();
        let (root, stop) = (ownplayer_dir(&self.dir), cancel.clone());
        let started = std::thread::Builder::new()
            .name("ownplayer-download".into())
            .spawn(move || {
                let done = ownplayer::install(&root, download, &release, &stop, &|progress| {
                    let _ = steps.send_blocking(Step::Progress(progress));
                });
                let _ = steps.send_blocking(Step::Done(done));
            });
        if let Err(error) = started {
            self.ownplayer_error = Some(tr!("Could not start the download: {error}").into());
            cx.notify();
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            while let Ok(step) = received.recv().await {
                let done = matches!(step, Step::Done(_));
                let _ = this.update(cx, |this, cx| this.ownplayer_step(step, cx));
                if done {
                    break;
                }
            }
        });
        self.ownplayer = Some(Running {
            // Nothing arrived yet.
            progress: Progress { done: 0, total: 0 },
            cancel,
            _task: task,
        });
        cx.notify();
    }

    fn ownplayer_step(&mut self, step: Step, cx: &mut Context<Self>) {
        match step {
            Step::Progress(progress) => {
                if let Some(running) = &mut self.ownplayer {
                    running.progress = progress;
                }
                cx.notify();
            }
            Step::Done(done) => {
                self.ownplayer = None;
                let installed = done.is_ok();
                if let Err(InstallError::Failed(error)) = done {
                    self.ownplayer_error = Some(error.into());
                }
                self.reload(cx);
                if installed {
                    self.updated("ownplayer", cx);
                }
            }
        }
    }

    /// Stops the download. It counts as running until its thread is done with its files.
    pub fn cancel_ownplayer(&self) {
        if let Some(running) = &self.ownplayer {
            running.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Whether removing OwnPlayer deletes a download of it.
    pub fn has_downloaded_ownplayer(&self) -> bool {
        self.computer.has_downloaded_ownplayer()
    }

    /// Deletes the downloaded OwnPlayer: it can be downloaded again. The music library and
    /// playlists stay, in OwnPlayer's own folder.
    pub(super) fn delete_ownplayer(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let deleted = ownplayer::remove(&ownplayer_dir(&self.dir))
            .map_err(|error| tr!("Could not delete OwnPlayer: {error}"));
        self.update();
        cx.emit(Changed);
        cx.notify();
        deleted
    }
}

/// Where OwnPlayer is downloaded to, in the settings' folder `dir`.
pub(super) fn ownplayer_dir(dir: &std::path::Path) -> std::path::PathBuf {
    dir.join("ownplayer")
}

fn details(version: &str, size: u64) -> Details {
    Details {
        intro: tr!("Lets the model find songs, build playlists and play music in Code sessions.")
            .into(),
        parts: vec![Part {
            icon: AppIcon::BrandOwnPlayer.into(),
            name: format!("OwnPlayer {version}"),
            note: tr!("The music player and its MCP server").into(),
            size,
            link: Some(format!(
                "https://github.com/seba2390/OwnPlayer/releases/tag/v{version}"
            )),
        }],
        size,
        disk_size: None,
        note: tr!("It goes into Pistachio's own folder, and you can remove it at any time. License: MIT or Apache-2.0").into(),
        on: None,
    }
}

/// Asks whether to download OwnPlayer, or its latest version, showing what that is.
pub fn ask_to_download(window: &mut Window, cx: &mut App) {
    let entity = mcp(cx);
    let Some(download) = entity.read(cx).ownplayer_download().filter(|_| {
        let state = entity.read(cx);
        !state.ownplayer_checking && state.ownplayer.is_none()
    }) else {
        return;
    };
    entity.update(cx, |state, cx| {
        state.ownplayer_checking = true;
        state.ownplayer_error = None;
        cx.notify();
    });
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let result = cx
            .background_executor()
            .spawn(async move { download.resolve() })
            .await;
        cx.update(|cx| {
            let release = entity.update(cx, |state, cx| {
                state.ownplayer_checking = false;
                let release = match result {
                    Ok(release) => Some(release),
                    Err(error) => {
                        state.ownplayer_error = Some(error.to_string().into());
                        None
                    }
                };
                cx.notify();
                release.filter(|_| state.ownplayer.is_none())
            });
            if let Some(release) = release {
                let _ = handle.update(cx, |_, window, cx| {
                    let root = ownplayer_dir(&entity.read(cx).dir);
                    super::ask_to_download(
                        "OwnPlayer",
                        &root,
                        &release.version.clone(),
                        details(&release.version, release.size),
                        move |cx| {
                            mcp(cx).update(cx, |state, cx| {
                                state.download_ownplayer(download, release.clone(), cx);
                            });
                        },
                        window,
                        cx,
                    );
                });
            }
        });
    })
    .detach();
}

/// How far the download is, while there is one.
pub fn progress(mcp: &Entity<Mcp>, cx: &App) -> Option<Div> {
    let Progress { done, total } = mcp.read(cx).ownplayer_progress()?;
    let mcp = mcp.clone();
    Some(download::transfer(
        "ownplayer",
        {
            let what = "OwnPlayer";
            tr!("Downloading {what}")
        },
        done,
        total,
        Some(Rc::new(move |_, cx| mcp.read(cx).cancel_ownplayer())),
        cx,
    ))
}

#[cfg(test)]
mod tests {
    use super::details;

    #[test]
    fn the_details_are_all_that_is_downloaded() {
        let details = details("9.2.3", 12345);
        details.assert_adds_up();
        assert_eq!(details.parts.len(), 1);
    }
}

//! Downloading Zword: what it is, the question before it, how far it is, and removing it.

use i18n::tr;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::*;
use mcp_servers::zword::{self, Download, InstallError, Progress, Release};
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
    /// What there is to download for Zword; `None` where it can't run.
    pub fn zword_download(&self) -> Option<Download> {
        Download::new()
    }

    /// How far the download of Zword is, while there is one.
    pub fn zword_progress(&self) -> Option<Progress> {
        self.zword.as_ref().map(|running| running.progress)
    }

    /// Why Zword could not be downloaded.
    pub fn zword_error(&self) -> Option<&SharedString> {
        self.zword_error.as_ref()
    }

    pub fn zword_checking(&self) -> bool {
        self.zword_checking
    }

    fn download_zword(&mut self, download: Download, release: Release, cx: &mut Context<Self>) {
        if self.zword.is_some() {
            return;
        }
        self.zword_error = None;
        let cancel = Arc::new(AtomicBool::new(false));
        let (steps, received) = async_channel::unbounded();
        let (root, stop) = (zword_dir(&self.dir), cancel.clone());
        let started = std::thread::Builder::new()
            .name("zword-download".into())
            .spawn(move || {
                let done = zword::install(&root, download, &release, &stop, &|progress| {
                    let _ = steps.send_blocking(Step::Progress(progress));
                });
                let _ = steps.send_blocking(Step::Done(done));
            });
        if let Err(error) = started {
            self.zword_error = Some(tr!("Could not start the download: {error}").into());
            cx.notify();
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            while let Ok(step) = received.recv().await {
                let done = matches!(step, Step::Done(_));
                let _ = this.update(cx, |this, cx| this.zword_step(step, cx));
                if done {
                    break;
                }
            }
        });
        self.zword = Some(Running {
            // Nothing arrived yet.
            progress: Progress { done: 0, total: 0 },
            cancel,
            _task: task,
        });
        cx.notify();
    }

    fn zword_step(&mut self, step: Step, cx: &mut Context<Self>) {
        match step {
            Step::Progress(progress) => {
                if let Some(running) = &mut self.zword {
                    running.progress = progress;
                }
                cx.notify();
            }
            Step::Done(done) => {
                self.zword = None;
                let installed = done.is_ok();
                if let Err(InstallError::Failed(error)) = done {
                    self.zword_error = Some(error.into());
                }
                self.reload(cx);
                if installed {
                    self.updated("zword", cx);
                }
            }
        }
    }

    /// Stops the download. It counts as running until its thread is done with its files.
    pub fn cancel_zword(&self) {
        if let Some(running) = &self.zword {
            running.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Whether removing Zword deletes a download of it.
    pub fn has_downloaded_zword(&self) -> bool {
        self.computer.has_downloaded_zword()
    }

    /// Whether Zword kept something: also one that Pistachio didn't download does.
    pub(super) fn has_zword_store(&self) -> bool {
        zword::store(&zword_dir(&self.dir)).is_dir()
    }

    /// Deletes the downloaded Zword and what it stored: it can be downloaded again.
    pub(super) fn delete_zword(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let deleted = zword::remove(&zword_dir(&self.dir))
            .map_err(|error| tr!("Could not delete Zword: {error}"));
        self.update();
        cx.emit(Changed);
        cx.notify();
        deleted
    }
}

/// Where Zword is downloaded to, in the settings' folder `dir`.
pub(super) fn zword_dir(dir: &std::path::Path) -> std::path::PathBuf {
    dir.join("zword")
}

fn details(version: &str, size: u64) -> Details {
    Details {
        intro: tr!("Lets the model analyze and decompile binaries in Code sessions.").into(),
        parts: vec![Part {
            icon: AppIcon::BrandZword.into(),
            name: format!("Zword {version}"),
            note: tr!("The reverse engineering engine and its MCP server").into(),
            size,
            link: Some(format!("https://github.com/sai2fast/zword/releases/tag/v{version}")),
        }],
        size,
        disk_size: None,
        note: tr!("It goes into Pistachio's own folder, and you can remove it at any time. License: Apache-2.0").into(),
        on: None,
    }
}

/// Asks whether to download Zword, or its latest version, showing what that is.
pub fn ask_to_download(window: &mut Window, cx: &mut App) {
    let entity = mcp(cx);
    let Some(download) = entity.read(cx).zword_download().filter(|_| {
        let state = entity.read(cx);
        !state.zword_checking && state.zword.is_none()
    }) else {
        return;
    };
    entity.update(cx, |state, cx| {
        state.zword_checking = true;
        state.zword_error = None;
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
                state.zword_checking = false;
                let release = match result {
                    Ok(release) => Some(release),
                    Err(error) => {
                        state.zword_error = Some(error.to_string().into());
                        None
                    }
                };
                cx.notify();
                release.filter(|_| state.zword.is_none())
            });
            if let Some(release) = release {
                let _ = handle.update(cx, |_, window, cx| {
                    let root = zword_dir(&entity.read(cx).dir);
                    super::ask_to_download(
                        "Zword",
                        &root,
                        &release.version.clone(),
                        details(&release.version, release.size),
                        move |cx| {
                            mcp(cx).update(cx, |state, cx| {
                                state.download_zword(download, release.clone(), cx);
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
    let Progress { done, total } = mcp.read(cx).zword_progress()?;
    let mcp = mcp.clone();
    Some(download::transfer(
        "zword",
        {
            let what = "Zword";
            tr!("Downloading {what}")
        },
        done,
        total,
        Some(Rc::new(move |_, cx| mcp.read(cx).cancel_zword())),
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

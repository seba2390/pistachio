//! A project's files, kept by Pistachio (the agent never hears of them): a file added to a
//! project (see `projects::tracked`) is copied into it, and again whenever it changes; in a
//! shared project that copy is what syncs with Drive, so it is shared.
//!
//! Every few seconds each project's tracked files are looked at in the background; a change in
//! a shared project starts a sync round at once.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::App;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use projects::tracked::{self, Change};

use crate::projects::Projects;

/// How often tracked files are looked at.
const LOOK_EVERY: Duration = Duration::from_secs(3);

pub fn init(cx: &mut App) {
    if cfg!(test) {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(LOOK_EVERY).await;
            let folders = cx.update(folders);
            let changed = cx
                .background_executor()
                .spawn(async move { look(&folders) })
                .await;
            if changed {
                cx.update(crate::shared_projects::sync_all);
            }
        }
    })
    .detach();
}

/// Each project's folder, files folder and whether it is shared.
fn folders(cx: &mut App) -> Vec<(PathBuf, PathBuf, bool)> {
    let projects = cx.global::<Projects>();
    projects
        .list()
        .iter()
        .filter_map(|project| {
            Some((
                projects.folder(&project.id)?,
                projects.artifacts(&project.id)?,
                project.shared.is_some(),
            ))
        })
        .collect()
}

/// Looks at every project's tracked files; whether a shared project's changed.
fn look(folders: &[(PathBuf, PathBuf, bool)]) -> bool {
    let mut shared_changed = false;
    for (folder, files, shared) in folders {
        if !folder.join(tracked::FILE).exists() {
            continue;
        }
        match tracked::refresh(folder, files) {
            Ok(changes) => {
                for change in &changes {
                    match change {
                        Change::Copied(name) => log::info!("project file {name} changed"),
                        Change::Renamed { from, to } => {
                            log::info!("project file {from} renamed {to}");
                        }
                        Change::Dropped(name) => log::info!("project file {name} was removed"),
                    }
                }
                shared_changed |= *shared && !changes.is_empty();
            }
            Err(error) => log::warn!("looking at {}'s files: {error}", folder.display()),
        }
    }
    shared_changed
}

/// The project of the conversation each window shows, if it shows one in a project (on this
/// computer): what its share buttons add files to.
#[derive(Default)]
pub struct ShareTargets(std::collections::HashMap<gpui_kit::WindowId, String>);

impl gpui_kit::Global for ShareTargets {}

/// Sets what window `id`'s share buttons add files to.
pub fn set_share_target(id: gpui_kit::WindowId, project: Option<&str>, cx: &mut App) {
    let targets = &mut cx.default_global::<ShareTargets>().0;
    match project {
        Some(project) if targets.get(&id).map(String::as_str) != Some(project) => {
            targets.insert(id, project.to_owned());
        }
        None => {
            targets.remove(&id);
        }
        Some(_) => {}
    }
}

/// The project window `id`'s share buttons add files to.
pub fn share_target(id: gpui_kit::WindowId, cx: &App) -> Option<&str> {
    cx.try_global::<ShareTargets>()?
        .0
        .get(&id)
        .map(String::as_str)
}

/// What adding a file to project `id` is called: sharing it, in a shared project.
pub fn add_label(id: &str, cx: &App) -> Option<&'static str> {
    let project = cx.try_global::<Projects>()?.get(id)?;
    Some(if project.shared.is_some() {
        "Share in the project"
    } else {
        "Add to the project"
    })
}

/// Adds the files at `paths` to project `id` (sharing them, in a shared project), in the
/// background; each by its file name, or the path in the project given with it.
pub fn add(cx: &mut App, id: &str, paths: Vec<(PathBuf, Option<String>)>) {
    let projects = cx.global::<Projects>();
    let (Some(project), Some(folder), Some(files)) = (
        projects.get(id).cloned(),
        projects.folder(id),
        projects.artifacts(id),
    ) else {
        return;
    };
    cx.spawn(async move |cx| {
        let failed = cx
            .background_executor()
            .spawn(async move {
                paths
                    .iter()
                    .filter_map(|(path, name)| {
                        tracked::add_as(&folder, &files, path, name.as_deref())
                            .err()
                            .map(|error| format!("{}: {error}", name_of(path)))
                    })
                    .collect::<Vec<_>>()
            })
            .await;
        cx.update(|cx| {
            if let Some(error) = failed.first() {
                notify(
                    cx,
                    Notification::error(format!("Couldn't add to \"{}\": {error}", project.name)),
                );
            }
            if project.shared.is_some() {
                crate::shared_projects::sync_all(cx);
            }
        });
    })
    .detach();
}

/// Takes the file `name` out of project `id`: its copy goes, and a shared project's sync moves
/// it to Drive's trash. Its source on this computer stays.
pub fn remove(cx: &mut App, id: &str, name: String) {
    let projects = cx.global::<Projects>();
    let (Some(project), Some(folder), Some(files)) = (
        projects.get(id).cloned(),
        projects.folder(id),
        projects.artifacts(id),
    ) else {
        return;
    };
    cx.spawn(async move |cx| {
        let result = cx
            .background_executor()
            .spawn({
                let name = name.clone();
                async move { tracked::remove(&folder, &files, &name) }
            })
            .await;
        cx.update(|cx| {
            if let Err(error) = result {
                notify(
                    cx,
                    Notification::error(format!("Couldn't remove {name}: {error}")),
                );
            }
            if project.shared.is_some() {
                crate::shared_projects::sync_all(cx);
            }
        });
    })
    .detach();
}

fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Shows `notification` in the window in front.
fn notify(cx: &mut App, notification: Notification) {
    let Some(handle) = cx
        .active_window()
        .or_else(|| cx.windows().into_iter().next())
    else {
        return;
    };
    let _ = handle.update(cx, |_, window, cx| {
        window.push_notification(notification, cx);
    });
}

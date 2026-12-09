//! Projects in the window: making, renaming and trashing them, starting a conversation in one,
//! and moving conversations in and out (see [`crate::projects`]).

use std::path::{Path, PathBuf};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{WindowExt as _, h_flex};
use gpui_kit::*;
use pi_sessions::Mode;

use super::MainWindow;
use crate::chat::ChatView;
use crate::config::AppConfig;
use crate::projects::Projects;
use crate::ui::dialog::{on_submit, open_form_dialog};

impl MainWindow {
    /// Asks for a name and makes a project.
    pub(super) fn prompt_new_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prompt_project_name(None, window, cx);
    }

    pub(super) fn prompt_rename_project(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prompt_project_name(Some(id), window, cx);
    }

    /// The name dialog: for project `id` (a rename), or a new project.
    fn prompt_project_name(
        &mut self,
        id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = id
            .as_deref()
            .and_then(|id| cx.global::<Projects>().get(id))
            .map_or_default(|project| project.name.clone());
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx)
                .placeholder("Project name")
                .default_value(current);
            input.select_all(window, cx);
            input
        });
        let renaming = id.is_some();
        let submit = on_submit(&input, window, cx, move |name, window, cx| {
            if projects::clean_name(&name).is_none() {
                return;
            }
            window.close_dialog(cx);
            match &id {
                Some(id) => Projects::rename(cx, id, &name),
                None => {
                    if let Err(error) = Projects::create(cx, &name) {
                        window.push_notification(
                            Notification::error(format!("Could not make the project: {error}")),
                            cx,
                        );
                    }
                }
            }
        });
        let focus = input.focus_handle(cx);
        open_form_dialog(Some(focus), window, cx, move |dialog, _, _| {
            let submit = submit.clone();
            dialog
                .title(if renaming {
                    "Rename project"
                } else {
                    "New project"
                })
                .w(px(420.))
                .child(Input::new(&input))
                .footer(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("project-name-cancel")
                                .label("Cancel")
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("project-name-ok")
                                .primary()
                                .label(if renaming { "Rename" } else { "Create" })
                                .on_click(move |_, window, cx| submit(window, cx)),
                        ),
                )
        });
    }

    /// Asks, then moves project `id` and its artifacts to the trash. Its conversations stay.
    pub(super) fn confirm_delete_project(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = cx
            .global::<Projects>()
            .get(&id)
            .map(|project| project.name.clone())
        else {
            return;
        };
        window.open_alert_dialog(cx, move |alert, _, _| {
            let id = id.clone();
            alert
                .title(format!("Move “{name}” to the trash?"))
                .description(
                    "The project and the files in its artifacts folder go to the trash. Its \
                     conversations are kept: they are listed under Chat and Code again.",
                )
                .confirm()
                .ok_text("Move to trash")
                .ok_variant(component::button::ButtonVariant::Danger)
                .on_ok(move |_, window, cx| {
                    if let Err(error) = Projects::trash(cx, &id) {
                        window.push_notification(
                            Notification::error(format!(
                                "Could not move the project to the trash: {error}"
                            )),
                            cx,
                        );
                    }
                    true
                })
        });
    }

    /// Shows project `id`'s artifacts folder in the file manager.
    pub(super) fn show_artifacts(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(dir) = cx.global::<Projects>().artifacts(id) else {
            return;
        };
        if let Err(error) = std::fs::create_dir_all(&dir) {
            log::warn!("could not create {}: {error}", dir.display());
            return;
        }
        cx.open_with_system(&dir);
    }

    /// A new conversation of the sidebar's mode in project `id`. A Code session starts in the
    /// folder of the project's latest Code session, else in the visible session's folder,
    /// else in a folder the user chooses.
    pub(super) fn new_in_project(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mode = self.sidebar.read(cx).mode();
        let folder = match mode {
            Mode::Chat => Some(cx.global::<AppConfig>().chat_dir.clone()),
            Mode::Code => self.project_folder(&id, cx),
        };
        match folder {
            Some(folder) => self.start_in_project(id, folder, window, cx),
            None => self.choose_folder_for_project(id, window, cx),
        }
    }

    /// Where a new Code session of project `id` starts without asking, if anywhere.
    fn project_folder(&self, id: &str, cx: &App) -> Option<PathBuf> {
        let config = cx.global::<AppConfig>();
        let project = cx.global::<Projects>().get(id)?;
        let latest = self
            .sidebar
            .read(cx)
            .listed()
            .iter()
            .find(|session| {
                project.contains(&session.path) && config.mode_of(&session.cwd) == Mode::Code
            })
            .map(|session| session.cwd.clone());
        latest.or_else(|| {
            let session = self.chat.read(cx).session().read(cx);
            (session.host().is_none() && config.mode_of(session.cwd()) == Mode::Code)
                .then(|| session.cwd().to_path_buf())
                .filter(|folder| folder.is_dir())
        })
    }

    fn choose_folder_for_project(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = paths.await
                && let Some(folder) = paths.pop()
            {
                let _ = this.update_in(cx, |this, window, cx| {
                    this.start_in_project(id, folder, window, cx);
                });
            }
        })
        .detach();
    }

    /// Shows a new local conversation in `folder` that joins project `id` with its first
    /// message.
    fn start_in_project(
        &mut self,
        id: String,
        folder: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        Projects::set_next(cx, Some(id));
        let chat = cx.new(|cx| ChatView::new(folder, None, None, window, cx));
        Projects::set_next(cx, None);
        self.close_pages(cx);
        self.show_chat(chat, window, cx);
    }

    /// Puts a session in project `id`, or takes it out of its project (`None`). Its pi learns
    /// of the change when the conversation is opened again.
    pub(super) fn move_to_project(&mut self, session: &Path, id: Option<&str>, cx: &mut App) {
        match id {
            Some(id) => Projects::add_session(cx, id, session),
            None => Projects::remove_sessions(cx, &[session.to_path_buf()]),
        }
    }
}

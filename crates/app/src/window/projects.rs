//! Projects in the window: making, renaming and trashing them, starting a conversation in one,
//! and moving conversations in and out (see [`crate::projects`]).

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::*;
use pi_sessions::Mode;

use super::MainWindow;
use crate::chat::ChatView;
use crate::config::AppConfig;
use crate::google::Google;
use crate::projects::Projects;
use crate::shared_projects;
use crate::ui::AppIcon;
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
        // Local or Shared (only for a new project, in a build that can sign in to Google).
        let can_share = !renaming && cx.global::<Google>().available();
        let shared = Rc::new(Cell::new(false));
        let submit = on_submit(&input, window, cx, {
            let shared = shared.clone();
            move |name, window, cx| {
                if projects::clean_name(&name).is_none() {
                    return;
                }
                if shared.get() {
                    // Signed out: the button signs in first, and the dialog stays.
                    if cx.global::<Google>().account().is_none() {
                        Google::sign_in(cx);
                        return;
                    }
                    window.close_dialog(cx);
                    let handle = window.window_handle();
                    shared_projects::create(cx, &name, move |result, cx| {
                        if let Err(error) = result {
                            let _ = handle.update(cx, |_, window, cx| {
                                window.push_notification(
                                    Notification::error(format!(
                                        "Couldn't share the project: {error}"
                                    )),
                                    cx,
                                );
                            });
                        }
                    });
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
            }
        });
        let focus = input.focus_handle(cx);
        open_form_dialog(Some(focus), window, cx, move |dialog, _, cx| {
            let submit = submit.clone();
            let is_shared = shared.get();
            let google = cx.global::<Google>();
            let (account, signing_in, error) = (
                google.account().cloned(),
                google.signing_in(),
                google.error().map(str::to_owned),
            );
            let muted = cx.theme().muted_foreground;
            let danger = cx.theme().danger;
            let switch = can_share.then(|| {
                let shared = shared.clone();
                TabBar::new("project-kind")
                    .segmented()
                    .small()
                    .w_full()
                    .selected_index(usize::from(is_shared))
                    .on_click(move |index, window, _| {
                        shared.set(*index == 1);
                        window.refresh();
                    })
                    .child(Tab::new().label("Local").flex_1())
                    .child(Tab::new().label("Shared").flex_1())
            });
            // Who it is shared as, or why signing in is needed.
            let account_line = (is_shared).then(|| {
                let text = match (&account, signing_in) {
                    (Some(account), _) => format!("{} · {}", account.label(), account.email),
                    (None, true) => "Finish signing in in your browser…".to_owned(),
                    (None, false) => {
                        "Sign in with Google to share with people you invite.".to_owned()
                    }
                };
                h_flex()
                    .gap_1p5()
                    .text_xs()
                    .text_color(muted)
                    .child(Icon::from(AppIcon::Users).xsmall())
                    .child(text)
            });
            let error_line = is_shared
                .then_some(error)
                .flatten()
                .map(|error| div().text_xs().text_color(danger).child(error));
            let primary = match (renaming, is_shared, account.is_some(), signing_in) {
                (true, ..) => "Rename",
                (false, true, false, false) => "Sign in with Google",
                (false, true, false, true) => "Waiting for the browser…",
                _ => "Create",
            };
            dialog
                .title(if renaming {
                    "Rename project"
                } else {
                    "New project"
                })
                .w(px(420.))
                .child(
                    v_flex()
                        .gap_3()
                        .children(switch)
                        .child(Input::new(&input))
                        .children(account_line)
                        .children(error_line),
                )
                .footer(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap_2()
                        .child(Button::new("project-name-cancel").label("Cancel").on_click(
                            |_, window, cx| {
                                if cx.global::<Google>().signing_in() {
                                    Google::cancel_sign_in(cx);
                                }
                                window.close_dialog(cx);
                            },
                        ))
                        .child(
                            Button::new("project-name-ok")
                                .primary()
                                .label(primary)
                                .disabled(is_shared && signing_in)
                                .on_click(move |_, window, cx| submit(window, cx)),
                        ),
                )
        });
    }

    /// Asks for addresses and invites them to the shared project `id` (Google emails them).
    pub(super) fn prompt_invite(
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
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder("ann@gmail.com, bo@uni.dk"));
        let problem: Rc<RefCell<Option<String>>> = Rc::default();
        let submit = on_submit(&input, window, cx, {
            let problem = problem.clone();
            move |text, window, cx| {
                let (emails, invalid) = projects::shared::parse_emails(&text);
                if let Some(word) = invalid.first() {
                    *problem.borrow_mut() = Some(format!("\"{word}\" isn't an email address."));
                    window.refresh();
                    return;
                }
                if emails.is_empty() {
                    *problem.borrow_mut() = Some("Enter an email address.".into());
                    window.refresh();
                    return;
                }
                window.close_dialog(cx);
                let handle = window.window_handle();
                shared_projects::invite(cx, &id, emails, move |result, cx| {
                    let notification = match result {
                        Ok(1) => Notification::success("Invitation sent"),
                        Ok(count) => Notification::success(format!("{count} invitations sent")),
                        Err(error) => Notification::error(format!("Couldn't invite: {error}")),
                    };
                    let _ = handle.update(cx, |_, window, cx| {
                        window.push_notification(notification, cx);
                    });
                });
            }
        });
        let focus = input.focus_handle(cx);
        open_form_dialog(Some(focus), window, cx, move |dialog, _, cx| {
            let submit = submit.clone();
            let (muted, danger) = (cx.theme().muted_foreground, cx.theme().danger);
            let problem = problem.borrow().clone();
            dialog
                .title(format!("Invite to \"{name}\""))
                .w(px(420.))
                .child(
                    v_flex()
                        .gap_2()
                        .child(Input::new(&input))
                        .child(div().text_xs().text_color(muted).child(
                            "Google emails them an invitation with a link that opens Pistachio.",
                        ))
                        .children(
                            problem
                                .map(|problem| div().text_xs().text_color(danger).child(problem)),
                        ),
                )
                .footer(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("invite-cancel")
                                .label("Cancel")
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("invite-ok")
                                .primary()
                                .label("Invite")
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

    /// Opens project `id`'s files folder in the file manager.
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

    /// Shows `path`, a file of project `id`'s, in Pistachio's viewer. A picture opens in the
    /// picture viewer beside the project's other pictures (newest first), read in the
    /// background; other files go to [`crate::chat::files::view_document`].
    pub(super) fn open_artifact(
        &mut self,
        id: &str,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::chat::files::picture_mime(&path).is_none() {
            crate::chat::files::view_document(path, window, cx);
            return;
        }
        let Some(dir) = cx.global::<Projects>().artifacts(id) else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let (pictures, start) = cx
                .background_executor()
                .spawn(async move { read_pictures(&dir, &path) })
                .await;
            let _ = this.update_in(cx, |_, window, cx| {
                crate::chat::files::open_pictures(pictures, start, window, cx);
            });
        })
        .detach();
    }

    /// A new conversation of `mode` in project `id`. A Code session starts in the folder of
    /// the project's latest Code session, else in the visible session's folder, else in a
    /// folder the user chooses.
    pub(super) fn new_in_project(
        &mut self,
        id: String,
        mode: Mode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

/// At most so many of a project's pictures go to the viewer at once.
const MAX_PICTURES: usize = 60;
/// Larger pictures are left out of the viewer (all of it is read into memory).
const MAX_PICTURE_BYTES: u64 = 40 * 1024 * 1024;

/// The pictures in `dir` (newest first, `clicked` always among them) with their names, and
/// where `clicked` is among them.
fn read_pictures(dir: &Path, clicked: &Path) -> (Vec<(transcript::Image, String)>, usize) {
    use crate::chat::files::picture_mime;
    use base64::Engine as _;
    let mut paths: Vec<PathBuf> = projects::recent_artifacts(dir, usize::MAX)
        .recent
        .into_iter()
        .map(|artifact| artifact.path)
        .filter(|path| picture_mime(path).is_some())
        .take(MAX_PICTURES)
        .collect();
    if !paths.iter().any(|path| path == clicked) {
        paths.insert(0, clicked.to_path_buf());
    }
    let mut pictures = Vec::new();
    let mut start = 0;
    for path in paths {
        let Some(mime) = picture_mime(&path) else {
            continue;
        };
        let small = std::fs::metadata(&path).is_ok_and(|meta| meta.len() <= MAX_PICTURE_BYTES);
        let Some(bytes) = small.then(|| std::fs::read(&path).ok()).flatten() else {
            continue;
        };
        if path == clicked {
            start = pictures.len();
        }
        let data = base64::engine::general_purpose::STANDARD.encode(bytes);
        let name = path
            .file_name()
            .map_or_default(|name| name.to_string_lossy().into_owned());
        pictures.push((transcript::Image::new(&data, mime), name));
    }
    (pictures, start)
}

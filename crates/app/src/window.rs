//! The main window: sidebar | chat (+ terminal below) | right panel.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::resizable::{h_resizable, resizable_panel};
use gpui_kit::component::{
    ActiveTheme as _, IconName, Selectable as _, Sizable as _, TitleBar, WindowExt as _, h_flex,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_sessions::SessionSummary;

use pi_sessions::Mode;

use crate::actions::{
    CheckForUpdates, FindInChat, FocusComposer, NewChat, OpenLogin, OpenSettings, ReloadSession,
    ResumeSession, ShowChatMode, ShowCodeMode, ShowDiff, ShowFiles, ShowProjects, ToggleRightPanel,
    ToggleSidebar, ToggleTerminal, WINDOW_CONTEXT,
};
use crate::chat::models_dialog::Open as ModelsOpen;
use crate::chat::session::PiSession;
use crate::chat::{ChatEvent, ChatView, ComposerEvent, Draft};
use crate::config::AppConfig;
use crate::hosts::HostsEvent;
use crate::panels::{RightPanel, RightPanelEvent, RightTab, TerminalPanel, TerminalPanelEvent};
use crate::remote_ui::{
    AddHost, AddHostEvent, ConnectFlow, ConnectFlowEvent, EditHost, EditHostEvent, ManageHosts,
    ManageHostsEvent, SavedHostAction,
};
use crate::settings::AppSettings;
use crate::settings::view::{SettingsEvent, SettingsView};
use crate::sidebar::{Activity, Sidebar, SidebarEvent};
use crate::ui::QuietButton as _;
use crate::ui::dialog::{on_submit, open_form_dialog};
use crate::ui::{AppIcon, TOP_BAR_HEIGHT, TRAFFIC_LIGHT_INSET, WindowDrag};
use crate::ui_state::{LastSession, UiState};
use remote::HostId;

mod chats;
mod drafts;
mod files;
mod fileshare_dialog;
mod header;
mod hosts;
mod link_invite;
mod members;
mod new_project;
mod pages;
mod panels;
mod pi_setup;
mod project_settings;
mod projects;
mod sessions;
mod side;
#[cfg(test)]
mod tests;
mod update_prompt;

use drafts::{DraftKey, Drafts};

/// Identifies the notification of "Check for updates", so that the result takes its place.
struct UpdateCheck;

/// Registers the window's key bindings and global models, once per process.
pub fn init(cx: &mut App) {
    crate::chat::init(cx);
    crate::panels::terminal_panel::init(cx);
    crate::hosts::init(cx);
}

/// Brings the main window back (Dock icon clicked, or a closed window on macOS), opening a
/// new one only if none exists.
pub fn reopen(cx: &mut App) {
    let windows = cx.windows();
    if windows.is_empty() {
        open_main_window(cx);
    } else {
        for handle in windows {
            let _ = handle.update(cx, |_, window, _| window.activate_window());
        }
    }
    cx.activate(true);
}

/// Hides the app instead of closing its window (macOS): chats that are still working keep
/// running, and clicking the Dock icon brings everything back as it was.
fn keep_alive_on_close(window: &mut Window, cx: &mut App) {
    if cfg!(target_os = "macos") {
        window.on_window_should_close(cx, |_, cx| {
            cx.hide();
            false
        });
    }
}

pub fn open_main_window(cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(1320.), px(860.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(560.), px(420.))),
        app_id: Some("pistachio".into()),
        ..TitleBar::window_options()
    };
    // GPUI caps a window that is not focused at 30 fps, so hovering it while another app
    // is in front (a common case) answered up to 33 ms late. Frames are still drawn only
    // when something changes; 60 fps keeps hover snappy. A benchmark run, which macOS may
    // keep in the background, measures what an active window does.
    let options = WindowOptions {
        inactive_frame_interval: (!crate::perf::bench::requested())
            .then_some(std::time::Duration::from_micros(16_667)),
        ..options
    };
    let opened = open_window(options, cx, |window, cx| {
        crate::theme::sync_with_window(window, cx);
        // Shown by X11 window managers and in task lists; macOS shows the app's name itself.
        if cfg!(target_os = "linux") {
            window.set_window_title("Pistachio");
        }
        keep_alive_on_close(window, cx);
        crate::perf::frame("startup: first frame", window);
        window.on_next_frame(|_, cx| {
            cx.spawn(async |cx| cx.update(crate::actions::install_menus))
                .detach();
        });
        cx.new(|cx| MainWindow::new(window, cx))
    });
    if let Err(error) = opened {
        log::error!("failed to open the main window: {error:#}");
    }
}

/// Layout of a cached child view: views only re-render when they notify, so streaming
/// in the chat never re-renders the sidebar, panels or terminal (and vice versa).
fn full() -> StyleRefinement {
    StyleRefinement::default().size_full()
}

/// Moves keyboard focus to `chat`'s composer.
fn focus_chat(chat: &Entity<ChatView>, window: &mut Window, cx: &mut App) {
    let focus = chat.read(cx).composer_focus(cx);
    focus.focus(window, cx);
}

/// What changed on disk that pi reads only when it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReloadReason {
    Models,
    Skills,
    /// The user asked for it (`/reload`).
    Asked,
}

/// A restart of one chat's pi that waits for its agent to settle, and the model to select
/// afterwards.
#[derive(Debug, Clone)]
struct PendingReload {
    /// The [`ChatView`] to restart; other chats are never touched.
    chat: EntityId,
    select: Option<(String, String)>,
}

/// A session on an SSH host to open once the host is connected.
#[derive(Debug, Clone)]
struct RemoteTarget {
    host: HostId,
    folder: PathBuf,
    /// The session file to resume; `None` starts a new session.
    file: Option<PathBuf>,
}

/// How long pi may take to start and rename a session that is not open.
const RENAME_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

#[allow(clippy::struct_excessive_bools)] // independent layout flags
pub struct MainWindow {
    sidebar: Entity<Sidebar>,
    chat: Entity<ChatView>,
    /// Chats switched away from while busy (a run, or messages not yet started) or waiting
    /// for an answer; kept alive until they settle so work is never lost to navigation.
    background: Vec<(Entity<ChatView>, Subscription)>,
    /// What was typed but not sent in chats that were let go.
    drafts: Drafts,
    /// The new session whose composer opened the connect (or "Add SSH connection") dialog:
    /// its draft moves to the session started there.
    moving: Option<EntityId>,
    /// Renames on their way to pi.
    renames: HashMap<(Option<HostId>, PathBuf), Task<()>>,
    /// Sessions that finished in the background and have not been looked at since.
    finished: HashSet<(Option<HostId>, PathBuf)>,
    right_panel: Entity<RightPanel>,
    terminal: Option<Entity<TerminalPanel>>,
    /// Terminals of other folders or machines, kept running (a dev server, a long build)
    /// until their shell exits; shown again when their folder's terminal is opened.
    parked_terminals: Vec<Entity<TerminalPanel>>,
    /// Events of the open SSH dialog (add host / connect flow / manage hosts).
    dialog_subscription: Option<Subscription>,
    /// The remote session to open when its host is ready: from the connect dialog's
    /// "connect, then open" mode, or restored at startup (`quiet`: no dialog).
    pending_remote: Option<(RemoteTarget, bool)>,
    /// `PISTACHIO_OPEN` panels to open once a remote session is shown.
    after_remote: Vec<String>,
    /// `PISTACHIO_OPEN=remote-latest:…`: open this host's newest session once it is listed.
    pending_latest: Option<HostId>,
    /// models.json changed while the agent worked: restart pi (and select this model) once
    /// it settles.
    models_reload: Vec<PendingReload>,
    /// The Skills page, shown in the chat column instead of the chat while `skills_open`.
    skills: Option<(Entity<crate::skills::SkillsView>, Subscription)>,
    skills_open: bool,
    /// The Settings page, shown in the chat column while set.
    settings: Option<(Entity<SettingsView>, Subscription)>,
    /// The New project page, shown in the chat column while set.
    new_project: Option<(Entity<new_project::NewProjectPage>, Subscription)>,
    /// Set while pi restarts for the Skills page, so showing the new chat keeps the page.
    keep_skills: bool,
    /// The welcome screen is showing (no session open yet; `chat` is an idle placeholder).
    welcome: bool,
    /// The project the welcome screen is for (just made): it offers a coding session and a
    /// chat in it.
    welcome_project: Option<String>,
    /// The welcome screen's animated background.
    pi_field: Entity<crate::ui::PiField>,
    sidebar_open: bool,
    right_open: bool,
    terminal_open: bool,
    /// The terminal's height (dragged with its top edge; remembered across launches).
    terminal_height: Pixels,
    drag: WindowDrag,
    focus_handle: FocusHandle,
    chat_subscription: Subscription,
    /// The side chat next to the visible one (see [`side`]).
    side: Option<side::SideChat>,
    /// A side chat's file being written.
    side_opening: Option<Task<()>>,
    /// Demo mode: the cursor overlay and the storyboard being played.
    demo: Option<(Entity<crate::demo::DemoCursor>, Task<()>)>,
    /// `PISTACHIO_BENCH`: the navigation benchmark being run.
    bench: Option<Task<()>>,
    /// The update prompt or "What's new" card, centered on the window.
    update_prompt: Option<update_prompt::Prompt>,
    /// What is drawn behind it: the window, blurred.
    update_backdrop: update_prompt::Backdrop,
    _subscriptions: Vec<Subscription>,
}

impl MainWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sidebar = cx.new(|cx| Sidebar::new(window, cx));
        // Start on the welcome screen: no pi process and no folder until the user picks one
        // (starting in the launch folder, often `~` or `/`, was surprising and made the file
        // index walk the whole home folder).
        let mode = sidebar.read(cx).mode();
        let cwd = cx
            .global::<AppConfig>()
            .home
            .clone()
            .unwrap_or_else(std::env::temp_dir);
        let chat = cx.new(|cx| ChatView::idle(cwd.clone(), mode, window, cx));
        let right_panel = cx.new(|cx| RightPanel::new(cwd, window, cx));
        let chat_subscription = cx.subscribe_in(&chat, window, Self::on_chat_event);
        let document_parsers = crate::document_parsers::document_parsers(cx);
        let (image_models, image_engines) =
            crate::imaging::try_imaging(cx).map_or((None, None), |imaging| {
                let imaging = imaging.read(cx);
                (Some(imaging.models.clone()), Some(imaging.engines.clone()))
            });
        let subscriptions = vec![
            cx.subscribe_in(&sidebar, window, Self::on_sidebar_event),
            cx.subscribe_in(
                &right_panel,
                window,
                |this, _, event: &RightPanelEvent, window, cx| match event {
                    RightPanelEvent::InsertPath(path) => {
                        let mention = format!(
                            "{} ",
                            crate::chat::mention::file_reference(&path.display().to_string())
                        );
                        let chat = this.chat.clone();
                        chat.read(cx).composer().clone().update(cx, |composer, cx| {
                            composer.insert_text(&mention, window, cx);
                        });
                    }
                    RightPanelEvent::StopWatcher(id) => {
                        let session = this.watchers_session(cx);
                        session.update(cx, |session, cx| session.stop_watcher(id, cx));
                    }
                    RightPanelEvent::Minimize => this.set_right_open(false, cx),
                },
            ),
            cx.observe_window_appearance(window, |_, window, cx| {
                crate::theme::sync_with_window(window, cx);
            }),
            cx.subscribe_in(
                &crate::stt::models::models(cx),
                window,
                |_, _, event: &crate::stt::models::SpeechModelsEvent, window, cx| {
                    crate::stt::ui::notify_download(event, window, cx);
                },
            ),
            cx.subscribe_in(
                &crate::search_server::search_server(cx),
                window,
                |_, _, event: &crate::search_server::SearchServerEvent, window, cx| {
                    crate::search_server::notify(event, window, cx);
                },
            ),
            cx.subscribe_in(
                &document_parsers,
                window,
                |_, _, event: &crate::document_parsers::DocumentParsersEvent, window, cx| {
                    crate::document_parsers::notify(event, window, cx);
                },
            ),
            cx.subscribe_in(
                &crate::naming::models(cx),
                window,
                |_, _, event: &crate::naming::NamingModelsEvent, window, cx| {
                    crate::naming::ui::notify_download(event, window, cx);
                },
            ),
            cx.subscribe_in(
                &crate::hosts::hosts(cx),
                window,
                |this, hosts, event: &HostsEvent, window, cx| match event {
                    HostsEvent::Prompt => {
                        while let Some(prompt) = hosts.update(cx, |hosts, _| hosts.take_prompt()) {
                            crate::remote_ui::open_prompt(prompt, window, cx);
                        }
                    }
                    HostsEvent::Changed => this.check_pending_remote(window, cx),
                    HostsEvent::SessionsChanged(host) => {
                        this.check_pending_remote(window, cx);
                        if this.pending_latest.as_ref() == Some(host) {
                            let latest = hosts.read(cx).sessions(host).first().cloned();
                            if let Some(latest) = latest {
                                this.pending_latest = None;
                                let target = RemoteTarget {
                                    host: host.clone(),
                                    folder: latest.cwd,
                                    file: Some(latest.path),
                                };
                                this.open_remote(target, window, cx);
                            }
                        }
                    }
                },
            ),
        ];
        // The window starts on the welcome screen, which has no message box: focus the window
        // itself, so its actions (Settings…, Check for Updates…, ⌘N…) are available in the
        // menu bar and from the keyboard right away. Whenever focus is lost later (a focused
        // control went away), it comes back here for the same reason.
        let focus_handle = cx.focus_handle();
        let mut subscriptions = subscriptions;
        if let Some(models) = image_models {
            subscriptions.push(cx.subscribe_in(
                &models,
                window,
                |_, _, event: &crate::model_store::StoreEvent, window, cx| {
                    crate::imaging::ui::notify_download(event, window, cx);
                },
            ));
        }
        if let Some(engines) = image_engines {
            subscriptions.push(cx.subscribe_in(
                &engines,
                window,
                |_, _, event: &crate::model_store::StoreEvent, window, cx| {
                    crate::imaging::ui::notify_engine(event, window, cx);
                },
            ));
        }
        subscriptions.push(cx.on_focus_lost(window, |this, window, cx| {
            this.focus_handle.focus(window, cx);
        }));
        let open_at_startup = cx.global::<AppConfig>().open_at_startup.clone();
        let start_focus = focus_handle.clone();
        window.defer(cx, move |window, cx| start_focus.focus(window, cx));
        let this = cx.weak_entity();
        let (reopen, check_updates) = {
            let settings = cx.default_global::<AppSettings>();
            (settings.reopen_last_session, settings.check_for_updates)
        };
        let scripted = cx.global::<AppConfig>().scripted();
        window.defer(cx, move |window, cx| {
            let _ = this.update(cx, |this, cx| {
                if reopen && !scripted {
                    this.reopen_last_local_session(window, cx);
                }
                this.open_panels(&open_at_startup, window, cx);
                if !scripted {
                    this.show_whats_new_if_updated(window, cx);
                    this.show_crash_report_if_any(window, cx);
                    this.look_for_pi(window, cx);
                    cx.background_executor()
                        .spawn(async { updates::install::clean_up() })
                        .detach();
                }
                if check_updates && !scripted {
                    this.check_for_updates(false, window, cx);
                }
            });
        });
        // With "Reopen the last session", a Code session on an SSH host comes back after a
        // restart (once the host connected quietly; nothing happens if it cannot be reached).
        let restore = {
            let state = cx.default_global::<UiState>();
            (reopen && !scripted && state.mode == Mode::Code && mode == Mode::Code)
                .then(|| state.last_sessions.get(&Mode::Code).cloned())
                .flatten()
                .and_then(|last| {
                    Some(RemoteTarget {
                        host: HostId(last.host?),
                        folder: last.folder?,
                        file: Some(last.file),
                    })
                })
                .filter(|target| crate::hosts::hosts(cx).read(cx).get(&target.host).is_some())
        };
        // Its host may not connect at start on its own (that is a separate setting).
        if let Some(target) = &restore {
            let host = target.host.clone();
            crate::hosts::hosts(cx).update(cx, |hosts, cx| hosts.connect_quietly(&host, cx));
        }
        let demo = cx.global::<AppConfig>().demo.clone().map(|storyboard| {
            let cursor = cx.new(|_| crate::demo::DemoCursor::new(point(px(0.), px(0.))));
            let task = crate::demo::start(storyboard, cursor.clone(), window, cx);
            (cursor, task)
        });
        Self {
            sidebar,
            chat,
            background: Vec::new(),
            drafts: Drafts::default(),
            moving: None,
            renames: HashMap::new(),
            right_panel,
            terminal: None,
            parked_terminals: Vec::new(),
            dialog_subscription: None,
            update_prompt: None,
            update_backdrop: update_prompt::Backdrop::None,
            pending_remote: restore.map(|target| (target, true)),
            after_remote: Vec::new(),
            pending_latest: None,
            welcome: true,
            welcome_project: None,
            finished: HashSet::new(),
            pi_field: cx.new(|_| crate::ui::PiField::new()),
            models_reload: Vec::new(),
            skills: None,
            skills_open: false,
            settings: None,
            new_project: None,
            keep_skills: false,
            sidebar_open: true,
            right_open: false,
            terminal_open: false,
            terminal_height: px(cx
                .default_global::<UiState>()
                .terminal_height
                .map_or(DEFAULT_TERMINAL_HEIGHT, f32::from)),
            drag: WindowDrag::default(),
            focus_handle,
            chat_subscription,
            side: None,
            side_opening: None,
            demo,
            bench: None,
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn sidebar_entity(&self) -> &Entity<Sidebar> {
        &self.sidebar
    }

    /// The conversation in the chat column (demo mode drives it).
    pub(crate) fn visible_chat(&self) -> &Entity<ChatView> {
        &self.chat
    }

    /// The welcome screen is showing instead of a conversation.
    pub(crate) fn welcome_visible(&self) -> bool {
        self.welcome && !self.page_open()
    }

    /// Opens panels and dialogs named in `PISTACHIO_OPEN` (scripted screenshots and checks).
    fn open_panels(&mut self, panels: &[String], window: &mut Window, cx: &mut Context<Self>) {
        for (index, panel) in panels.iter().enumerate() {
            // Panels need a session: scripted runs open one in the launch folder.
            if self.welcome
                && matches!(
                    panel.as_str(),
                    "terminal"
                        | "diff"
                        | "diff-expand-all"
                        | "files"
                        | "attach"
                        | "context"
                        | "question"
                        | "question-plain"
                        | "question-web"
                )
                && let Ok(folder) = std::env::current_dir()
            {
                self.new_chat_in(folder, window, cx);
            }
            match panel.as_str() {
                "terminal" => self.toggle_terminal(&ToggleTerminal, window, cx),
                "diff" => self.show_diff(&ShowDiff, window, cx),
                "diff-expand-all" => {
                    self.right_panel
                        .update(cx, |panel, cx| panel.expand_all_diffs(cx));
                    self.show_diff(&ShowDiff, window, cx);
                }
                "expand-tools" => {
                    let chat = self.chat.clone();
                    chat.update(cx, |chat, cx| chat.set_expand_tools(true, cx));
                }
                "files" => self.show_files(&ShowFiles, window, cx),
                "no-sidebar" => self.toggle_sidebar(&ToggleSidebar, window, cx),
                "chat" => self.switch_to_mode(Mode::Chat, window, cx),
                // Once the restored conversation has loaded.
                "side-chat" => cx
                    .spawn_in(window, async move |this, cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_secs(2))
                            .await;
                        let _ = this.update_in(cx, |this, window, cx| {
                            this.open_side_chat(&crate::actions::OpenSideChat, window, cx);
                        });
                    })
                    .detach(),
                "add-host" => self.open_add_host(window, cx),
                "pi-missing" => self.show_pi_missing(window, cx),
                "crash" => crate::crash::crash_on_purpose(),
                "crash-report" => self.show_crash_report_if_any(window, cx),
                "manage-hosts" => self.open_manage_hosts(window, cx),
                "skills" => self.toggle_skills(window, cx),
                "settings" => self.open_settings(&OpenSettings, window, cx),
                "settings-models" => {
                    self.open_settings(&OpenSettings, window, cx);
                    if let Some(settings) = self.settings.as_ref().map(|s| s.0.clone()) {
                        settings.update(cx, |settings, _| settings.start_on_models());
                    }
                }
                "settings-web" => {
                    self.open_settings(&OpenSettings, window, cx);
                    if let Some(settings) = self.settings.as_ref().map(|s| s.0.clone()) {
                        settings.update(cx, |settings, _| settings.start_on_web_search());
                    }
                }
                "web-advanced" => {
                    if let Some(settings) = self.settings.as_ref().map(|s| s.0.clone()) {
                        settings.update(cx, |settings, _| settings.open_advanced());
                    }
                }
                "searxng-setup" => crate::settings::open_searxng_setup(window, cx),
                "searxng-get" => crate::settings::use_local_searxng(cx),
                "settings-ssh" => {
                    self.open_settings(&OpenSettings, window, cx);
                    if let Some(settings) = self.settings.as_ref().map(|s| s.0.clone()) {
                        settings.update(cx, |settings, _| settings.start_on_ssh());
                    }
                }
                // The New project page on Shared.
                "new-project-shared" => {
                    self.prompt_new_project(window, cx);
                    if let Some(page) = self.new_project.as_ref().map(|p| p.0.clone()) {
                        page.update(cx, |page, cx| page.set_shared(true, window, cx));
                    }
                }
                // `invite:<project id>`: its invite dialog.
                other if other.starts_with("invite:") => {
                    self.prompt_invite(other["invite:".len()..].to_owned(), window, cx);
                }
                // `host-view:<host id>`: a saved connection's own view.
                other if other.starts_with("host-view:") => {
                    let host = HostId(other["host-view:".len()..].to_owned());
                    self.open_host_view(&host, window, cx);
                }
                // `file-server:<host id>`: file sharing on a saved connection.
                other if other.starts_with("file-server:") => {
                    let host = HostId(other["file-server:".len()..].to_owned());
                    self.open_file_server_view(host, window, cx);
                }
                // `project-start:<project id>`: its start screen, on the Projects tab.
                other if other.starts_with("project-start:") => {
                    let id = other["project-start:".len()..].to_owned();
                    let mode = self.mode(cx);
                    self.show_welcome(mode, window, cx);
                    self.welcome_project = Some(id.clone());
                    self.sidebar.update(cx, |sidebar, cx| {
                        sidebar.set_projects_tab(true, window, cx);
                        sidebar.set_welcome_project(Some(id), cx);
                    });
                }
                "settings-file-sharing" => {
                    self.open_settings(&OpenSettings, window, cx);
                    if let Some(settings) = self.settings.as_ref().map(|s| s.0.clone()) {
                        settings.update(cx, |settings, _| settings.start_on_file_sharing());
                    }
                }
                "settings-speech" => {
                    self.open_settings(&OpenSettings, window, cx);
                    if let Some(settings) = self.settings.as_ref().map(|s| s.0.clone()) {
                        settings.update(cx, |settings, _| settings.start_on_speech());
                    }
                }
                "settings-names" => {
                    self.open_settings(&OpenSettings, window, cx);
                    if let Some(settings) = self.settings.as_ref().map(|s| s.0.clone()) {
                        settings.update(cx, |settings, _| settings.start_on_names());
                    }
                }
                "settings-documents" => {
                    self.open_settings(&OpenSettings, window, cx);
                    if let Some(settings) = self.settings.as_ref().map(|s| s.0.clone()) {
                        settings.update(cx, |settings, _| settings.start_on_documents());
                    }
                }
                "settings-security" => {
                    self.open_settings(&OpenSettings, window, cx);
                    if let Some(settings) = self.settings.as_ref().map(|s| s.0.clone()) {
                        settings.update(cx, |settings, _| settings.start_on_security());
                    }
                }
                "settings-tools" => {
                    self.open_settings(&OpenSettings, window, cx);
                    if let Some(settings) = self.settings.as_ref().map(|s| s.0.clone()) {
                        settings.update(cx, |settings, _| settings.start_on_tools());
                    }
                }
                // The sandbox gate's question, docked above the composer: with a warning (open
                // at first) or without (one line).
                "question" | "question-plain" | "question-web" => {
                    let warning = if panel == "question" {
                        "\n⚠ main is the remote's default branch"
                    } else {
                        ""
                    };
                    let request = pi_rpc::protocol::ExtensionUiRequest {
                        id: "layout-check".into(),
                        method: pi_rpc::protocol::ExtensionUiMethod::Select {
                            title: if panel == "question-web" {
                                "pistachio-gate:web\nLet commands reach pypi.org\n\
                                 · For this conversation: downloads, installs and requests to \
                                 this site.\n· Other sites are asked about separately."
                                    .to_owned()
                            } else {
                                format!(
                                    "pistachio-gate:push\n\
                                     Push 1 commit on feature to github.com/acme/fibonacci as ana\n\
                                     · 1e6145f Initial commit: Fibonacci sequence printer{warning}"
                                )
                            },
                            options: ["Allow", "Always for this folder", "Don't allow"]
                                .map(str::to_owned)
                                .to_vec(),
                            timeout: None,
                        },
                    };
                    self.chat
                        .update(cx, |chat, cx| chat.ask(&request, window, cx));
                }
                // A `request_user_help` pill, folded (`help-request`) or open (`help-request-open`).
                "help-request" | "help-request-open" => {
                    let title = format!(
                        "{}{}",
                        sandbox::help::MARK,
                        serde_json::json!({
                            "title": "Install the Xcode command line tools",
                            "reason": "Building needs clang, and installing the command line tools changes \
                                       /Library, which the sandbox doesn't let commands write.",
                            "suggested_command": "xcode-select --install",
                            "blocked": {
                                "command": "xcode-select --install",
                                "cwd": "/Users/ana/code/fibonacci",
                                "error": "xcode-select: error: Operation not permitted",
                            },
                        })
                    );
                    let request = pi_rpc::protocol::ExtensionUiRequest {
                        id: "layout-check-help".into(),
                        method: pi_rpc::protocol::ExtensionUiMethod::Select {
                            title,
                            options: [sandbox::help::DONE, sandbox::help::DISMISS]
                                .map(str::to_owned)
                                .to_vec(),
                            timeout: None,
                        },
                    };
                    self.chat.update(cx, |chat, cx| {
                        chat.ask(&request, window, cx);
                        if panel == "help-request-open" {
                            chat.expand_help(cx);
                        }
                    });
                }
                "settings-git" => {
                    self.open_settings(&OpenSettings, window, cx);
                    if let Some(settings) = self.settings.as_ref().map(|s| s.0.clone()) {
                        settings.update(cx, |settings, _| settings.start_on_git());
                    }
                }
                // `settings-at:<page>:<section>`: Settings on that page (0 is General), scrolled
                // to that section (for the documentation's screenshots).
                other if other.starts_with("settings-at:") => {
                    let mut numbers = other["settings-at:".len()..]
                        .split(':')
                        .map(|number| number.parse::<usize>().ok());
                    let page = numbers.next().flatten().unwrap_or(0);
                    let group = numbers.next().flatten();
                    self.open_settings(&OpenSettings, window, cx);
                    if let Some(settings) = self.settings.as_ref().map(|s| s.0.clone()) {
                        settings.update(cx, |settings, _| settings.start_on(page, group));
                    }
                }
                // `settings-later:<page>:<section>`: like `settings-at`, once what the pages ask
                // for (pi's tools) has arrived, so the section is where the scroll ends.
                other if other.starts_with("settings-later:") => {
                    let at = format!("settings-at:{}", &other["settings-later:".len()..]);
                    cx.spawn_in(window, async move |this, cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_secs(8))
                            .await;
                        let _ = this.update_in(cx, |this, window, cx| {
                            if this.settings.is_some() {
                                this.close_settings(cx);
                            }
                            this.open_panels(&[at], window, cx);
                        });
                    })
                    .detach();
                }
                // `image:<path>`: the picture viewer on that file.
                other if other.starts_with("image:") => {
                    let path = PathBuf::from(&other["image:".len()..]);
                    crate::chat::image_card::open(&path, window, cx);
                }
                "speech-download" => crate::stt::ui::open_download_dialog(window, cx),
                "dictate" => {
                    let composer = self.chat.read(cx).composer().clone();
                    composer.update(cx, |composer, cx| composer.toggle_dictation(window, cx));
                }
                other if other.starts_with("speech-get:") => {
                    if let Some(model) = crate::stt::catalog::model(&other["speech-get:".len()..]) {
                        crate::stt::ui::start_download(model, cx);
                    }
                }
                // `download-ask:<id>`: asks whether to download that model or parser.
                other if other.starts_with("download-ask:") => {
                    let id = &other["download-ask:".len()..];
                    if let Some(model) = crate::stt::catalog::model(id) {
                        crate::stt::ui::ask_to_download(model, window, cx);
                    } else if let Some(model) = crate::naming::catalog::model(id) {
                        crate::naming::ui::ask_to_download(model, window, cx);
                    } else if let Some(parser) = documents::Parser::from_id(id) {
                        crate::settings::ask_to_download_parser(parser, window, cx);
                    }
                }
                // `view-file:<path>`: the Files tab's viewer on that file (relative to the folder).
                other if other.starts_with("view-file:") => {
                    let path = PathBuf::from(&other["view-file:".len()..]);
                    if self.folder_tools(cx) {
                        self.open_in_files(path, None, window, cx);
                    }
                }
                other if other == "report-check" || other.starts_with("image-viewer:") => {
                    let start = other
                        .strip_prefix("image-viewer:")
                        .map(|start| start.parse().unwrap_or(0));
                    // The session loads in the background; a scripted check waits (up to a few
                    // seconds) for its pictures or report.
                    cx.spawn_in(window, async move |this, cx| {
                        for _ in 0..50 {
                            let opened = this
                                .update_in(cx, |this, window, cx| {
                                    let chat = this.chat.clone();
                                    match start {
                                        Some(start) => {
                                            ChatView::open_images(&chat, start, window, cx)
                                        }
                                        None => ChatView::open_report_check(&chat, window, cx),
                                    }
                                })
                                .unwrap_or(true);
                            if opened {
                                break;
                            }
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(100))
                                .await;
                        }
                    })
                    .detach();
                }
                // Plays the sidebar's typing animation for the open session's row, as if an
                // automatic name arrived 2.5 s after start (the name is not saved).
                other if other.starts_with("type-name:") => {
                    let title = other["type-name:".len()..].to_owned();
                    let key = session_key(&self.chat, cx);
                    cx.spawn(async move |_, cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(2500))
                            .await;
                        if let Some((host, path)) = key {
                            cx.update(|cx| crate::naming::announce(host, Some(path), title, cx));
                        }
                    })
                    .detach();
                }
                other if other.starts_with("send:") => {
                    let text = other["send:".len()..].to_owned();
                    let composer = self.chat.read(cx).composer().clone();
                    composer.update(cx, |composer, cx| composer.send_text(&text, window, cx));
                }
                other if other.starts_with("attach:") => {
                    let path = other["attach:".len()..].into();
                    let composer = self.chat.read(cx).composer().clone();
                    composer.update(cx, |composer, cx| composer.attach_paths(vec![path], cx));
                }
                other if other.starts_with("view-text:") => {
                    let path = other["view-text:".len()..].into();
                    crate::chat::text_viewer::open(path, window, cx);
                }
                // `open-artifact:<project id>:<path>`: that project file in Pistachio's viewer.
                other if other.starts_with("open-artifact:") => {
                    if let Some((id, path)) = other["open-artifact:".len()..].split_once(':') {
                        self.open_artifact(id, path.into(), window, cx);
                    }
                }
                other if other.starts_with("view-pdf:") => {
                    let path = other["view-pdf:".len()..].into();
                    crate::chat::pdf_viewer::open(path, window, cx);
                }
                other if other.starts_with("find:") => {
                    let chat = self.chat.clone();
                    let text = other["find:".len()..].to_owned();
                    chat.update(cx, |chat, cx| chat.find_text(&text, window, cx));
                }
                other if other.starts_with("open-skill:") => {
                    let path = other.trim_start_matches("open-skill:").to_owned();
                    self.toggle_skills(window, cx);
                    if let Some((skills, _)) = &self.skills {
                        skills.update(cx, |skills, cx| skills.open_skill(path, window, cx));
                    }
                }
                "new-skill" => {
                    self.toggle_skills(window, cx);
                    if let Some((skills, _)) = &self.skills {
                        skills.update(cx, |skills, cx| skills.start_new(window, cx));
                    }
                }
                "models" => self.open_models_dialog(ModelsOpen::Start, None, window, cx),
                "edit-models" => self.open_models_dialog(ModelsOpen::Json, None, window, cx),
                other if other.starts_with("models-provider:") => {
                    let open = ModelsOpen::Provider(other["models-provider:".len()..].to_owned());
                    self.open_models_dialog(open, None, window, cx);
                }
                // `models-model:<provider>/<model>`: that model's fields.
                other if other.starts_with("models-model:") => {
                    let rest = &other["models-model:".len()..];
                    if let Some((provider, model)) = rest.split_once('/') {
                        let open = ModelsOpen::Model {
                            provider: provider.to_owned(),
                            model: model.to_owned(),
                        };
                        self.open_models_dialog(open, None, window, cx);
                    }
                }
                other if other.starts_with("models-server:") => {
                    let open = ModelsOpen::Server(other["models-server:".len()..].to_owned());
                    self.open_models_dialog(open, None, window, cx);
                }
                other if other.starts_with("ssh:") => {
                    let alias = other.trim_start_matches("ssh:").to_owned();
                    let host = add_alias_host(alias, cx);
                    self.open_connect_flow(host, window, cx);
                }
                // `remote:<ssh alias>:<folder>`: a new session there once connected.
                // `remote:<ssh alias>:<folder>`: a new session there once connected; the
                // panels after it apply to that session.
                other if other.starts_with("remote:") => {
                    let rest = other.trim_start_matches("remote:");
                    if let Some((alias, folder)) = rest.split_once(':') {
                        let host = add_alias_host(alias.to_owned(), cx);
                        let target = RemoteTarget {
                            host,
                            folder: PathBuf::from(folder),
                            file: None,
                        };
                        self.after_remote = panels[index + 1..].to_vec();
                        self.open_remote(target, window, cx);
                        return;
                    }
                }
                // `remote-latest:<ssh alias>`: the newest session on that host, once listed.
                other if other.starts_with("remote-latest:") => {
                    let alias = other.trim_start_matches("remote-latest:").to_owned();
                    let host = add_alias_host(alias, cx);
                    crate::hosts::hosts(cx).update(cx, |hosts, cx| hosts.connect(&host, false, cx));
                    self.after_remote = panels[index + 1..].to_vec();
                    self.pending_latest = Some(host);
                    return;
                }
                "code" => self.switch_to_mode(Mode::Code, window, cx),
                "new-chat" => self.new_chat(&NewChat, window, cx),
                "latest" => {
                    let dir = cx.global::<AppConfig>().sessions_dir.clone();
                    if let Some(latest) =
                        dir.and_then(|dir| pi_sessions::scan(&dir).into_iter().next())
                    {
                        drop(self.open_session(None, &latest, window, cx));
                    }
                }
                "context" => {
                    let composer = self.chat.read(cx).composer().clone();
                    composer.update(cx, |composer, cx| composer.open_context_breakdown(cx));
                }
                "attach" => {
                    let composer = self.chat.read(cx).composer().clone();
                    composer.update(cx, |composer, cx| composer.open_attach_picker(window, cx));
                }
                "bench" => self.bench = Some(crate::perf::bench::start(window, cx)),
                other => log::warn!("PISTACHIO_OPEN: unknown panel {other:?}"),
            }
        }
    }

    fn cwd(&self, cx: &App) -> PathBuf {
        self.chat.read(cx).session().read(cx).cwd().to_owned()
    }

    /// The visible conversation is a Code session on this computer.
    fn local_code(&self, cx: &App) -> bool {
        !self.welcome && self.chat.read(cx).session().read(cx).is_local_code()
    }

    fn folder_tools(&self, cx: &App) -> bool {
        !self.welcome && self.chat.read(cx).session().read(cx).has_folder_tools()
    }

    /// The SSH host of the visible conversation.
    fn host(&self, cx: &App) -> Option<HostId> {
        self.chat.read(cx).session().read(cx).host().cloned()
    }

    /// The mode of the visible conversation.
    fn mode(&self, cx: &App) -> Mode {
        self.chat.read(cx).session().read(cx).mode()
    }

    /// A new conversation in `mode`: a chat in the chat folder. A Code session never takes a
    /// folder by itself (that could be the home folder, where listing files makes macOS ask
    /// for Downloads, Documents and the rest): the welcome screen asks which, and when it is
    /// already shown, the system's folder dialog.
    fn new_in_default_folder(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        match mode {
            Mode::Chat => {
                let folder = cx.global::<AppConfig>().chat_dir.clone();
                self.new_chat_in(folder, window, cx);
            }
            Mode::Code if self.welcome_visible() => self.choose_folder(None, window, cx),
            Mode::Code => {
                self.close_pages(cx);
                self.show_welcome(Mode::Code, window, cx);
            }
        }
    }

    /// The system folder dialog; a new Code session starts in the chosen folder, with the
    /// draft of `moving` (a new session) if that is still shown.
    fn choose_folder(
        &mut self,
        moving: Option<EntityId>,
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
                    let draft = this.take_moving_draft(moving, window, cx);
                    this.show_new(None, folder, draft, window, cx);
                });
            }
        })
        .detach();
    }

    /// Shows the welcome screen for `mode` (nothing running until the user starts something).
    fn show_welcome(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        let cwd = cx
            .global::<AppConfig>()
            .home
            .clone()
            .unwrap_or_else(std::env::temp_dir);
        let chat = cx.new(|cx| ChatView::idle(cwd, mode, window, cx));
        self.show_chat(chat, window, cx);
        if !self.welcome {
            self.pi_field.update(cx, |field, cx| field.replay(cx));
        }
        self.welcome = true;
        self.terminal_open = false;
        if self.right_open {
            self.set_right_open(false, cx);
        }
        cx.notify();
    }

    /// Shows `mode`'s start screen ("Start a chat", "Start a coding session"), never an older
    /// conversation; one still working keeps working in the background. Chat has no folder, so
    /// the terminal and side panel close.
    fn switch_to_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar.update(cx, |sidebar, cx| {
            sidebar.set_projects_tab(false, window, cx);
            sidebar.set_mode(mode, window, cx);
        });
        if mode == Mode::Chat {
            self.terminal_open = false;
            self.set_right_open(false, cx);
            if self.skills_open {
                self.close_skills(cx);
            }
        }
        if self.welcome && self.mode(cx) == mode {
            self.close_pages(cx);
            return;
        }
        self.show_welcome(mode, window, cx);
    }

    fn show_chat_mode(&mut self, _: &ShowChatMode, window: &mut Window, cx: &mut Context<Self>) {
        self.switch_to_mode(Mode::Chat, window, cx);
    }

    fn show_code_mode(&mut self, _: &ShowCodeMode, window: &mut Window, cx: &mut Context<Self>) {
        self.switch_to_mode(Mode::Code, window, cx);
    }

    /// Shows the sidebar's Projects tab (and the sidebar, if it was hidden) and the New project
    /// page.
    fn show_projects(&mut self, _: &ShowProjects, window: &mut Window, cx: &mut Context<Self>) {
        if !self.sidebar_open {
            self.toggle_sidebar(&ToggleSidebar, window, cx);
        }
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.set_projects_tab(true, window, cx));
        self.prompt_new_project(window, cx);
    }

    fn on_sidebar_event(
        &mut self,
        _: &Entity<Sidebar>,
        event: &SidebarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            // Clicking a conversation shows it, even the one already behind the Skills or
            // Settings page (opening it is a no-op then, so close the page here).
            SidebarEvent::Open(None, summary) => {
                self.close_pages(cx);
                drop(self.open_session(None, summary, window, cx));
            }
            SidebarEvent::Open(Some(host), summary) => {
                self.close_pages(cx);
                let target = RemoteTarget {
                    host: host.clone(),
                    folder: summary.cwd.clone(),
                    file: Some(summary.path.clone()),
                };
                self.open_remote(target, window, cx);
            }
            SidebarEvent::NewChat => self.new_chat(&NewChat, window, cx),
            SidebarEvent::NewInFolder(None, folder) => self.new_chat_in(folder.clone(), window, cx),
            SidebarEvent::NewInFolder(Some(host), folder) => {
                let target = RemoteTarget {
                    host: host.clone(),
                    folder: folder.clone(),
                    file: None,
                };
                self.open_remote(target, window, cx);
            }
            SidebarEvent::ModeChanged(mode) => self.switch_to_mode(*mode, window, cx),
            SidebarEvent::Collapse => self.toggle_sidebar(&ToggleSidebar, window, cx),
            SidebarEvent::Delete(host, summary) => {
                self.confirm_delete(host.clone(), summary.clone(), window, cx);
            }
            SidebarEvent::Rename(host, summary) => {
                self.prompt_rename(host.clone(), summary.clone(), window, cx);
            }
            SidebarEvent::ConnectHost(host) => self.open_connect_flow(host.clone(), window, cx),
            SidebarEvent::ShowSkills => self.toggle_skills(window, cx),
            SidebarEvent::ShowSettings => self.toggle_settings(window, cx),
            SidebarEvent::DeleteFolder(host, folder) => {
                self.confirm_delete_folder(host.clone(), folder.clone(), window, cx);
            }
            SidebarEvent::NewProject => self.prompt_new_project(window, cx),
            SidebarEvent::NewInProject(id, mode) => {
                self.new_in_project(id.clone(), *mode, window, cx);
            }
            SidebarEvent::InviteToProject(id) => self.prompt_invite(id.clone(), window, cx),
            SidebarEvent::RenameProject(id) => {
                self.prompt_rename_project(id.clone(), window, cx);
            }
            SidebarEvent::ProjectSettings(id) => {
                self.open_project_settings(id.clone(), window, cx);
            }
            SidebarEvent::DeleteProject(id) => {
                self.confirm_delete_project(id.clone(), window, cx);
            }
            SidebarEvent::LeaveSharedProject(id) => {
                self.confirm_leave_shared_project(id.clone(), window, cx);
            }
            SidebarEvent::ShowArtifacts(id) => self.show_artifacts(id, cx),
            SidebarEvent::OpenTheirs(project, file, author) => {
                self.close_pages(cx);
                self.open_theirs(project.clone(), file.clone(), author.clone(), window, cx);
            }
            SidebarEvent::RemoveProjectFile(id, name) => {
                self.confirm_remove_project_file(id.clone(), name.clone(), window, cx);
            }
            SidebarEvent::OpenArtifact(id, path) => {
                self.open_artifact(id, path.clone(), window, cx);
            }
            SidebarEvent::MoveToProject(session, id) => {
                self.move_to_project(session, id.as_deref(), cx);
            }
        }
    }

    fn on_chat_event(
        &mut self,
        _: &Entity<ChatView>,
        event: &ChatEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ChatEvent::SessionChanged | ChatEvent::BusyChanged
                if self.run_pending_reload(window, cx) => {}
            ChatEvent::SessionChanged => {
                let session_file = self.chat.read(cx).session().read(cx).session_file();
                let host = self.host(cx);
                remember(&self.chat, cx);
                self.sidebar.update(cx, |sidebar, cx| {
                    sidebar.set_active(session_file, host.clone(), cx);
                    sidebar.refresh(cx);
                });
                self.update_activity(cx);
                if let Some(host) = host {
                    crate::hosts::hosts(cx)
                        .update(cx, |hosts, cx| hosts.refresh_sessions(&host, cx));
                }
                self.right_panel.update(cx, |panel, cx| panel.refresh(cx));
                cx.notify();
            }
            ChatEvent::Reconnect => self.reconnect(window, cx),
            ChatEvent::BusyChanged | ChatEvent::NeedsAttention | ChatEvent::Stopped => {
                self.update_activity(cx);
            }
            ChatEvent::WatchersChanged => self.sync_watchers(cx),
            ChatEvent::Composer(event) => match event {
                // A new session moves: what is typed in it comes along.
                ComposerEvent::ChangeFolder(folder) => {
                    let moving = Some(self.chat.entity_id());
                    // A new session of a project stays in it.
                    let project = self
                        .chat
                        .read(cx)
                        .session()
                        .read(cx)
                        .project()
                        .map(str::to_owned);
                    let draft = self.take_moving_draft(moving, window, cx);
                    crate::projects::Projects::set_next(cx, project);
                    self.show_new(None, folder.clone(), draft, window, cx);
                    crate::projects::Projects::set_next(cx, None);
                }
                ComposerEvent::ChooseHost(None) => {
                    if self.chat.read(cx).session().read(cx).host().is_some() {
                        // Which folder here is asked, never guessed.
                        let moving = Some(self.chat.entity_id());
                        self.choose_folder(moving, window, cx);
                    }
                }
                ComposerEvent::ChooseHost(Some(host)) | ComposerEvent::BrowseRemote(host) => {
                    self.open_connect_flow(host.clone(), window, cx);
                    self.moving = Some(self.chat.entity_id());
                }
                ComposerEvent::AddHost => {
                    self.open_add_host(window, cx);
                    self.moving = Some(self.chat.entity_id());
                }
                ComposerEvent::ManageHosts => self.open_manage_hosts(window, cx),
                ComposerEvent::Models => {
                    let host = self.models_host(cx);
                    self.open_models_dialog(ModelsOpen::Start, host, window, cx);
                }
            },
        }
    }

    /// `/reload`: restarts the visible session's pi, which reads sign-ins, extensions, skills
    /// and settings when it starts.
    fn reload_session(&mut self, _: &ReloadSession, window: &mut Window, cx: &mut Context<Self>) {
        let off = self
            .host(cx)
            .is_some_and(|host| crate::hosts::hosts(cx).read(cx).is_turned_off(&host));
        if off {
            window.push_notification("This session's SSH connection is turned off.", cx);
            return;
        }
        let busy = self.chat.read(cx).session().read(cx).is_busy();
        self.reload_models(None, ReloadReason::Asked, window, cx);
        if !busy {
            window.push_notification("Restarted pi.", cx);
        }
    }

    fn new_chat(&mut self, _: &NewChat, window: &mut Window, cx: &mut Context<Self>) {
        // An untouched conversation of the sidebar's mode is already "new": just focus it.
        let mode = self.sidebar.read(cx).mode();
        if self.welcome {
            self.new_in_default_folder(mode, window, cx);
            return;
        }
        if self.mode(cx) == mode && self.chat.read(cx).session().read(cx).is_empty() {
            // The Skills or Settings page covers the chat: going back to it is the new
            // conversation (otherwise the click seems to do nothing).
            self.close_pages(cx);
            focus_chat(&self.chat, window, cx);
            return;
        }
        // On an SSH host, a new session stays on that host and folder.
        let remote = {
            let session = self.chat.read(cx).session().read(cx);
            session
                .host()
                .cloned()
                .filter(|_| mode == Mode::Code)
                .map(|host| (host, session.cwd().to_string_lossy().into_owned()))
        };
        if let Some((host, folder)) = remote {
            self.new_remote_chat(host, folder, window, cx);
            return;
        }
        self.new_in_default_folder(mode, window, cx);
    }

    /// ⌘F: the find bar of the conversation on screen.
    fn find_in_chat(&mut self, _: &FindInChat, window: &mut Window, cx: &mut Context<Self>) {
        if self.welcome {
            return;
        }
        let chat = self.chat.clone();
        chat.update(cx, |chat, cx| chat.open_find(window, cx));
    }

    fn focus_composer(&mut self, _: &FocusComposer, window: &mut Window, cx: &mut Context<Self>) {
        focus_chat(&self.chat, window, cx);
    }

    // ---- rendering -----------------------------------------------------------
}

/// Saves `chat`'s session as the one to come back to in its mode (also across restarts).
const DEFAULT_TERMINAL_HEIGHT: f32 = 240.;
const MIN_TERMINAL_HEIGHT: Pixels = px(100.);
const MIN_CHAT_HEIGHT: Pixels = px(160.);
/// The chat column is never squeezed narrower than this by the side panels: room for the
/// header's buttons and the message box's model picker, thinking level and send button.
const MIN_CHAT_WIDTH: Pixels = px(400.);

/// What is dragged while resizing the terminal (no visible drag image).
#[derive(Clone)]
struct TerminalEdge;

impl Render for TerminalEdge {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// The terminal's top edge: a line that highlights on hover and drags to resize.
fn render_terminal_edge(cx: &mut Context<MainWindow>) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let (line, hover) = (theme.border, crate::theme::palette(cx).accent);
    div()
        .id("terminal-edge")
        .flex_none()
        .w_full()
        .h(px(7.))
        .flex()
        .items_center()
        .cursor(CursorStyle::ResizeUpDown)
        .group("terminal-edge")
        .on_drag(TerminalEdge, |edge, _, _, cx| {
            cx.stop_propagation();
            cx.new(|_| edge.clone())
        })
        .child(
            div()
                .w_full()
                .h(px(1.))
                .bg(line)
                .group_hover("terminal-edge", move |style| style.h(px(3.)).bg(hover)),
        )
}

/// A chat with work in flight or a question waiting: switching away must not drop it.
/// Whether background chats show toasts, and ask for attention (Dock bounce) — Settings.
fn notify_settings(cx: &App) -> (bool, bool) {
    let settings = cx.try_global::<AppSettings>().cloned().unwrap_or_default();
    (
        settings.background_notifications,
        settings.request_attention,
    )
}

/// Whether `chat` must stay alive when it is not shown: it works, asks something, or the
/// agent watches a command (whose wake-up would otherwise be lost).
fn keeps_working(chat: &Entity<ChatView>, cx: &App) -> bool {
    works(chat, cx) || chat.read(cx).session().read(cx).is_watching()
}

/// Whether `chat` works or asks something.
fn works(chat: &Entity<ChatView>, cx: &App) -> bool {
    let chat = chat.read(cx);
    chat.needs_attention() || chat.session().read(cx).is_busy()
}

/// The session a chat shows, as the sidebar identifies it: its host and file.
fn session_key(chat: &Entity<ChatView>, cx: &App) -> Option<(Option<HostId>, PathBuf)> {
    let session = chat.read(cx).session().read(cx);
    Some((session.host().cloned(), session.session_file()?))
}

/// Empties `chat`'s composer (see [`crate::chat::composer::Composer::take_draft`]).
fn take_draft(chat: &Entity<ChatView>, window: &mut Window, cx: &mut App) -> Draft {
    let composer = chat.read(cx).composer().clone();
    composer.update(cx, |composer, cx| composer.take_draft(window, cx))
}

fn set_draft(chat: &Entity<ChatView>, draft: Draft, window: &mut Window, cx: &mut App) {
    let composer = chat.read(cx).composer().clone();
    composer.update(cx, |composer, cx| composer.set_draft(draft, window, cx));
}

fn remember(chat: &Entity<ChatView>, cx: &mut App) {
    let (mode, last) = {
        let session = chat.read(cx).session().read(cx);
        let Some(file) = session.session_file() else {
            return;
        };
        (
            session.mode(),
            LastSession {
                file,
                host: session.host().map(|host| host.0.clone()),
                folder: session.host().map(|_| session.cwd().to_path_buf()),
            },
        )
    };
    UiState::update(cx, |state| {
        state.last_sessions.insert(mode, last);
    });
}

/// Saves (or finds) the host for an ssh config alias.
fn add_alias_host(alias: String, cx: &mut App) -> HostId {
    let target = remote::Target::Alias {
        alias: alias.clone(),
    };
    crate::hosts::hosts(cx).update(cx, |hosts, cx| hosts.add(alias, target, cx))
}

impl MainWindow {
    /// The start screen: logo and a button that starts a session (Code: in a recent folder,
    /// a chosen folder or on an SSH host; Chat: a new chat).
    fn render_welcome(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mode = self.sidebar.read(cx).mode();
        let theme = cx.theme();
        let (muted, foreground) = (theme.muted_foreground, theme.foreground);
        let accent = crate::theme::palette(cx).accent;
        let (headline, detail, label) = match mode {
            Mode::Code => (
                "Start a coding session",
                "Open a folder on this computer or an SSH host, or pick up a session from the \
                 sidebar.",
                "New session",
            ),
            Mode::Chat => (
                "Start a chat",
                "A plain conversation, without access to your files.",
                "New chat",
            ),
        };
        let weak = cx.weak_entity();
        let button = Button::new("welcome-new")
            .quiet_outline(AppIcon::SquarePen, cx)
            .label(label);
        let button = match mode {
            Mode::Chat => button
                .child(
                    div()
                        .text_sm()
                        .text_color(muted)
                        .child(crate::actions::NEW_CHAT_KEYS),
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.new_in_default_folder(Mode::Chat, window, cx);
                }))
                .into_any_element(),
            Mode::Code => button
                .child(
                    component::Icon::new(IconName::ChevronDown)
                        .small()
                        .text_color(muted),
                )
                .dropdown_menu_with_anchor(Anchor::TopCenter, move |menu, _, cx| {
                    welcome_menu(menu, weak.clone(), None, cx)
                })
                .into_any_element(),
        };
        let content = v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_3()
            .px_6()
            .child(
                component::Icon::from(AppIcon::PiSerif)
                    .size_12()
                    .text_color(accent),
            )
            .child(div().text_xl().text_color(foreground).child(headline))
            .child(
                div()
                    .max_w(px(420.))
                    .text_sm()
                    .text_center()
                    .text_color(muted)
                    .child(detail),
            )
            .child(div().pt_2().child(crate::demo::mark("welcome-new", button)));
        let content = match self
            .welcome_project
            .clone()
            .filter(|id| cx.global::<crate::projects::Projects>().get(id).is_some())
        {
            Some(project) => self.render_project_welcome(project, cx),
            None => content.into_any_element(),
        };
        // The field is its own cached view: its frames re-render only it, and nothing runs
        // while it is still.
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .child(self.pi_field.clone().cached(full())),
            )
            .child(content)
    }
}

/// The top bar's Share button for conversation `file` of a shared project, or, once shared,
/// Shared (its menu stops sharing; with Everything, all are shared and it only says so).
fn share_header_button(
    file: PathBuf,
    share: crate::projects::shared::SessionShare,
    cx: &mut Context<MainWindow>,
) -> AnyElement {
    let accent = crate::theme::palette(cx).accent;
    if !share.shared {
        let tip = format!("Share with {}", share.project_name);
        return Button::new("share-conversation")
            .quiet_outline(AppIcon::Share, cx)
            .small()
            .label("Share")
            .accessibility_label(tip.clone())
            .tooltip(tip)
            .on_click(move |_, _, cx| {
                crate::projects::shared::share_session(cx, &share.project, &file, true);
            })
            .into_any_element();
    }
    let shared = Button::new("share-conversation")
        .tinted(accent, cx)
        .small()
        .icon(component::Icon::from(AppIcon::Users))
        .label("Shared");
    if share.everything {
        return shared
            .tooltip(format!(
                "Every conversation in {} is shared; change it in the project's settings",
                share.project_name
            ))
            .into_any_element();
    }
    shared
        .tooltip(format!("Shared with {}", share.project_name))
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            let (project, file) = (share.project.clone(), file.clone());
            menu.item(
                component::menu::PopupMenuItem::new("Stop sharing").on_click(move |_, _, cx| {
                    crate::projects::shared::share_session(cx, &project, &file, false);
                }),
            )
        })
        .into_any_element()
}

impl MainWindow {
    /// A just-made project's start screen: one π over two columns, a coding session (in a
    /// recent folder or a chosen one) and a chat, each in the project.
    fn render_project_welcome(&self, project: String, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (muted, foreground, border) = (theme.muted_foreground, theme.foreground, theme.border);
        let accent = crate::theme::palette(cx).accent;
        let column = |key: &'static str,
                      headline: &'static str,
                      detail: &'static str,
                      button: AnyElement| {
            v_flex()
                .debug_selector(move || format!("welcome-project:{key}"))
                .w(px(240.))
                .items_center()
                .gap_3()
                .child(div().text_xl().text_color(foreground).child(headline))
                .child(
                    div()
                        .min_h(px(40.))
                        .text_sm()
                        .text_center()
                        .text_color(muted)
                        .child(detail),
                )
                .child(div().pt_2().child(button))
        };
        let weak = cx.weak_entity();
        let session = {
            let project = project.clone();
            Button::new("welcome-project-session")
                .quiet_outline(AppIcon::SquarePen, cx)
                .label("New session")
                .child(
                    component::Icon::new(IconName::ChevronDown)
                        .small()
                        .text_color(muted),
                )
                .dropdown_menu_with_anchor(Anchor::TopCenter, move |menu, _, cx| {
                    welcome_menu(menu, weak.clone(), Some(project.clone()), cx)
                })
                .into_any_element()
        };
        let chat = Button::new("welcome-project-chat")
            .quiet_outline(AppIcon::SquarePen, cx)
            .label("New chat")
            .child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child(crate::actions::NEW_CHAT_KEYS),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.new_in_project(project.clone(), Mode::Chat, window, cx);
            }))
            .into_any_element();
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_8()
            .px_6()
            .child(
                component::Icon::from(AppIcon::PiSerif)
                    .size_16()
                    .text_color(accent),
            )
            .child(
                h_flex()
                    .items_stretch()
                    .gap(px(40.))
                    .child(column(
                        "session",
                        "Start a coding session",
                        "Works in a folder on this computer.",
                        session,
                    ))
                    .child(div().flex_none().w(px(1.)).bg(border))
                    .child(column(
                        "chat",
                        "Start a chat",
                        "A conversation; what it makes goes to Files.",
                        chat,
                    )),
            )
            .into_any_element()
    }
}

/// The welcome screen's "New session" menu: recent folders (checked now, not at startup),
/// "Choose a folder…", and SSH hosts. For `project`, the session is in it, and SSH hosts
/// aren't offered (sessions there are in no project).
fn welcome_menu(
    mut menu: component::menu::PopupMenu,
    window_view: WeakEntity<MainWindow>,
    project: Option<String>,
    cx: &mut Context<component::menu::PopupMenu>,
) -> component::menu::PopupMenu {
    let home = cx.global::<AppConfig>().home.clone();
    let recent: Vec<PathBuf> = cx
        .try_global::<crate::config::RecentFolders>()
        .map_or_default(|recent| recent.0.clone())
        .into_iter()
        .filter(|folder| folder.is_dir())
        .take(crate::config::RECENT_FOLDERS)
        .collect();
    menu = menu.min_w(px(300.)).max_w(px(460.));
    if !recent.is_empty() {
        menu = menu.label("Recent folders");
        for folder in recent {
            // Name, then its folder in muted text, cut with an ellipsis: long paths must not
            // stretch the menu.
            let (name, parent) = crate::chat::composer::folder_label(&folder, home.as_deref());
            let view = window_view.clone();
            menu = menu.item(
                component::menu::PopupMenuItem::element(move |_, cx| {
                    let muted = cx.theme().muted_foreground;
                    h_flex()
                        .w_full()
                        .max_w(px(400.))
                        .min_w_0()
                        .gap_2()
                        .child(
                            component::Icon::new(IconName::Folder)
                                .small()
                                .text_color(muted),
                        )
                        .child(
                            div()
                                .flex_none()
                                .max_w(px(180.))
                                .truncate()
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(muted)
                                .child(parent.clone()),
                        )
                })
                .on_click({
                    let project = project.clone();
                    move |_, window, cx| {
                        let folder = folder.clone();
                        let _ = view.update(cx, |this, cx| match &project {
                            Some(id) => this.start_in_project(id.clone(), folder, window, cx),
                            None => this.new_chat_in(folder, window, cx),
                        });
                    }
                }),
            );
        }
        menu = menu.separator();
    }
    let view = window_view.clone();
    menu = menu.item(
        component::menu::PopupMenuItem::new("Choose a folder…")
            .icon(IconName::FolderOpen)
            .on_click({
                let project = project.clone();
                move |_, window, cx| {
                    let _ = view.update(cx, |this, cx| match &project {
                        Some(id) => this.choose_folder_for_project(id.clone(), window, cx),
                        None => this.choose_folder(None, window, cx),
                    });
                }
            }),
    );
    if project.is_some() {
        return menu;
    }
    let hosts: Vec<(HostId, String, crate::hosts::HostStatus)> = {
        let hosts = crate::hosts::hosts(cx);
        let hosts = hosts.read(cx);
        hosts
            .hosts()
            .iter()
            .map(|host| (host.id.clone(), host.label.clone(), hosts.status(&host.id)))
            .collect()
    };
    menu = menu.separator().label("On an SSH host");
    for (id, label, status) in hosts {
        let view = window_view.clone();
        menu = menu.item(
            component::menu::PopupMenuItem::element(move |_, cx| {
                h_flex()
                    .gap_2()
                    .child(crate::remote_ui::status_dot(Some(&status), cx))
                    .child(label.clone())
            })
            .on_click(move |_, window, cx| {
                let id = id.clone();
                let _ = view.update(cx, |this, cx| this.open_connect_flow(id, window, cx));
            }),
        );
    }
    let view = window_view;
    menu.item(
        component::menu::PopupMenuItem::new("Add SSH connection…")
            .icon(IconName::Plus)
            .on_click(move |_, window, cx| {
                let _ = view.update(cx, |this, cx| this.open_add_host(window, cx));
            }),
    )
}

impl Focusable for MainWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// The most files "Share all files" adds at once.
const SHARE_ALL_LIMIT: usize = 2_000;

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _timer = crate::perf::render("window");
        // The window's own buttons (Windows, Linux without server decorations) sit over the
        // right end of the rightmost column's top bar, which keeps room for them.
        let controls = crate::ui::window_controls::inset(window);
        let side_open = self.side_chat().is_some();
        let (chat_inset, side_inset) = match (self.right_open, side_open) {
            (true, _) => (px(0.), px(0.)),
            (false, true) => (px(0.), controls),
            (false, false) => (controls, px(0.)),
        };
        let (background, foreground, font_family) = (
            cx.theme().background,
            cx.theme().foreground,
            cx.theme().font_family.clone(),
        );
        // What the share buttons in this window's answers add files to.
        let share_target = {
            let session = self.chat.read(cx).session().read(cx);
            session
                .project()
                .filter(|_| session.host().is_none() && !self.welcome)
                .map(str::to_owned)
        };
        crate::projects::files::set_share_target(
            window.window_handle().window_id(),
            share_target.as_deref(),
            cx,
        );
        let settings = self.settings.as_ref().map(|(settings, _)| settings.clone());
        let skills = self
            .skills
            .as_ref()
            .filter(|_| self.skills_open && settings.is_none())
            .map(|(skills, _)| skills.clone());
        let new_project = self
            .new_project
            .as_ref()
            .filter(|_| settings.is_none() && skills.is_none())
            .map(|(page, _)| page.clone());
        let page_open = self.page_open();
        let chat_column = v_flex()
            .size_full()
            .min_w_0()
            // Whatever does not fit a narrow column is clipped here, never drawn over the
            // right panel.
            .overflow_hidden()
            .child(self.render_chat_header(chat_inset, cx))
            .when_some(settings, |this, settings| {
                let pi_field = settings.read(cx).pi_field();
                this.child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full()
                                .child(pi_field.cached(full())),
                        )
                        .child(settings.cached(full())),
                )
            })
            .when_some(skills, |this, skills| {
                this.child(div().flex_1().min_h_0().child(skills.cached(full())))
            })
            .when_some(new_project, |this, page| {
                this.child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full()
                                .child(self.pi_field.clone().cached(full())),
                        )
                        .child(page),
                )
            })
            .when(self.welcome && !page_open, |this| {
                this.child(self.render_welcome(cx))
            })
            .when(!page_open && !self.welcome, |this| {
                let terminal = self.terminal.clone().filter(|_| self.terminal_open);
                this.child(
                    v_flex()
                        .id("chat-and-terminal")
                        .flex_1()
                        .min_h_0()
                        .on_drag_move(cx.listener(Self::drag_terminal_edge))
                        .on_drop(cx.listener(|this, _: &TerminalEdge, _, cx| {
                            this.save_terminal_height(cx);
                        }))
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .min_h_0()
                                .child(self.chat.clone().cached(full()))
                                .children(self.render_side_tab(cx)),
                        )
                        .when_some(terminal, |this, terminal| {
                            this.child(
                                v_flex()
                                    .flex_none()
                                    .h(self.terminal_height)
                                    // A height remembered on a bigger screen must not
                                    // squeeze out the chat and its message box.
                                    .max_h(relative(0.75))
                                    .child(render_terminal_edge(cx))
                                    .child(div().flex_1().min_h_0().child(terminal.cached(full()))),
                            )
                        }),
                )
            });

        let side_column = self.render_side_column(side_inset, cx);
        div()
            .key_context(WINDOW_CONTEXT)
            .on_key_down(cx.listener(Self::update_prompt_key))
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::new_chat))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(Self::toggle_right_panel))
            .on_action(cx.listener(Self::open_side_chat))
            .on_action(cx.listener(Self::toggle_terminal))
            .on_action(cx.listener(Self::show_diff))
            .on_action(cx.listener(Self::show_files))
            .on_action(cx.listener(Self::open_file_link))
            .on_action(cx.listener(Self::share_file))
            .on_action(cx.listener(Self::share_all_files))
            .on_action(cx.listener(Self::copy_to_continue))
            .on_action(cx.listener(Self::focus_composer))
            .on_action(cx.listener(Self::interrupt_agent))
            .on_action(cx.listener(Self::find_in_chat))
            .on_action(cx.listener(Self::show_chat_mode))
            .on_action(cx.listener(Self::show_code_mode))
            .on_action(cx.listener(Self::show_projects))
            .on_action(cx.listener(Self::resume_session))
            .on_action(cx.listener(Self::reload_session))
            .on_action(cx.listener(Self::open_login))
            .on_action(cx.listener(Self::open_settings))
            .on_action(cx.listener(Self::open_security_settings))
            .on_action(cx.listener(Self::open_model_limits))
            .on_action(cx.listener(|this, _: &CheckForUpdates, window, cx| {
                this.check_for_updates(true, window, cx);
            }))
            .on_action(|_: &crate::actions::CloseWindow, window, cx| {
                if cfg!(target_os = "macos") {
                    cx.hide();
                } else {
                    window.remove_window();
                }
            })
            .on_action(|_: &crate::actions::Minimize, window, _| window.minimize_window())
            .on_action(|_: &crate::actions::Zoom, window, _| window.zoom_window())
            .size_full()
            .bg(background)
            .text_color(foreground)
            .font_family(font_family)
            .child(
                h_resizable("main-columns")
                    .child(
                        resizable_panel()
                            .visible(self.sidebar_open)
                            .size(px(272.))
                            .size_range(px(200.)..px(440.))
                            .child(self.sidebar.clone().cached(full())),
                    )
                    .child(
                        resizable_panel()
                            // Dragging the right panel wide stops here, so the chat keeps room
                            // for its header buttons and the message box's controls.
                            .size_range(MIN_CHAT_WIDTH..Pixels::MAX)
                            .child(chat_column),
                    )
                    .child(
                        resizable_panel()
                            .visible(side_column.is_some())
                            .size(px(520.))
                            .size_range(MIN_CHAT_WIDTH..Pixels::MAX)
                            .children(side_column),
                    )
                    .child(
                        resizable_panel()
                            .visible(self.right_open)
                            .size(px(460.))
                            .size_range(px(300.)..px(1200.))
                            .child(self.right_panel.clone().cached(full())),
                    ),
            )
            .children(crate::ui::window_controls::render(window, cx))
            .children(self.render_update_scrim(cx))
            .children(self.render_update_card(cx))
            // Above menus and popovers (deferred at low priorities).
            .when_some(self.demo.as_ref(), |this, (cursor, _)| {
                this.child(deferred(cursor.clone()).with_priority(1000))
            })
    }
}

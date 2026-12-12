//! The composer: multi-line input plus the bottom toolbar (attachments, working
//! folder, model, thinking level, context-window wheel, send/stop).
//!
//! Key behaviour mirrors pi's terminal: Enter submits (steers while the agent
//! works), Shift+Enter inserts a newline, Alt+Enter queues a follow-up, Esc
//! interrupts, Alt+Up restores queued messages, Shift+Tab cycles thinking.

use pi_sessions::Mode;
use remote::HostId;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use deepsearch::effort::Effort;
use documents::attached;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{
    Escape, IndentInline, InputEvent, MoveDown, MoveUp, Textarea, TextareaState,
};
use gpui_kit::component::list::{List, ListState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::progress::ProgressCircle;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::speech::{SpeechEvent, SpeechState, SpeechStatus, SpeechWaveform};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, IndexPath, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_rpc::protocol::ImageContent;
use pi_sessions::prompt;

use self::attachment_card::{Card, Preview};
use self::commands::{CommandOutcome, Suggestion, SuggestionList};
use self::file_picker::{FilePicker, Pick};
use self::mention::History;
use crate::app::config::{AppConfig, RecentFolders};
use crate::chat::composer::document::{AttachedDocument, Reading, Room};
use crate::chat::conversation::images;
use crate::chat::viewers::pdf as pdf_viewer;
use crate::chat::viewers::text as text_viewer;
use crate::pi::session::{Lifecycle, PiSession, WebMode};
use gpui_kit::component::WindowExt as _;
use widgets::theme::palette;
use widgets::{AppIcon, FadingText, QuietButton as _, lit_item, spinner};

mod attachments;
mod dictation;
mod suggestions;
mod toolbar;

actions!(
    composer,
    [SendFollowUp, Interrupt, Dequeue, CycleThinking, Complete]
);

const COMPOSER_CONTEXT: &str = "Composer";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("alt-enter", SendFollowUp, Some(COMPOSER_CONTEXT)),
        KeyBinding::new("escape", Interrupt, Some(COMPOSER_CONTEXT)),
        KeyBinding::new("alt-up", Dequeue, Some(COMPOSER_CONTEXT)),
        KeyBinding::new("shift-tab", CycleThinking, Some(COMPOSER_CONTEXT)),
        KeyBinding::new("tab", Complete, Some(COMPOSER_CONTEXT)),
    ]);
}

#[derive(Debug, Clone)]
pub enum ComposerEvent {
    ChangeFolder(PathBuf),
    /// Run Code sessions on this computer (`None`) or a saved SSH host.
    ChooseHost(Option<HostId>),
    /// Open the "Add SSH connection" dialog.
    AddHost,
    /// Pick another folder on this session's SSH host.
    BrowseRemote(HostId),
    /// Open "Manage SSH connections".
    ManageHosts,
    /// Open the Models dialog.
    Models,
}

/// A file attached to the next prompt.
struct Attachment {
    /// Its place among the attachments and those still being read.
    order: u64,
    path: PathBuf,
    name: SharedString,
    preview: Preview,
    /// Images are sent as image content; other files as `@path` references,
    /// which is how pi's terminal refers to files.
    image: Option<ImageContent>,
    /// In chat mode the model has no `read` tool, so the text of files and documents goes along
    /// with the prompt.
    inline: Option<InlineText>,
    /// What the app knows a file whose text goes along by ([`documents::attached`]).
    id: Option<String>,
}

/// An attachment's contents for chat mode, or why it could not be included.
enum InlineText {
    Document(AttachedDocument),
    /// The block of a message that came back, as it was sent.
    Sent(String),
    Skipped(String),
}

impl InlineText {
    fn skipped(reason: &str) -> Self {
        Self::Skipped(reason.to_owned())
    }
}

/// A local file being read to attach, which the composer may be emptied before.
struct Loading {
    order: u64,
    path: PathBuf,
    preview: Preview,
    /// Dropping it stops the reading of a document, which can take a while.
    _document: Option<Reading>,
}

/// What is typed and attached in a composer but not sent.
pub struct Draft {
    text: String,
    attachments: Vec<Attachment>,
    /// Files whose attachments were still being read.
    unread: Vec<PathBuf>,
    /// The SSH host of the session it was written in.
    host: Option<HostId>,
}

impl Draft {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.attachments.is_empty() && self.unread.is_empty()
    }

    /// Adds a later draft of the same session after this one.
    pub fn append(&mut self, later: Self) {
        self.text = merge_restored(&self.text, &later.text, false);
        self.attachments.extend(later.attachments);
        self.unread.extend(later.unread);
    }

    #[cfg(test)]
    pub fn for_tests(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            attachments: Vec::new(),
            unread: Vec::new(),
            host: None,
        }
    }

    #[cfg(test)]
    pub fn text(&self) -> &str {
        &self.text
    }
}

pub struct Composer {
    session: Entity<PiSession>,
    /// The model whose connection light was last asked for, and when (see `model_lights`).
    light_checked: Option<(Option<String>, Instant)>,
    input: Entity<TextareaState>,
    attachments: Vec<Attachment>,
    /// Attachments still being read.
    loading: Vec<Loading>,
    next_attachment: u64,
    /// Repaints the spinners while something is being read.
    spinning: Option<Task<()>>,
    /// The attach popover's file list (searchable, indexed in the background).
    picker: Entity<ListState<FilePicker>>,
    picker_open: bool,
    /// The context breakdown popover is open.
    context_open: bool,
    /// Inline `@file` completion for the mention being typed.
    mention: Option<Mention>,
    /// The `/` list: its highlighted row, and whether Esc closed it.
    suggestions: SuggestionList,
    suggestions_scroll: ScrollHandle,
    /// ↑ / ↓ through earlier prompts.
    history: History,
    /// Dictation: microphone, local recognizer and the live transcript.
    speech: Entity<SpeechState>,
    /// While dictating: the draft as it was when dictation began, and the transcript so far.
    dictation: Option<Dictation>,
    /// Focus for the dictation view (it replaces the input while dictating).
    dictation_focus: FocusHandle,
    /// The dictation shortcut between its press and release (hold to talk, tap to toggle).
    push_to_talk: crate::stt::shortcut::PushToTalk,
    /// Deep search's effort, as the index of an [`Effort`].
    effort: Entity<SliderState>,
    /// The effort is being changed: what the session says is older.
    effort_moving: bool,
    _subscriptions: Vec<Subscription>,
}

/// A dictation in progress.
struct Dictation {
    draft: String,
    transcript: SharedString,
}

/// The `@` mention at the cursor and the files that match it.
struct Mention {
    /// Byte offset of the `@` in the input.
    start: usize,
    matches: Vec<String>,
    selected: usize,
}

/// Files offered for an `@` mention at once.
const MENTION_RESULTS: usize = 8;
/// The distance between two stops of the effort slider.
const EFFORT_STOP: f32 = 28.;
/// The `/` list's height: about 8 rows, then it scrolls.
const SUGGESTIONS_HEIGHT: Rems = rems(16.5);

impl EventEmitter<ComposerEvent> for Composer {}

impl Composer {
    pub fn new(session: Entity<PiSession>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = match session.read(cx).mode() {
            Mode::Chat => "Message pi…  (/ for commands)",
            Mode::Code => "Message pi…  (/ for commands, ! to run a shell command)",
        };
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 12)
                .submit_on_enter(true)
                .placeholder(placeholder)
        });
        let speech = cx.new(|cx| {
            let state = SpeechState::new(cx)
                .recognizer(crate::stt::engine::LocalRecognizer {
                    config: Box::new(crate::stt::session_config),
                })
                // Only the local model: the system recognizers may send audio to a service.
                .system_fallback(false)
                .stop_timeout(Duration::from_secs(15));
            match crate::stt::engine::WavInput::from_env() {
                Some(input) => state.input(input),
                None => state,
            }
        });
        let mut subscriptions =
            vec![
                cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                    match event {
                        InputEvent::PressEnter { shift: false, .. } => {
                            if this.mention.is_some() {
                                this.accept_mention(window, cx);
                            } else if !this.enter_suggestion(window, cx) {
                                this.submit(false, window, cx);
                            }
                        }
                        InputEvent::Change => this.on_input_changed(cx),
                        _ => {}
                    }
                }),
                cx.observe(&session, |_, _, cx| cx.notify()),
                // Repaint the device button's status dot.
                cx.observe(&crate::hosts::hosts(cx), |_, _, cx| cx.notify()),
            ];
        // Repaint the sandbox badge.
        let security = crate::pi::security::security(cx);
        subscriptions.push(cx.observe(&security, |_, _, cx| cx.notify()));
        subscriptions.push(cx.subscribe_in(
            &speech,
            window,
            |this, _, event: &SpeechEvent, window, cx| this.on_speech(event, window, cx),
        ));
        subscriptions.push(cx.observe(&speech, |_, _, cx| cx.notify()));
        subscriptions.push(cx.observe(&crate::stt::models::models(cx), |_, _, cx| cx.notify()));
        let effort = effort_value(session.read(cx).web_effort());
        let effort = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(effort_value(Effort::Max))
                .step(1.)
                .default_value(effort)
        });
        subscriptions.push(cx.subscribe(&effort, Self::on_effort));
        subscriptions.push(
            cx.observe_in(&session, window, |this, session, window, cx| {
                let effort = session.read(cx).web_effort();
                let value = effort_value(effort);
                if !this.effort_moving && effort_at(this.effort.read(cx).value().end()) != effort {
                    this.effort
                        .update(cx, |effort, cx| effort.set_value(value, window, cx));
                }
            }),
        );
        let weak = cx.weak_entity();
        let root = session.read(cx).cwd().to_path_buf();
        let location = match session.read(cx).host().cloned() {
            Some(host) => crate::hosts::hosts(cx).update(cx, |hosts, _| hosts.location(&host)),
            None => workspace::Location::Local,
        };
        let picker = cx.new(|cx| {
            let delegate = FilePicker::new(root, location, move |pick, window, cx| {
                let _ = weak.update(cx, |this, cx| this.on_pick(pick, window, cx));
            });
            ListState::new(delegate, window, cx).searchable(true)
        });
        // Index the folder in the background (never for the welcome screen's placeholder).
        if session.read(cx).has_folder_tools() && !session.read(cx).is_idle() {
            file_picker::refresh_index(&picker, cx);
        }
        Self {
            session,
            light_checked: None,
            input,
            attachments: Vec::new(),
            loading: Vec::new(),
            next_attachment: 0,
            spinning: None,
            picker,
            picker_open: false,
            context_open: false,
            mention: None,
            suggestions: SuggestionList::default(),
            suggestions_scroll: ScrollHandle::new(),
            history: History::default(),
            speech,
            dictation: None,
            dictation_focus: cx.focus_handle(),
            push_to_talk: crate::stt::shortcut::PushToTalk::default(),
            effort,
            effort_moving: false,
            _subscriptions: subscriptions,
        }
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }

    /// Sends `text` as if typed and sent with Enter (`PISTACHIO_OPEN=send:<text>`, for
    /// scripted end-to-end checks).
    pub fn send_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.set_text(text, window, cx);
        if self.loading.is_empty() {
            self.submit(false, window, cx);
            return;
        }
        // Once what is attached is read.
        cx.spawn_in(window, async move |this, cx| {
            let wait = Duration::from_millis(100);
            while let Ok(true) = this.read_with(cx, |this, _| !this.loading.is_empty()) {
                cx.background_executor().timer(wait).await;
            }
            let _ = this.update_in(cx, |this, window, cx| this.submit(false, window, cx));
        })
        .detach();
    }

    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
        let focus = self.focus_handle(cx);
        focus.focus(window, cx);
    }

    /// Puts messages given back by the session into the composer: before the current draft
    /// (or instead of it with `replace`), with their files and images as attachments.
    pub fn restore(
        &mut self,
        text: &str,
        images: Vec<ImageContent>,
        replace: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let draft = self.input.read(cx).value().to_string();
        let prompt = prompt::split(text);
        let merged = merge_restored(prompt.text, &draft, replace);
        self.input
            .update(cx, |input, cx| input.set_value(merged, window, cx));
        if replace {
            self.attachments.clear();
        }
        let dir = cx.global::<AppConfig>().documents_dir.clone();
        for (file, block) in prompt.files {
            let preview = match &file.id {
                Some(id) => remembered_preview(&dir, id),
                None => Preview::None,
            };
            self.attach(Attachment {
                order: 0,
                path: PathBuf::new(),
                name: file.name.into(),
                preview,
                image: None,
                inline: Some(InlineText::Sent(block.to_owned())),
                id: file.id,
            });
        }
        for (index, image) in images.into_iter().enumerate() {
            self.attach(Attachment {
                order: 0,
                path: PathBuf::new(),
                name: format!("Image {}", index + 1).into(),
                preview: images::from_base64(&image.data, &image.mime_type)
                    .map_or(Preview::None, Preview::Image),
                image: Some(image),
                inline: None,
                id: None,
            });
        }
        let focus = self.focus_handle(cx);
        focus.focus(window, cx);
        cx.notify();
    }

    /// Whether anything is typed or attached but not sent.
    pub fn has_draft(&self, cx: &App) -> bool {
        !self.input.read(cx).value().trim().is_empty()
            || !self.attachments.is_empty()
            || !self.loading.is_empty()
            || self
                .dictation
                .as_ref()
                .is_some_and(|dictation| !dictation.transcript.trim().is_empty())
    }

    #[cfg(test)]
    pub fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// Takes what is typed and attached but not sent, leaving the composer empty: its chat is
    /// let go, or the draft moves to another one. A dictation ends, and what it heard so far
    /// is part of the draft.
    pub fn take_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Draft {
        let mut text = self.input.read(cx).value().to_string();
        if let Some(dictation) = self.dictation.take() {
            text = append_dictation(&text, &dictation.transcript);
        }
        self.speech.update(cx, |speech, cx| speech.cancel(cx));
        let draft = Draft {
            text,
            attachments: std::mem::take(&mut self.attachments),
            unread: std::mem::take(&mut self.loading)
                .into_iter()
                .map(|loading| loading.path)
                .collect(),
            host: self.session.read(cx).host().cloned(),
        };
        self.clear(window, cx);
        draft
    }

    /// Puts a draft taken from another composer into this one, before anything typed here.
    /// Attached files are read or referenced the way this session needs them; files on the
    /// draft's SSH host cannot come along to another machine.
    pub fn set_draft(&mut self, draft: Draft, window: &mut Window, cx: &mut Context<Self>) {
        if draft.is_empty() {
            return;
        }
        let typed = self.input.read(cx).value().to_string();
        let text = if typed.trim().is_empty() {
            draft.text
        } else {
            merge_restored(&draft.text, &typed, false)
        };
        self.input.update(cx, |input, cx| {
            let end = text.len();
            input.set_value(text, window, cx);
            input.set_selected_range(end..end, cx);
        });
        let (inline, moved) = {
            let session = self.session.read(cx);
            (
                !session.is_local_code(),
                draft.host.as_ref() != session.host(),
            )
        };
        let mut local = draft.unread;
        let mut left_behind = Vec::new();
        for attachment in draft.attachments {
            let on_host = draft.host.is_some() && attachment.inline.is_none();
            let sent = matches!(attachment.inline, Some(InlineText::Sent(_)));
            if attachment.image.is_some() || sent {
                self.attach(attachment);
            } else if on_host && moved {
                left_behind.push(attachment.name);
            } else if on_host || attachment.inline.is_some() == inline {
                self.attach(attachment);
            } else {
                local.push(attachment.path);
            }
        }
        if !local.is_empty() {
            self.attach_paths(local, cx);
        }
        if !left_behind.is_empty() {
            window.push_notification(
                format!(
                    "Not attached here, because they are on the SSH host: {}",
                    left_behind.join(", ")
                ),
                cx,
            );
        }
        cx.notify();
    }

    /// Inserts `text` at the cursor (e.g. an `@path` mention from the Files tab) and focuses
    /// the input.
    pub fn insert_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.insert(text.to_owned(), window, cx));
        let focus = self.focus_handle(cx);
        focus.focus(window, cx);
    }

    fn submit(&mut self, follow_up: bool, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().trim().to_owned();
        if text.is_empty() && self.attachments.is_empty() {
            return;
        }

        if self.attachments.is_empty() {
            match commands::handle(&text, &self.session, window, cx) {
                CommandOutcome::Handled => {
                    self.clear(window, cx);
                    return;
                }
                CommandOutcome::Keep => return,
                CommandOutcome::NotACommand => {}
            }
        }

        // Still being read: the message waits here for it.
        if let Some(loading) = self.loading.first() {
            let name = attachment_name(&loading.path);
            window.push_notification(
                format!("Not sent yet: {name} is still being read. Wait for it, or remove it."),
                cx,
            );
            return;
        }

        // pi has stopped: keep the message (and attachments) here instead of queueing it
        // where it would never be sent.
        if let Lifecycle::Exited { .. } = self.session.read(cx).lifecycle() {
            window.push_notification(
                "pi is not running, so the message was kept. Reconnect or start a new session.",
                cx,
            );
            return;
        }

        let cwd = self.session.read(cx).cwd().to_owned();
        let mut blocks = Vec::new();
        let mut references = Vec::new();
        let mut images = Vec::new();
        let mut room = self.room(cx);
        for attachment in self.attachments.drain(..) {
            let block = |contents: &str| {
                prompt::block(&attachment.name, attachment.id.as_deref(), contents)
            };
            match (attachment.image, attachment.inline) {
                (Some(image), _) => images.push(image),
                (None, Some(InlineText::Document(document))) => {
                    let contents = document.contents(&text, &room);
                    room.take(contents.len());
                    blocks.push(block(&contents));
                }
                (None, Some(InlineText::Sent(sent))) => blocks.push(sent),
                (None, Some(InlineText::Skipped(reason))) => {
                    references.push(format!(
                        "(Attachment `{}` was not included: {reason}.)",
                        attachment.name
                    ));
                }
                (None, None) => {
                    let path = attachment
                        .path
                        .strip_prefix(&cwd)
                        .unwrap_or(&attachment.path);
                    references.push(mention::file_reference(&path.display().to_string()));
                }
            }
        }
        let message = if references.is_empty() {
            text
        } else {
            // What is said of files (chat mode) gets paragraphs; `@path`s share a line.
            let separator = if self.session.read(cx).is_local_code() {
                " "
            } else {
                "\n\n"
            };
            format!("{}\n\n{text}", references.join(separator))
                .trim()
                .to_owned()
        };

        let message = prompt::join(blocks.iter().map(String::as_str), &message);

        self.session.update(cx, |session, cx| {
            session.submit(message, images, follow_up, cx);
        });
        self.clear(window, cx);
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.attachments.clear();
        self.history.reset();
        self.mention = None;
        self.suggestions = SuggestionList::default();
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }

    fn send_follow_up(&mut self, _: &SendFollowUp, window: &mut Window, cx: &mut Context<Self>) {
        self.submit(true, window, cx);
    }

    fn interrupt(&mut self, _: &Interrupt, _: &mut Window, cx: &mut Context<Self>) {
        if self.mention.take().is_some() {
            cx.notify();
            return;
        }
        // Also while a prompt is on its way or waits to be sent, not only during a run.
        if self.session.read(cx).is_busy() {
            self.session.update(cx, |session, cx| session.interrupt(cx));
        } else {
            cx.propagate();
        }
    }

    fn dequeue(&mut self, _: &Dequeue, _: &mut Window, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| session.dequeue(cx));
    }

    fn cycle_thinking(&mut self, _: &CycleThinking, _: &mut Window, cx: &mut Context<Self>) {
        self.session
            .update(cx, |session, cx| session.cycle_thinking_level(cx));
    }

    pub fn open_context_breakdown(&mut self, cx: &mut Context<Self>) {
        self.context_open = true;
        cx.notify();
    }

    pub fn close_context_breakdown(&mut self, cx: &mut Context<Self>) {
        self.context_open = false;
        cx.notify();
    }

    /// The attach picker, whose index lists the folder's files.
    pub(crate) fn file_picker(&self) -> Entity<ListState<FilePicker>> {
        self.picker.clone()
    }

    /// Lists the folder's files again (e.g. after a turn that may have made some).
    pub fn refresh_file_index(&mut self, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        if session.has_folder_tools() && !session.is_idle() {
            file_picker::refresh_index(&self.picker, cx);
        }
    }

    fn render_status(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        // Deep search's status drives its toolbar button and the "Working…" line instead.
        let statuses = self
            .session
            .read(cx)
            .extension_status()
            .iter()
            .filter(|(key, _)| {
                ![
                    deepsearch::STATUS_KEY,
                    deepsearch::EFFORT_KEY,
                    deepsearch::PROGRESS_KEY,
                ]
                .contains(&key.as_str())
            })
            .map(|(_, text)| text.clone())
            .collect::<Vec<_>>();
        if statuses.is_empty() {
            return None;
        }
        let text = statuses.join("  ·  ");
        Some(
            div()
                .px_3()
                .pb_1()
                .truncate()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(text),
        )
    }

    fn render_queue(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let session = self.session.read(cx);
        let queue = session.transcript().queue();
        let widgets = session.widgets();
        let pending: Vec<(String, usize)> = session
            .pending_prompts()
            .map(|(text, images, _)| (text.to_owned(), images))
            .collect();
        if queue.is_empty() && widgets.is_empty() && pending.is_empty() {
            return None;
        }
        let muted = cx.theme().muted_foreground;
        // Typed but not handed to pi yet (it is starting, or busy with the last one); a local
        // model can take a while to load, so that is said.
        let waiting: SharedString = if session.starts_local_model() {
            format!(
                "↳ Starting {} on this computer:",
                session
                    .model()
                    .map_or("the model", pi_rpc::protocol::Model::display_name)
            )
            .into()
        } else {
            "↳ Waiting to send:".into()
        };
        let pending_lines = pending
            .into_iter()
            .enumerate()
            .map(|(index, (text, images))| {
                let text = waiting_line(&text, images);
                h_flex()
                    .gap_2()
                    .text_xs()
                    .child(div().flex_none().text_color(muted).child(waiting.clone()))
                    .child(div().flex_1().min_w_0().truncate().child(text))
                    .child(
                        Button::new(("cancel-pending", index))
                            .icon(IconName::Close)
                            .xsmall()
                            .ghost()
                            .tooltip("Cancel (back to the message box)")
                            .accessibility_label("Cancel waiting message")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.session
                                    .update(cx, |session, cx| session.cancel_pending(index, cx));
                            })),
                    )
            });
        let lines = queue
            .steering
            .iter()
            .map(|text| ("Steering", text.clone()))
            .chain(
                queue
                    .follow_up
                    .iter()
                    .map(|text| ("Follow-up", text.clone())),
            )
            .map(move |(kind, text)| {
                h_flex()
                    .gap_2()
                    .text_xs()
                    .child(div().text_color(muted).child(format!("↳ {kind}:")))
                    .child(div().truncate().child(waiting_line(&text, 0)))
            });
        let widget_lines = widgets
            .values()
            .flatten()
            .cloned()
            .map(move |line| div().text_xs().text_color(muted).child(line));
        Some(
            v_flex()
                .px_3()
                .pt_2()
                .gap_0p5()
                .children(widget_lines)
                .children(pending_lines)
                .children(lines)
                .when(!queue.is_empty(), |this| {
                    this.child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child("alt+↑ to edit queued messages"),
                    )
                }),
        )
    }
}

impl Render for Composer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _timer = crate::app::perf::render("composer");
        self.check_model_light(cx);
        let colors = palette(cx);
        let queue = self.render_queue(cx);
        let suggestions = self.render_suggestions(cx);
        let mention = self.render_mention(cx);
        let status = self.render_status(cx);
        let has_attachments = !self.attachments.is_empty() || self.is_reading();
        v_flex()
            .key_context(COMPOSER_CONTEXT)
            .on_action(cx.listener(Self::send_follow_up))
            .on_action(cx.listener(Self::interrupt))
            .on_action(cx.listener(Self::dequeue))
            .on_action(cx.listener(Self::cycle_thinking))
            .on_action(cx.listener(Self::complete))
            .capture_key_down(cx.listener(Self::on_dictation_key_down))
            .on_key_up(cx.listener(|this, event: &KeyUpEvent, _, cx| {
                if event.keystroke.key == "space" {
                    this.on_dictation_release(cx);
                }
            }))
            .on_modifiers_changed(cx.listener(|this, event: &ModifiersChangedEvent, _, cx| {
                if !dictation_modifiers_held(event.modifiers) {
                    this.on_dictation_release(cx);
                }
            }))
            .capture_action(cx.listener(Self::on_move_up))
            .capture_action(cx.listener(Self::on_move_down))
            // The input binds Tab and Esc itself; with the `@` or `/` list open they act on it.
            .capture_action(cx.listener(|this, _: &IndentInline, window, cx| {
                if this.complete_selected(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &Escape, _, cx| {
                if this.mention.take().is_some() {
                    cx.notify();
                    cx.stop_propagation();
                } else if this.close_suggestions(cx) {
                    cx.stop_propagation();
                }
            }))
            // Esc with the focus on one of the composer's buttons.
            .capture_action(cx.listener(|this, _: &Interrupt, _, cx| {
                if this.close_suggestions(cx) {
                    cx.stop_propagation();
                }
            }))
            // The input binds Esc to its own `Escape` action, so the `escape` → `Interrupt`
            // binding never matches while typing. What the input lets bubble up (it had no
            // selection or completion to dismiss) interrupts the agent.
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                this.interrupt(&Interrupt, window, cx);
            }))
            .w_full()
            .rounded_xl()
            .border_1()
            .border_color(cx.theme().input)
            .bg(colors.surface)
            .shadow_sm()
            .children(suggestions)
            .children(mention)
            .children(queue)
            .when(has_attachments, |this| {
                this.child(self.render_attachments(cx))
            })
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.attach_paths(paths.paths().to_vec(), cx);
            }))
            .child(
                div()
                    .relative()
                    .px_3()
                    .pt_3()
                    .pb_1()
                    .child(
                        h_flex()
                            .w_full()
                            .items_start()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(match self.dictation.as_ref() {
                                        Some(dictation) => self.render_dictation(dictation, cx),
                                        None => {
                                            let weak = cx.weak_entity();
                                            Textarea::new(&self.input)
                                                .aria_label("Message")
                                                .appearance(false)
                                                .on_paste(move |item, _, cx| {
                                                    weak.update(cx, |this, cx| this.paste(item, cx))
                                                        .unwrap_or(false)
                                                })
                                                .into_any_element()
                                        }
                                    }),
                            )
                            .child(self.render_mic(cx)),
                    )
                    .children(widgets::marks::probe("composer-input")),
            )
            .child(self.render_toolbar(cx))
            .children(status)
    }
}

/// The parsed dictation shortcut.
fn dictation_shortcut() -> &'static Keystroke {
    static SHORTCUT: std::sync::OnceLock<Keystroke> = std::sync::OnceLock::new();
    SHORTCUT.get_or_init(|| {
        Keystroke::parse(crate::stt::shortcut::KEYS).expect("the dictation shortcut parses")
    })
}

/// `keystroke` is the dictation shortcut (exactly its modifiers, so ⌘⌥⇧Space is not).
fn is_dictation_shortcut(keystroke: &Keystroke) -> bool {
    let shortcut = dictation_shortcut();
    keystroke.key == shortcut.key && keystroke.modifiers == shortcut.modifiers
}

/// All of the shortcut's modifiers are still down.
fn dictation_modifiers_held(modifiers: Modifiers) -> bool {
    let wanted = dictation_shortcut().modifiers;
    (!wanted.platform || modifiers.platform)
        && (!wanted.control || modifiers.control)
        && (!wanted.shift || modifiers.shift)
        && (!wanted.alt || modifiers.alt)
}

/// The composer text after dictating `spoken` into a composer holding `draft`.
fn append_dictation(draft: &str, spoken: &str) -> String {
    let spoken = spoken.trim();
    if spoken.is_empty() {
        draft.to_owned()
    } else if draft.is_empty() || draft.ends_with(char::is_whitespace) {
        format!("{draft}{spoken}")
    } else {
        format!("{draft} {spoken}")
    }
}

/// The composer text after restoring `restored` into a composer holding `draft`.
/// A message that waits to be sent, in one line.
fn waiting_line(text: &str, images: usize) -> String {
    let prompt = prompt::split(text);
    let files = prompt.files.len();
    let with: Vec<_> = [(files, "file(s)"), (images, "image(s)")]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, what)| format!("{n} {what}"))
        .collect();
    match (prompt.text, with.join(", ")) {
        (text, with) if with.is_empty() => text.to_owned(),
        ("", with) => format!("[{with}]"),
        (text, with) => format!("{text} [+{with}]"),
    }
}

fn merge_restored(restored: &str, draft: &str, replace: bool) -> String {
    let (restored, draft) = (restored.trim_end(), draft.trim());
    if replace || draft.is_empty() {
        restored.to_owned()
    } else if restored.is_empty() {
        draft.to_owned()
    } else {
        format!("{restored}\n\n{draft}")
    }
}

impl Loading {
    fn card(&self) -> Card {
        let name = attachment_name(&self.path);
        Card {
            id: ElementId::NamedInteger("attachment".into(), self.order),
            extension: marker(&name, None),
            name,
            preview: self.preview.clone(),
            status: "Reading…".into(),
            why: None,
            left_out: false,
            reading: true,
            can_show: is_pdf(&self.path),
        }
    }
}

impl Attachment {
    /// Its card, after others took their part of `room`.
    fn card(&self, room: &mut Room) -> Card {
        let (remark, why) = self.remark(room);
        if let Some(InlineText::Document(document)) = &self.inline {
            room.take(document.text().len());
        }
        Card {
            id: ElementId::NamedInteger("attachment".into(), self.order),
            name: self.name.clone(),
            extension: marker(&self.name, self.image.as_ref()),
            preview: self.preview.clone(),
            status: remark.unwrap_or_else(|| self.kind()).into(),
            why,
            left_out: matches!(self.inline, Some(InlineText::Skipped(_))),
            reading: false,
            can_show: self.image.is_some()
                || self.is_plain()
                || is_pdf(Path::new(self.name.as_ref())),
        }
    }

    /// Whether it is plain text.
    fn is_plain(&self) -> bool {
        let read = matches!(self.inline, Some(InlineText::Document(_)));
        documents::Kind::of(Path::new(self.name.as_ref())).is_none()
            && self.image.is_none()
            && (read || matches!(self.preview, Preview::Text(_)))
    }

    fn kind(&self) -> &'static str {
        if self.image.is_some() {
            "Image"
        } else if let Some(kind) = documents::Kind::of(Path::new(self.name.as_ref())) {
            kind.label()
        } else if self.is_plain() {
            "Text"
        } else {
            "File"
        }
    }

    /// What its card says besides the name and the kind of file, and why.
    fn remark(&self, room: &Room) -> (Option<&'static str>, Option<SharedString>) {
        match &self.inline {
            Some(InlineText::Skipped(reason)) => (
                Some("Not included"),
                Some(format!("It is not included: {reason}.").into()),
            ),
            Some(InlineText::Document(document)) if document.is_cut(room) => (
                Some("Shortened"),
                Some(shortened(document.text().len()).into()),
            ),
            Some(InlineText::Document(document)) => match document.note() {
                Some(note) => (Some("Built-in reader"), Some(note.to_owned().into())),
                None => (None, None),
            },
            _ => (None, None),
        }
    }
}

/// The extension a card shows: pictures have that of their format, as once they are sent.
fn marker(name: &str, image: Option<&ImageContent>) -> Option<SharedString> {
    image
        .and_then(|image| transcript::image_extension(&image.mime_type))
        .map(SharedString::from)
        .or_else(|| prompt::extension(name).map(Into::into))
}

/// The small picture of the file that is remembered as `id`.
fn remembered_preview(dir: &Path, id: &str) -> Preview {
    match attached::picture(dir, id) {
        Some(page) => Preview::Page(page),
        None => attached::original(dir, id)
            .as_deref()
            .map_or(Preview::None, text_preview),
    }
}

fn shortened(bytes: usize) -> String {
    let size = if bytes < 1024 * 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        #[allow(clippy::cast_precision_loss)] // a size to show
        let mb = bytes as f64 / (1024. * 1024.);
        format!("{mb:.1} MB")
    };
    format!(
        "It is {size} of text, so the model gets its start and the parts that match your message. \
         Settings → Document parsing says how much goes whole."
    )
}

fn is_pdf(path: &Path) -> bool {
    documents::Kind::of(path) == Some(documents::Kind::Pdf)
}

fn text_preview(path: &Path) -> Preview {
    // Some PDFs start like a text.
    if documents::Kind::of(path).is_some() {
        return Preview::None;
    }
    attached::first_lines(path).map_or(Preview::None, |lines| Preview::Text(lines.into()))
}

fn attachment_name(path: &Path) -> SharedString {
    path.file_name()
        .map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
        .into()
}

fn load_attachment(path: PathBuf, inline: bool, dir: &Path, svg: &SvgRenderer) -> Attachment {
    let name = attachment_name(&path);
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map_or_default(str::to_ascii_lowercase);
    let as_it_is = match extension.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    };
    let image = match as_it_is {
        Some(mime) => std::fs::read(&path).ok().map(|bytes| (bytes, mime)),
        // In Code sessions the source of a drawing is what matters.
        None if extension == "svg" && !inline => None,
        None => convert::to_png(&path, &extension, svg).map(|png| (png, "image/png")),
    };
    let image = image.map(|(bytes, mime)| {
        ImageContent::new(
            base64::engine::general_purpose::STANDARD.encode(bytes),
            mime,
        )
    });
    let preview = match &image {
        Some(image) => {
            images::from_base64(&image.data, &image.mime_type).map_or(Preview::None, Preview::Image)
        }
        None => text_preview(&path),
    };
    let inline = (inline && image.is_none()).then(|| match AttachedDocument::read_plain(&path) {
        Ok(text) => InlineText::Document(text),
        Err(reason) => InlineText::skipped(reason),
    });
    let id = match &inline {
        Some(InlineText::Document(_)) => attached::remember(dir, &path),
        _ => None,
    };
    Attachment {
        order: 0,
        path,
        name,
        preview,
        image,
        inline,
        id,
    }
}

/// Builds the folder menu: recent working folders (instant, no disk access) and a fallback to
/// the system folder dialog, which macOS takes a noticeable moment to open.
/// The model menu scrolls when it has more models than this.
const LONG_MODEL_MENU: usize = 15;

const FOLDER_MENU_WIDTH: f32 = 440.;

/// The device menu: this computer, saved SSH hosts (with status dots) and "Add SSH connection…".
fn device_menu(
    composer: WeakEntity<Composer>,
    current: Option<HostId>,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    move |mut menu, _, cx| {
        let hosts = crate::hosts::hosts(cx);
        let entries: Vec<(
            Option<HostId>,
            String,
            Option<crate::hosts::HostStatus>,
            String,
        )> = std::iter::once((None, "This computer".to_owned(), None, String::new()))
            .chain(hosts.read(cx).hosts().iter().map(|host| {
                let status = hosts.read(cx).status(&host.id);
                (
                    Some(host.id.clone()),
                    host.label.clone(),
                    Some(status),
                    host.target.display(),
                )
            }))
            .collect();
        menu = menu
            .min_w(px(240.))
            .max_w(px(FOLDER_MENU_WIDTH))
            .label("Run on");
        for (id, label, status, detail) in entries {
            let checked = id == current;
            let composer = composer.clone();
            menu = menu.item(
                PopupMenuItem::element(move |_, cx| {
                    let muted = cx.theme().muted_foreground;
                    h_flex()
                        .min_w_0()
                        .max_w(px(FOLDER_MENU_WIDTH - 64.))
                        .gap_2()
                        .child(crate::hosts::ui::status_dot(status.as_ref(), cx))
                        .child(
                            div()
                                .flex_none()
                                .max_w(px(180.))
                                .truncate()
                                .child(label.clone()),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(muted)
                                .child(detail.clone()),
                        )
                })
                .checked(checked)
                .on_click(move |_, _, cx| {
                    let id = id.clone();
                    let _ = composer.update(cx, |_, cx| cx.emit(ComposerEvent::ChooseHost(id)));
                }),
            );
        }
        let (add, manage) = (composer.clone(), composer.clone());
        menu.separator()
            .item(
                PopupMenuItem::new("Add SSH connection…")
                    .icon(IconName::Plus)
                    .on_click(move |_, _, cx| {
                        let _ = add.update(cx, |_, cx| cx.emit(ComposerEvent::AddHost));
                    }),
            )
            .item(
                PopupMenuItem::new("Manage SSH connections…")
                    .icon(IconName::Settings)
                    .on_click(move |_, _, cx| {
                        let _ = manage.update(cx, |_, cx| cx.emit(ComposerEvent::ManageHosts));
                    }),
            )
    }
}

/// `(folder name, shortened parent)` for a menu row; the home folder is just `~`.
pub(crate) fn folder_label(folder: &Path, home: Option<&Path>) -> (SharedString, SharedString) {
    let short = widgets::short_path(folder, home);
    match (folder.file_name(), folder.parent()) {
        _ if short == "~" => ("~".into(), SharedString::default()),
        (Some(name), Some(parent)) => (
            name.to_string_lossy().into_owned().into(),
            widgets::short_path(parent, home).into(),
        ),
        _ => (short.into(), SharedString::default()),
    }
}

/// Element id for a dropdown whose items depend on `key`. gpui-kit keeps a built menu per
/// trigger id and only rebuilds it after certain dismissals, so a stale menu could be shown
/// (e.g. the previous model's thinking levels); a content-derived id always gets a fresh one.
/// The effort slider's track: a line with a dot per level, filled up to `effort`.
fn effort_stops(effort: Effort, cx: &App) -> Div {
    const DOT: f32 = 8.;
    const LINE: f32 = 3.;
    let colors = palette(cx);
    let rest = cx.theme().muted_foreground.opacity(0.45);
    let line =
        |width: f32, color: Hsla| div().absolute().left_0().w(px(width)).h(px(LINE)).bg(color);
    let dots = Effort::ALL.map(|level| {
        div()
            .absolute()
            .left(px(EFFORT_STOP * effort_value(level) - DOT / 2.))
            .size(px(DOT))
            .rounded_full()
            .map(|dot| {
                if level <= effort {
                    dot.bg(colors.accent)
                } else {
                    // Hollow: the line does not show through.
                    dot.bg(colors.surface).border_1().border_color(rest)
                }
            })
    });
    h_flex()
        .absolute()
        .inset_0()
        .child(line(EFFORT_STOP * effort_value(Effort::Max), rest))
        .child(line(EFFORT_STOP * effort_value(effort), colors.accent))
        .children(dots)
}

#[allow(clippy::cast_precision_loss)] // One of four.
fn effort_value(effort: Effort) -> f32 {
    Effort::ALL
        .iter()
        .position(|other| *other == effort)
        .unwrap_or_default() as f32
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // One of four.
fn effort_at(value: f32) -> Effort {
    Effort::ALL
        .get(value.round() as usize)
        .copied()
        .unwrap_or_default()
}

fn web_mode_label(mode: WebMode) -> &'static str {
    match mode {
        WebMode::Off => "Off",
        WebMode::Search => "Search",
        WebMode::Deep => "Deep search",
    }
}

fn menu_id(name: &'static str, key: &impl std::hash::Hash) -> ElementId {
    use std::hash::BuildHasher as _;

    ElementId::NamedInteger(
        name.into(),
        std::hash::BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::default()
            .hash_one(key),
    )
}

/// How much the folder gives way in a narrow toolbar, compared with the device's 1: it shrinks
/// as far as it can first.
const FOLDER_SHRINK: f32 = 1000.;

/// A toolbar button that gives way in a narrow column.
fn shrinking(name: &'static str, shrink: f32, button: impl IntoElement) -> Div {
    div()
        .debug_selector(|| name.into())
        .flex_shrink(shrink)
        .child(button)
}

fn folder_menu(
    composer: WeakEntity<Composer>,
    cwd: PathBuf,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    move |mut menu, _, cx| {
        let home = cx.global::<AppConfig>().home.clone();
        let recent = cx
            .try_global::<RecentFolders>()
            .map_or_default(|recent| recent.0.clone());
        let mut folders = vec![cwd.clone()];
        // Folders are checked when the menu opens (not at startup): checking a folder under
        // Desktop or Documents can make macOS ask for access.
        folders.extend(
            recent
                .into_iter()
                .filter(|folder| *folder != cwd && folder.is_dir())
                .take(crate::app::config::RECENT_FOLDERS),
        );
        menu = menu
            .min_w(px(260.))
            .max_w(px(FOLDER_MENU_WIDTH))
            .label("Working folder");
        for folder in folders {
            let (name, parent) = folder_label(&folder, home.as_deref());
            let checked = folder == cwd;
            let composer = composer.clone();
            menu = menu.item(
                PopupMenuItem::element(move |_, cx| {
                    let muted = cx.theme().muted_foreground;
                    // Long paths are cut with an ellipsis instead of overflowing the menu.
                    h_flex()
                        .w_full()
                        .max_w(px(FOLDER_MENU_WIDTH - 64.))
                        .min_w_0()
                        .gap_2()
                        .child(Icon::new(IconName::Folder).small().text_color(muted))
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
                .checked(checked)
                .on_click(move |_, _, cx| {
                    let folder = folder.clone();
                    let _ = composer.update(cx, |this, cx| this.change_folder(folder, cx));
                }),
            );
        }
        let composer = composer.clone();
        menu.separator()
            .item(
                PopupMenuItem::new("Choose another folder…").on_click(move |_, _, cx| {
                    let _ = composer.update(cx, |this, cx| this.pick_folder(cx));
                }),
            )
    }
}

#[cfg(test)]
mod inline_tests;

#[cfg(test)]
mod suggestion_tests;

#[cfg(test)]
mod toolbar_tests;

pub mod attachment_card;
pub mod commands;
pub mod context_panel;
pub mod convert;
pub mod document;
#[cfg(test)]
mod draft_tests;
pub mod file_picker;
pub mod mention;

//! The windows of MCP servers: one server, adding one, and `mcp.json` as text.

use gpui_kit::component::button::Button;
use gpui_kit::component::input::{
    Editor, EditorState, Input, InputEvent, InputState, Textarea, TextareaState,
};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use i18n::tr;
use mcp_servers::Server;
use mcp_servers::file::Edited;
use widgets::dialog::open_form_dialog;
use widgets::{AppIcon, FadingText, QuietButton as _, buttons, hover_switch, light};

use super::{Mcp, Status, icon, mcp};
use crate::ui::download::offline_aware;

/// Opens the window of server `id`.
pub fn open_server(id: &str, window: &mut Window, cx: &mut App) {
    let id = id.to_owned();
    let view = cx.new(|cx| ServerWindow::new(id, window, cx));
    open_form_dialog(None, window, cx, move |dialog, _, _| {
        dialog.w(px(440.)).child(view.clone())
    });
}

/// Opens the window that adds a server.
pub fn open_add(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| AddWindow::new(window, cx));
    let focus = view.read(cx).input.focus_handle(cx);
    open_form_dialog(Some(focus), window, cx, move |dialog, _, _| {
        dialog
            .title(tr!("Add server"))
            .w(px(440.))
            .child(view.clone())
    });
}

/// Opens `mcp.json` as text.
pub fn open_json(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| JsonWindow::new(window, cx));
    open_form_dialog(None, window, cx, move |dialog, _, _| {
        dialog.title("mcp.json").w(px(600.)).child(view.clone())
    });
}

fn error_line(error: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .w_full()
        .text_xs()
        .text_color(widgets::theme::palette(cx).error)
        .child(error.into())
}

/// A button of the row at the bottom, with a quiet symbol.
fn action(
    id: &'static str,
    symbol: impl Into<Icon>,
    label: impl Into<SharedString>,
    cx: &App,
) -> Button {
    Button::new(id)
        .form_other(cx)
        .icon(symbol.into().text_color(cx.theme().muted_foreground))
        .label(label)
}

struct ServerWindow {
    id: String,
    mcp: Entity<Mcp>,
    /// The list of tools is unfolded.
    tools: bool,
    editing: Option<Form>,
    error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

/// The fields of Edit.
struct Form {
    name: Entity<InputState>,
    address: Entity<InputState>,
    /// Only online servers take one.
    key: Option<Entity<InputState>>,
    _subscriptions: Vec<Subscription>,
}

impl ServerWindow {
    fn new(id: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mcp = mcp(cx);
        let subscriptions = vec![
            cx.observe(&mcp, |_, _, cx| cx.notify()),
            // Its program may have been installed meanwhile.
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.mcp.update(cx, Mcp::reload);
                }
            }),
        ];
        Self {
            id,
            mcp,
            tools: false,
            editing: None,
            error: None,
            _subscriptions: subscriptions,
        }
    }

    /// Makes a change, or shows why it could not be made.
    fn change(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Mcp, &str, &mut Context<Mcp>) -> Result<(), String>,
    ) {
        let id = self.id.clone();
        let changed = self.mcp.update(cx, |mcp, cx| change(mcp, &id, cx));
        self.error = changed.err().map(Into::into);
        cx.notify();
    }

    fn start_editing(&mut self, server: &Server, window: &mut Window, cx: &mut Context<Self>) {
        let Some(config) = &server.config else {
            return;
        };
        let edited = Edited::of(&server.id, config);
        let online = super::for_chats(server);
        let mut field = |value: String, masked: bool| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .masked(masked)
                    .default_value(value)
            })
        };
        let name = field(edited.name, false);
        let address = field(edited.address, false);
        let key = online.then(|| field(edited.key, true));
        let subscriptions = [Some(&name), Some(&address), key.as_ref()]
            .into_iter()
            .flatten()
            .map(|input| {
                cx.subscribe_in(input, window, |this, _, event: &InputEvent, _, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.save(cx);
                    }
                })
            })
            .collect();
        self.error = None;
        self.editing = Some(Form {
            name,
            address,
            key,
            _subscriptions: subscriptions,
        });
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &self.editing else {
            return;
        };
        let value = |input: &Entity<InputState>| input.read(cx).value().trim().to_owned();
        let edited = Edited {
            name: value(&form.name),
            address: value(&form.address),
            key: form.key.as_ref().map_or_default(value),
        };
        self.change(cx, |mcp, id, cx| mcp.edit(id, &edited, cx));
        if self.error.is_none() {
            self.id = edited.name;
            self.editing = None;
        }
    }

    fn header(server: &Server, status: &Status, cx: &App) -> Div {
        let muted = cx.theme().muted_foreground;
        h_flex()
            .w_full()
            .gap_3()
            .text_color(cx.theme().foreground)
            // Beside the button that closes the window.
            .pr_6()
            .child(icon(server.symbol).size(px(26.)).flex_none())
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::MEDIUM)
                            .child(FadingText::new(server.name.clone())),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .gap_1p5()
                            .text_xs()
                            .text_color(muted)
                            .child(light(status.color(cx)))
                            .child(div().flex_1().min_w_0().child(FadingText::new(format!(
                                "{} · {}",
                                status.label(),
                                server.detail
                            )))),
                    ),
            )
    }

    fn switch(
        id: &'static str,
        symbol: AppIcon,
        label: &'static str,
        on: bool,
        cx: &Context<Self>,
        set: impl Fn(&mut Mcp, &str, bool, &mut Context<Mcp>) -> Result<(), String> + 'static,
    ) -> Div {
        let weak = cx.weak_entity();
        h_flex()
            .w_full()
            .gap_3()
            .py(px(6.))
            .child(
                Icon::from(symbol)
                    .size(px(17.))
                    .flex_none()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(div().flex_1().min_w_0().text_sm().child(label))
            .child(
                div()
                    .flex_none()
                    .debug_selector(move || id.into())
                    .child(hover_switch(
                        id,
                        on,
                        move |on, _, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.change(cx, |mcp, id, cx| set(mcp, id, on, cx));
                            });
                        },
                        Some(label.into()),
                        cx,
                    )),
            )
    }

    fn tools(&self, server: &Server, cx: &Context<Self>) -> Option<Div> {
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        let asks = widgets::theme::palette(cx).warning;
        let mcp = self.mcp.read(cx);
        let tools = mcp.tools(&server.id);
        if tools.is_empty() {
            return None;
        }
        let always = mcp.always(&server.id);
        let count = match tools.len() {
            1 => tr!("1 tool").to_owned(),
            n => tr!("{n} tools"),
        };
        let open = self.tools;
        let row = h_flex()
            .id("mcp-tools")
            .debug_selector(|| "mcp-tools".into())
            .w_full()
            .gap_3()
            .py(px(6.))
            .cursor_pointer()
            .child(
                Icon::from(AppIcon::Wrench)
                    .size(px(17.))
                    .flex_none()
                    .text_color(muted),
            )
            .child(div().flex_1().text_sm().child(count))
            .child(
                Icon::new(if open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .flex_none()
                .text_color(muted),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.tools = !this.tools;
                cx.notify();
            }));
        let list = open.then(|| {
            v_flex()
                .id("mcp-tool-list")
                .w_full()
                .max_h(px(260.))
                .overflow_y_scroll()
                .children(tools.iter().map(|tool| {
                    let (color, says) = if tool.reads {
                        (muted, tr!("Only reads"))
                    } else if server.ask && !always.contains(&tool.name) {
                        (asks, tr!("Asks first"))
                    } else {
                        (muted, tr!("Doesn't ask"))
                    };
                    h_flex()
                        .w_full()
                        .flex_none()
                        .gap_3()
                        .py(px(5.))
                        .text_size(px(13.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(FadingText::new(tool.title())),
                        )
                        .child(div().flex_none().text_xs().text_color(color).child(says))
                }))
        });
        Some(
            v_flex()
                .w_full()
                .mt_1()
                .pt_2()
                .border_t_1()
                .border_color(border)
                .child(row)
                .children(list),
        )
    }

    fn actions(&self, server: &Server, status: &Status, cx: &Context<Self>) -> Div {
        let mut row = buttons();
        if !server.ready() {
            let mcp = self.mcp.read(cx);
            if server.is_sculta()
                && mcp.sculta_progress().is_none()
                && mcp.sculta_download().is_some()
            {
                let label = if mcp.sculta_checking() {
                    tr!("Checking…")
                } else {
                    tr!("Download")
                };
                row = row.child(
                    offline_aware(action("mcp-download", AppIcon::Download, label, cx), cx)
                        .disabled(mcp.sculta_checking())
                        .on_click(|_, window, cx| super::sculta::ask_to_download(window, cx)),
                );
            } else if server.is_zword()
                && mcp.zword_progress().is_none()
                && mcp.zword_download().is_some()
            {
                let label = if mcp.zword_checking() {
                    tr!("Checking…")
                } else {
                    tr!("Download")
                };
                row = row.child(
                    offline_aware(
                        action("mcp-download-zword", AppIcon::Download, label, cx),
                        cx,
                    )
                    .disabled(mcp.zword_checking())
                    .on_click(|_, window, cx| super::zword::ask_to_download(window, cx)),
                );
            } else if server.is_ownplayer()
                && mcp.ownplayer_progress().is_none()
                && mcp.ownplayer_download().is_some()
            {
                let label = if mcp.ownplayer_checking() {
                    tr!("Checking…")
                } else {
                    tr!("Download")
                };
                row = row.child(
                    offline_aware(
                        action("mcp-download-ownplayer", AppIcon::Download, label, cx),
                        cx,
                    )
                    .disabled(mcp.ownplayer_checking())
                    .on_click(|_, window, cx| super::ownplayer::ask_to_download(window, cx)),
                );
            } else if let Some(page) = server.get() {
                let label = tr!("Get {}", server.name);
                row = row.child(
                    action("mcp-get", IconName::ExternalLink, label, cx)
                        .on_click(move |_, _, cx| cx.open_url(page)),
                );
            }
            return row;
        }
        if *status == Status::SigningIn {
            return row.child(
                action("mcp-sign-in-cancel", IconName::Close, tr!("Cancel"), cx).on_click(
                    cx.listener(|this, _, _, cx| {
                        let id = this.id.clone();
                        this.mcp.update(cx, |mcp, cx| mcp.cancel_sign_in(&id, cx));
                    }),
                ),
            );
        }
        row = row.child(div().debug_selector(|| "mcp-edit".into()).child(
            action("mcp-edit", AppIcon::Pencil, tr!("Edit…"), cx).on_click(cx.listener(
                |this, _, window, cx| {
                    if let Some(server) = this.mcp.read(cx).server(&this.id).cloned() {
                        this.start_editing(&server, window, cx);
                    }
                },
            )),
        ));
        if matches!(status, Status::Failed(_)) {
            row = row.child(
                action("mcp-again", AppIcon::RotateCcw, tr!("Try again"), cx).on_click(
                    cx.listener(|this, _, _, cx| {
                        let id = this.id.clone();
                        this.mcp.update(cx, |mcp, cx| mcp.ask(vec![id], cx));
                    }),
                ),
            );
        }
        if self.mcp.read(cx).is_signed_in(&server.id) {
            row = row.child(
                action("mcp-sign-out", AppIcon::LogOut, tr!("Sign out"), cx).on_click(cx.listener(
                    |this, _, _, cx| {
                        let id = this.id.clone();
                        this.mcp.update(cx, |mcp, cx| mcp.sign_out(&id, cx));
                    },
                )),
            );
        } else if *status == Status::NeedsSignIn || (server.takes_account() && !server.off()) {
            row = row.child(
                action("mcp-sign-in", IconName::CircleUser, tr!("Sign in"), cx).on_click(
                    cx.listener(|this, _, _, cx| {
                        let id = this.id.clone();
                        this.mcp.update(cx, |mcp, cx| mcp.sign_in(&id, cx));
                    }),
                ),
            );
        }
        row
    }

    fn form(form: &Form, server: &Server, cx: &Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let field = |label: &'static str, input: Input| {
            v_flex()
                .w_full()
                .gap_1()
                .child(div().text_xs().text_color(muted).child(label))
                .child(input.aria_label(label))
        };
        let address = if super::for_chats(server) {
            tr!("Address")
        } else {
            tr!("Command")
        };
        v_flex()
            .w_full()
            .gap_3()
            .child(field(tr!("Name"), Input::new(&form.name)))
            .child(field(address, Input::new(&form.address)))
            .children(
                form.key
                    .as_ref()
                    .map(|key| field(tr!("Key, if it needs one"), Input::new(key).mask_toggle())),
            )
            .child(
                buttons()
                    .child(
                        div().debug_selector(|| "mcp-save".into()).child(
                            Button::new("mcp-save")
                                .form_action(cx)
                                .label(tr!("Save"))
                                .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                        ),
                    )
                    .child(
                        Button::new("mcp-back")
                            .form_other(cx)
                            .label(tr!("Cancel"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.editing = None;
                                this.error = None;
                                cx.notify();
                            })),
                    ),
            )
    }
}

impl Render for ServerWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mcp = self.mcp.read(cx);
        let Some(server) = mcp.server(&self.id).cloned() else {
            return v_flex().child(tr!("This server was removed."));
        };
        let status = mcp.status(&server);
        let error = self
            .error
            .clone()
            .or_else(|| mcp.login_error(&self.id).cloned())
            .or_else(|| match &status {
                Status::NotInstalled if server.is_sculta() => mcp.sculta_error().cloned(),
                Status::NotInstalled if server.is_zword() => mcp.zword_error().cloned(),
                Status::NotInstalled if server.is_ownplayer() => mcp.ownplayer_error().cloned(),
                Status::Failed(error) => Some(error.clone()),
                _ => None,
            });
        let top = v_flex()
            .w_full()
            .gap_3()
            .child(Self::header(&server, &status, cx))
            .children(error.map(|error| error_line(error, cx)));
        if let Some(form) = &self.editing {
            return top.child(Self::form(form, &server, cx));
        }
        top.when(server.ready(), |this| {
            this.child(
                v_flex()
                    .w_full()
                    .when(super::for_chats(&server), |this| {
                        this.child(Self::switch(
                            "mcp-chat",
                            AppIcon::MessageSquare,
                            tr!("Use in Chat"),
                            server.chat,
                            cx,
                            Mcp::set_chat,
                        ))
                    })
                    .child(Self::switch(
                        "mcp-code",
                        AppIcon::CodeXml,
                        tr!("Use in Code"),
                        server.code,
                        cx,
                        Mcp::set_code,
                    ))
                    .child(Self::switch(
                        "mcp-ask",
                        AppIcon::ShieldCheck,
                        tr!("Ask me before it changes something"),
                        server.ask,
                        cx,
                        Mcp::set_ask,
                    ))
                    .children(self.tools(&server, cx)),
            )
        })
        .when(server.is_sculta(), |this| {
            this.children(super::sculta::progress(&self.mcp, cx))
        })
        .when(server.is_zword(), |this| {
            this.children(super::zword::progress(&self.mcp, cx))
        })
        .when(server.is_ownplayer(), |this| {
            this.children(super::ownplayer::progress(&self.mcp, cx))
        })
        .child(self.actions(&server, &status, cx))
    }
}

struct AddWindow {
    input: Entity<TextareaState>,
    error: Option<SharedString>,
    _subscription: Subscription,
}

impl AddWindow {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 10)
                // Shift+Enter starts a new line.
                .submit_on_enter(true)
                .placeholder(tr!("Paste an address, a command or JSON"))
        });
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change if this.error.take().is_some() => cx.notify(),
                InputEvent::PressEnter { shift: false, .. } => this.add(window, cx),
                _ => {}
            },
        );
        Self {
            input,
            error: None,
            _subscription: subscription,
        }
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        match mcp(cx).update(cx, |mcp, cx| mcp.add(&text, cx)) {
            Ok(added) => {
                window.close_dialog(cx);
                // How it connects, and what it may do, is in its window.
                if let [only] = added.as_slice() {
                    let id = only.clone();
                    window.defer(cx, move |window, cx| open_server(&id, window, cx));
                }
            }
            Err(error) => {
                self.error = Some(error.into());
                cx.notify();
            }
        }
    }
}

impl Render for AddWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .w_full()
            .gap_3()
            .child(Textarea::new(&self.input).aria_label(tr!("Address, command or JSON")))
            .children(self.error.clone().map(|error| error_line(error, cx)))
            .child(
                buttons().child(
                    div().debug_selector(|| "mcp-add".into()).child(
                        Button::new("mcp-add")
                            .form_action(cx)
                            .label(tr!("Add"))
                            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
                    ),
                ),
            )
    }
}

struct JsonWindow {
    editor: Entity<EditorState>,
    path: SharedString,
    error: Option<SharedString>,
}

impl JsonWindow {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mcp = mcp(cx);
        let mcp = mcp.read(cx);
        let home = cx.global::<crate::app::config::AppConfig>().home.clone();
        let path = widgets::short_path(mcp.file_path().as_ref(), home.as_deref()).into();
        let (text, error) = match mcp.read_text() {
            Ok(text) if text.trim().is_empty() => (mcp_servers::McpFile::default().to_text(), None),
            Ok(text) => (text, mcp.file_error().cloned()),
            Err(error) => (String::new(), Some(error.into())),
        };
        let editor = cx.new(|cx| {
            let mut editor = EditorState::new(window, cx).language("json");
            editor.set_value(text, window, cx);
            editor
        });
        Self {
            editor,
            path,
            error,
        }
    }
}

impl Render for JsonWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        v_flex()
            .w_full()
            .gap_3()
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(FadingText::new(self.path.clone())),
            )
            .child(
                div()
                    .h(px(400.))
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .overflow_hidden()
                    .child(Editor::new(&self.editor).size_full()),
            )
            .children(self.error.clone().map(|error| error_line(error, cx)))
            .child(
                buttons()
                    .child(
                        Button::new("mcp-json-save")
                            .form_action(cx)
                            .label(tr!("Save"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                let text = this.editor.read(cx).value().to_string();
                                match mcp(cx).update(cx, |mcp, cx| mcp.save_text(&text, cx)) {
                                    Ok(()) => window.close_dialog(cx),
                                    Err(error) => {
                                        this.error = Some(error.into());
                                        cx.notify();
                                    }
                                }
                            })),
                    )
                    .child(
                        Button::new("mcp-json-cancel")
                            .form_other(cx)
                            .label(tr!("Cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
            )
    }
}

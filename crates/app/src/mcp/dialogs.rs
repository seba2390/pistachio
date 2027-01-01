//! The windows of MCP servers: one server, adding one, and `mcp.json` as text.

use std::rc::Rc;

use gpui_kit::component::UiText as _;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::input::{
    Editor, EditorState, Input, InputEvent, InputState, Textarea, TextareaState,
};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use i18n::tr;
use mcp_servers::file::Edited;
use mcp_servers::{Permission, Place, Server, Tool};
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
        .text_detail()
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

    /// Asks before chats may use a program of this computer.
    fn set_chat(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let server = self.mcp.read(cx).server(&self.id);
        let Some(server) = server.filter(|server| on && server.place == Place::Computer) else {
            self.change(cx, |mcp, id, cx| mcp.set_chat(id, on, cx));
            return;
        };
        let view = cx.weak_entity();
        let turn_on = move |_: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |this, cx| {
                this.change(cx, |mcp, id, cx| mcp.set_chat(id, true, cx));
            });
        };
        ask_for_chats(server.name.clone(), turn_on, window, cx);
    }

    fn start_editing(&mut self, server: &Server, window: &mut Window, cx: &mut Context<Self>) {
        let Some(config) = &server.config else {
            return;
        };
        let edited = Edited::of(&server.id, config);
        let online = server.place == Place::Online;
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
                            .weight_medium()
                            .child(FadingText::new(server.name.clone())),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .gap_1p5()
                            .text_detail()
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
        set: impl Fn(&mut Self, bool, &mut Window, &mut Context<Self>) + 'static,
    ) -> Div {
        let weak = cx.weak_entity();
        h_flex()
            .w_full()
            .gap_3()
            .py(px(3.))
            .child(
                Icon::from(symbol)
                    .size(px(17.))
                    .flex_none()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(div().flex_1().min_w_0().text_ui().child(label))
            .child(
                div()
                    .flex_none()
                    .debug_selector(move || id.into())
                    .child(hover_switch(
                        id,
                        on,
                        move |on, window, cx| {
                            let _ = weak.update(cx, |this, cx| set(this, on, window, cx));
                        },
                        Some(label.into()),
                        cx,
                    )),
            )
    }

    /// The tools, those that can change things first, with what each may do.
    fn tools(&self, server: &Server, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let tools = self.mcp.read(cx).permissions(&server.id);
        if tools.is_empty() {
            return None;
        }
        let (reading, changing): (Vec<_>, Vec<_>) =
            tools.into_iter().partition(|(tool, _)| tool.reads);
        // The rest of the window keeps its place.
        let room = (window.viewport_size().height - px(330.)).max(px(160.));
        Some(
            v_flex()
                .id("mcp-tool-list")
                .w_full()
                .gap_3()
                .max_h(room)
                .overflow_y_scroll()
                .children(Self::group(
                    "change",
                    tr!("Can change things"),
                    &changing,
                    cx,
                ))
                .children(Self::group("read", tr!("Only read"), &reading, cx))
                .into_any_element(),
        )
    }

    fn group(
        id: &'static str,
        title: &'static str,
        tools: &[(Tool, Permission)],
        cx: &Context<Self>,
    ) -> Option<Div> {
        let (_, first) = tools.first()?;
        let theme = cx.theme();
        let (muted, foreground) = (theme.muted_foreground, theme.foreground);
        let all = tools.iter().all(|(_, one)| one == first).then_some(*first);
        let names = tools.iter().map(|(tool, _)| tool.name.clone()).collect();
        let row = |label: Div, choices: Div| {
            h_flex()
                .w_full()
                .flex_none()
                .gap_3()
                .py(px(4.))
                .child(label.flex_1().min_w_0())
                .child(choices)
        };
        Some(
            v_flex()
                .w_full()
                .flex_none()
                .pt_2()
                .border_t_1()
                .border_color(theme.border)
                .child(row(
                    div().text_detail().text_color(muted).child(title),
                    Self::choices(id, names, all, true, cx),
                ))
                .children(tools.iter().map(|(tool, permission)| {
                    let color = if *permission == Permission::Off {
                        muted
                    } else {
                        foreground
                    };
                    row(
                        div()
                            .text_size(px(13.))
                            .text_color(color)
                            .child(FadingText::new(tool.title())),
                        Self::choices(
                            &tool.name,
                            vec![tool.name.clone()],
                            Some(*permission),
                            false,
                            cx,
                        ),
                    )
                })),
        )
    }

    /// Allow, ask or off for the tools `names`; `chosen` is what all of them have.
    fn choices(
        id: &str,
        names: Vec<String>,
        chosen: Option<Permission>,
        group: bool,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let palette = widgets::theme::palette(cx);
        h_flex()
            .flex_none()
            .gap(px(2.))
            .children(Permission::ALL.map(|permission| {
                let (icon, color) = match permission {
                    Permission::Allow => (Icon::new(IconName::Check), palette.success),
                    Permission::Ask => (Icon::from(AppIcon::Hand), palette.warning),
                    Permission::Off => (Icon::from(AppIcon::Ban), palette.error),
                };
                let says = match (permission, group) {
                    (Permission::Allow, false) => tr!("Always allow: runs without asking you"),
                    (Permission::Ask, false) => tr!("Ask first: asks you each time"),
                    (Permission::Off, false) => tr!("Off: the model can't use it"),
                    (Permission::Allow, true) => tr!("Always allow all of these"),
                    (Permission::Ask, true) => tr!("Ask first for all of these"),
                    (Permission::Off, true) => tr!("Turn all of these off"),
                };
                let on = chosen == Some(permission);
                let kind = if group { "group" } else { "tool" };
                let name = format!("mcp-{kind}:{id}:{}", permission.as_str());
                let names = names.clone();
                let button = Button::new(SharedString::from(name.clone()))
                    .custom(
                        ButtonCustomVariant::new(cx)
                            .color(if on {
                                theme.secondary_hover
                            } else {
                                transparent_black()
                            })
                            .hover(theme.secondary_hover)
                            .active(theme.secondary_active),
                    )
                    .w(px(28.))
                    .h(px(24.))
                    .p_0()
                    .rounded(px(6.))
                    .toggled(on)
                    .when(on, |button| button.bg(theme.secondary_hover))
                    .icon(icon.size(px(15.)).text_color(if on {
                        color
                    } else {
                        theme.muted_foreground
                    }))
                    .accessibility_label(says)
                    .tooltip(says)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change(cx, |mcp, id, cx| {
                            mcp.set_permission(id, &names, permission, cx)
                        });
                    }));
                div().debug_selector(move || name).child(button)
            }))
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
        let mcp = self.mcp.read(cx);
        if mcp.can_update(server) {
            let updating = mcp.is_updating(server);
            let label = if updating {
                tr!("Checking…")
            } else {
                tr!("Update")
            };
            let ask = if server.is_sculta() {
                super::sculta::ask_to_download
            } else if server.is_zword() {
                super::zword::ask_to_download
            } else {
                super::ownplayer::ask_to_download
            };
            row = row.child(
                div().debug_selector(|| "mcp-update".into()).child(
                    offline_aware(action("mcp-update", AppIcon::Download, label, cx), cx)
                        .disabled(updating)
                        .on_click(move |_, window, cx| ask(window, cx)),
                ),
            );
        }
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
                .child(div().text_detail().text_color(muted).child(label))
                .child(input.aria_label(label))
        };
        let address = if server.place == Place::Online {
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                _ if server.is_sculta() && mcp.sculta_error().is_some() => {
                    mcp.sculta_error().cloned()
                }
                _ if server.is_zword() && mcp.zword_error().is_some() => mcp.zword_error().cloned(),
                _ if server.is_ownplayer() && mcp.ownplayer_error().is_some() => {
                    mcp.ownplayer_error().cloned()
                }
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
                    .child(Self::switch(
                        "mcp-chat",
                        AppIcon::MessageSquare,
                        tr!("Use in Chat"),
                        server.chat,
                        cx,
                        Self::set_chat,
                    ))
                    .child(Self::switch(
                        "mcp-code",
                        AppIcon::CodeXml,
                        tr!("Use in Code"),
                        server.code,
                        cx,
                        |this, on, _, cx| {
                            this.change(cx, |mcp, id, cx| mcp.set_code(id, on, cx));
                        },
                    )),
            )
            .children(self.tools(&server, window, cx))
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

/// Asks whether chats may use the program `name`; `turn_on` is called on a yes.
pub fn ask_for_chats(
    name: String,
    turn_on: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let turn_on = Rc::new(turn_on);
    open_form_dialog(None, window, cx, move |dialog, _, cx| {
        let turn_on = turn_on.clone();
        let theme = cx.theme();
        dialog.w(px(380.)).close_button(false).child(
            v_flex()
                .w_full()
                .gap_3()
                .text_color(theme.foreground)
                .child(
                    h_flex()
                        .gap(px(10.))
                        .text_base()
                        .weight_medium()
                        .child(
                            Icon::new(IconName::TriangleAlert)
                                .size(px(18.))
                                .flex_none()
                                .text_color(widgets::theme::palette(cx).warning),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(tr!("Let chats use {name}?")),
                        ),
                )
                .child(
                    div()
                        .text_ui()
                        .text_color(theme.muted_foreground)
                        .child(tr!(
                            "Chats normally can't touch your computer. {name} runs on it, so a chat that uses it can change things there."
                        )),
                )
                .child(
                    buttons()
                        .pt_1()
                        .child(
                            div().debug_selector(|| "mcp-chat-on".into()).child(
                                Button::new("mcp-chat-on")
                                    .form_action(cx)
                                    .label(tr!("Turn on"))
                                    .on_click(move |_, window, cx| {
                                        window.close_dialog(cx);
                                        turn_on(window, cx);
                                    }),
                            ),
                        )
                        .child(
                            div().debug_selector(|| "mcp-chat-cancel".into()).child(
                                Button::new("mcp-chat-cancel")
                                    .form_other(cx)
                                    .label(tr!("Cancel"))
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            ),
                        ),
                ),
        )
    });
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
                    .text_detail()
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

//! The rows of Settings → Tools: a tool or an MCP server each, how Chat and Code get it, and,
//! opened, what the model is told.

use super::*;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use i18n::tr;
use mcp_servers::Place;
use widgets::QuietButton as _;

use crate::mcp::{Status, dialogs};

/// The width of the Chat and the Code column.
const COLUMN: Pixels = px(112.);

/// The window's text size the interface's sizes are parts of (see `UiText`), so these grow with it.
const REM: f32 = 14. * 1.1;

/// What stands beside a name: 13 px, between the interface's two sizes, so a line holds both.
pub(super) fn small<T: Styled>(element: T) -> T {
    element.text_size(rems(13. / REM))
}

/// The columns' names, and what each mode's tools take with every message (`None`: not known).
pub(super) fn header(heads: [(&'static str, Option<usize>); 2], cx: &App) -> Div {
    let theme = cx.theme();
    let muted = theme.muted_foreground;
    h_flex()
        .w_full()
        .pb(px(10.))
        .border_b_1()
        .border_color(theme.border)
        .child(
            small(div())
                .flex_1()
                .min_w_0()
                .text_color(muted)
                .child(tr!("Tokens with every message")),
        )
        .children(heads.map(|(name, chars)| {
            v_flex()
                .flex_none()
                .w(COLUMN)
                .items_center()
                .child(
                    div()
                        .text_size(rems(15. / REM))
                        .weight_semibold()
                        .text_color(theme.foreground)
                        .child(name),
                )
                .child(small(div()).text_color(muted).child(
                    chars.map_or_else(|| "–".to_owned(), |chars| format!("≈ {}", tokens(chars))),
                ))
        }))
}

/// A section: its symbol and title in green, and its rows to add below.
pub(super) fn heading(
    icon: Icon,
    title: &'static str,
    note: Option<&'static str>,
    cx: &App,
) -> Div {
    let green = palette(cx).accent_icon;
    v_flex().w_full().child(
        small(h_flex())
            .w_full()
            .pt_4()
            .pb_1()
            .gap_2()
            .text_color(green)
            .child(icon.size(px(18.)).flex_none().text_color(green))
            .child(div().flex_none().weight_semibold().child(title))
            .children(note.map(|note| {
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(cx.theme().muted_foreground)
                    .child(note)
            })),
    )
}

/// What a row shows, whatever it is of.
struct Row {
    /// What [`ToolCatalog::open`](super::catalog::ToolCatalog) has it under.
    key: String,
    name: SharedString,
    /// The name is one the model uses.
    mono: bool,
    summary: SharedString,
    /// At the end of its line: how many tools, or what keeps a server from having any.
    note: Option<SharedString>,
    chat: AnyElement,
    code: AnyElement,
    /// What is below it, while it is open.
    details: Option<AnyElement>,
}

fn row(row: Row, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let muted = theme.muted_foreground;
    let open = row.details.is_some();
    let key = row.key.clone();
    let line = h_flex()
        .id(SharedString::from(format!("tool-line-{}", row.key)))
        .debug_selector({
            let key = row.key.clone();
            move || format!("tool-{key}")
        })
        .flex_1()
        .min_w_0()
        .min_h(px(36.))
        .gap(px(10.))
        .cursor_pointer()
        .child(
            Icon::new(if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .size(px(14.))
            .flex_none(),
        )
        .child(
            div()
                .flex_none()
                .text_ui()
                .weight_medium()
                .when(row.mono, |this| {
                    this.font_family(theme.mono_font_family.clone())
                })
                .child(row.name),
        )
        .child(
            small(div())
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(muted)
                .child(row.summary),
        )
        .children(row.note.map(|note| {
            small(div())
                .flex_none()
                .pr_1p5()
                .text_color(muted)
                .child(note)
        }))
        .on_click(move |_, _, cx| {
            tool_catalog(cx).update(cx, |catalog, cx| catalog.toggle_open(&key, cx));
        });
    let column = |cell: AnyElement| h_flex().flex_none().w(COLUMN).justify_center().child(cell);
    v_flex()
        .w_full()
        .text_color(theme.foreground)
        .border_b_1()
        .border_color(theme.border)
        .child(
            h_flex()
                .w_full()
                .child(line)
                .child(column(row.chat))
                .child(column(row.code)),
        )
        .children(row.details.map(|details| {
            v_flex()
                .ml(px(22.))
                .mb_3()
                .px(px(14.))
                .py_3()
                .gap(px(10.))
                .items_start()
                .rounded_lg()
                .bg(palette(cx).code_bg)
                .child(details)
        }))
        .into_any_element()
}

/// How a mode gets a tool, in words.
fn words(text: &'static str, cx: &App) -> AnyElement {
    small(div())
        .text_color(cx.theme().muted_foreground)
        .child(text)
        .into_any_element()
}

fn switch(
    mode: Mode,
    key: &str,
    name: &str,
    on: bool,
    change: impl Fn(bool, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let label = match mode {
        Mode::Chat => tr!("Use {name} in Chat"),
        Mode::Code => tr!("Use {name} in Code"),
    };
    let id = format!("tool-switch-{}-{key}", mode_id(mode));
    div()
        .debug_selector({
            let id = id.clone();
            move || id
        })
        .child(widgets::hover_switch(
            SharedString::from(id),
            on,
            change,
            Some(label.into()),
            cx,
        ))
        .into_any_element()
}

fn cell(mode: Mode, tool: &str, offer: Option<Offer>, cx: &App) -> AnyElement {
    match offer {
        None => words("–", cx),
        Some(Offer::Always) => words(tr!("Always" in "tool"), cx),
        Some(Offer::WithWebSearch) => words(tr!("With web search"), cx),
        Some(Offer::Switch(on) | Offer::WithSandbox { on, .. }) => {
            let name = tool.to_owned();
            let change = move |on, window: &mut Window, cx: &mut App| {
                switch_tool(mode, &name, on, window, cx);
            };
            switch(mode, tool, tool, on, change, cx)
        }
    }
}

/// A tool: its name, our summary and how each mode gets it; opened, exactly what the model is told
/// (to edit, for Pistachio's tools).
pub(super) fn tool_row(
    entry: &Entry,
    edit: Option<Edit>,
    app_dir: Option<&Path>,
    cx: &mut App,
) -> AnyElement {
    let tool = entry.tool;
    let catalog = tool_catalog(cx);
    let cx = &*cx;
    let (open, changed) = {
        let catalog = catalog.read(cx);
        (
            catalog.open.contains(&tool.name),
            catalog.texts.contains_key(&tool.name),
        )
    };
    let details = open.then(|| {
        let size = tokens(tool.context_chars());
        let origin = origin(tool, app_dir);
        let mut about = tr!("What the model sees · from {origin} · ≈ {size} tokens");
        if matches!(entry.code, Some(Offer::WithSandbox { .. })) {
            about = format!("{about} · {}", tr!("only while the sandbox is on"));
        }
        if changed {
            about = format!("{about} · {}", tr!("edited"));
        }
        v_flex()
            .w_full()
            .gap(px(10.))
            .items_start()
            .child(
                small(div())
                    .text_color(cx.theme().muted_foreground)
                    .child(about),
            )
            .child(match edit {
                Some(edit) => editable_text(tool, edit, changed, cx),
                None => model_text(tool, ours(tool, app_dir), cx),
            })
            .into_any_element()
    });
    row(
        Row {
            key: tool.name.clone(),
            name: tool.name.clone().into(),
            mono: true,
            summary: summary(tool).into(),
            note: None,
            chat: cell(Mode::Chat, &tool.name, entry.chat, cx),
            code: cell(Mode::Code, &tool.name, entry.code, cx),
            details,
        },
        cx,
    )
}

/// An MCP server: where it may be used, as Settings → MCP servers has it; opened, its tools.
pub(super) fn server_row(server: &Server, mcp: &Entity<Mcp>, cx: &mut App) -> AnyElement {
    let key = format!("mcp:{}", server.id);
    let open = tool_catalog(cx).read(cx).open.contains(&key);
    let cx = &*cx;
    let status = mcp.read(cx).status(server);
    let tools = mcp.read(cx).offered_tools(&server.id);
    let count = match tools.len() {
        1 => tr!("1 tool").to_owned(),
        count => tr!("{count} tools"),
    };
    let note = match &status {
        // Off, it was never asked; otherwise it says what is missing.
        Status::Off | Status::NotInstalled if tools.is_empty() => None,
        Status::Connecting | Status::SigningIn if tools.is_empty() => Some(status.label().into()),
        Status::NeedsSignIn | Status::Failed(_) => Some(status.label().into()),
        _ => Some(SharedString::from(count.clone())),
    };
    let details = open.then(|| {
        let chars: usize = tools.iter().map(|tool| tool.chars).sum();
        let about = if tools.is_empty() {
            match &status {
                Status::Off => tr!("Turn it on to see its tools.").to_owned(),
                Status::Failed(error) => error.to_string(),
                status => status.label().to_owned(),
            }
        } else if server.code && !server.described_in_code(tools.len()) {
            // With so many, only the ones it looks for take room.
            format!("{count} · {}", tr!("searched for when needed in Code"))
        } else if chars == 0 {
            count
        } else {
            let size = tokens(chars);
            tr!("{count} · ≈ {size} tokens")
        };
        let id = server.id.clone();
        v_flex()
            .w_full()
            .gap(px(10.))
            .items_start()
            .child(
                small(div())
                    .text_color(cx.theme().muted_foreground)
                    .child(about),
            )
            .when(!tools.is_empty(), |this| {
                this.child(
                    small(h_flex())
                        .w_full()
                        .flex_wrap()
                        .gap_x(px(24.))
                        .gap_y_1()
                        .font_family(cx.theme().mono_font_family.clone())
                        .children(tools.iter().map(|tool| div().child(tool.name.clone()))),
                )
            })
            .child(
                div()
                    .debug_selector({
                        let id = id.clone();
                        move || format!("tool-permissions-{id}")
                    })
                    .child(
                        Button::new(SharedString::from(format!("tool-permissions-{id}")))
                            .form_other(cx)
                            .label(tr!("Permissions…"))
                            .on_click(move |_, window, cx| dialogs::open_server(&id, window, cx)),
                    ),
            )
            .into_any_element()
    });
    let cell = |mode: Mode, on: bool| {
        let server = server.clone();
        let name = server.name.clone();
        let change = move |on, window: &mut Window, cx: &mut App| {
            switch_server(mode, &server, on, window, cx);
        };
        switch(mode, &key, &name, on, change, cx)
    };
    let (chat, code) = (cell(Mode::Chat, server.chat), cell(Mode::Code, server.code));
    row(
        Row {
            name: server.name.clone().into(),
            mono: false,
            summary: server
                .built_in
                .map_or_else(
                    || server.detail.clone(),
                    |built_in| i18n::of(built_in.summary).to_owned(),
                )
                .into(),
            note,
            chat,
            code,
            details,
            key,
        },
        cx,
    )
}

/// Turns "Use in Chat" or "Use in Code" of a server on or off. Chats may use a program of this
/// computer only after a yes, as in the server's window.
fn switch_server(mode: Mode, server: &Server, on: bool, window: &mut Window, cx: &mut App) {
    let id = server.id.clone();
    let change = move |window: &mut Window, cx: &mut App| {
        let changed = crate::mcp::mcp(cx).update(cx, |mcp, cx| match mode {
            Mode::Chat => mcp.set_chat(&id, on, cx),
            Mode::Code => mcp.set_code(&id, on, cx),
        });
        if let Err(error) = changed {
            window.push_notification(Notification::error(error), cx);
        }
    };
    if mode == Mode::Chat && on && server.place == Place::Computer {
        dialogs::ask_for_chats(server.name.clone(), change, window, cx);
    } else {
        change(window, cx);
    }
}

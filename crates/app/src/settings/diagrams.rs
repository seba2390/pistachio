//! Small drawings under a page's description, of what the page is about.

use gpui_kit::component::UiText as _;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, h_flex, v_flex};
use gpui_kit::*;
use i18n::tr;
use widgets::theme::palette;

/// What a box stands for: something apart, Pistachio's part, what the agent may use, what it may not.
#[derive(Clone, Copy)]
enum Look {
    Plain,
    Green,
    Yellow,
    Red,
}

impl Look {
    /// A box's outline and its fill.
    fn colors(self, cx: &App) -> (Hsla, Hsla) {
        let tinted = |color: Hsla| (color.opacity(0.55), color.opacity(0.1));
        match self {
            Self::Plain => (palette(cx).switch_edge, cx.theme().secondary),
            Self::Green => {
                let accent = palette(cx).accent;
                let (edge, fill) = if cx.theme().mode.is_dark() {
                    (0.55, 0.14)
                } else {
                    (0.5, 0.1)
                };
                (accent.opacity(edge), accent.opacity(fill))
            }
            Self::Yellow => tinted(yellow()),
            Self::Red => tinted(rgb(0x00E5_675B).into()),
        }
    }
}

/// The same in light and dark, as an outline and a tint.
fn yellow() -> Hsla {
    rgb(0x00D9_A63C).into()
}

/// pi & models: a message goes through Pistachio and pi to a model, online or on this computer.
pub(super) fn models(cx: &mut App) -> AnyElement {
    drawing()
        .debug_selector(|| "models-diagram".into())
        .child(node(tr!("You"), tr!("Write a message"), Look::Plain, cx))
        .child(between(IconName::ArrowRight, cx))
        .child(node(
            tr!("Pistachio and pi"),
            tr!("Pass it on"),
            Look::Green,
            cx,
        ))
        .child(between(IconName::ArrowRight, cx))
        .child(
            stack()
                .child(node(
                    tr!("Online model"),
                    tr!("Run by a company"),
                    Look::Plain,
                    cx,
                ))
                .child(node(
                    tr!("Local model"),
                    tr!("On this computer"),
                    Look::Plain,
                    cx,
                )),
        )
        .into_any_element()
}

/// Sandboxing & Security: what the agent's commands reach from the sandbox, and what they don't.
pub(super) fn sandbox(cx: &mut App) -> AnyElement {
    drawing()
        .debug_selector(|| "sandbox-diagram".into())
        .child(
            v_flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .p(px(8.))
                .rounded(px(12.))
                .border_1()
                .border_dashed()
                .border_color(yellow().opacity(0.5))
                .child(
                    v_flex()
                        .items_center()
                        .text_detail()
                        .child(
                            div()
                                .weight_medium()
                                .text_color(palette(cx).warning)
                                .child(tr!("Sandbox")),
                        )
                        .child(
                            div()
                                .text_color(cx.theme().muted_foreground)
                                .child(tr!("The agent's commands")),
                        ),
                )
                .child(node(
                    tr!("Session folder"),
                    tr!("Can read and change"),
                    Look::Yellow,
                    cx,
                )),
        )
        .child(between(IconName::Close, cx))
        .child(
            stack()
                .child(node(
                    tr!("Your other files"),
                    tr!("Hidden until allowed"),
                    Look::Red,
                    cx,
                ))
                .child(node(
                    tr!("Other websites"),
                    tr!("Blocked until allowed"),
                    Look::Red,
                    cx,
                )),
        )
        .into_any_element()
}

/// MCP servers: the model uses an app through one, a music player for example.
pub(super) fn mcp_servers(cx: &mut App) -> AnyElement {
    drawing()
        .debug_selector(|| "mcp-diagram".into())
        .child(node(tr!("Model"), tr!("Picks a song"), Look::Plain, cx))
        .child(between(IconName::ArrowRight, cx))
        .child(node(
            tr!("MCP server"),
            tr!("The connection"),
            Look::Green,
            cx,
        ))
        .child(between(IconName::ArrowRight, cx))
        .child(node("OwnPlayer", tr!("Plays the music"), Look::Plain, cx))
        .into_any_element()
}

/// Boxes side by side, in the middle of the page.
fn drawing() -> Div {
    h_flex()
        .w_full()
        .flex_wrap()
        .justify_center()
        .gap(px(8.))
        .px(px(12.))
        .py(px(18.))
        .line_height(relative(1.4))
}

/// Boxes one above the other.
fn stack() -> Div {
    v_flex().flex_none().gap(px(8.))
}

/// A box: what it is, and a few words about it.
fn node(title: &'static str, about: &'static str, look: Look, cx: &App) -> Div {
    let (edge, fill) = look.colors(cx);
    v_flex()
        .w(px(158.))
        .flex_none()
        .px(px(12.))
        .py(px(8.))
        .rounded(px(8.))
        .border_1()
        .border_color(edge)
        .bg(fill)
        .text_center()
        .text_color(cx.theme().foreground)
        .child(div().text_ui().weight_medium().child(title))
        .child(
            div()
                .text_detail()
                .text_color(cx.theme().muted_foreground)
                .child(about),
        )
}

/// What is between two boxes: where it goes on, or that it doesn't.
fn between(icon: IconName, cx: &App) -> Icon {
    Icon::new(icon)
        .size(px(16.))
        .text_color(cx.theme().muted_foreground)
}

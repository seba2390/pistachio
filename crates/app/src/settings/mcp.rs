//! Settings → MCP servers: the servers online and on this computer, and how each is.

use gpui_kit::component::button::Button;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::setting::{SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mcp_servers::{Place, Server};
use widgets::{AppIcon, FadingText, QuietButton as _, buttons, light};

use crate::mcp::{Mcp, dialogs, icon, mcp};

pub(super) fn page() -> SettingPage {
    SettingPage::new("MCP servers")
        .icon(AppIcon::Plug)
        .topics([
            "Model Context Protocol",
            "connector",
            "integration",
            "add-on",
        ])
        .group(
            SettingGroup::new()
                .title("MCP servers")
                .topics([
                    "MCP",
                    "Model Context Protocol",
                    "connector",
                    "integration",
                    "plugin",
                    "extension",
                    "add-on",
                    "tools",
                    "service",
                    "connect",
                    "app",
                    "Hugging Face",
                    "Context7",
                    "Sculta",
                    "SolidCraft",
                    "Notion",
                    "Linear",
                    "Sentry",
                    "GitHub",
                    "Figma",
                    "Slack",
                    "Blender",
                    "3D",
                    "CAD",
                    "mcp.json",
                    "sign in",
                    "permission",
                    "always allow",
                ])
                .item(SettingItem::render(|_, window, cx| {
                    let mcp = mcp(cx);
                    // Asked once Settings is open and the page is seen.
                    cx.defer({
                        let mcp = mcp.clone();
                        move |cx| mcp.update(cx, Mcp::refresh)
                    });
                    // The server whose trash was pressed: removing it waits for a yes.
                    let removing =
                        window.use_keyed_state("mcp-removing", cx, |_, _| None::<String>);
                    list(&mcp, &removing, cx)
                })),
        )
}

fn list(mcp: &Entity<Mcp>, removing: &Entity<Option<String>>, cx: &App) -> AnyElement {
    let accent = widgets::theme::palette(cx).accent_icon;
    let muted = cx.theme().muted_foreground;
    let state = mcp.read(cx);
    let group = |place: Place, symbol: AppIcon, title: &'static str| {
        let rows: Vec<AnyElement> = state
            .servers()
            .iter()
            .filter(|server| server.place == place)
            .map(|server| row(server, mcp, removing, cx))
            .collect();
        (!rows.is_empty()).then(|| {
            v_flex()
                .w_full()
                .gap_2()
                .child(
                    h_flex()
                        .gap_1p5()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(muted)
                        .child(Icon::from(symbol).small())
                        .child(title),
                )
                .children(rows)
        })
    };
    v_flex()
        .w_full()
        .gap_4()
        .children(group(Place::Online, AppIcon::Globe, "Online"))
        .children(group(Place::Computer, AppIcon::Laptop, "On this computer"))
        .children(state.file_error().cloned().map(|error| {
            div()
                .text_sm()
                .text_color(widgets::theme::palette(cx).error)
                .child(error)
        }))
        .child(
            buttons()
                .child(
                    Button::new("mcp-add-server")
                        .form_other(cx)
                        .icon(Icon::from(IconName::Plus).text_color(accent))
                        .label("Add server…")
                        .on_click(|_, window, cx| dialogs::open_add(window, cx)),
                )
                .child(
                    Button::new("mcp-edit-json")
                        .form_other(cx)
                        .icon(Icon::from(AppIcon::SquarePen).text_color(accent))
                        .label("Edit mcp.json…")
                        .on_click(|_, window, cx| dialogs::open_json(window, cx)),
                ),
        )
        .into_any_element()
}

fn row(
    server: &Server,
    mcp: &Entity<Mcp>,
    removing: &Entity<Option<String>>,
    cx: &App,
) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let status = mcp.read(cx).status(server);
    let detail = match server.used_in() {
        Some(used) => format!("{} · {used}", server.detail),
        None => server.detail.clone(),
    };
    let id = server.id.clone();
    let card = Button::new(SharedString::from(format!("mcp:{id}")))
        .choice_card(false, cx)
        .accessibility_label(format!("{}, {detail}, {}", server.name, status.label()))
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .gap_2p5()
                .child(
                    icon(server.symbol)
                        .size(px(20.))
                        .flex_none()
                        .text_color(muted),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .items_start()
                        .child(FadingText::new(server.name.clone()))
                        .child(
                            div()
                                .w_full()
                                .text_xs()
                                .font_weight(FontWeight::NORMAL)
                                .text_color(muted)
                                .child(FadingText::new(detail)),
                        ),
                )
                .child(
                    h_flex()
                        .flex_none()
                        .gap_1p5()
                        .text_xs()
                        .text_color(muted)
                        .child(light(status.color(cx)))
                        .child(status.label()),
                )
                .child(Icon::new(IconName::ChevronRight).text_color(muted)),
        )
        .on_click({
            let id = id.clone();
            move |_, window, cx| dialogs::open_server(&id, window, cx)
        });
    let trash = Button::new(SharedString::from(format!("mcp-remove:{id}")))
        .quiet(cx)
        .small()
        .icon(Icon::from(AppIcon::Trash).text_color(muted))
        .accessibility_label(format!("Remove {}", server.name))
        .on_click({
            let (removing, id) = (removing.clone(), id.clone());
            move |_, _, cx| {
                removing.update(cx, |removing, cx| {
                    *removing = Some(id.clone());
                    cx.notify();
                });
            }
        });
    let asks = removing.read(cx).as_deref() == Some(id.as_str());
    v_flex()
        .w_full()
        .gap_1p5()
        .debug_selector(|| format!("mcp:{id}"))
        .child(
            h_flex()
                .w_full()
                .gap_1()
                .child(div().flex_1().min_w_0().child(card))
                .child(div().flex_none().child(trash)),
        )
        .when(asks, |this| this.child(confirm(server, mcp, removing, cx)))
        .into_any_element()
}

/// Asks before removing a server.
fn confirm(server: &Server, mcp: &Entity<Mcp>, removing: &Entity<Option<String>>, cx: &App) -> Div {
    let question = if mcp.read(cx).is_signed_in(&server.id) {
        format!("Remove {} and sign out of it?", server.name)
    } else if server.place == Place::Computer && server.config.is_some() {
        format!(
            "Remove {}? Its program stays on this computer.",
            server.name
        )
    } else {
        format!("Remove {}?", server.name)
    };
    let done = {
        let removing = removing.clone();
        move |cx: &mut App| {
            removing.update(cx, |removing, cx| {
                *removing = None;
                cx.notify();
            });
        }
    };
    let id = server.id.clone();
    h_flex()
        .w_full()
        .gap_2()
        .pl_2()
        .child(div().flex_1().min_w_0().text_xs().child(question))
        .child(
            Button::new(SharedString::from(format!("mcp-confirm:{id}")))
                .form_danger(cx)
                .label("Remove")
                .on_click({
                    let (mcp, done) = (mcp.clone(), done.clone());
                    move |_, window, cx| {
                        done(cx);
                        if let Err(error) = mcp.update(cx, |mcp, cx| mcp.remove(&id, cx)) {
                            window.push_notification(Notification::error(error), cx);
                        }
                    }
                }),
        )
        .child(
            Button::new(SharedString::from(format!("mcp-keep:{}", server.id)))
                .form_other(cx)
                .label("Keep")
                .on_click(move |_, _, cx| done(cx)),
        )
}

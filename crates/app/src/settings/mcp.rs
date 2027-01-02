//! Settings → MCP servers: the servers online and on this computer, and how each is.

use gpui_kit::component::UiText as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::setting::{SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, WindowExt as _, h_flex,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use i18n::tr;
use mcp_servers::catalog::BuiltIn;
use mcp_servers::{Place, Server};
use widgets::theme::palette;
use widgets::{AppIcon, FadingText, QuietButton as _, buttons, light};

use crate::mcp::{Mcp, Status, dialogs, icon, mcp};
use crate::ui::download::offline_aware;

pub(super) fn page() -> SettingPage {
    SettingPage::new(tr!("MCP servers"))
        .icon(AppIcon::Plug)
        .topics([
            "Model Context Protocol",
            "connector",
            "integration",
            "add-on",
        ])
        .description(tr!(
            "MCP servers connect the model to other apps and services, such as a music library \
             or a 3D program, so it can use them for you. Turn on the ones you want, for chats, \
             for Code or for both."
        ))
        .intro(|_, cx| super::diagrams::mcp_servers(cx))
        .group(
            SettingGroup::new()
                .title(tr!("MCP servers"))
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
                    "Zword",
                    "reverse engineering",
                    "decompiler",
                    "binary analysis",
                    "OwnPlayer",
                    "music",
                    "playlist",
                    "songs",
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
                    crate::app::online::refresh(cx);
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
    let accent = palette(cx).accent_icon;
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
                .gap_2p5()
                .child(
                    h_flex()
                        .gap_1p5()
                        .text_ui()
                        .weight_medium()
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
        .children(group(Place::Online, AppIcon::Globe, tr!("Online")))
        .children(group(
            Place::Computer,
            AppIcon::Laptop,
            tr!("On this computer"),
        ))
        .children(
            state
                .file_error()
                .cloned()
                .map(|error| div().text_ui().text_color(palette(cx).error).child(error)),
        )
        .child(
            buttons()
                .child(
                    Button::new("mcp-add-server")
                        .form_other(cx)
                        .icon(Icon::from(IconName::Plus).text_color(accent))
                        .label(tr!("Add server…"))
                        .on_click(|_, window, cx| dialogs::open_add(window, cx)),
                )
                .child(
                    Button::new("mcp-edit-json")
                        .form_other(cx)
                        .icon(Icon::from(AppIcon::Pencil).text_color(accent))
                        .label(tr!("Edit mcp.json…"))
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
    let installed = server.ready();
    // Greyed out while its program isn't here.
    let quiet = if installed { muted } else { palette(cx).subtle };
    // Its button to get it says the rest.
    let label = if installed {
        status.label()
    } else {
        Status::Off.label()
    };
    let detail = match server.used_in() {
        Some(used) => format!("{} · {used}", server.detail),
        None => server.detail.clone(),
    };
    let id = server.id.clone();
    let card = Button::new(SharedString::from(format!("mcp:{id}")))
        .choice_card(false, cx)
        .when(!installed, |card| card.border_color(cx.theme().border))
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
                        .text_color(quiet),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .items_start()
                        .when(!installed, |this| this.text_color(quiet))
                        .child(FadingText::new(server.name.clone()))
                        .child(
                            div()
                                .w_full()
                                .text_detail()
                                .weight_body()
                                .text_color(quiet)
                                .child(FadingText::new(detail)),
                        ),
                )
                .children(get_button(server, mcp, cx))
                .child(
                    h_flex()
                        .flex_none()
                        .gap_1p5()
                        .text_detail()
                        .text_color(muted)
                        .child(light(status.color(cx)))
                        .child(label),
                )
                .child(Icon::new(IconName::ChevronRight).text_color(quiet)),
        )
        .on_click({
            let id = id.clone();
            move |_, window, cx| dialogs::open_server(&id, window, cx)
        });
    let trash = Button::new(SharedString::from(format!("mcp-remove:{id}")))
        .quiet(cx)
        .small()
        .icon(Icon::from(AppIcon::Trash).text_color(muted))
        .accessibility_label(tr!("Remove {}", server.name))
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
                .gap_2()
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .child(card)
                        .children(server.built_in.map(|built_in| about(built_in, cx))),
                )
                .child(div().flex_none().child(trash)),
        )
        .when(server.is_sculta(), |this| {
            this.children(crate::mcp::sculta::progress(mcp, cx))
                .children(mcp.read(cx).sculta_error().cloned().map(|error| {
                    div()
                        .text_detail()
                        .text_color(palette(cx).error)
                        .child(error)
                }))
        })
        .when(server.is_zword(), |this| {
            this.children(crate::mcp::zword::progress(mcp, cx))
                .children(mcp.read(cx).zword_error().cloned().map(|error| {
                    div()
                        .text_detail()
                        .text_color(palette(cx).error)
                        .child(error)
                }))
        })
        .when(server.is_ownplayer(), |this| {
            this.children(crate::mcp::ownplayer::progress(mcp, cx))
                .children(mcp.read(cx).ownplayer_error().cloned().map(|error| {
                    div()
                        .text_detail()
                        .text_color(palette(cx).error)
                        .child(error)
                }))
        })
        .when(asks, |this| this.child(confirm(server, mcp, removing, cx)))
        .into_any_element()
}

/// Gets the program of a server that isn't on this computer: Pistachio downloads Sculta, Zword
/// and OwnPlayer, others have a page to get them from.
fn get_button(server: &Server, mcp: &Entity<Mcp>, cx: &App) -> Option<AnyElement> {
    if server.ready() {
        return None;
    }
    let state = mcp.read(cx);
    if server.is_sculta() {
        // While it is downloaded, a bar below says how far it is.
        state
            .sculta_download()
            .filter(|_| state.sculta_progress().is_none())?;
        let label = if state.sculta_checking() {
            tr!("Checking…")
        } else {
            tr!("Download")
        };
        let name = "Sculta";
        let button = offline_aware(
            Button::new("mcp-download")
                .icon(AppIcon::Download)
                .label(label)
                .accessibility_label(format!("{label}, {name}"))
                .outline()
                .xsmall()
                .disabled(state.sculta_checking()),
            cx,
        )
        .on_click(|_, window, cx| {
            // Not the card it is on.
            cx.stop_propagation();
            crate::mcp::sculta::ask_to_download(window, cx);
        });
        return Some(
            div()
                .flex_none()
                .debug_selector(|| "mcp-download".into())
                .child(button)
                .into_any_element(),
        );
    }
    if server.is_zword() && state.zword_download().is_some() && state.zword_progress().is_none() {
        let label = if state.zword_checking() {
            tr!("Checking…")
        } else {
            tr!("Download")
        };
        let name = "Zword";
        let button = offline_aware(
            Button::new("mcp-download-zword")
                .icon(AppIcon::Download)
                .label(label)
                .accessibility_label(format!("{label}, {name}"))
                .outline()
                .xsmall()
                .disabled(state.zword_checking()),
            cx,
        )
        .on_click(|_, window, cx| {
            cx.stop_propagation();
            crate::mcp::zword::ask_to_download(window, cx);
        });
        return Some(
            div()
                .flex_none()
                .debug_selector(|| "mcp-download-zword".into())
                .child(button)
                .into_any_element(),
        );
    }
    if server.is_ownplayer()
        && state.ownplayer_download().is_some()
        && state.ownplayer_progress().is_none()
    {
        let label = if state.ownplayer_checking() {
            tr!("Checking…")
        } else {
            tr!("Download")
        };
        let name = "OwnPlayer";
        let button = offline_aware(
            Button::new("mcp-download-ownplayer")
                .icon(AppIcon::Download)
                .label(label)
                .accessibility_label(format!("{label}, {name}"))
                .outline()
                .xsmall()
                .disabled(state.ownplayer_checking()),
            cx,
        )
        .on_click(|_, window, cx| {
            cx.stop_propagation();
            crate::mcp::ownplayer::ask_to_download(window, cx);
        });
        return Some(
            div()
                .flex_none()
                .debug_selector(|| "mcp-download-ownplayer".into())
                .child(button)
                .into_any_element(),
        );
    }
    let page = server.get()?;
    let button = Button::new(SharedString::from(format!("mcp-get:{}", server.id)))
        .icon(AppIcon::ExternalLink)
        .label(tr!("Get {}", server.name))
        .outline()
        .xsmall()
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            cx.open_url(page);
        });
    Some(div().flex_none().child(button).into_any_element())
}

/// The "i" on the corner of a built-in server's card: what the server is, and its page.
fn about(server: &'static BuiltIn, cx: &App) -> Div {
    const SIZE: f32 = 16.;
    let theme = cx.theme();
    let button = Button::new(SharedString::from(format!("mcp-about:{}", server.id)))
        .quiet(cx)
        .size(px(SIZE))
        .p_0()
        .rounded_full()
        // Over the card's edge.
        .bg(theme.background)
        .icon(
            Icon::from(IconName::Info)
                .size(px(SIZE))
                .text_color(theme.muted_foreground),
        )
        .accessibility_label(tr!("About {}", server.name));
    let popover = Popover::new(SharedString::from(format!("mcp-about-box:{}", server.id)))
        .anchor(Anchor::TopRight)
        .trigger(button)
        .w(px(320.))
        .content(move |_, _, cx| {
            let muted = cx.theme().muted_foreground;
            let blue = palette(cx).info;
            v_flex()
                .w_full()
                .gap_2()
                .text_size(px(13.))
                .line_height(relative(1.45))
                .children(server.about.iter().enumerate().map(|(ix, text)| {
                    div()
                        .w_full()
                        .when(ix > 0, |this| this.text_color(muted))
                        .child(i18n::of(text))
                }))
                .child(
                    h_flex().w_full().justify_center().child(
                        h_flex()
                            .id("mcp-about-site")
                            .debug_selector(|| "mcp-about-site".into())
                            .gap_1p5()
                            .cursor_pointer()
                            .text_color(blue)
                            .child(Icon::from(AppIcon::ExternalLink).size(px(14.)))
                            .child(server.site_label())
                            .hover(|style| style.underline())
                            .on_click(|_, _, cx| cx.open_url(server.site)),
                    ),
                )
        });
    div()
        .absolute()
        .top(px(-SIZE / 2.))
        .right(px(-SIZE / 2.))
        .debug_selector(|| format!("mcp-about:{}", server.id))
        .child(popover)
}

/// Asks before removing a server.
fn confirm(server: &Server, mcp: &Entity<Mcp>, removing: &Entity<Option<String>>, cx: &App) -> Div {
    let question = if mcp.read(cx).is_signed_in(&server.id) {
        tr!("Remove {} and sign out of it?", server.name)
    } else if server.is_sculta() && mcp.read(cx).has_downloaded_sculta() {
        tr!("Remove Sculta and delete its download?").to_owned()
    } else if server.is_zword() && mcp.read(cx).has_downloaded_zword() {
        tr!("Remove Zword and delete its download?").to_owned()
    } else if server.is_ownplayer() && mcp.read(cx).has_downloaded_ownplayer() {
        tr!("Remove OwnPlayer and delete its download?").to_owned()
    } else if server.place == Place::Computer && server.config.is_some() {
        tr!(
            "Remove {}? Its program stays on this computer.",
            server.name
        )
    } else {
        tr!("Remove {}?", server.name)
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
        .child(div().flex_1().min_w_0().text_detail().child(question))
        .child(
            Button::new(SharedString::from(format!("mcp-confirm:{id}")))
                .form_danger(cx)
                .label(tr!("Remove"))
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
                .label(tr!("Keep"))
                .on_click(move |_, _, cx| done(cx)),
        )
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::Root;
    use gpui_kit::{AppContext as _, Modifiers, TestAppContext, VisualTestContext};
    use shell_env::ChildEnv;
    use widgets::dialog::testing::{click, draw, is_open};

    use crate::app::config::AppConfig;
    use crate::app::settings::AppSettings;
    use crate::settings::view::SettingsView;

    #[gpui_kit::test]
    fn a_card_s_info_and_download_are_not_the_card(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let mut config = AppConfig::for_tests("/nonexistent/pi".into());
        config.mcp_dir = dir.path().join("mcp");
        // No program is on this computer.
        let path = dir.path().to_owned();
        config.child_env = ChildEnv::resolve(move || vec![("PATH".into(), path.into())]);
        config.child_env.vars();
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_kit::component::init(cx);
            cx.set_reduce_motion(true);
            cx.set_global(config);
            cx.set_global(AppSettings::default());
            crate::pi::search_server::init(cx);
            crate::stt::init(cx);
            crate::naming::init(cx);
            let hosts = cx.new(|_| crate::hosts::Hosts::for_tests(Vec::new()));
            cx.set_global(crate::hosts::HostsHandle(hosts));
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let page = cx.new(|cx| {
                let mut page = SettingsView::new(Vec::new(), window, cx);
                page.start_on_mcp();
                page
            });
            Root::new(page, window, cx)
        });
        draw(cx);
        let press = |id: &'static str, cx: &mut VisualTestContext| {
            let at = cx.debug_bounds(id).unwrap_or_else(|| panic!("no {id}"));
            cx.simulate_click(at.center(), Modifiers::none());
            draw(cx);
        };

        press("mcp-about:solidcraft", cx);
        press("mcp-about-site", cx);
        assert_eq!(cx.opened_url().as_deref(), Some("https://solidcraft.io"));
        assert!(!is_open(cx), "no window opened");

        press("mcp-download", cx);
        click("download-cancel", cx);
        assert!(!is_open(cx), "only the question was open");
    }
}

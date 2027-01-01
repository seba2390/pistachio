//! Settings → Tools: the tools the model gets in chats and in Code sessions on this computer, each
//! once, with a switch per mode for the optional ones, how much of the model's context they take,
//! and the text of Pistachio's own tools to edit. pi is asked when the page is first shown after
//! Settings opens (see [`pi_config::tools`]): a pi that keeps no session, launched like a
//! conversation of each mode, reports them and quits.
//!
//! MCP servers are a row each. Their switches are the **Use in Chat** and **Use in Code** of
//! Settings → MCP servers: both pages show and change the one [`crate::mcp::Mcp`].

use gpui_kit::component::UiText as _;
use i18n::tr;

mod catalog;
mod rows;
#[cfg(test)]
mod tests;
mod texts;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::setting::{SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mcp_servers::Server;
use pi_config::tools::{CHARS_PER_TOKEN, OPTIONAL_CODE_TOOLS, Text, Texts, Tool, parse};
use pi_rpc::ClientEvent;
use pi_rpc::protocol::ExtensionUiMethod;
use pi_sessions::Mode;

use crate::app::config::AppConfig;
use crate::app::settings::AppSettings;
use crate::mcp::Mcp;
use widgets::AppIcon;
use widgets::theme::palette;

pub(super) use catalog::tool_catalog;
use catalog::{
    Entry, Listing, Offer, Section, Switches, entries, every_message, mode_id, origin, ours,
    sandbox_on, summary, tokens,
};
use rows::{header, heading, server_row, small, tool_row};
use texts::{editable_text, model_text};

pub(super) fn page() -> SettingPage {
    SettingPage::new(tr!("Tools"))
        .icon(AppIcon::Wrench)
        .topics([
            "function",
            "capability",
            "ability",
            "plugin",
            "addon",
            "extension",
            "MCP",
            "tokens",
            "cost",
            "MCP server",
            "plugins",
            "browser",
            "integrations",
            "overhead",
            "add a tool",
            "remove a tool",
            "descriptions",
        ])
        .group(
            SettingGroup::new()
                .search_title(tr!("Tools in Chat and Code"))
                .about(tr!(
                    "What the model can use in each mode, and how much of its context that takes."
                ))
                .topics([
                    "web search",
                    "calculator",
                    "image",
                    "function",
                    "browse",
                    "internet",
                    "shell",
                    "terminal",
                    "console",
                    "command line",
                    "file",
                    "programming",
                    "plugin",
                    "addon",
                    "extension",
                    "MCP",
                    "enable",
                    "disable",
                    "commands",
                    "search files",
                    "switch off",
                    "remove",
                    "disable Python",
                    "create files",
                    "run commands",
                ])
                .item(
                    SettingItem::render(|_, window, cx| list(window, cx)).keywords([
                        "python",
                        "generate_image",
                        "web_search",
                        "web_fetch",
                        "read",
                        "bash",
                        "edit",
                        "write",
                        "grep",
                        "find",
                        "ls",
                        "codemode",
                        "monitor",
                        "request_user_help",
                        "help",
                        "sandbox",
                        "chat",
                        "code",
                        "tokens",
                        "context",
                        "Hugging Face",
                        "Context7",
                        "Sculta",
                        "Zword",
                        "OwnPlayer",
                        "SolidCraft",
                    ]),
                ),
        )
}

/// Every tool once, with how Chat and Code get it side by side: what they take with every
/// message, the tools by what they are for, then the MCP servers.
fn list(window: &mut Window, cx: &mut App) -> AnyElement {
    let catalog = tool_catalog(cx);
    catalog.update(cx, |catalog, cx| catalog.ask(cx));
    let mcp = crate::mcp::mcp(cx);
    // What the servers' tools take; asked once Settings is open and the page is seen.
    cx.defer({
        let mcp = mcp.clone();
        move |cx| mcp.update(cx, Mcp::refresh)
    });
    let code_tools = crate::pi::session::code_tools(cx);
    let switches = Switches {
        python: python_tool::enabled(&cx.global::<AppConfig>().python_dir),
        code_tools: &code_tools,
        help: crate::pi::session::help_tool(cx),
        sandbox: sandbox_on(cx),
        images: image_gen::chat_enabled(&cx.global::<AppConfig>().images_dir),
    };
    let app_dir = pi_sessions::app_dir();
    let (chat, code) = {
        let catalog = catalog.read(cx);
        (catalog.chat.clone(), catalog.code.clone())
    };
    let entries = entries(chat.tools(), code.tools(), &switches, app_dir.as_deref());
    // The fields of the tools being edited.
    let editing = catalog.read(cx).editing.clone();
    let mut edits: HashMap<String, Edit> = entries
        .iter()
        .filter(|entry| editing.contains(&entry.tool.name))
        .map(|entry| {
            catalog.update(cx, |catalog, cx| {
                let editor = catalog.editor(entry.tool, window, cx);
                let edit = Edit {
                    description: editor.description.clone(),
                    guidelines: editor.guidelines.clone(),
                };
                (entry.tool.name.clone(), edit)
            })
        })
        .collect();
    // Ones whose program isn't here can't be used: Settings → MCP servers gets it.
    let servers: Vec<Server> = mcp
        .read(cx)
        .servers()
        .iter()
        .filter(|server| server.ready())
        .cloned()
        .collect();
    let servers_in_code: usize = servers
        .iter()
        .filter(|server| server.code)
        .map(|server| {
            let tools = mcp.read(cx).offered_tools(&server.id);
            if server.described_in_code(tools.len()) {
                tools.iter().map(|tool| tool.chars).sum()
            } else {
                0
            }
        })
        .sum();
    let total = |listing: &Listing, mode: Mode, more: usize| match listing {
        Listing::Listed(_) => Some(every_message(&entries, mode) + more),
        Listing::Asking | Listing::Failed(_) => None,
    };
    let heads = [
        (tr!("Chat"), total(&chat, Mode::Chat, 0)),
        (tr!("Code"), total(&code, Mode::Code, servers_in_code)),
    ];
    let mut problems: Vec<String> = Vec::new();
    for listing in [&chat, &code] {
        if let Listing::Failed(error) = listing
            && !problems.contains(error)
        {
            problems.push(error.clone());
        }
    }
    let asking = [&chat, &code]
        .iter()
        .any(|listing| matches!(listing, Listing::Asking));
    let warning = palette(cx).warning;
    let muted = cx.theme().muted_foreground;
    let sections: Vec<AnyElement> = Section::ALL
        .into_iter()
        .filter_map(|section| {
            let rows: Vec<AnyElement> = entries
                .iter()
                .filter(|entry| entry.section == section)
                .map(|entry| {
                    let edit = edits.remove(&entry.tool.name);
                    tool_row(entry, edit, app_dir.as_deref(), cx)
                })
                .collect();
            (!rows.is_empty()).then(|| {
                let (icon, title) = section.heading();
                heading(icon, title, None, cx)
                    .children(rows)
                    .into_any_element()
            })
        })
        .collect();
    let servers: Vec<AnyElement> = servers
        .iter()
        .map(|server| server_row(server, &mcp, cx))
        .collect();
    v_flex()
        .w_full()
        .debug_selector(|| "tools-list".into())
        .child(header(heads, cx))
        .children(
            problems
                .into_iter()
                .map(|problem| small(div()).pt_3().text_color(warning).child(problem)),
        )
        .when(asking, |this| {
            this.child(
                small(div())
                    .pt_3()
                    .text_color(muted)
                    .child(tr!("Asking pi…")),
            )
        })
        .children(sections)
        .when(!servers.is_empty(), |this| {
            this.child(
                heading(
                    AppIcon::Plug.into(),
                    tr!("MCP servers"),
                    Some(tr!("· in a chat, turn allowed ones on with the plug")),
                    cx,
                )
                .children(servers),
            )
        })
        .into_any_element()
}

/// The fields of a Pistachio tool's text, while it is edited.
struct Edit {
    description: Entity<TextareaState>,
    guidelines: Entity<TextareaState>,
}

/// Turns Python or `generate_image` (chats), an optional Code tool or `request_user_help` on or
/// off. `generate_image` turned on without a model offers one.
fn switch_tool(mode: Mode, name: &str, on: bool, window: &mut Window, cx: &mut App) {
    match mode {
        Mode::Chat if name == image_gen::TOOL => {
            let dir = cx.global::<AppConfig>().images_dir.clone();
            if let Err(error) = image_gen::set_chat_enabled(&dir, on) {
                log::warn!(
                    "could not save the image tool setting in {}: {error}",
                    dir.display()
                );
            }
            tool_catalog(cx).update(cx, |_, cx| cx.notify());
        }
        Mode::Chat => {
            let dir = cx.global::<AppConfig>().python_dir.clone();
            if let Err(error) = python_tool::set_enabled(&dir, on) {
                log::warn!(
                    "could not save the Python setting in {}: {error}",
                    dir.display()
                );
            }
            tool_catalog(cx).update(cx, |_, cx| cx.notify());
        }
        Mode::Code if name == sandbox::help::TOOL => {
            AppSettings::update(cx, |settings| settings.help_tool = on);
            tool_catalog(cx).update(cx, |_, cx| cx.notify());
        }
        Mode::Code => {
            tool_catalog(cx).update(cx, |catalog, cx| catalog.set_code_tool(name, on, cx));
        }
    }
    if name == image_gen::TOOL
        && let Some(imaging) = crate::imaging::try_imaging(cx)
    {
        imaging.update(cx, |imaging, cx| imaging.ensure_server(cx));
        if on && !imaging.read(cx).any_ready(cx) {
            crate::imaging::ui::offer_models(window, cx);
        }
    }
}

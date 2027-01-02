use std::path::Path;

use gpui_kit::component::Root;
use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext};
use pi_config::tools::Tool;
use pi_sessions::Mode;
use shell_env::ChildEnv;
use widgets::dialog::testing::{click, draw, is_open};

use super::catalog::{
    Listing, Offer, Section, Switches, entries, guideline_lines, kept_listing, kept_path, offer,
    origin, summary, tokens, tools_take,
};

use super::servers_take;
use crate::app::config::AppConfig;
use crate::app::settings::AppSettings;
use crate::settings::view::SettingsView;

fn tool(name: &str, extension: Option<&str>, active: bool) -> Tool {
    Tool {
        name: name.into(),
        description: String::new(),
        guidelines: Vec::new(),
        schema: String::new(),
        parameters: Vec::new(),
        extension: extension.map(Into::into),
        active,
    }
}

#[test]
fn origins_are_named_plainly() {
    let app = Path::new("/home/me/.pi/agent/pistachio");
    let name = |extension| origin(&tool("t", extension, true), Some(app));
    assert_eq!(name(None), "pi");
    assert_eq!(
        name(Some("/home/me/.pi/agent/pistachio/python/extension.ts")),
        "Pistachio"
    );
    assert_eq!(name(Some("/home/me/.pi/agent/extensions/todo.ts")), "todo");
    assert_eq!(
        name(Some("/home/me/.pi/agent/extensions/mcp/index.ts")),
        "mcp"
    );
}

#[test]
fn how_tools_are_offered() {
    let none: &[String] = &[];
    let on: &[String] = &["grep".to_owned()];
    assert_eq!(
        offer(
            Mode::Chat,
            &tool("web_search", None, false),
            &switches(true, none)
        ),
        Some(Offer::WithWebSearch)
    );
    assert_eq!(
        offer(
            Mode::Chat,
            &tool("python", None, true),
            &switches(false, none)
        ),
        Some(Offer::Switch(false))
    );
    assert_eq!(
        offer(
            Mode::Chat,
            &tool("python", None, false),
            &switches(true, none)
        ),
        Some(Offer::Switch(true))
    );
    // Chats never offer pi's file tools, though pi lists them.
    assert_eq!(
        offer(
            Mode::Chat,
            &tool("read", None, false),
            &switches(true, none)
        ),
        None
    );
    // The optional Code tools follow their switches, whatever pi reported.
    assert_eq!(
        offer(Mode::Code, &tool("grep", None, false), &switches(true, on)),
        Some(Offer::Switch(true))
    );
    assert_eq!(
        offer(
            Mode::Code,
            &tool("codemode", None, true),
            &switches(true, on)
        ),
        Some(Offer::Switch(false))
    );
    assert_eq!(
        offer(Mode::Code, &tool("read", None, true), &switches(true, none)),
        Some(Offer::Always)
    );
    assert_eq!(
        offer(
            Mode::Code,
            &tool("powershell", None, false),
            &switches(true, none)
        ),
        None
    );
    assert!(Offer::Switch(true).counted() && !Offer::Switch(false).counted());
    assert!(Offer::Always.counted() && !Offer::WithWebSearch.counted());
}

fn switches(python: bool, code_tools: &[String]) -> Switches<'_> {
    Switches {
        python,
        code_tools,
        help: true,
        sandbox: true,
        images: false,
    }
}

/// `request_user_help` has a switch, and goes with every message only while the sandbox is
/// on too (pi reports it inactive when the sandbox is off).
#[test]
fn the_help_tool_needs_its_switch_and_the_sandbox() {
    let help = tool(sandbox::help::TOOL, Some("/x/sandbox/extension.ts"), false);
    let offered = |help_on, sandbox| {
        offer(
            Mode::Code,
            &help,
            &Switches {
                python: true,
                code_tools: &[],
                help: help_on,
                sandbox,
                images: false,
            },
        )
        .expect("offered in Code sessions")
    };
    let on = offered(true, true);
    assert!(on.counted());
    let no_sandbox = offered(true, false);
    assert!(!no_sandbox.counted());
    let off = offered(false, true);
    assert!(!off.counted());
    assert_eq!(offer(Mode::Chat, &help, &switches(true, &[])), None);
}

/// Each tool has one row, in its section, with how both modes get it; MCP servers' tools have none.
#[test]
fn every_tool_is_listed_once() {
    let app = Path::new("/app");
    let ours = Some("/app/x/extension.ts");
    let code = [
        tool("todo", Some("/x/todo.ts"), true),
        tool("generate_image", ours, false),
        tool("mcp__context7__query-docs", ours, true),
        tool(sandbox::monitor::TOOL, ours, false),
        tool("grep", None, false),
        tool(sandbox::help::TOOL, ours, true),
        tool("read", None, true),
    ];
    let chat = [
        tool("python", ours, true),
        tool("read", None, false),
        tool("generate_image", ours, false),
        tool("web_search", ours, false),
    ];
    let entries = entries(&chat, &code, &switches(true, &[]), Some(app));
    let rows: Vec<_> = entries
        .iter()
        .map(|entry| {
            (
                entry.tool.name.as_str(),
                entry.section,
                entry.chat,
                entry.code,
            )
        })
        .collect();
    let off = Some(Offer::Switch(false));
    let help = Some(Offer::WithSandbox {
        on: true,
        sandbox: true,
    });
    assert_eq!(
        rows,
        [
            ("read", Section::Files, None, Some(Offer::Always)),
            ("grep", Section::Files, None, off),
            ("web_search", Section::Web, Some(Offer::WithWebSearch), None),
            ("python", Section::Web, Some(Offer::Switch(true)), None),
            ("generate_image", Section::Web, off, off),
            (sandbox::help::TOOL, Section::Helpers, None, help),
            (sandbox::monitor::TOOL, Section::Helpers, None, off),
            ("todo", Section::Extensions, None, Some(Offer::Always)),
        ]
    );
    // Only what goes along with every message; the names are all these tools have.
    let chat = tools_take(&entries, Mode::Chat);
    assert_eq!(chat.tools, "python".len());
    assert_eq!(chat.web, "web_search".len());
    assert_eq!(chat.most, "pythonweb_searchgenerate_image".len());
    assert_eq!(
        tools_take(&entries, Mode::Code).tools,
        "read".len() + sandbox::help::TOOL.len() + "todo".len()
    );
}

#[test]
fn edited_guidelines_are_one_per_line() {
    assert_eq!(
        guideline_lines("  Use it.\n\n- Not this way \n"),
        ["Use it.", "- Not this way"]
    );
    assert_eq!(guideline_lines("\n \n"), Vec::<String>::new());
}

#[test]
fn summaries_are_ours_or_the_first_sentence() {
    assert_eq!(summary(&tool("edit", None, true)), "Changes part of a file");
    let mut other = tool("todo", Some("/x/todo.ts"), true);
    other.description = "Keeps a list. Use it to plan.\nMore.".into();
    assert_eq!(summary(&other), "Keeps a list.");
}

#[test]
fn sizes_read_easily() {
    assert_eq!(tokens(10), "3");
    assert_eq!(tokens(4_800), "1.2k");
}

/// pi's last report shows at once; one that is missing or can't be read means asking pi.
#[test]
fn the_last_report_is_shown_until_pi_answers() {
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(
        kept_listing(dir.path(), Mode::Chat),
        Listing::Asking
    ));
    std::fs::write(
        kept_path(dir.path(), Mode::Chat),
        r#"[{"name":"web_search","path":"builtin:web_search","active":true}]"#,
    )
    .unwrap();
    match kept_listing(dir.path(), Mode::Chat) {
        Listing::Listed(tools) => assert_eq!(tools[0].name, "web_search"),
        other => panic!("expected the kept tools, got {other:?}"),
    }
    assert!(matches!(
        kept_listing(dir.path(), Mode::Code),
        Listing::Asking
    ));
    std::fs::write(kept_path(dir.path(), Mode::Code), "not json").unwrap();
    assert!(matches!(
        kept_listing(dir.path(), Mode::Code),
        Listing::Asking
    ));
}

/// The servers' switches are those of Settings → MCP servers: a change on either page is one on
/// both, and a program of this computer is let into chats only after a yes.
#[gpui_kit::test]
fn servers_are_switched_here_and_in_their_own_page(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut config = AppConfig::for_tests("/nonexistent/pi".into());
    config.mcp_dir = dir.path().join("mcp");
    config.tools_dir = dir.path().join("tools");
    let agent = config.mcp_dir.join("agent");
    std::fs::create_dir_all(&agent).unwrap();
    std::fs::write(
        agent.join("mcp.json"),
        r#"{"mcpServers": {"cad": {"command": "/opt/cad", "enabled": false}}}"#,
    )
    .unwrap();
    // No program is on this computer.
    let path = dir.path().to_owned();
    config.child_env = ChildEnv::resolve(move || vec![("PATH".into(), path.into())]);
    config.child_env.vars();
    let cx = open(config, cx);
    draw(cx);
    let used = |id: &str, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let mcp = crate::mcp::mcp(cx);
            let server = mcp.read(cx).server(id).unwrap();
            (server.chat, server.code)
        })
    };

    // Once pi answered: more tools than Code sessions are told about.
    let tools: Vec<_> = (0..21)
        .map(|ix| mcp_servers::Tool {
            name: format!("tool_{ix}"),
            reads: true,
            chars: 100,
        })
        .collect();
    let taken = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let mcp = crate::mcp::mcp(cx);
            mcp.update(cx, |mcp, _| mcp.answer_for_tests("cad", tools.clone()));
            let mcp = mcp.read(cx);
            let take = |mode| servers_take(mcp.servers(), mcp, mode).0;
            (take(Mode::Chat), take(Mode::Code))
        })
    };

    click("tool-switch-code-mcp:context7", cx);
    assert_eq!(used("context7", cx), (false, true));
    // Turned on in the server's window, it is on here: pressing it turns it off.
    cx.update(|_, cx| {
        let mcp = crate::mcp::mcp(cx);
        mcp.update(cx, |mcp, cx| mcp.set_chat("context7", true, cx))
            .unwrap();
    });
    draw(cx);
    click("tool-switch-chat-mcp:context7", cx);
    assert_eq!(used("context7", cx), (false, true));

    click("tool-switch-chat-mcp:cad", cx);
    assert!(is_open(cx));
    assert_eq!(used("cad", cx), (false, false));
    assert_eq!(taken(cx), (0, 0));
    click("mcp-chat-on", cx);
    assert_eq!(used("cad", cx), (true, false));
    // Its tools count for Chat at once. Code searches for that many, so they take nothing there.
    assert_eq!(taken(cx), (2100, 0));
    click("tool-switch-code-mcp:cad", cx);
    assert_eq!(used("cad", cx), (true, true));
    assert_eq!(taken(cx), (2100, 0));

    // Its row opens its window, for what each of its tools may do.
    let line = cx.debug_bounds("tool-mcp:cad").unwrap();
    cx.simulate_click(line.center(), gpui_kit::Modifiers::default());
    draw(cx);
    click("tool-permissions-cad", cx);
    assert!(is_open(cx));
    assert!(
        cx.debug_bounds("tool-mcp:sculta").is_none(),
        "its program isn't here"
    );
}

fn prepare(config: AppConfig, cx: &mut gpui_kit::App) {
    gpui_kit::component::init(cx);
    cx.set_reduce_motion(true);
    cx.set_global(config);
    cx.set_global(AppSettings::default());
    crate::pi::search_server::init(cx);
    crate::stt::init(cx);
    crate::naming::init(cx);
    let hosts = cx.new(|_| crate::hosts::Hosts::for_tests(Vec::new()));
    cx.set_global(crate::hosts::HostsHandle(hosts));
}

fn page(window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) -> gpui_kit::Entity<SettingsView> {
    cx.new(|cx| {
        let mut page = SettingsView::new(Vec::new(), window, cx);
        page.start_on_tools();
        page
    })
}

/// The Tools page in a window.
fn open(config: AppConfig, cx: &mut TestAppContext) -> &mut VisualTestContext {
    cx.executor().allow_parking();
    cx.update(|cx| prepare(config, cx));
    let (_, cx) = cx.add_window_view(|window, cx| {
        let page = page(window, cx);
        Root::new(page, window, cx)
    });
    cx
}

/// The cards say what a switch changed, and a slim row takes their place once they are scrolled away.
#[gpui_kit::test]
fn the_cards_show_a_change_and_stay_as_a_slim_row(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut config = AppConfig::for_tests("/nonexistent/pi".into());
    config.mcp_dir = dir.path().join("mcp");
    config.tools_dir = dir.path().join("tools");
    config.python_dir = dir.path().join("python");
    let cx = open(config, cx);
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1100.), gpui_kit::px(1400.)));
    cx.run_until_parked();
    // As if pi had answered.
    let mut python = tool("python", None, true);
    python.description = "x".repeat(394);
    let code: Vec<Tool> = ["read", "bash", "edit", "write", "grep", "find", "ls"]
        .map(|name| tool(name, None, true))
        .into();
    cx.update(|_, cx| {
        super::tool_catalog(cx).update(cx, |catalog, cx| {
            catalog.chat = Listing::Listed(vec![python]);
            catalog.code = Listing::Listed(code);
            cx.notify();
        });
    });
    draw(cx);
    let change = |mode, cx: &mut VisualTestContext| {
        cx.update(|_, cx| super::tool_catalog(cx).read(cx).change(mode))
    };
    assert_eq!(change(Mode::Chat, cx), None, "no switch was pressed");
    click("tool-switch-chat-python", cx);
    draw(cx);
    let first = change(Mode::Chat, cx).unwrap();
    assert_eq!(first.abs(), 400);
    click("tool-switch-chat-python", cx);
    draw(cx);
    assert_eq!(change(Mode::Chat, cx), Some(-first));
    assert_eq!(change(Mode::Code, cx), None);

    // Too small for all of the rows.
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1100.), gpui_kit::px(500.)));
    draw(cx);
    assert!(cx.debug_bounds("tools-slim").is_none());
    let card = cx.debug_bounds("tools-card-chat").unwrap();
    let scroll = |by: f32, cx: &mut VisualTestContext| {
        cx.simulate_event(gpui_kit::ScrollEvent {
            position: card.center(),
            delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(
                gpui_kit::px(0.),
                gpui_kit::px(by),
            )),
            ..Default::default()
        });
        cx.run_until_parked();
        draw(cx);
    };
    scroll(-200., cx);
    let slim = cx.debug_bounds("tools-slim").expect("the slim row");
    assert!(slim.top() <= card.top(), "at the top of the page");
    scroll(200., cx);
    assert!(cx.debug_bounds("tools-slim").is_none());
}

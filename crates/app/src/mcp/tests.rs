//! The store and its windows, against a folder of their own and no pi.

use std::path::Path;

use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use mcp_servers::file::Edited;
use mcp_servers::{Known, Permission, State, Tool};
use pretty_assertions::assert_eq;
use shell_env::ChildEnv;
use widgets::dialog::testing::{click, draw, is_open, press, window};

use super::{Mcp, Settings, Status, dialogs, mcp};
use crate::app::config::AppConfig;

fn start(cx: &mut TestAppContext) -> (tempfile::TempDir, Entity<Mcp>) {
    let dir = tempfile::tempdir().unwrap();
    let mut config = AppConfig::for_tests("/nonexistent/pi".into());
    config.mcp_dir = dir.path().to_owned();
    // The programs of this computer: only Node.js.
    let bin = dir.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    let node = if cfg!(windows) { "node.exe" } else { "node" };
    std::fs::write(bin.join(node), "").unwrap();
    config.child_env = ChildEnv::resolve(move || vec![("PATH".into(), bin.into())]);
    // They are there from the start.
    config.child_env.vars();
    let mcp = cx.update(|cx| {
        cx.set_global(config);
        mcp(cx)
    });
    (dir, mcp)
}

fn file(dir: &tempfile::TempDir) -> serde_json::Value {
    let text = std::fs::read_to_string(dir.path().join("agent/mcp.json")).unwrap_or_default();
    serde_json::from_str::<serde_json::Value>(&text).unwrap_or_default()["mcpServers"].take()
}

fn connected(mcp: &mut Mcp, id: &str) {
    let tools = [("search_pages", true), ("delete_page", false)]
        .map(|(name, reads)| Tool {
            name: name.into(),
            reads,
            chars: 0,
        })
        .to_vec();
    mcp.asking.clear();
    mcp.known.insert(
        id.into(),
        Known {
            state: State::Connected,
            tools,
            error: None,
        },
    );
}

#[gpui_kit::test]
fn a_built_in_server_is_written_once_it_is_used(cx: &mut TestAppContext) {
    let (dir, mcp) = start(cx);
    mcp.update(cx, |mcp, cx| {
        let server = mcp.server("context7").unwrap().clone();
        assert_eq!(mcp.status(&server), Status::Off);
        assert_eq!(file(&dir), serde_json::Value::Null);

        // For chats only: pi leaves it alone elsewhere.
        mcp.set_chat("context7", true, cx).unwrap();
        assert_eq!(file(&dir)["context7"]["enabled"], false);
        let server = mcp.server("context7").unwrap().clone();
        assert_eq!(server.used_in(), Some("Chat only"));
        assert_eq!(mcp.status(&server), Status::Connecting);

        mcp.set_code("context7", true, cx).unwrap();
        assert_eq!(file(&dir)["context7"].get("enabled"), None);
        connected(mcp, "context7");
        let server = mcp.server("context7").unwrap().clone();
        assert_eq!(server.used_in(), Some("Chat and Code"));
        assert_eq!(mcp.status(&server), Status::Connected);

        // Off in one folder.
        let (here, there) = (Path::new("/here"), Path::new("/there"));
        mcp.set_in_folder(here, "context7", false, cx).unwrap();
        assert!(!mcp.on_in(here, &server) && mcp.on_in(there, &server));
    });
}

#[gpui_kit::test]
fn adding_editing_and_removing(cx: &mut TestAppContext) {
    let (dir, mcp) = start(cx);
    mcp.update(cx, |mcp, cx| {
        assert!(mcp.add("", cx).is_err());
        assert_eq!(mcp.add("mcp.notion.com/mcp", cx).unwrap(), ["notion"]);
        assert_eq!(mcp.add("uvx blender-mcp", cx).unwrap(), ["blender"]);
        let used = |mcp: &Mcp, id: &str| mcp.server(id).unwrap().used_in();
        assert_eq!(used(mcp, "notion"), Some("Chat and Code"));
        assert_eq!(used(mcp, "blender"), Some("Code only"));

        let mut edited = Edited::of(
            "notion",
            mcp.server("notion").unwrap().config.as_ref().unwrap(),
        );
        edited.name = "work".into();
        mcp.edit("notion", &edited, cx).unwrap();
        assert_eq!(used(mcp, "work"), Some("Chat and Code"));
        assert!(mcp.server("notion").is_none());

        mcp.remove("work", cx).unwrap();
        mcp.remove("sculta", cx).unwrap();
        assert!(mcp.server("work").is_none() && mcp.server("sculta").is_none());
        assert!(file(&dir).get("work").is_none() && file(&dir).get("blender").is_some());
        // Settings opened anew: it stays out of the list.
        assert!(!Settings::load(dir.path()).chat("work"));
        assert!(Settings::load(dir.path()).hidden("sculta"));
    });
}

#[gpui_kit::test]
fn a_broken_file_is_never_replaced(cx: &mut TestAppContext) {
    let (dir, mcp) = start(cx);
    let path = dir.path().join("agent/mcp.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "{ oops").unwrap();
    mcp.update(cx, |mcp, cx| {
        mcp.reload(cx);
        assert!(mcp.file_error().unwrap().contains("mcp.json has a problem"));
        assert!(mcp.add("mcp.notion.com/mcp", cx).is_err());
        assert!(mcp.set_code("context7", true, cx).is_err());
    });
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ oops");
}

#[gpui_kit::test]
fn without_pi_a_server_says_why(cx: &mut TestAppContext) {
    let (_dir, mcp) = start(cx);
    mcp.update(cx, |mcp, cx| mcp.set_code("context7", true, cx).unwrap());
    cx.run_until_parked();
    mcp.read_with(cx, |mcp, _| {
        let server = mcp.server("context7").unwrap();
        let Status::Failed(error) = mcp.status(server) else {
            panic!("{:?}", mcp.status(server));
        };
        assert!(error.contains("Could not start pi"), "{error}");
    });
}

fn open(cx: &mut VisualTestContext, id: &'static str) {
    cx.update(|window, cx| dialogs::open_server(id, window, cx));
    draw(cx);
}

#[gpui_kit::test]
fn the_window_of_a_server(cx: &mut TestAppContext) {
    let (_dir, mcp) = start(cx);
    mcp.update(cx, |mcp, cx| {
        mcp.set_code("context7", true, cx).unwrap();
        connected(mcp, "context7");
    });
    let cx = window(cx);
    open(cx, "context7");
    assert!(is_open(cx));
    // A service online is used in chats right away.
    click("mcp-chat", cx);
    let permissions = |cx: &mut VisualTestContext| {
        mcp.read_with(cx, |mcp, _| {
            let tools = mcp.permissions("context7");
            tools.into_iter().map(|(_, one)| one).collect::<Vec<_>>()
        })
    };
    // Search pages only reads, Delete page doesn't.
    assert_eq!(permissions(cx), [Permission::Allow, Permission::Ask]);
    click("mcp-tool:search_pages:off", cx);
    click("mcp-group:change:allow", cx);
    assert_eq!(permissions(cx), [Permission::Off, Permission::Allow]);
    click("mcp-group:read:ask", cx);
    click("mcp-tool:delete_page:off", cx);
    assert_eq!(permissions(cx), [Permission::Ask, Permission::Off]);
    mcp.read_with(cx, |mcp, _| {
        let server = mcp.server("context7").unwrap();
        assert!(server.chat && server.code);
    });
    // Its fields, saved with Enter.
    click("mcp-edit", cx);
    click("mcp-save", cx);
    assert!(is_open(cx));
}

#[gpui_kit::test]
fn a_program_is_let_into_chats_after_a_question(cx: &mut TestAppContext) {
    let (_dir, mcp) = start(cx);
    mcp.update(cx, |mcp, cx| {
        mcp.add("uvx blender-mcp", cx).unwrap();
        connected(mcp, "blender");
    });
    let cx = window(cx);
    let chat = |cx: &mut VisualTestContext| {
        mcp.read_with(cx, |mcp, _| mcp.server("blender").unwrap().chat)
    };
    open(cx, "blender");
    click("mcp-chat", cx);
    assert!(!chat(cx));
    click("mcp-chat-cancel", cx);
    assert!(!chat(cx) && is_open(cx));
    click("mcp-chat", cx);
    click("mcp-chat-on", cx);
    assert!(chat(cx) && is_open(cx));
    // Off needs no question.
    click("mcp-chat", cx);
    assert!(!chat(cx));
}

/// "Always" in a chat shows here, and choosing something else takes it back.
#[gpui_kit::test]
fn always_is_taken_back_in_settings(cx: &mut TestAppContext) {
    let (dir, mcp) = start(cx);
    mcp.update(cx, |mcp, cx| {
        connected(mcp, "context7");
        let always = dir.path().join(mcp_servers::settings::ALWAYS_FILE);
        std::fs::write(&always, r#"{"context7": ["delete_page"]}"#).unwrap();
        assert_eq!(mcp.permissions("context7")[1].1, Permission::Allow);
        mcp.set_permission("context7", &["delete_page".into()], Permission::Ask, cx)
            .unwrap();
        assert_eq!(mcp.permissions("context7")[1].1, Permission::Ask);
    });
}

#[gpui_kit::test]
fn adding_from_the_window(cx: &mut TestAppContext) {
    let (_dir, mcp) = start(cx);
    let cx = window(cx);
    cx.update(dialogs::open_add);
    draw(cx);
    // Nothing pasted yet: it says so and stays.
    press("enter", cx);
    assert!(is_open(cx));
    cx.simulate_input("mcp.linear.app/mcp");
    press("enter", cx);
    mcp.read_with(cx, |mcp, _| assert!(mcp.server("linear").is_some()));
}

#[gpui_kit::test]
fn a_removed_sculta_can_be_downloaded_again(cx: &mut TestAppContext) {
    let (dir, mcp) = start(cx);
    let script = dir.path().join("sculta/app/bin/sculta-mcp.mjs");
    std::fs::create_dir_all(script.parent().unwrap()).unwrap();
    std::fs::write(&script, "").unwrap();
    mcp.update(cx, |mcp, cx| {
        mcp.reload(cx);
        mcp.set_code("sculta", true, cx).unwrap();
        assert_eq!(file(&dir)["sculta"]["command"], "node");

        mcp.remove("sculta", cx).unwrap();
        assert!(!dir.path().join("sculta").exists());
        assert!(file(&dir).get("sculta").is_none());
        let server = mcp.server("sculta").expect("it stays in the list");
        assert!(server.off() && !mcp.has_downloaded_sculta());
    });
}

#[gpui_kit::test]
fn zword_stays_off_until_enabled_and_can_be_downloaded_again(cx: &mut TestAppContext) {
    let (dir, mcp) = start(cx);
    let executable = dir.path().join("zword/app").join(if cfg!(windows) {
        "zword-mcp.exe"
    } else {
        "zword-mcp"
    });
    mcp.read_with(cx, |mcp, _| {
        let server = mcp.server("zword").expect("built-in");
        assert!(server.off() && !server.saved);
        assert_eq!(mcp.status(server), Status::NotInstalled);
    });
    std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
    std::fs::write(&executable, "").unwrap();
    mcp.update(cx, |mcp, cx| {
        mcp.reload(cx);
        assert!(mcp.server("zword").unwrap().off());
        mcp.set_code("zword", true, cx).unwrap();
        assert_eq!(
            file(&dir)["zword"]["command"],
            executable.to_string_lossy().as_ref()
        );
        assert_eq!(file(&dir)["zword"]["args"][1], ".");
        let store = dir.path().join("zword/store");
        assert_eq!(
            file(&dir)["zword"]["args"][3],
            dir.path()
                .join("zword")
                .join("store")
                .to_string_lossy()
                .as_ref()
        );
        std::fs::create_dir_all(&store).unwrap();
        mcp.remove("zword", cx).unwrap();
        assert!(!executable.exists() && !store.exists());
        assert!(file(&dir).get("zword").is_none());
        let server = mcp.server("zword").expect("it stays in the list");
        assert!(server.off() && !server.ready());
    });
}

#[gpui_kit::test]
fn ownplayer_stays_off_until_enabled_and_can_be_downloaded_again(cx: &mut TestAppContext) {
    let (dir, mcp) = start(cx);
    let executable = dir
        .path()
        .join("ownplayer/app")
        .join(if cfg!(target_os = "macos") {
            "OwnPlayer.app/Contents/MacOS/ownplayer"
        } else {
            "bin/ownplayer"
        });
    mcp.read_with(cx, |mcp, _| {
        let server = mcp.server("ownplayer").expect("built-in");
        assert!(server.off() && !server.saved);
        assert_eq!(mcp.status(server), Status::NotInstalled);
    });
    std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
    std::fs::write(&executable, "").unwrap();
    mcp.update(cx, |mcp, cx| {
        mcp.reload(cx);
        assert!(mcp.server("ownplayer").unwrap().off());
        mcp.set_code("ownplayer", true, cx).unwrap();
        assert_eq!(
            file(&dir)["ownplayer"]["command"],
            executable.to_string_lossy().as_ref()
        );
        assert_eq!(file(&dir)["ownplayer"]["args"][0], "--mcp");
        mcp.remove("ownplayer", cx).unwrap();
        assert!(!executable.exists() && !dir.path().join("ownplayer").exists());
        assert!(file(&dir).get("ownplayer").is_none());
        let server = mcp.server("ownplayer").expect("it stays in the list");
        assert!(server.off() && !server.ready());
    });
}

/// Only what Pistachio downloaded can be updated here, and its settings stay.
#[gpui_kit::test]
fn a_downloaded_server_can_be_updated(cx: &mut TestAppContext) {
    let (dir, mcp) = start(cx);
    let script = dir.path().join("sculta/app/bin/sculta-mcp.mjs");
    std::fs::create_dir_all(script.parent().unwrap()).unwrap();
    std::fs::write(&script, "").unwrap();
    mcp.update(cx, |mcp, cx| {
        mcp.reload(cx);
        mcp.set_code("sculta", true, cx).unwrap();
        connected(mcp, "sculta");
        mcp.set_permission("sculta", &["delete_page".into()], Permission::Off, cx)
            .unwrap();
        mcp.updated("sculta", cx);
        let server = mcp.server("sculta").unwrap().clone();
        assert_eq!(mcp.status(&server), Status::Connecting);
        assert_eq!(mcp.permissions("sculta")[1].1, Permission::Off);
        mcp.add("uvx blender-mcp", cx).unwrap();
    });
    let cx = window(cx);
    open(cx, "sculta");
    assert!(cx.debug_bounds("mcp-update").is_some());
    cx.update(|window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.close_dialog(cx);
    });
    open(cx, "blender");
    assert!(cx.debug_bounds("mcp-update").is_none());
}

/// Settings from when a server could be told never to ask: a tool that comes later does.
#[gpui_kit::test]
fn a_tool_an_update_adds_asks(cx: &mut TestAppContext) {
    let (dir, mcp) = start(cx);
    let settings = r#"{"servers": {"context7": {"chat": false, "ask": false}}}"#;
    std::fs::write(dir.path().join("settings.json"), settings).unwrap();
    mcp.update(cx, |mcp, _| {
        mcp.settings = Settings::load(dir.path());
        connected(mcp, "context7");
        mcp.settle_permissions();
        mcp.known.get_mut("context7").unwrap().tools.push(Tool {
            name: "wipe".into(),
            reads: false,
            chars: 0,
        });
        let permissions: Vec<_> = mcp
            .permissions("context7")
            .into_iter()
            .map(|(_, one)| one)
            .collect();
        use Permission::{Allow, Ask};
        assert_eq!(permissions, [Allow, Allow, Ask]);
    });
}

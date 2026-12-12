use deepsearch::config::BackendKind;
use gpui_kit::component::Root;
use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext};

use super::{AppConfig, AppSettings, SettingsView, choose_service, update_web, web_config};
use std::path::{Path, PathBuf};
// Only for the tests of the SearXNG that can be downloaded.
#[cfg(any(target_os = "macos", target_os = "linux"))]
use super::{download_cancelled, search_server};
use widgets::dialog::testing as dialog;

/// The Web search page, with its settings in `dir`.
fn open<'a>(dir: &Path, cx: &'a mut TestAppContext) -> &'a mut VisualTestContext {
    open_with("/nonexistent/pi".into(), dir, cx)
}

fn open_with<'a>(pi: PathBuf, dir: &Path, cx: &'a mut TestAppContext) -> &'a mut VisualTestContext {
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::component::init(cx);
        cx.set_reduce_motion(true);
        let mut config = AppConfig::for_tests(pi);
        config.deepsearch_dir = dir.to_path_buf();
        cx.set_global(config);
        cx.set_global(AppSettings::default());
        crate::pi::search_server::init(cx);
        crate::stt::init(cx);
        crate::naming::init(cx);
        let hosts = cx.new(|_| crate::hosts::Hosts::for_tests(Vec::new()));
        cx.set_global(crate::hosts::HostsHandle(hosts));
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = SettingsView::new(Vec::new(), window, cx);
            view.start_on_web_search();
            view
        });
        Root::new(view, window, cx)
    });
    cx.run_until_parked();
    cx
}

/// Scrolling over a long list on the Sandboxing page moves the list, not the page.
#[gpui_kit::test]
fn a_long_list_scrolls_by_itself(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("temp dir");
    let settings = sandbox::Settings {
        tool_folders: false,
        allowed: (0..8)
            .map(|n| sandbox::Allowed::new(format!("~/folder-{n}"), false))
            .collect(),
        ..sandbox::Settings::default()
    };
    settings.save(dir.path()).expect("save");
    cx.executor().allow_parking();
    cx.update(|cx| {
        gpui_kit::component::init(cx);
        cx.set_reduce_motion(true);
        let mut config = AppConfig::for_tests("/nonexistent/pi".into());
        config.deepsearch_dir = dir.path().to_path_buf();
        config.sandbox_dir = dir.path().to_path_buf();
        cx.set_global(config);
        cx.set_global(AppSettings::default());
        crate::pi::search_server::init(cx);
        crate::stt::init(cx);
        crate::naming::init(cx);
        let hosts = cx.new(|_| crate::hosts::Hosts::for_tests(Vec::new()));
        cx.set_global(crate::hosts::HostsHandle(hosts));
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = SettingsView::new(Vec::new(), window, cx);
            view.start_on_security();
            view
        });
        Root::new(view, window, cx)
    });
    // Short enough that the page scrolls too, tall enough to show the whole list.
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1100.), gpui_kit::px(950.)));
    cx.run_until_parked();
    let bounds = cx
        .debug_bounds("sandbox-allowed")
        .expect("the list is drawn");
    let over = gpui_kit::point(bounds.center().x, bounds.bottom() - gpui_kit::px(80.));
    let offset = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            crate::pi::security::existing(cx)
                .and_then(|s| s.read(cx).list_offsets.get("sandbox-allowed").copied())
                .unwrap_or(0.)
        })
    };
    for _ in 0..3 {
        cx.simulate_event(gpui_kit::ScrollEvent {
            position: over,
            delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(
                gpui_kit::px(0.),
                gpui_kit::px(-40.),
            )),
            ..Default::default()
        });
        cx.run_until_parked();
    }
    assert!(
        (offset(cx) - 120.).abs() < 0.01,
        "scrolling down moved the list by as much"
    );
    let after = cx
        .debug_bounds("sandbox-allowed")
        .expect("the list is drawn");
    assert_eq!(after.origin, bounds.origin, "the page stayed where it was");
}

/// Every model pi has can be the startup model, also when there is no session.
#[cfg(unix)]
#[gpui_kit::test]
fn the_startup_models_do_not_need_a_session(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let pi = dir.path().join("pi");
    std::fs::write(
        &pi,
        "#!/bin/sh\n[ \"$1\" = --list-models ] || exit 1\n\
         echo 'provider  model    context  max-out  thinking  images'\n\
         echo 'test-box  model-a  262.1K   32.8K    yes       yes   '\n\
         echo 'test-box  model-b  1.0M     65.5K    yes       yes   '\n",
    )
    .unwrap();
    std::fs::set_permissions(&pi, std::fs::Permissions::from_mode(0o755)).unwrap();
    let cx = open_with(pi, dir.path(), cx);
    let values: Vec<String> = cx.update(|window, cx| {
        let root = window.root::<Root>().flatten().unwrap();
        let view = root.read(cx).view().clone();
        let view = view.downcast::<SettingsView>().unwrap();
        let models = &view.read(cx).models;
        models.iter().map(|(value, _)| value.to_string()).collect()
    });
    assert_eq!(values, ["test-box/model-a", "test-box/model-b"]);
}

/// Choosing a search service shows what it needs, and only that, right away; the others
/// keep what was entered.
#[gpui_kit::test]
fn only_the_chosen_search_service_is_shown(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let cx = open(dir.path(), cx);
    for (backend, shown) in [
        (BackendKind::Duckduckgo, (false, false)),
        (BackendKind::Brave, (true, false)),
        (BackendKind::Tavily, (false, true)),
        (BackendKind::Searxng, (false, false)),
        (BackendKind::Brave, (true, false)),
    ] {
        cx.update(|_, cx| {
            update_web(cx, |config| {
                config.backend = backend;
                config.searxng.url = "http://127.0.0.1:9".into();
                config.brave.api_key.get_or_insert_with(|| "key".into());
            });
        });
        cx.run_until_parked();
        let visible = ["brave-key", "tavily-key"].map(|key| cx.debug_bounds(key).is_some());
        assert_eq!((visible[0], visible[1]), shown, "{backend:?}");
    }
    let key = cx.read(|cx| web_config(cx).brave.api_key.clone());
    assert_eq!(key.as_deref(), Some("key"));
}

/// The advanced sections are closed until their title is clicked, which stays where it is.
#[gpui_kit::test]
fn the_advanced_sections_open_and_close(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let cx = open(dir.path(), cx);
    for (title, inside) in [
        ("web-search-options", "text-per-page"),
        ("deep-search-options", "deep-searches-standard"),
    ] {
        let place = cx.debug_bounds(title).unwrap();
        for open in [true, false] {
            let row = cx.debug_bounds(title).unwrap();
            cx.simulate_click(row.center(), gpui_kit::Modifiers::default());
            dialog::draw(cx);
            assert_eq!(cx.debug_bounds(inside).is_some(), open, "{inside}");
            assert_eq!(cx.debug_bounds(title).unwrap(), place, "{title}");
        }
    }
}

/// A slider saves where it is let go.
#[gpui_kit::test]
fn a_slider_sets_the_text_per_page(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let cx = open(dir.path(), cx);
    let title = cx.debug_bounds("web-search-options").unwrap();
    cx.simulate_click(title.center(), gpui_kit::Modifiers::default());
    dialog::draw(cx);
    let chars = |cx: &mut VisualTestContext| cx.read(|cx| web_config(cx).fetch.max_chars);
    assert_eq!(chars(cx), 12_000);
    let slider = cx.debug_bounds("text-per-page").unwrap();
    // The slider's middle: the value is beside it.
    let at = gpui_kit::point(slider.left() + gpui_kit::px(95.), slider.center().y);
    cx.simulate_click(at, gpui_kit::Modifiers::default());
    dialog::draw(cx);
    let set = chars(cx);
    assert!((45_000..=55_000).contains(&set), "{set}");
    let (saved, _) = deepsearch::config::load(dir.path()).unwrap();
    assert_eq!(saved.fetch.max_chars, set);
}

/// Addresses where a SearXNG answers, and where nothing does.
fn addresses() -> (String, String) {
    use std::io::{Read as _, Write as _};

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let running = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.read(&mut [0; 2048]);
            let body = r#"{"error": "No query"}"#;
            let _ = write!(
                stream,
                "HTTP/1.1 400 Bad Request\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    (running, format!("http://{}", free.local_addr().unwrap()))
}

/// Chooses SearXNG, with `url` as its address, after Brave.
fn choose_searxng(url: &str, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        update_web(cx, |config| {
            config.backend = BackendKind::Brave;
            config.searxng.local = false;
            config.searxng.url = url.into();
        });
        choose_service(BackendKind::Searxng, cx);
    });
    dialog::draw(cx);
}

fn service(cx: &mut VisualTestContext) -> (BackendKind, bool) {
    cx.read(|cx| (web_config(cx).backend, web_config(cx).searxng.local))
}

#[gpui_kit::test]
fn a_searxng_that_answers_is_used(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let cx = open(dir.path(), cx);
    let (running, nothing) = addresses();
    choose_searxng(&running, cx);
    assert!(!dialog::is_open(cx));
    assert!(cx.debug_bounds("searxng-on").is_some());
    assert!(cx.debug_bounds("searxng-menu").is_some());
    assert_eq!(service(cx), (BackendKind::Searxng, false));

    // Losing it later shows, but does not interrupt.
    cx.update(|_, cx| update_web(cx, |config| config.searxng.url = nothing));
    dialog::draw(cx);
    assert!(!dialog::is_open(cx));
    assert!(cx.debug_bounds("searxng-on").is_none());
    assert!(cx.debug_bounds("searxng-off").is_some());
}

/// Without one the user is asked whether to download it, and Cancel and Esc go back to the
/// service from before.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[gpui_kit::test]
fn a_missing_searxng_is_offered(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let cx = open(dir.path(), cx);
    let (running, nothing) = addresses();
    for cancel in [true, false] {
        choose_searxng(&nothing, cx);
        assert!(dialog::is_open(cx));
        assert_eq!(service(cx), (BackendKind::Searxng, false));
        if cancel {
            dialog::click("searxng-setup-cancel", cx);
        } else {
            dialog::press("escape", cx);
        }
        assert!(!dialog::is_open(cx));
        assert_eq!(service(cx), (BackendKind::Brave, false));
    }

    // Choosing it again asks again.
    cx.update(|_, cx| update_web(cx, |config| config.backend = BackendKind::Searxng));
    dialog::draw(cx);
    assert!(!dialog::is_open(cx));
    cx.update(|_, cx| choose_service(BackendKind::Searxng, cx));
    dialog::draw(cx);
    assert!(dialog::is_open(cx));
    dialog::click("searxng-setup-cancel", cx);
    assert_eq!(service(cx), (BackendKind::Searxng, false));

    // Another address instead.
    choose_searxng(&nothing, cx);
    dialog::click("searxng-setup-address", cx);
    assert!(dialog::is_open(cx));
    dialog::click("searxng-address-cancel", cx);
    assert_eq!(service(cx), (BackendKind::Brave, false));
    choose_searxng(&nothing, cx);
    dialog::click("searxng-setup-address", cx);
    cx.simulate_keystrokes("secondary-a backspace");
    // Without "http://", which is added.
    cx.simulate_input(running.trim_start_matches("http://"));
    dialog::press("enter", cx);
    assert!(!dialog::is_open(cx));
    assert_eq!(service(cx), (BackendKind::Searxng, false));
    assert_eq!(cx.read(|cx| web_config(cx).searxng.url.clone()), running);
    assert!(cx.debug_bounds("searxng-on").is_some());
}

/// The one that was downloaded before is used without asking; a cancelled download leaves
/// nothing chosen that is not there.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[gpui_kit::test]
fn an_installed_searxng_is_used(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let cx = open(dir.path(), cx);
    let (_, nothing) = addresses();
    cx.update(|_, cx| {
        update_web(cx, |config| {
            config.backend = BackendKind::Searxng;
            config.searxng.local = true;
        });
        download_cancelled(cx);
    });
    assert_eq!(service(cx), (BackendKind::Duckduckgo, false));

    let app = dir.path().join("searxng/app");
    std::fs::create_dir_all(app.join("python/bin")).unwrap();
    std::fs::write(app.join("python/bin/python3"), "").unwrap();
    std::fs::write(app.join(".installed"), "older").unwrap();
    cx.update(|_, cx| {
        search_server(cx).update(cx, crate::pi::search_server::SearchServer::refresh);
    });
    choose_searxng(&nothing, cx);
    assert!(!dialog::is_open(cx));
    assert_eq!(service(cx), (BackendKind::Searxng, true));
    // This one cannot start: the light is red, and the row says why.
    assert!(cx.debug_bounds("searxng-off").is_some());
    cx.update(|_, cx| {
        let server = search_server(cx).read(cx);
        assert!(server.error().unwrap().contains("could not start"));
    });

    // "⋮" has Start, Update, Change address… and Remove….
    let choose = |downs: usize, cx: &mut VisualTestContext| {
        let menu = cx.debug_bounds("searxng-menu").unwrap();
        cx.simulate_click(menu.center(), gpui_kit::Modifiers::default());
        dialog::draw(cx);
        cx.simulate_keystrokes(&vec!["down"; downs].join(" "));
        cx.simulate_keystrokes("enter");
        dialog::draw(cx);
    };
    choose(3, cx);
    assert!(dialog::is_open(cx));
    dialog::click("searxng-address-cancel", cx);
    assert_eq!(service(cx), (BackendKind::Searxng, true));
    choose(4, cx);
    assert!(dialog::is_open(cx));
    dialog::click("searxng-remove", cx);
    assert!(!dialog::is_open(cx));
    assert_eq!(service(cx), (BackendKind::Duckduckgo, false));
    assert!(!dir.path().join("searxng").exists());
}

use std::path::PathBuf;

use gpui_kit::component::Root;
use gpui_kit::{AppContext as _, Bounds, Pixels, TestAppContext, VisualTestContext, px, size};
use pi_sessions::Mode;

use super::{Composer, PiSession};

/// The device's and the folder's button, in a window of `width` with the folder `name`.
fn buttons<'a>(
    name: &str,
    width: Pixels,
    cx: &'a mut TestAppContext,
) -> ([Bounds<Pixels>; 2], &'a mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::component::init(cx);
        cx.set_global(crate::app::config::AppConfig::for_tests("pi".into()));
        cx.set_global(crate::app::settings::AppSettings::default());
        let hosts = cx.new(|_| crate::hosts::Hosts::for_tests(Vec::new()));
        cx.set_global(crate::hosts::HostsHandle(hosts));
        crate::stt::models::init(cx);
    });
    let folder = PathBuf::from("/code").join(name);
    let (_, cx) = cx.add_window_view(|window, cx| {
        let session = cx.new(|_| PiSession::idle(folder, Mode::Code));
        let view = cx.new(|cx| Composer::new(session, window, cx));
        Root::new(view, window, cx)
    });
    (at(width, cx), cx)
}

fn at(width: Pixels, cx: &mut VisualTestContext) -> [Bounds<Pixels>; 2] {
    cx.simulate_resize(size(width, px(400.)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    ["composer-device", "composer-folder"].map(|name| cx.debug_bounds(name).unwrap())
}

/// A long folder name gives way to the model, then the device's does. Neither is squeezed
/// to nothing.
#[gpui_kit::test]
fn a_long_folder_name_gives_way(cx: &mut TestAppContext) {
    let name = "spin-adapted-decomposition-search.retired-2026-09-24";
    let ([device, whole], cx) = buttons(name, px(2000.), cx);
    assert!(whole.left() >= device.right());

    // Room for the model, a shortened folder and the sandbox badge at its widest ("No
    // sandbox": the tests' app has none).
    let [same, less] = at(px(680.), cx);
    assert_eq!(
        same.size.width, device.size.width,
        "the device gave way first"
    );
    assert!(less.size.width < whole.size.width);
    let left = cx.debug_bounds("composer-left").unwrap();
    assert!(less.right() <= left.right(), "the folder is clipped");

    let [smaller, least] = at(px(300.), cx);
    assert!(smaller.size.width < device.size.width);
    assert!(least.size.width > px(56.), "the name is gone");
}

/// The effort slider is there in deep search only, and follows the session.
#[gpui_kit::test]
fn deep_search_has_an_effort_slider(cx: &mut TestAppContext) {
    use super::{Effort, WebMode, effort_at};

    cx.update(|cx| {
        gpui_kit::component::init(cx);
        cx.set_global(crate::app::config::AppConfig::for_tests("pi".into()));
        cx.set_global(crate::app::settings::AppSettings::default());
        let hosts = cx.new(|_| crate::hosts::Hosts::for_tests(Vec::new()));
        cx.set_global(crate::hosts::HostsHandle(hosts));
        crate::stt::models::init(cx);
    });
    let session = cx.new(|_| PiSession::idle(PathBuf::from("/chat"), Mode::Chat));
    let shown = session.clone();
    let mut composer = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Composer::new(shown, window, cx));
        composer = Some(view.clone());
        Root::new(view, window, cx)
    });
    let composer = composer.unwrap();
    let mut show = |mode, effort| {
        session.update(cx, |session, cx| {
            session.set_web_for_tests(mode, effort, cx);
        });
        cx.run_until_parked();
        let at = cx.read(|cx| effort_at(composer.read(cx).effort.read(cx).value().end()));
        (cx.debug_bounds("web-effort").is_some(), at)
    };
    assert_eq!(
        show(WebMode::Search, Effort::Standard),
        (false, Effort::Standard)
    );
    assert_eq!(show(WebMode::Deep, Effort::Max), (true, Effort::Max));
    assert_eq!(show(WebMode::Deep, Effort::Light), (true, Effort::Light));
    assert!(!show(WebMode::Off, Effort::Light).0);

    // Moving it is not undone by what the session says meanwhile.
    show(WebMode::Deep, Effort::Light);
    let track = cx.debug_bounds("web-effort-track").unwrap();
    let end = gpui_kit::point(track.right() - px(2.), track.center().y);
    cx.simulate_mouse_down(
        end,
        gpui_kit::MouseButton::Left,
        gpui_kit::Modifiers::default(),
    );
    session.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let effort = |cx: &VisualTestContext| {
        effort_at(cx.read(|cx| composer.read(cx).effort.read(cx).value().end()))
    };
    assert_eq!(effort(cx), Effort::Max);
    cx.simulate_mouse_up(
        end,
        gpui_kit::MouseButton::Left,
        gpui_kit::Modifiers::default(),
    );

    // Every stop has as much room as the next one, the ends' partly beside the track.
    let bounds = |name, cx: &mut VisualTestContext| cx.debug_bounds(name).unwrap();
    let (first, last) = (
        bounds("web-effort-first", cx),
        bounds("web-effort-last", cx),
    );
    assert_eq!((first.right(), last.left()), (track.left(), track.right()));
    let stop = track.size.width / 3.;
    for (index, expected) in Effort::ALL.into_iter().enumerate() {
        #[allow(clippy::cast_precision_loss)] // One of four.
        let left = first.left() + stop * index as f32;
        for x in [left + px(3.), left + stop - px(3.)] {
            cx.simulate_click(
                gpui_kit::point(x, track.center().y),
                gpui_kit::Modifiers::default(),
            );
            cx.run_until_parked();
            assert_eq!(effort(cx), expected, "{x:?}");
        }
    }
}

/// The plug button shows once pi has the servers' extension, with the symbols of those on.
#[gpui_kit::test]
fn the_plug_shows_the_servers_that_are_on(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    cx.update(|cx| {
        gpui_kit::component::init(cx);
        let mut config = crate::app::config::AppConfig::for_tests("/nonexistent/pi".into());
        config.mcp_dir = dir.path().to_owned();
        cx.set_global(config);
        cx.set_global(crate::app::settings::AppSettings::default());
        let hosts = cx.new(|_| crate::hosts::Hosts::for_tests(Vec::new()));
        cx.set_global(crate::hosts::HostsHandle(hosts));
        crate::stt::models::init(cx);
        crate::mcp::mcp(cx).update(cx, |mcp, cx| {
            for server in ["context7", "huggingface"] {
                mcp.set_chat(server, true, cx).unwrap();
            }
        });
    });
    let session = cx.new(|_| PiSession::idle(PathBuf::from("/chat"), Mode::Chat));
    let shown = session.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Composer::new(shown, window, cx));
        Root::new(view, window, cx)
    });
    let mut width = |servers: Option<&[&str]>| {
        if let Some(servers) = servers {
            session.update(cx, |session, cx| session.set_mcp_for_tests(servers, cx));
        }
        cx.run_until_parked();
        cx.debug_bounds("composer-mcp")
            .map(|bounds| bounds.size.width)
    };
    assert_eq!(width(None), None);
    let none = width(Some(&[])).unwrap();
    let one = width(Some(&["context7"])).unwrap();
    let two = width(Some(&["context7", "huggingface"])).unwrap();
    assert!(none < one && one < two);
    // A server chats may not use (anymore) is not shown as on.
    assert_eq!(width(Some(&["context7", "sculta"])), Some(one));
}

/// A short name is as wide as it is, in any window.
#[gpui_kit::test]
fn a_short_folder_name_stays_whole(cx: &mut TestAppContext) {
    let ([_, whole], cx) = buttons("app", px(2000.), cx);
    assert!(whole.size.width < px(120.));
    for width in [900., 520., 300.] {
        assert_eq!(at(px(width), cx)[1].size.width, whole.size.width, "{width}");
    }
}

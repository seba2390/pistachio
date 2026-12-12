use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::Root;
use gpui_kit::component::input::Enter;
use gpui_kit::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use pi_sessions::Mode;

use super::Composer;
use crate::pi::session::PiSession;

/// A composer in a window, over a Code session without a pi.
fn composer(cx: &mut TestAppContext) -> (Entity<Composer>, &mut VisualTestContext) {
    composer_in(Mode::Code, cx)
}

fn composer_in(mode: Mode, cx: &mut TestAppContext) -> (Entity<Composer>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::component::init(cx);
        super::init(cx);
        cx.set_global(crate::app::config::AppConfig::for_tests("pi".into()));
        cx.set_global(crate::app::settings::AppSettings::default());
        let hosts = cx.new(|_| crate::hosts::Hosts::for_tests(Vec::new()));
        cx.set_global(crate::hosts::HostsHandle(hosts));
        crate::stt::models::init(cx);
    });
    let mut composer = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let session = cx.new(|_| PiSession::idle(std::env::temp_dir(), mode));
        let view = cx.new(|cx| Composer::new(session, window, cx));
        composer = Some(view.clone());
        Root::new(view, window, cx)
    });
    let composer = composer.unwrap();
    cx.update(|window, cx| {
        let focus = composer.read(cx).focus_handle(cx);
        focus.focus(window, cx);
    });
    (composer, cx)
}

/// Enter in the input. (A simulated keystroke would also type a newline first: the test
/// platform inserts the text of a key its action lets through.)
fn press_enter(cx: &mut VisualTestContext) {
    cx.dispatch_action(Enter {
        secondary: false,
        shift: false,
    });
    cx.run_until_parked();
}

fn text(composer: &Entity<Composer>, cx: &VisualTestContext) -> String {
    cx.read(|cx| composer.read(cx).input.read(cx).value().to_string())
}

fn rows(composer: &Entity<Composer>, cx: &VisualTestContext) -> Vec<String> {
    cx.read(|cx| {
        let rows = composer.read(cx).suggestion_rows(cx);
        rows.into_iter().map(|row| row.name).collect()
    })
}

#[gpui_kit::test]
fn arrows_and_enter_complete_the_highlighted_command(cx: &mut TestAppContext) {
    let (composer, cx) = composer(cx);
    cx.simulate_input("/co");
    assert_eq!(rows(&composer, cx), ["compact", "copy"]);
    cx.simulate_keystrokes("down down up");
    press_enter(cx);
    // Completed, not sent; the caret is after it, ready for arguments.
    assert_eq!(text(&composer, cx), "/compact ");
    assert_eq!(rows(&composer, cx), Vec::<String>::new());
    cx.simulate_input("keep it");
    assert_eq!(text(&composer, cx), "/compact keep it");
}

#[gpui_kit::test]
fn tab_completes_and_esc_closes_the_list(cx: &mut TestAppContext) {
    let (composer, cx) = composer(cx);
    cx.simulate_input("/th");
    cx.simulate_keystrokes("tab");
    assert_eq!(text(&composer, cx), "/thinking ");
    cx.update(|window, cx| {
        composer.update(cx, |composer, cx| composer.clear(window, cx));
    });
    cx.simulate_input("/comp");
    cx.simulate_keystrokes("escape");
    assert_eq!(rows(&composer, cx), Vec::<String>::new());
    assert_eq!(text(&composer, cx), "/comp");
    // It opens again for other text.
    cx.simulate_input("a");
    assert_eq!(rows(&composer, cx), ["compact"]);
}

#[gpui_kit::test]
fn enter_runs_a_named_command_and_one_without_arguments(cx: &mut TestAppContext) {
    let (composer, cx) = composer(cx);
    let opened = Rc::new(Cell::new(0));
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.on_action(move |_: &crate::app::actions::NewChat, _| opened.set(opened.get() + 1));
    });
    // Fully typed: no list, Enter runs it.
    cx.simulate_input("/new");
    assert_eq!(rows(&composer, cx), Vec::<String>::new());
    press_enter(cx);
    assert_eq!((text(&composer, cx).as_str(), opened.get()), ("", 1));
    // Its highlighted row: Enter runs it as well.
    cx.simulate_input("/ne");
    press_enter(cx);
    assert_eq!((text(&composer, cx).as_str(), opened.get()), ("", 2));
}

#[gpui_kit::test]
fn the_whole_list_is_reachable_and_stays_in_view(cx: &mut TestAppContext) {
    let (composer, cx) = composer(cx);
    cx.simulate_input("/");
    let all = rows(&composer, cx);
    assert_eq!(all.len(), crate::chat::composer::commands::SUPPORTED.len());
    for _ in 0..all.len() + 3 {
        cx.simulate_keystrokes("down");
    }
    cx.run_until_parked();
    cx.read(|cx| {
        let composer = composer.read(cx);
        let rows = composer.suggestion_rows(cx);
        assert_eq!(composer.suggestions.selected(&rows), rows.len() - 1);
        let scroll = &composer.suggestions_scroll;
        let last = scroll.bounds_for_item(rows.len() - 1).unwrap();
        let list = scroll.bounds();
        assert!(list.size.height < gpui_kit::px(320.), "{list:?}");
        assert!(
            last.bottom() + scroll.offset().y <= list.bottom() + gpui_kit::px(1.),
            "{last:?} {list:?} {:?}",
            scroll.offset()
        );
    });
    press_enter(cx);
    assert_eq!(text(&composer, cx), "/quit ");
}

/// `/login` asks the window for a terminal in a Code session, and says what to do in a chat.
#[gpui_kit::test]
fn login_leads_somewhere(cx: &mut TestAppContext) {
    use crate::app::actions::OpenLogin;

    let opened = Rc::new(std::cell::RefCell::new(Vec::new()));
    for mode in [Mode::Code, Mode::Chat] {
        let (composer, cx) = composer_in(mode, cx);
        cx.update(|_, cx| {
            let opened = opened.clone();
            cx.on_action(move |login: &OpenLogin, _| opened.borrow_mut().push(login.clone()));
        });
        cx.simulate_input("/login anthropic");
        press_enter(cx);
        assert_eq!(text(&composer, cx), "");
        let notices = cx.read(|cx| {
            let session = composer.read(cx).session.read(cx);
            session.transcript().items().len()
        });
        assert_eq!(notices, usize::from(mode == Mode::Chat));
    }
    let login = OpenLogin {
        logout: false,
        provider: Some("anthropic".into()),
    };
    assert_eq!(*opened.borrow(), [login]);
}

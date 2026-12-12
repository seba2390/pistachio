#[test]
fn every_effort_has_its_place_on_the_slider() {
    use super::{Effort, effort_at, effort_value};
    for effort in Effort::ALL {
        assert_eq!(effort_at(effort_value(effort)), effort);
    }
}

#[test]
fn dictation_shortcut_matches_exactly() {
    use super::dictation::{dictation_modifiers_held, dictation_shortcut, is_dictation_shortcut};
    use gpui_kit::{Keystroke, Modifiers};
    let shortcut = dictation_shortcut().clone();
    assert!(is_dictation_shortcut(&shortcut));
    let plain_space = Keystroke::parse("space").unwrap();
    assert!(!is_dictation_shortcut(&plain_space));
    let shift_space = Keystroke::parse("shift-space").unwrap();
    assert!(!is_dictation_shortcut(&shift_space));
    let extra = Keystroke {
        modifiers: Modifiers {
            alt: true,
            ..shortcut.modifiers
        },
        ..shortcut.clone()
    };
    assert!(!is_dictation_shortcut(&extra));

    assert!(dictation_modifiers_held(shortcut.modifiers));
    // Letting go of either modifier is a release.
    let no_shift = Modifiers {
        shift: false,
        ..shortcut.modifiers
    };
    assert!(!dictation_modifiers_held(no_shift));
    assert!(!dictation_modifiers_held(Modifiers::default()));
}

#[test]
fn dictation_joins_the_draft() {
    use super::append_dictation;
    assert_eq!(append_dictation("", " Hello there. "), "Hello there.");
    assert_eq!(append_dictation("Fix", "the tests"), "Fix the tests");
    assert_eq!(append_dictation("Fix\n", "the tests"), "Fix\nthe tests");
    assert_eq!(append_dictation("Keep", "  "), "Keep");
}

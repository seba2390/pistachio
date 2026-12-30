//! Pistachio: the interface's text, set as Claude Code sets its own: the system font at 14 px, 12 px
//! for details, in the font's own stroke width.
//!
//! Its styles (version 20.10192) say `font-size: .875rem` and `.75rem`, `-webkit-font-smoothing:
//! antialiased` and, for the system font, `"wght" 380` on dark and 400 on light (420 and 500 for
//! emphasis, 500 and 580 on light). A dark background makes light text look bolder, hence the
//! lighter weights there.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use gpui::{FontWeight, Styled, rems};

/// The theme's 14 px at the app's Default text size (1.1). Sizes are relative to it, so the Text
/// size setting scales them.
const DEFAULT_REM: f32 = 14. * 1.1;

/// The app is dark. Kept here for the weights, which are set where there is no `cx`; the window's
/// root updates it before anything in it is rendered.
static DARK: AtomicBool = AtomicBool::new(false);

pub(crate) fn set_dark(dark: bool) {
    DARK.store(dark, Relaxed);
}

/// Weights between the named ones exist on macOS only (see `vendor/gpui-pre-apple`).
fn weight(dark: f32, light: f32, named: FontWeight) -> FontWeight {
    if cfg!(not(target_os = "macos")) {
        named
    } else if DARK.load(Relaxed) {
        FontWeight(dark)
    } else {
        FontWeight(light)
    }
}

/// Text sizes and weights of the interface.
pub trait UiText: Styled + Sized {
    /// Names, labels, buttons: 14 px.
    fn text_ui(self) -> Self {
        self.text_size(rems(14. / DEFAULT_REM))
    }

    /// Descriptions, ages, counts and hints: 12 px.
    fn text_detail(self) -> Self {
        self.text_size(rems(12. / DEFAULT_REM))
    }

    /// Plain text; what a window's text has unless it says otherwise.
    fn weight_body(self) -> Self {
        self.font_weight(weight(380., 400., FontWeight::NORMAL))
    }

    /// Text that stands out a little: a chosen tab, a name above its description.
    fn weight_medium(self) -> Self {
        self.font_weight(weight(420., 500., FontWeight::MEDIUM))
    }

    /// Titles.
    fn weight_semibold(self) -> Self {
        self.font_weight(weight(500., 580., FontWeight::SEMIBOLD))
    }
}

impl<T: Styled> UiText for T {}

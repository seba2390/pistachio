//! The sidebar's text, set as Claude Code sets its side panel: the system font at 14 px (12 px for
//! details), regular, in the font's own stroke width.
//!
//! Its styles (version 20.10192) say `font-size: .875rem`, `-webkit-font-smoothing: antialiased`
//! and, for the system font, `"wght" 380` on dark and 400 on light. A dark background makes light
//! text look bolder, hence the lighter weight there.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

/// The theme's 14 px at the Default text size (1.1). Sizes are relative to it, so the Text size
/// setting scales them.
const DEFAULT_REM: f32 = 14. * 1.1;

pub(super) trait SidebarTextSize: Styled + Sized {
    /// A row's name, a button's label.
    fn row_text(self) -> Self {
        self.text_size(rems(14. / DEFAULT_REM))
    }

    /// Ages, counts and hints.
    fn detail_text(self) -> Self {
        self.text_size(rems(12. / DEFAULT_REM))
    }
}

impl<T: Styled> SidebarTextSize for T {}

/// The weight of the sidebar's text. In-between weights exist on macOS only (see
/// `vendor/gpui-pre-apple`); elsewhere the closest one is used.
pub(super) fn weight(cx: &App) -> FontWeight {
    if cx.theme().mode.is_dark() {
        FontWeight(380.)
    } else {
        FontWeight::NORMAL
    }
}

/// Draws `child` without the thickening of macOS's font smoothing.
pub(super) fn plain_strokes(child: impl IntoElement) -> PlainStrokes {
    PlainStrokes(child.into_any_element())
}

pub(super) struct PlainStrokes(AnyElement);

impl Element for PlainStrokes {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.0.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.0.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        #[cfg(target_os = "macos")]
        gpui_macos::without_font_smoothing(|| self.0.paint(window, cx));
        #[cfg(not(target_os = "macos"))]
        self.0.paint(window, cx);
    }
}

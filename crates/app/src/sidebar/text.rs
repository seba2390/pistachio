//! The sidebar's text: a touch larger than the rest of the interface, in thin strokes.

use gpui_kit::*;

/// How much larger than the rest of the interface. The theme's 14 px at the Default text size
/// (1.1) and `text_sm` (0.875) come to 13.475 px; this makes that 14 px, a size SF sets a
/// little wider too. The Text size setting still scales it.
const SCALE: f32 = 14. / (14. * 1.1 * 0.875);

/// Draws `child` with the sidebar's text size and strokes.
pub(super) fn sidebar_text(child: impl IntoElement) -> SidebarText {
    SidebarText(child.into_any_element())
}

pub(super) struct SidebarText(AnyElement);

impl Element for SidebarText {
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
        let layout = scaled(window, |window| self.0.request_layout(window, cx));
        (layout, ())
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
        scaled(window, |window| self.0.prepaint(window, cx));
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
        scaled(window, |window| {
            thin_strokes(|| self.0.paint(window, cx));
        });
    }
}

fn scaled<R>(window: &mut Window, f: impl FnOnce(&mut Window) -> R) -> R {
    let size = window.rem_size() * SCALE;
    window.with_rem_size(Some(size), f)
}

/// Without the thickening macOS gives light text on a dark background (see
/// `vendor/gpui-pre-apple`); elsewhere there is none.
fn thin_strokes<R>(f: impl FnOnce() -> R) -> R {
    #[cfg(target_os = "macos")]
    return gpui_macos::without_font_smoothing(f);
    #[cfg(not(target_os = "macos"))]
    f()
}

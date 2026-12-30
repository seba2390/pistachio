//! The theme as Settings choose it: the [`widgets::theme`] with the chosen Code colors, light or
//! dark mode and text size.

use gpui_kit::component::{ActiveTheme as _, Theme, ThemeMode};
use gpui_kit::{App, Window};

use crate::app::assets::AppAssets;
use crate::app::settings::AppSettings;

/// Loads the themes with the Code colors from Settings.
pub fn init(cx: &mut App) {
    let json = AppAssets::get("themes/pi.json").and_then(|bytes| std::str::from_utf8(bytes).ok());
    let colors = cx.default_global::<AppSettings>().code_colors;
    widgets::theme::load(json, colors, cx);
}

/// Applies a changed Code colors setting to the open windows.
pub fn apply_code_colors(cx: &mut App) {
    let colors = cx.default_global::<AppSettings>().code_colors;
    widgets::theme::set_code_colors(colors, cx);
    // Re-apply the current mode so code blocks, editors and the text view defaults pick up
    // the new colors; that resets the text size, so restore it.
    let mode = cx.theme().mode;
    Theme::change(mode, None, cx);
    crate::app::settings::apply_text_size(cx);
}

/// Light or dark as chosen in Settings, following the OS for `window` by default.
pub fn sync_with_window(window: &mut Window, cx: &mut App) {
    use crate::app::settings::ThemeChoice;
    let mode = match cx.default_global::<AppSettings>().theme {
        ThemeChoice::Light => ThemeMode::Light,
        ThemeChoice::Dark => ThemeMode::Dark,
        ThemeChoice::System => match window.appearance() {
            gpui_kit::WindowAppearance::Dark | gpui_kit::WindowAppearance::VibrantDark => {
                ThemeMode::Dark
            }
            gpui_kit::WindowAppearance::Light | gpui_kit::WindowAppearance::VibrantLight => {
                ThemeMode::Light
            }
        },
    };
    if cx.theme().mode != mode {
        Theme::change(mode, Some(window), cx);
        crate::app::settings::apply_text_size(cx);
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::input::{Input, InputState};
    use gpui_kit::component::{ActiveTheme as _, Root, Theme, ThemeMode};
    use gpui_kit::{
        AppContext as _, Context, Entity, Hsla, IntoElement, ParentElement as _, Render,
        Styled as _, TestAppContext, Window, div, px,
    };

    struct Field(Entity<InputState>);

    impl Render for Field {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(300.)).p_4().child(Input::new(&self.0))
        }
    }

    /// A focused text field has one thin outline, which is not green, in both themes.
    #[gpui_kit::test]
    fn a_focused_field_has_a_plain_outline(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::component::init(cx);
            super::init(cx);
        });
        let mut input = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let state = cx.new(|cx| InputState::new(window, cx));
            input = Some(state.clone());
            let field = cx.new(|_| Field(state));
            Root::new(field, window, cx)
        });
        let input = input.unwrap();
        cx.update(|window, cx| input.update(cx, |input, cx| input.focus(window, cx)));
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            cx.update(|window, cx| Theme::change(mode, Some(window), cx));
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
                let ring = cx.theme().ring;
                assert!(ring.s < 0.3, "{mode:?}: {ring:?}");
                let scale = window.scale_factor();
                let none = px(0.).scale(scale);
                // An outline is painted in pieces, all with its bounds. A glow is around it, in
                // the same color but fainter.
                let outlines: Vec<_> = (window.painted_quads().into_iter())
                    .filter(|quad| {
                        let color = Hsla {
                            a: 1.,
                            ..quad.border_color
                        };
                        color == ring && quad.border_color.a > 0. && quad.border_widths.top > none
                    })
                    .collect();
                assert!(!outlines.is_empty(), "{mode:?}: no outline");
                for quad in &outlines {
                    assert_eq!(quad.bounds, outlines[0].bounds, "{mode:?}: a glow");
                    assert_eq!(quad.border_color, ring, "{mode:?}: a glow");
                    assert!(quad.border_widths.top <= px(1.).scale(scale));
                }
            });
        }
    }

    /// Each weight the interface uses is a font of its own, and text laid out in it is drawn with
    /// it. CoreText names some of them like another weight's font.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_weights_of_the_interface_are_drawn() {
        use gpui_kit::{FontRun, FontWeight, PlatformTextSystem as _, font};

        let fonts = gpui_macos::AppleTextSystem::new();
        let text = "New session";
        let widths = [380., 400., 420., 500., 580.].map(|weight| {
            let mut font = font(".AppleSystemUIFont");
            font.weight = FontWeight(weight);
            let font_id = fonts.font_id(&font).unwrap();
            let run = FontRun {
                len: text.len(),
                font_id,
            };
            let line = fonts.layout_line(text, px(14.), &[run]);
            let drawn: Vec<_> = line.runs.iter().map(|run| run.font_id).collect();
            assert_eq!(drawn, [font_id], "{weight}");
            line.width
        });
        assert!(widths.is_sorted_by(|a, b| a < b), "{widths:?}");
    }
}

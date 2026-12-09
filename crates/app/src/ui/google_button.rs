//! Google's "Sign in with Google" button, drawn from Google's own images, unchanged (see
//! `assets/google/README.md`): light or dark with the app's theme, at the screen's scale.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

/// The button's size and corners, as Google draws it (points).
const WIDTH: Pixels = px(180.);
const HEIGHT: Pixels = px(40.);
const RADIUS: Pixels = px(4.);

/// Google's image of the button for a light or dark theme, at a screen's scale factor: the
/// smallest one with at least as many pixels as the screen shows.
pub fn image_path(dark: bool, scale: f32) -> &'static str {
    let size = if scale <= 1. {
        0
    } else if scale <= 2. {
        1
    } else {
        2
    };
    match (dark, size) {
        (false, 0) => "google/sign-in-light.png",
        (false, 1) => "google/sign-in-light@2x.png",
        (false, _) => "google/sign-in-light@3x.png",
        (true, 0) => "google/sign-in-dark.png",
        (true, 1) => "google/sign-in-dark@2x.png",
        (true, _) => "google/sign-in-dark@3x.png",
    }
}

/// The button; give it an `on_click`. Under the pointer it darkens (light) or lightens (dark)
/// a little, over Google's image.
pub fn sign_in_with_google(id: impl Into<ElementId>, window: &Window, cx: &App) -> Stateful<Div> {
    let dark = cx.theme().mode.is_dark();
    let hover = if dark {
        white().opacity(0.08)
    } else {
        black().opacity(0.06)
    };
    div()
        .id(id)
        .group("google-sign-in")
        .relative()
        .flex_none()
        .w(WIDTH)
        .h(HEIGHT)
        .rounded(RADIUS)
        .cursor_pointer()
        .child(img(image_path(dark, window.scale_factor())).size_full())
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .rounded(RADIUS)
                .group_hover("google-sign-in", |this| this.bg(hover)),
        )
}

#[cfg(test)]
mod tests {
    use super::image_path;
    use crate::assets::AppAssets;

    #[test]
    fn picks_googles_image_for_the_theme_and_scale() {
        assert_eq!(image_path(false, 1.), "google/sign-in-light.png");
        assert_eq!(image_path(false, 2.), "google/sign-in-light@2x.png");
        assert_eq!(image_path(true, 1.5), "google/sign-in-dark@2x.png");
        assert_eq!(image_path(true, 3.), "google/sign-in-dark@3x.png");
        for dark in [false, true] {
            for scale in [1., 2., 3.] {
                assert!(AppAssets::get(image_path(dark, scale)).is_some());
            }
        }
    }
}

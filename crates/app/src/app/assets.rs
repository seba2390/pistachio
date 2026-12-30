//! Asset source: the app's own icons and theme first, then gpui-kit's defaults.

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

macro_rules! embedded {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_bytes!(concat!("../../assets/", $path)) as &[u8])),*]
    };
}

/// Files bundled into the binary, by asset path.
static EMBEDDED: &[(&str, &[u8])] = embedded![
    "demo/cursor.svg",
    "icons/brain.svg",
    "icons/check-check.svg",
    "icons/sparkles.svg",
    "icons/code-xml.svg",
    "icons/corner-down-right.svg",
    "icons/download.svg",
    "icons/files.svg",
    "icons/git-branch.svg",
    "icons/git-compare.svg",
    "icons/globe.svg",
    "icons/globe-lock.svg",
    "icons/globe-off.svg",
    "icons/wifi-off.svg",
    "icons/hand.svg",
    "icons/hand-helping.svg",
    "icons/image.svg",
    "icons/link.svg",
    "icons/message-square.svg",
    "icons/package.svg",
    "icons/paperclip.svg",
    "icons/pencil.svg",
    "icons/eye.svg",
    "icons/pi-logo.svg",
    "icons/pi-serif.svg",
    "icons/play.svg",
    "icons/rotate-ccw.svg",
    "icons/square-pen.svg",
    "icons/text-wrap.svg",
    "icons/wrench.svg",
    "icons/maximize-2.svg",
    "icons/contrast.svg",
    "icons/crop.svg",
    "icons/external-link.svg",
    "icons/scroll-text.svg",
    "icons/gauge.svg",
    "icons/gpu.svg",
    "icons/hard-drive.svg",
    "icons/laptop.svg",
    "icons/memory-stick.svg",
    "icons/plug.svg",
    "icons/book-open.svg",
    "icons/bug.svg",
    "icons/chart-column.svg",
    "icons/database.svg",
    "icons/file-text.svg",
    "icons/flask-conical.svg",
    "icons/key.svg",
    "icons/library.svg",
    "icons/palette.svg",
    "icons/puzzle.svg",
    "icons/rocket.svg",
    "icons/server.svg",
    "icons/shield-check.svg",
    "icons/shield-off.svg",
    "icons/trash.svg",
    "icons/radar.svg",
    "icons/zap.svg",
    "icons/ban.svg",
    "icons/pin.svg",
    "icons/folder-plus.svg",
    "icons/users.svg",
    "icons/share-2.svg",
    "icons/log-out.svg",
    "icons/google-g.svg",
    "icons/box.svg",
    "icons/brand-blender.svg",
    "icons/brand-figma.svg",
    "icons/brand-gitlab.svg",
    "icons/brand-context7.svg",
    "icons/brand-hugging-face.svg",
    "icons/brand-linear.svg",
    "icons/brand-notion.svg",
    "icons/brand-ownplayer.svg",
    "icons/brand-sentry.svg",
    "icons/brand-slack.svg",
    "icons/brand-solidcraft.svg",
    "icons/brand-zword.svg",
    "icons/cone.svg",
    "icons/github.svg",
    "icons/library-big.svg",
    "google/sign-in-light.png",
    "google/sign-in-light@2x.png",
    "google/sign-in-light@3x.png",
    "google/sign-in-dark.png",
    "google/sign-in-dark@2x.png",
    "google/sign-in-dark@3x.png",
    "themes/pi.json",
];

pub struct AppAssets;

impl AppAssets {
    pub fn get(path: &str) -> Option<&'static [u8]> {
        EMBEDDED
            .iter()
            .find(|(name, _)| *name == path)
            .map(|(_, bytes)| *bytes)
    }
}

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = Self::get(path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut entries = gpui_kit::assets::Assets.list(path)?;
        entries.extend(
            EMBEDDED
                .iter()
                .filter(|(name, _)| name.starts_with(path))
                .map(|(name, _)| SharedString::from(*name)),
        );
        Ok(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_assets_resolve_and_theme_parses() {
        assert!(AppAssets::get("icons/paperclip.svg").is_some());
        let theme = AppAssets::get("themes/pi.json").unwrap();
        let value: serde_json::Value = serde_json::from_slice(theme).unwrap();
        assert_eq!(value["themes"].as_array().unwrap().len(), 2);
    }

    /// An icon that is not in the list draws as nothing.
    #[test]
    fn every_icon_file_is_embedded() {
        let icons = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons");
        for file in std::fs::read_dir(icons).unwrap() {
            let file = file.unwrap().path();
            if file.extension().is_some_and(|extension| extension == "svg") {
                let path = format!("icons/{}", file.file_name().unwrap().display());
                assert!(AppAssets::get(&path).is_some(), "{path} is not in EMBEDDED");
            }
        }
    }

    #[test]
    fn googles_sign_in_images_are_embedded() {
        for dark in [false, true] {
            for scale in [1., 2., 3.] {
                let path = widgets::google_button::image_path(dark, scale);
                assert!(AppAssets::get(path).is_some(), "{path}");
            }
        }
    }
}

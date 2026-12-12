//! What the app has learned about each model's reply speed (see [`transcript::rate`]), kept in
//! `<agent dir>/pistachio/token-rates.json`: a session adds each finished reply, and the chat's
//! tokens-per-second pill ([`crate::chat::conversation::token_rate`]) reads it.

use std::path::{Path, PathBuf};

use gpui_kit::*;
use transcript::rate::RateCalibration;

/// What the app has learned about each model's replies.
#[derive(Default)]
pub struct TokenRates(pub RateCalibration);

impl Global for TokenRates {}

impl TokenRates {
    pub fn path() -> Option<PathBuf> {
        if cfg!(test) {
            return None;
        }
        pi_sessions::app_dir().map(|dir| dir.join("token-rates.json"))
    }

    pub fn load(path: Option<&Path>) -> Self {
        Self(path.map_or_default(crate::app::persist::load))
    }

    /// Saves it in the background.
    pub fn save(cx: &App) {
        let Some(path) = Self::path() else { return };
        let after = cx.global::<Self>().0.clone();
        crate::app::persist::save_in_background(cx, path, move |path| {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
            std::fs::write(
                &tmp,
                serde_json::to_vec(&after).map_err(std::io::Error::other)?,
            )?;
            std::fs::rename(tmp, path)
        });
    }
}

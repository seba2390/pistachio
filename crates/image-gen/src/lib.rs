//! Local image generation: the `generate_image` tool makes pictures on this computer.
//!
//! Nothing ships with the app. Settings → Image generation offers four models ([`catalog`]),
//! from one that runs on any laptop to one that needs a large machine, and the first download
//! also fetches the engine built for this computer ([`engine`]). The app then keeps the engine's
//! server running while the tool is on ([`server`]); the pi extension ([`EXTENSION_SOURCE`])
//! sends it the prompt, passes each step's preview to the chat and saves the picture.
//!
//! Everything is below one folder, `<pi agent dir>/pistachio/images/`:
//! - `models/<id>/` and `engines/<id>/`: what was downloaded (the engine unpacked to `bin/`);
//! - `settings.json`: whether chats offer the tool ([`chat_enabled`]);
//! - `server.json`: how the tool reaches the running server ([`server::STATUS_FILE`]);
//! - `output/`: the pictures of chats.

use std::io;
use std::path::{Path, PathBuf};

pub mod catalog;
pub mod engine;
pub mod fit;
pub mod server;

/// The pi extension that registers the tool.
pub const EXTENSION_SOURCE: &str = include_str!("extension.ts");
/// The tool's name.
pub const TOOL: &str = "generate_image";
/// The environment variable that tells the extension where the images folder is.
pub const DIR_ENV: &str = "PISTACHIO_IMAGES_DIR";
/// The environment variable that tells the extension it runs in a chat (`chat`), where it turns
/// itself on or off as [`chat_enabled`] says; in Code sessions pi's `--tools` decides.
pub const MODE_ENV: &str = "PISTACHIO_IMAGES_MODE";
/// In Code sessions: `on` when the tool's switch in Settings → Tools is on, else `off`.
pub const CODE_ENV: &str = "PISTACHIO_IMAGES_CODE";
/// Whether chats offer the tool: `{"chat": true}`. Read by the extension before each message.
pub const SETTINGS_FILE: &str = "settings.json";

/// `<pi agent dir>/pistachio/images`.
pub fn default_dir(app_dir: Option<PathBuf>) -> PathBuf {
    app_dir.map_or_else(
        || std::env::temp_dir().join("pistachio-images"),
        |dir| dir.join("images"),
    )
}

/// Writes the extension into `dir` (when it changed) and returns its path.
pub fn install_extension(dir: &Path) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join("extension.ts");
    if std::fs::read_to_string(&path).ok().as_deref() != Some(EXTENSION_SOURCE) {
        std::fs::write(&path, EXTENSION_SOURCE)?;
    }
    Ok(path)
}

/// Whether chats offer the tool: off unless [`SETTINGS_FILE`] in `dir` says so.
pub fn chat_enabled(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join(SETTINGS_FILE))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|settings| settings["chat"].as_bool())
        .unwrap_or(false)
}

/// Turns the tool on or off for chats.
pub fn set_chat_enabled(dir: &Path, on: bool) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let text = serde_json::to_string_pretty(&serde_json::json!({ "chat": on }))?;
    std::fs::write(dir.join(SETTINGS_FILE), text + "\n")
}

#[cfg(test)]
mod tests {
    #[test]
    fn chats_offer_it_only_when_turned_on() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!super::chat_enabled(dir.path()));
        super::set_chat_enabled(dir.path(), true).unwrap();
        assert!(super::chat_enabled(dir.path()));
        super::set_chat_enabled(dir.path(), false).unwrap();
        assert!(!super::chat_enabled(dir.path()));
    }
}

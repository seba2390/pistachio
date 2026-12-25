//! What Pistachio keeps about each server beside `mcp.json`: whether chats may use it, whether
//! it asks before it changes something, and the folders it is off in.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

use serde_json::{Map, Value, json};

/// The settings' file, in the folder the extension is told of ([`crate::DIR_ENV`]).
pub const FILE: &str = "settings.json";
/// The tools the user said "Always" to, by server. The extension adds to it.
pub const ALWAYS_FILE: &str = "always.json";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    servers: BTreeMap<String, Choice>,
    /// The servers that are off in a folder.
    off: BTreeMap<String, BTreeSet<String>>,
    /// Built-in servers taken out of the list.
    hidden: BTreeSet<String>,
}

/// What is chosen for one server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Choice {
    chat: bool,
    ask: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            chat: false,
            ask: true,
        }
    }
}

impl Settings {
    /// Reads them from `dir`: none are chosen while there is no file, or none that can be read.
    pub fn load(dir: &Path) -> Self {
        std::fs::read_to_string(dir.join(FILE))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .map_or_else(Self::default, |file| Self::read(&file))
    }

    fn read(file: &Value) -> Self {
        let names = |value: &Value| -> BTreeSet<String> {
            value
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|name| name.as_str().map(str::to_owned))
                .collect()
        };
        let object = |key: &str| file[key].as_object().cloned().unwrap_or_default();
        Self {
            servers: object("servers")
                .into_iter()
                .map(|(name, choice)| {
                    let choice = Choice {
                        chat: choice["chat"].as_bool().unwrap_or(false),
                        ask: choice["ask"].as_bool().unwrap_or(true),
                    };
                    (name, choice)
                })
                .collect(),
            off: object("off")
                .into_iter()
                .map(|(folder, off)| (folder, names(&off)))
                .collect(),
            hidden: names(&file["hidden"]),
        }
    }

    /// Writes them to `dir`.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        let servers: Map<String, Value> = self
            .servers
            .iter()
            .map(|(name, choice)| {
                (
                    name.clone(),
                    json!({ "chat": choice.chat, "ask": choice.ask }),
                )
            })
            .collect();
        let file = json!({ "servers": servers, "off": self.off, "hidden": self.hidden });
        write(&dir.join(FILE), &file)
    }

    fn choice(&self, server: &str) -> Choice {
        self.servers.get(server).copied().unwrap_or_default()
    }

    /// Whether chats may use `server` (each chat still turns it on for itself).
    pub fn chat(&self, server: &str) -> bool {
        self.choice(server).chat
    }

    pub fn set_chat(&mut self, server: &str, on: bool) {
        self.servers.entry(server.to_owned()).or_default().chat = on;
    }

    /// Whether `server` asks before a tool changes something.
    pub fn ask(&self, server: &str) -> bool {
        self.choice(server).ask
    }

    pub fn set_ask(&mut self, server: &str, on: bool) {
        self.servers.entry(server.to_owned()).or_default().ask = on;
    }

    /// Whether `server` was turned off for the Code sessions of `folder`.
    pub fn off_in(&self, folder: &str, server: &str) -> bool {
        self.off
            .get(folder)
            .is_some_and(|servers| servers.contains(server))
    }

    pub fn set_off_in(&mut self, folder: &str, server: &str, off: bool) {
        let servers = self.off.entry(folder.to_owned()).or_default();
        if off {
            servers.insert(server.to_owned());
        } else {
            servers.remove(server);
        }
        if servers.is_empty() {
            self.off.remove(folder);
        }
    }

    /// Whether the built-in `server` was taken out of the list.
    pub fn hidden(&self, server: &str) -> bool {
        self.hidden.contains(server)
    }

    pub fn set_hidden(&mut self, server: &str, hidden: bool) {
        if hidden {
            self.hidden.insert(server.to_owned());
        } else {
            self.hidden.remove(server);
        }
    }

    /// Forgets what was chosen for `server`.
    pub fn forget(&mut self, server: &str) {
        self.servers.remove(server);
        for servers in self.off.values_mut() {
            servers.remove(server);
        }
        self.off.retain(|_, servers| !servers.is_empty());
    }

    /// `from` is called `to` now.
    pub fn rename(&mut self, from: &str, to: &str) {
        if let Some(choice) = self.servers.remove(from) {
            self.servers.insert(to.to_owned(), choice);
        }
        for servers in self.off.values_mut() {
            if servers.remove(from) {
                servers.insert(to.to_owned());
            }
        }
    }
}

/// The tools of `server` the user said "Always" to.
pub fn always(dir: &Path, server: &str) -> BTreeSet<String> {
    let file = read_always(dir);
    file.get(server)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|tool| tool.as_str().map(str::to_owned))
        .collect()
}

/// Asks again for every tool of `server`.
pub fn forget_always(dir: &Path, server: &str) -> io::Result<()> {
    let mut file = read_always(dir);
    if file.shift_remove(server).is_none() {
        return Ok(());
    }
    write(&dir.join(ALWAYS_FILE), &Value::Object(file))
}

fn read_always(dir: &Path) -> Map<String, Value> {
    std::fs::read_to_string(dir.join(ALWAYS_FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Writes `value` to `path` in one step: the extension may be reading it.
pub(crate) fn write(path: &Path, value: &Value) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut next = path.as_os_str().to_owned();
    next.push(".new");
    std::fs::write(&next, format!("{value:#}\n"))?;
    std::fs::rename(&next, path)
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn a_new_server_asks_and_is_not_in_chats() {
        let settings = Settings::default();
        assert!(settings.ask("x"));
        assert!(!settings.chat("x"));
        assert!(!settings.off_in("/w", "x"));
    }

    #[test]
    fn what_is_chosen_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = Settings::default();
        settings.set_chat("notion", true);
        settings.set_ask("blender", false);
        settings.set_off_in("/w", "blender", true);
        settings.set_hidden("sculta", true);
        settings.save(dir.path()).unwrap();
        let read = Settings::load(dir.path());
        assert_eq!(read, settings);
        assert!(read.chat("notion") && read.ask("notion"));
        assert!(!read.ask("blender") && !read.chat("blender"));
        assert!(read.off_in("/w", "blender") && !read.off_in("/v", "blender"));
        assert!(read.hidden("sculta"));
    }

    #[test]
    fn renaming_and_forgetting_reach_every_folder() {
        let mut settings = Settings::default();
        settings.set_chat("a", true);
        settings.set_off_in("/w", "a", true);
        settings.rename("a", "b");
        assert!(settings.chat("b") && settings.off_in("/w", "b"));
        assert!(!settings.chat("a") && !settings.off_in("/w", "a"));
        settings.forget("b");
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn always_is_forgotten_per_server() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(ALWAYS_FILE),
            r#"{"a": ["delete"], "b": ["send"]}"#,
        )
        .unwrap();
        assert!(always(dir.path(), "a").contains("delete"));
        forget_always(dir.path(), "a").unwrap();
        assert!(always(dir.path(), "a").is_empty());
        assert!(always(dir.path(), "b").contains("send"));
    }
}

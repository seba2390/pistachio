//! What Pistachio keeps about each server beside `mcp.json`: whether chats may use it, what each
//! of its tools may do, and the folders it is off in.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

use serde_json::{Map, Value, json};

use crate::known::Tool;

/// The settings' file, in the folder the extension is told of ([`crate::DIR_ENV`]).
pub const FILE: &str = "settings.json";
/// The tools the user said "Always" to, by server. The extension adds to it.
pub const ALWAYS_FILE: &str = "always.json";
/// Before a tool in it that only read when the user said so: it asks once it changes things.
pub const READS: &str = "reads:";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    servers: BTreeMap<String, Choice>,
    /// The servers that are off in a folder.
    off: BTreeMap<String, BTreeSet<String>>,
    /// Built-in servers taken out of the list.
    hidden: BTreeSet<String>,
}

/// What a tool may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    /// It runs without asking.
    Allow,
    /// It asks each time.
    Ask,
    /// The model can't use it.
    Off,
}

impl Permission {
    pub const ALL: [Self; 3] = [Self::Allow, Self::Ask, Self::Off];

    /// As the settings' file has it (keep in step with `extension.ts`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Ask => "ask",
            Self::Off => "off",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.as_str() == text)
    }
}

/// What is chosen for one server.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Choice {
    chat: bool,
    /// Its tools that may change something ask, where nothing is chosen for them.
    ask: bool,
    /// What was chosen for single tools.
    tools: BTreeMap<String, Permission>,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            chat: false,
            ask: true,
            tools: BTreeMap::new(),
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
                        tools: choice["tools"]
                            .as_object()
                            .into_iter()
                            .flatten()
                            .filter_map(|(tool, permission)| {
                                Some((tool.clone(), Permission::parse(permission.as_str()?)?))
                            })
                            .collect(),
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
                let mut entry = json!({ "chat": choice.chat, "ask": choice.ask });
                if !choice.tools.is_empty() {
                    let tools: Map<String, Value> = choice
                        .tools
                        .iter()
                        .map(|(tool, permission)| (tool.clone(), permission.as_str().into()))
                        .collect();
                    entry["tools"] = tools.into();
                }
                (name.clone(), entry)
            })
            .collect();
        let file = json!({ "servers": servers, "off": self.off, "hidden": self.hidden });
        write(&dir.join(FILE), &file)
    }

    /// Whether chats may use `server` (each chat still turns it on for itself).
    pub fn chat(&self, server: &str) -> bool {
        self.servers.get(server).is_some_and(|choice| choice.chat)
    }

    pub fn set_chat(&mut self, server: &str, on: bool) {
        self.servers.entry(server.to_owned()).or_default().chat = on;
    }

    /// What `tool` of `server` may do. `always` are the tools the user said "Always" to
    /// ([`always`]). (`extension.ts` works it out the same way.)
    pub fn permission(&self, server: &str, tool: &Tool, always: &BTreeSet<String>) -> Permission {
        let choice = self.servers.get(server);
        let chosen = choice.and_then(|choice| choice.tools.get(&tool.name).copied());
        match chosen {
            Some(Permission::Off) => Permission::Off,
            // Said after it was chosen: choosing takes it back.
            _ if always.contains(&tool.name)
                || tool.reads && always.contains(&format!("{READS}{}", tool.name)) =>
            {
                Permission::Allow
            }
            Some(chosen) => chosen,
            None if tool.reads || choice.is_some_and(|choice| !choice.ask) => Permission::Allow,
            None => Permission::Ask,
        }
    }

    /// Chooses what `names` of `server`'s `tools` may do.
    pub fn set_permission(
        &mut self,
        server: &str,
        tools: &[Tool],
        names: &[String],
        permission: Permission,
    ) {
        self.settle(server, tools);
        let choice = self.servers.entry(server.to_owned()).or_default();
        for name in names {
            let reads = tools.iter().any(|tool| tool.name == *name && tool.reads);
            if reads && permission == Permission::Allow {
                // As it comes: should an update make it change things, it asks.
                choice.tools.remove(name);
            } else {
                choice.tools.insert(name.clone(), permission);
            }
        }
    }

    /// A server that asks for nothing asks for the tools it gets from now on; the `tools` it has
    /// stay allowed. Returns whether that changed something.
    pub fn settle(&mut self, server: &str, tools: &[Tool]) -> bool {
        let Some(choice) = self.servers.get_mut(server) else {
            return false;
        };
        if choice.ask || tools.is_empty() {
            return false;
        }
        choice.ask = true;
        for tool in tools.iter().filter(|tool| !tool.reads) {
            choice
                .tools
                .entry(tool.name.clone())
                .or_insert(Permission::Allow);
        }
        true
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

/// Forgets every "Always" of `server`.
pub fn forget_always(dir: &Path, server: &str) -> io::Result<()> {
    let mut file = read_always(dir);
    if file.shift_remove(server).is_none() {
        return Ok(());
    }
    write(&dir.join(ALWAYS_FILE), &Value::Object(file))
}

/// Forgets the "Always" of `tools` of `server`.
pub fn forget_always_of(dir: &Path, server: &str, tools: &[String]) -> io::Result<()> {
    let mut file = read_always(dir);
    let Some(always) = file.get_mut(server).and_then(Value::as_array_mut) else {
        return Ok(());
    };
    let before = always.len();
    always.retain(|tool| {
        let tool = tool.as_str().unwrap_or_default();
        !tools
            .iter()
            .any(|name| tool.strip_prefix(READS).unwrap_or(tool) == name)
    });
    if always.len() == before {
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

    use super::Permission::{Allow, Ask, Off};
    use super::*;

    fn tools() -> Vec<Tool> {
        [("search", true), ("send", false), ("delete", false)]
            .map(|(name, reads)| Tool {
                name: name.into(),
                reads,
                chars: 0,
            })
            .to_vec()
    }

    fn permissions(settings: &Settings, always: &[&str]) -> Vec<Permission> {
        let always = always.iter().map(|&name| name.to_owned()).collect();
        tools()
            .iter()
            .map(|tool| settings.permission("x", tool, &always))
            .collect()
    }

    #[test]
    fn a_new_server_asks_and_is_not_in_chats() {
        let settings = Settings::default();
        assert_eq!(permissions(&settings, &[]), [Allow, Ask, Ask]);
        assert!(!settings.chat("x"));
        assert!(!settings.off_in("/w", "x"));
    }

    #[test]
    fn what_is_chosen_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = Settings::default();
        settings.set_chat("notion", true);
        settings.set_permission("x", &tools(), &["search".into()], Off);
        settings.set_permission("x", &tools(), &["send".into()], Allow);
        settings.set_off_in("/w", "blender", true);
        settings.set_hidden("sculta", true);
        settings.save(dir.path()).unwrap();
        let read = Settings::load(dir.path());
        assert_eq!(read, settings);
        assert!(read.chat("notion") && !read.chat("blender"));
        assert_eq!(permissions(&read, &[]), [Off, Allow, Ask]);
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

    /// "Always" in a chat counts until something else is chosen, but never for a tool that is off.
    #[test]
    fn always_allows_what_is_not_off() {
        let mut settings = Settings::default();
        assert_eq!(permissions(&settings, &["send"]), [Allow, Allow, Ask]);
        settings.set_permission("x", &tools(), &["send".into()], Ask);
        settings.set_permission("x", &tools(), &["delete".into()], Off);
        let always = ["send", "delete"];
        assert_eq!(permissions(&settings, &always), [Allow, Allow, Off]);
        assert_eq!(permissions(&settings, &[]), [Allow, Ask, Off]);
    }

    /// Settings from before each tool had its own.
    #[test]
    fn a_server_that_never_asked_asks_for_the_tools_it_gets_later() {
        let mut settings = Settings::read(&json!({"servers": {"x": {"ask": false}}}));
        assert_eq!(permissions(&settings, &[]), [Allow, Allow, Allow]);
        assert!(!settings.settle("x", &[]));
        assert!(settings.settle("x", &tools()) && !settings.settle("x", &tools()));
        assert_eq!(permissions(&settings, &[]), [Allow, Allow, Allow]);
        let new = Tool {
            name: "wipe".into(),
            reads: false,
            chars: 0,
        };
        assert_eq!(settings.permission("x", &new, &BTreeSet::new()), Ask);
    }

    #[test]
    fn a_tool_that_starts_to_change_things_asks() {
        let mut settings = Settings::default();
        let changed = Tool {
            name: "search".into(),
            reads: false,
            chars: 0,
        };
        let names = ["search".to_owned()];
        settings.set_permission("x", &tools(), &names, Ask);
        // "Always" in a chat, while it only read.
        let always = [format!("{READS}search")].into();
        assert_eq!(settings.permission("x", &tools()[0], &always), Allow);
        assert_eq!(settings.permission("x", &changed, &always), Ask);
        settings.set_permission("x", &tools(), &names, Allow);
        let none = BTreeSet::new();
        assert_eq!(settings.permission("x", &tools()[0], &none), Allow);
        assert_eq!(settings.permission("x", &changed, &none), Ask);
        settings.set_permission("x", &tools(), &names, Off);
        assert_eq!(settings.permission("x", &changed, &none), Off);
    }

    #[test]
    fn always_is_forgotten_per_server() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(ALWAYS_FILE),
            r#"{"a": ["delete", "reads:send"], "b": ["send"]}"#,
        )
        .unwrap();
        forget_always_of(dir.path(), "a", &["send".into()]).unwrap();
        assert_eq!(always(dir.path(), "a"), ["delete".to_owned()].into());
        forget_always(dir.path(), "a").unwrap();
        assert!(always(dir.path(), "a").is_empty());
        assert!(always(dir.path(), "b").contains("send"));
    }
}

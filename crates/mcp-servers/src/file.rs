//! `mcp.json`: pi's own list of servers (`~/.pi/agent/mcp.json`), in the shape most MCP clients
//! share. Everything in it that Pistachio doesn't know is kept as it is.

use i18n::tr;
use serde_json::{Map, Value, json};

use crate::add::{join_words, split_words};

/// The file's name in pi's agent folder.
pub const NAME: &str = "mcp.json";
const SCHEMA_URL: &str = "https://pi.dev/schemas/mcp.schema.json";
const SERVERS: &str = "mcpServers";

#[derive(Debug, Clone, PartialEq)]
pub struct McpFile {
    doc: Map<String, Value>,
}

impl Default for McpFile {
    fn default() -> Self {
        let mut doc = Map::new();
        doc.insert("$schema".into(), SCHEMA_URL.into());
        doc.insert(SERVERS.into(), Value::Object(Map::new()));
        Self { doc }
    }
}

impl McpFile {
    /// Reads and checks the file; blank text is a file without servers.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.trim().is_empty() {
            return Ok(Self::default());
        }
        let value: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
        let Value::Object(doc) = value else {
            return Err(tr!("It must be a JSON object, like {{\"mcpServers\": {{…}}}}.").into());
        };
        let this = Self { doc };
        match this.doc.get(SERVERS) {
            None => {}
            Some(Value::Object(servers)) => {
                for (name, config) in servers {
                    check_name(name)?;
                    check_config(name, config)?;
                }
            }
            Some(_) => return Err(tr!("\"{SERVERS}\" must be an object.")),
        }
        Ok(this)
    }

    pub fn to_text(&self) -> String {
        format!("{:#}\n", Value::Object(self.doc.clone()))
    }

    /// The servers, in the file's order.
    pub fn servers(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.doc
            .get(SERVERS)
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .map(|(name, config)| (name.as_str(), config))
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.doc.get(SERVERS)?.get(name)
    }

    fn servers_mut(&mut self) -> &mut Map<String, Value> {
        let servers = self.doc.entry(SERVERS).or_insert_with(|| json!({}));
        if !servers.is_object() {
            *servers = json!({});
        }
        servers.as_object_mut().expect("just made one")
    }

    /// Adds `name`, or replaces it where it is.
    pub fn set(&mut self, name: &str, config: Value) {
        self.servers_mut().insert(name.to_owned(), config);
    }

    pub fn remove(&mut self, name: &str) {
        self.servers_mut().shift_remove(name);
    }

    /// Whether pi connects `name` in Code sessions and in a terminal.
    pub fn enabled(&self, name: &str) -> bool {
        self.get(name).is_some_and(is_enabled)
    }

    pub fn set_enabled(&mut self, name: &str, on: bool) {
        let Some(config) = self
            .servers_mut()
            .get_mut(name)
            .and_then(Value::as_object_mut)
        else {
            return;
        };
        if on {
            config.shift_remove("enabled");
        } else {
            config.insert("enabled".into(), false.into());
        }
    }

    /// Changes what Edit shows of `name`: what it is called, its address or command, and its key.
    /// Whatever else its entry says stays.
    pub fn edit(&mut self, name: &str, edited: &Edited) -> Result<(), String> {
        let to = edited.name.trim();
        check_name(to)?;
        if to != name && self.get(to).is_some() {
            return Err(tr!("There already is a server called \"{to}\"."));
        }
        let mut config = self
            .get(name)
            .and_then(Value::as_object)
            .cloned()
            .ok_or(tr!("It isn't in mcp.json anymore."))?;
        let address = edited.address.trim();
        if config.contains_key("url") {
            if !crate::add::is_url(address) {
                return Err(tr!("The address must start with https:// or http://.").into());
            }
            config.insert("url".into(), address.into());
            set_key(&mut config, name, edited.key.trim());
        } else {
            let words = split_words(address);
            let Some((command, args)) = words.split_first() else {
                return Err(tr!("Enter the command that starts it.").into());
            };
            config.insert("command".into(), command.as_str().into());
            if args.is_empty() {
                config.shift_remove("args");
            } else {
                config.insert("args".into(), args.into());
            }
        }
        // In its place, also under another name.
        let servers = std::mem::take(self.servers_mut());
        *self.servers_mut() = servers
            .into_iter()
            .map(|(key, value)| {
                if key == name {
                    (to.to_owned(), Value::Object(config.clone()))
                } else {
                    (key, value)
                }
            })
            .collect();
        Ok(())
    }
}

/// What Edit shows and changes of a server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Edited {
    pub name: String,
    /// Its URL, or its command line.
    pub address: String,
    /// The key it is sent (online servers), empty for none.
    pub key: String,
}

impl Edited {
    pub fn of(name: &str, config: &Value) -> Self {
        Self {
            name: name.to_owned(),
            address: address(config),
            key: key(name, config),
        }
    }
}

/// The file pi keeps sign-ins in, beside `mcp.json`.
pub const SIGN_INS: &str = "mcp-auth.json";

/// Whether [`SIGN_INS`] (its `text`) has a sign-in for the online server `name`: pi keeps them
/// by name and address, older ones by address alone.
pub fn signed_in(text: &str, name: &str, config: &Value) -> bool {
    let Some(url) = config["url"].as_str() else {
        return false;
    };
    let same = |other: &str| other.trim_end_matches('/') == url.trim_end_matches('/');
    let ours = format!("mcp__{}", name.replace('-', "_"));
    let Ok(Value::Object(states)) = serde_json::from_str(text) else {
        return false;
    };
    states.iter().any(|(key, state)| {
        state["tokens"].is_object()
            && match key.split_once('|') {
                Some((name, url)) => name == ours && same(url),
                None => same(key),
            }
    })
}

pub(crate) fn is_enabled(config: &Value) -> bool {
    config["enabled"].as_bool().unwrap_or(true)
}

/// The URL, or the command line, of a server's entry.
pub fn address(config: &Value) -> String {
    if let Some(url) = config["url"].as_str() {
        return url.to_owned();
    }
    let args = config["args"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    join_words(config["command"].as_str().into_iter().chain(args))
}

/// The header that takes a server's key, and what goes before the key in it.
fn key_header(name: &str, config: &Value) -> (&'static str, &'static str) {
    let context7 = name == "context7"
        || config["url"].as_str().is_some_and(|url| {
            crate::list::host(url).is_some_and(|host| host.ends_with("context7.com"))
        });
    if context7 {
        ("CONTEXT7_API_KEY", "")
    } else {
        ("Authorization", "Bearer ")
    }
}

fn key(name: &str, config: &Value) -> String {
    let (header, before) = key_header(name, config);
    config["headers"]
        .as_object()
        .into_iter()
        .flatten()
        .find(|(name, _)| name.eq_ignore_ascii_case(header))
        .and_then(|(_, value)| value.as_str())
        .map_or_default(|value| value.strip_prefix(before).unwrap_or(value).to_owned())
}

fn set_key(config: &mut Map<String, Value>, name: &str, key: &str) {
    let (header, before) = key_header(name, &Value::Object(config.clone()));
    let mut headers = config
        .get("headers")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    headers.retain(|name, _| !name.eq_ignore_ascii_case(header));
    if !key.is_empty() {
        headers.insert(header.into(), format!("{before}{key}").into());
    }
    if headers.is_empty() {
        config.shift_remove("headers");
    } else {
        config.insert("headers".into(), Value::Object(headers));
    }
}

/// What pi takes as a server's name.
pub fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err(tr!("Give it a name.").into());
    }
    if name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        Ok(())
    } else {
        Err(tr!(
            "The name \"{name}\" can only have letters, digits, - and _."
        ))
    }
}

/// What a server's entry must have.
pub fn check_config(name: &str, config: &Value) -> Result<(), String> {
    let Some(entry) = config.as_object() else {
        return Err(tr!("\"{name}\" must be an object."));
    };
    if entry.get("type").and_then(Value::as_str) == Some("sse") {
        return Err(tr!(
            "\"{name}\" uses the old SSE connection, which pi doesn't speak. Many of those \
             servers have a newer address ending in /mcp."
        ));
    }
    let text = |key: &str| {
        entry
            .get(key)
            .and_then(Value::as_str)
            .is_some_and(|text| !text.trim().is_empty())
    };
    if text("url") || text("command") {
        Ok(())
    } else {
        Err(tr!("\"{name}\" needs a \"url\" or a \"command\"."))
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    const TEXT: &str = r#"{
  "autoEnableCodemode": false,
  "mcpServers": {
    "notion": {"url": "https://mcp.notion.com/mcp", "timeout": 90},
    "blender": {"command": "uvx", "args": ["blender-mcp", "a b"], "env": {"X": "1"}, "enabled": false}
  }
}"#;

    fn names(file: &McpFile) -> Vec<&str> {
        file.servers().map(|(name, _)| name).collect()
    }

    #[test]
    fn unknown_things_stay() {
        let mut file = McpFile::parse(TEXT).unwrap();
        assert_eq!(names(&file), ["notion", "blender"]);
        assert!(file.enabled("notion") && !file.enabled("blender"));
        file.set_enabled("blender", true);
        file.set_enabled("notion", false);
        let file = McpFile::parse(&file.to_text()).unwrap();
        assert!(!file.enabled("notion") && file.enabled("blender"));
        assert_eq!(file.get("notion").unwrap()["timeout"], 90);
        assert_eq!(file.get("blender").unwrap().get("enabled"), None);
        assert!(file.to_text().contains("autoEnableCodemode"));
    }

    #[test]
    fn a_blank_file_has_no_servers() {
        let mut file = McpFile::parse(" \n").unwrap();
        assert_eq!(names(&file), Vec::<&str>::new());
        file.set("a", json!({"url": "https://a.example/mcp"}));
        assert_eq!(names(&file), ["a"]);
        file.remove("a");
        assert_eq!(names(&file), Vec::<&str>::new());
    }

    #[test]
    fn wrong_files_say_what_is_wrong() {
        for (text, wanted) in [
            ("[1]", "JSON object"),
            (r#"{"mcpServers": []}"#, "must be an object"),
            (r#"{"mcpServers": {"a b": {"url": "x"}}}"#, "letters"),
            (r#"{"mcpServers": {"a": {}}}"#, "\"url\" or a \"command\""),
            (
                r#"{"mcpServers": {"a": {"type": "sse", "url": "https://x"}}}"#,
                "SSE",
            ),
            ("{", "line 1"),
        ] {
            let error = McpFile::parse(text).unwrap_err();
            assert!(error.contains(wanted), "{text}: {error}");
        }
    }

    #[test]
    fn editing_an_online_server() {
        let mut file = McpFile::parse(TEXT).unwrap();
        let mut edited = Edited::of("notion", file.get("notion").unwrap());
        assert_eq!(edited.address, "https://mcp.notion.com/mcp");
        assert_eq!(edited.key, "");
        edited.name = "work".into();
        edited.key = "abc".into();
        file.edit("notion", &edited).unwrap();
        assert_eq!(names(&file), ["work", "blender"]);
        let config = file.get("work").unwrap();
        assert_eq!(config["headers"]["Authorization"], "Bearer abc");
        assert_eq!(config["timeout"], 90);
        assert_eq!(Edited::of("work", config).key, "abc");
        edited.key.clear();
        file.edit("work", &edited).unwrap();
        assert_eq!(file.get("work").unwrap().get("headers"), None);
    }

    #[test]
    fn context7_takes_its_key_its_own_way() {
        let mut file = McpFile::default();
        file.set("context7", json!({"url": "https://mcp.context7.com/mcp"}));
        let mut edited = Edited::of("context7", file.get("context7").unwrap());
        edited.key = "ctx7".into();
        file.edit("context7", &edited).unwrap();
        let config = file.get("context7").unwrap();
        assert_eq!(config["headers"], json!({"CONTEXT7_API_KEY": "ctx7"}));
        assert_eq!(Edited::of("context7", config).key, "ctx7");
    }

    #[test]
    fn sign_ins() {
        let text = r#"{
            "mcp__my_notion|https://mcp.notion.com/mcp": {"tokens": {"access_token": "x"}},
            "mcp__other|https://mcp.notion.com/mcp": {"client": {}},
            "https://old.example/": {"tokens": {"access_token": "y"}}
        }"#;
        let at = |url: &str| json!({ "url": url });
        let notion = at("https://mcp.notion.com/mcp");
        assert!(signed_in(text, "my-notion", &notion));
        assert!(!signed_in(text, "other", &notion));
        assert!(!signed_in(text, "my-notion", &at("https://else.example")));
        assert!(signed_in(text, "old", &at("https://old.example")));
        assert!(!signed_in(text, "x", &json!({"command": "x"})));
        assert!(!signed_in("", "my-notion", &notion));
    }

    #[test]
    fn editing_a_program() {
        let mut file = McpFile::parse(TEXT).unwrap();
        let mut edited = Edited::of("blender", file.get("blender").unwrap());
        assert_eq!(edited.address, "uvx blender-mcp 'a b'");
        edited.address = "uvx other".into();
        file.edit("blender", &edited).unwrap();
        let config = file.get("blender").unwrap();
        assert_eq!(config["args"], json!(["other"]));
        assert_eq!(config["env"]["X"], "1");
    }

    #[test]
    fn a_wrong_edit_changes_nothing() {
        let mut file = McpFile::parse(TEXT).unwrap();
        let before = file.clone();
        let edited = |name: &str, address: &str| Edited {
            name: name.into(),
            address: address.into(),
            key: String::new(),
        };
        for (server, wrong) in [
            ("notion", edited("blender", "https://x.example")),
            ("notion", edited("a b", "https://x.example")),
            ("notion", edited("notion", "x")),
            ("blender", edited("blender", " ")),
        ] {
            assert!(file.edit(server, &wrong).is_err());
        }
        assert_eq!(file, before);
    }
}

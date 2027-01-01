//! The servers as Settings and the plug button show them: `mcp.json`, the built-in ones and what
//! Pistachio keeps of each, put together.

use i18n::tr;
use serde_json::Value;

use crate::catalog::{BUILT_IN, BuiltIn, Computer, Symbol, built_in, symbol};
use crate::file::{McpFile, address};
use crate::settings::Settings;

/// Above this many tools, Code sessions search for a server's tools (`extension.ts` has the same
/// number).
const DIRECT_MAX: usize = 20;

/// Where a server is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Online,
    /// A program started on this computer.
    Computer,
}

#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::struct_excessive_bools)] // independent switches
pub struct Server {
    /// Its name in `mcp.json`, and in its tools' names.
    pub id: String,
    /// What it is called in the app.
    pub name: String,
    /// Its host, or its command, for the list.
    pub detail: String,
    pub place: Place,
    pub symbol: Symbol,
    /// Chats may use it.
    pub chat: bool,
    /// Code sessions use it (and pi in a terminal).
    pub code: bool,
    pub built_in: Option<&'static BuiltIn>,
    /// Its entry; `None` for a built-in one whose program isn't on this computer.
    pub config: Option<Value>,
    /// It is in `mcp.json`.
    pub saved: bool,
}

impl Server {
    /// Used nowhere.
    pub fn off(&self) -> bool {
        !self.chat && !self.code
    }

    /// Where it is used, for the list: `Chat and Code`; nothing while it is off.
    pub fn used_in(&self) -> Option<&'static str> {
        match (self.chat, self.code) {
            (true, true) => Some(tr!("Chat and Code")),
            (true, false) => Some(tr!("Chat only")),
            (false, true) => Some(tr!("Code only")),
            (false, false) => None,
        }
    }

    /// Whether its `tools` tools are described to the model with every message in Code, as
    /// `extension.ts` has it: not when there are many, which are searched for instead, nor when
    /// its entry in `mcp.json` says another way.
    pub fn described_in_code(&self, tools: usize) -> bool {
        match self.config.as_ref().map(|config| &config["exposure"]) {
            Some(Value::String(exposure)) => exposure == "direct",
            _ => tools <= DIRECT_MAX,
        }
    }

    /// It works without an account and has none yet, but takes one (at another address).
    pub fn takes_account(&self) -> bool {
        let (Some(built_in), Some(config)) = (self.built_in, &self.config) else {
            return false;
        };
        config["headers"].is_null()
            && config["url"].as_str() == built_in.without_account()
            && self.place == Place::Online
    }

    /// It can be used here: a service online, or a program that is or can be started.
    pub fn ready(&self) -> bool {
        self.config.is_some()
    }

    /// The page to get its program from, while it isn't on this computer.
    pub fn get(&self) -> Option<&'static str> {
        self.built_in
            .filter(|_| {
                !self.ready()
                    && (!self.is_zword() || crate::zword::Download::new().is_none())
                    && (!self.is_ownplayer() || crate::ownplayer::Download::new().is_none())
            })
            .and_then(|built_in| built_in.get)
    }

    /// It is Zword, which Pistachio downloads.
    pub fn is_zword(&self) -> bool {
        self.built_in.is_some() && self.symbol == Symbol::Zword
    }

    /// It is OwnPlayer, which Pistachio downloads.
    pub fn is_ownplayer(&self) -> bool {
        self.built_in.is_some() && self.symbol == Symbol::OwnPlayer
    }

    /// It is Sculta, which Pistachio downloads.
    pub fn is_sculta(&self) -> bool {
        self.built_in.is_some() && self.symbol == Symbol::Sculta
    }
}

/// Every server: the ones in `file`, then the built-in ones that aren't in it.
pub fn servers(file: &McpFile, settings: &Settings, computer: &Computer) -> Vec<Server> {
    let mut servers: Vec<Server> = file
        .servers()
        .map(|(id, config)| {
            let address = address(config);
            let place = place(config);
            let known = built_in(id);
            Server {
                id: id.to_owned(),
                name: known.map_or(id, |known| known.name).to_owned(),
                detail: match (host(&address), known) {
                    (Some(host), _) if place == Place::Online => host.to_owned(),
                    // However it is started here.
                    (_, Some(known)) if !known.is_online() => known.detail.to_owned(),
                    _ => short_command(config),
                },
                place,
                symbol: symbol(id, &address),
                chat: settings.chat(id),
                code: crate::file::is_enabled(config),
                built_in: known,
                config: Some(config.clone()),
                saved: true,
            }
        })
        .collect();
    for known in &BUILT_IN {
        let listed = servers.iter().any(|server| {
            server.id == known.id
                || server.place == Place::Online
                    && known.is_online()
                    && server.detail == known.detail
        });
        if listed || settings.hidden(known.id) {
            continue;
        }
        servers.push(Server {
            id: known.id.to_owned(),
            name: known.name.to_owned(),
            detail: known.detail.to_owned(),
            place: if known.is_online() {
                Place::Online
            } else {
                Place::Computer
            },
            symbol: symbol(known.id, ""),
            chat: false,
            code: false,
            built_in: Some(known),
            config: known.config(computer),
            saved: false,
        });
    }
    servers
}

fn place(config: &Value) -> Place {
    if config["url"].is_string() {
        Place::Online
    } else {
        Place::Computer
    }
}

/// `uvx blender-mcp` for `/opt/homebrew/bin/uvx blender-mcp`.
fn short_command(config: &Value) -> String {
    let command = config["command"].as_str().unwrap_or_default();
    let program = command.rsplit(['/', '\\']).next().unwrap_or(command);
    let args = config["args"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    crate::add::join_words(std::iter::once(program).chain(args))
}

/// The host (and port) of a URL.
pub fn host(url: &str) -> Option<&str> {
    let (scheme, rest) = url.split_once("://")?;
    let known = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    (known && !host.is_empty()).then_some(host)
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn list(text: &str, settings: &Settings) -> Vec<Server> {
        servers(
            &McpFile::parse(text).unwrap(),
            settings,
            &Computer::default(),
        )
    }

    #[test]
    fn the_built_in_ones_are_there_and_off() {
        let servers = list("", &Settings::default());
        let names: Vec<&str> = servers.iter().map(|server| server.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Hugging Face",
                "Context7",
                "Sculta",
                "Zword",
                "OwnPlayer",
                "SolidCraft"
            ]
        );
        assert!(servers.iter().all(|server| server.off() && !server.saved));
        assert!(servers[0].takes_account() && !servers[2].takes_account());
        assert!(!servers[0].is_sculta() && servers[2].is_sculta());
        assert!(servers[3].is_zword() && servers[3].place == Place::Computer);
        assert!(servers[4].is_ownplayer() && !servers[3].is_ownplayer());
        assert_eq!(servers[4].place, Place::Computer);
        assert_eq!((servers[0].get(), servers[2].get()), (None, None));
        // Pistachio downloads it where there is a build; elsewhere its releases page.
        let releases = crate::ownplayer::Download::new()
            .is_none()
            .then_some("https://github.com/seba2390/OwnPlayer/releases");
        assert_eq!(servers[4].get(), releases);
        assert_eq!(servers[5].get(), Some("https://solidcraft.io/download"));
    }

    #[test]
    fn many_tools_are_searched_for_in_code() {
        let servers = list(
            r#"{"mcpServers": {
                "plain": {"command": "a"},
                "direct": {"command": "a", "exposure": "direct"},
                "deferred": {"command": "a", "exposure": "deferred"}
            }}"#,
            &Settings::default(),
        );
        let described = |tools| [0, 1, 2].map(|ix: usize| servers[ix].described_in_code(tools));
        assert_eq!(described(20), [true, true, false]);
        assert_eq!(described(21), [false, true, false]);
    }

    #[test]
    fn what_is_in_the_file_comes_first_and_once() {
        let mut settings = Settings::default();
        settings.set_chat("hf", true);
        settings.set_chat("blender", true);
        settings.set_hidden("sculta", true);
        let servers = list(
            r#"{"mcpServers": {
                "blender": {"command": "/opt/bin/uvx", "args": ["blender-mcp"]},
                "hf": {"url": "https://huggingface.co/mcp", "enabled": false},
                "context7": {"url": "https://mcp.context7.com/mcp"}
            }}"#,
            &settings,
        );
        let shown: Vec<_> = servers
            .iter()
            .map(|server| {
                (
                    server.name.as_str(),
                    server.detail.as_str(),
                    server.used_in(),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("blender", "uvx blender-mcp", Some("Chat and Code")),
                ("hf", "huggingface.co", Some("Chat only")),
                ("Context7", "mcp.context7.com", Some("Code only")),
                ("Zword", "zword-mcp", None),
                ("OwnPlayer", "ownplayer --mcp", None),
                ("SolidCraft", "solidcraft-cli mcp", None),
            ]
        );
    }

    #[test]
    fn hosts() {
        assert_eq!(host("https://mcp.notion.com/mcp"), Some("mcp.notion.com"));
        assert_eq!(host("http://localhost:3000"), Some("localhost:3000"));
        assert_eq!(host("HTTPS://u:p@x.example?a"), Some("x.example"));
        assert_eq!(host("uvx blender-mcp"), None);
        assert_eq!(host("https://"), None);
    }
}

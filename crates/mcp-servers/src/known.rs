//! How each server was when it was last asked, and the tools it has.
//!
//! The extension reports it: started with [`MODE`], it connects every server that is used
//! somewhere and sets the status [`STATUS_KEY`] as they answer. The last report is kept in
//! [`FILE`], to show until there is a new one.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use serde_json::{Map, Value, json};

/// The extension's mode ([`crate::MODE_ENV`]) for this.
pub const MODE: &str = "probe";
/// The servers to ask, `a,b`; without it all that are used somewhere.
pub const ONLY_ENV: &str = "PISTACHIO_MCP_ONLY";
/// The status with the report.
pub const STATUS_KEY: &str = "pistachio-mcp-probe";
/// The last report, in the folder of the settings.
pub const FILE: &str = "known.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Connected,
    /// It wants the user to sign in.
    NeedsSignIn,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tool {
    pub name: String,
    /// It changes nothing: the server says so, or `extension.ts` knows it of OwnPlayer.
    pub reads: bool,
    /// The characters that describe it to the model; 0 where that isn't known yet.
    pub chars: usize,
}

impl Tool {
    /// Its name in words: `Search pages` for `search_pages`, `search-pages` or `searchPages`.
    pub fn title(&self) -> String {
        title(&self.name)
    }
}

/// A tool's name in words (the extension's questions say it the same way).
pub fn title(name: &str) -> String {
    let mut words = String::new();
    let mut before = ' ';
    for c in name.chars() {
        if matches!(c, '_' | '-' | '.' | ' ') {
            if !words.is_empty() && !words.ends_with(' ') {
                words.push(' ');
            }
        } else {
            let starts_word =
                c.is_ascii_uppercase() && (before.is_ascii_lowercase() || before.is_ascii_digit());
            if starts_word {
                words.push(' ');
            }
            if words.is_empty() {
                words.extend(c.to_uppercase());
            } else {
                words.extend(c.to_lowercase());
            }
        }
        before = c;
    }
    words.truncate(words.trim_end().len());
    words
}

/// What is known of one server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub state: State,
    pub tools: Vec<Tool>,
    /// Why it failed.
    pub error: Option<String>,
}

/// What the extension reports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub servers: BTreeMap<String, Known>,
    /// What is wrong with `mcp.json`.
    pub problems: Vec<String>,
    /// Every server answered or failed.
    pub done: bool,
}

/// Reads a report; `None` for text that is none.
pub fn parse(text: &str) -> Option<Report> {
    let report: Value = serde_json::from_str(text).ok()?;
    Some(Report {
        servers: read_servers(&report["servers"])?,
        problems: report["problems"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|problem| problem.as_str().map(str::to_owned))
            .collect(),
        done: report["done"].as_bool().unwrap_or(false),
    })
}

fn read_servers(value: &Value) -> Option<BTreeMap<String, Known>> {
    let servers = value.as_object()?;
    Some(
        servers
            .iter()
            .map(|(name, known)| {
                let known = Known {
                    state: match known["state"].as_str() {
                        Some("connected") => State::Connected,
                        Some("needs-auth") => State::NeedsSignIn,
                        _ => State::Failed,
                    },
                    tools: known["tools"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|tool| {
                            Some(Tool {
                                name: tool["name"].as_str()?.to_owned(),
                                reads: tool["reads"].as_bool().unwrap_or(false),
                                chars: tool["chars"]
                                    .as_u64()
                                    .and_then(|chars| chars.try_into().ok())
                                    .unwrap_or(0),
                            })
                        })
                        .collect(),
                    error: known["error"].as_str().map(str::to_owned),
                };
                (name.clone(), known)
            })
            .collect(),
    )
}

/// What was known when it was last kept in `dir`.
pub fn load(dir: &Path) -> BTreeMap<String, Known> {
    std::fs::read_to_string(dir.join(FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .and_then(|value| read_servers(&value))
        .unwrap_or_default()
}

/// Keeps `servers` in `dir`.
pub fn save(dir: &Path, servers: &BTreeMap<String, Known>) -> io::Result<()> {
    let object: Map<String, Value> = servers
        .iter()
        .map(|(name, known)| {
            let state = match known.state {
                State::Connected => "connected",
                State::NeedsSignIn => "needs-auth",
                State::Failed => "failed",
            };
            let tools: Vec<Value> = known
                .tools
                .iter()
                .map(|tool| json!({ "name": tool.name, "reads": tool.reads, "chars": tool.chars }))
                .collect();
            let mut entry = json!({ "state": state, "tools": tools });
            if let Some(error) = &known.error {
                entry["error"] = error.as_str().into();
            }
            (name.clone(), entry)
        })
        .collect();
    crate::settings::write(&dir.join(FILE), &Value::Object(object))
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn tools_in_words() {
        for (name, words) in [
            ("search_pages", "Search pages"),
            ("resolve-library-id", "Resolve library id"),
            ("deleteNote", "Delete note"),
            ("notion-create.page_", "Notion create page"),
            ("hub", "Hub"),
        ] {
            assert_eq!(title(name), words);
        }
    }

    #[test]
    fn a_report_is_read_and_kept() {
        let report = parse(
            r#"{"servers": {
                "demo": {"state": "connected", "tools": [{"name": "search", "reads": true, "chars": 480}, {"name": "delete", "reads": false}]},
                "linear": {"state": "needs-auth", "tools": []},
                "broken": {"state": "failed", "tools": [], "error": "spawn x ENOENT"}
            }, "problems": ["mcp.json: no"], "done": true}"#,
        )
        .unwrap();
        assert!(report.done);
        assert_eq!(report.problems, ["mcp.json: no"]);
        assert_eq!(report.servers["demo"].state, State::Connected);
        assert!(report.servers["demo"].tools[0].reads && !report.servers["demo"].tools[1].reads);
        assert_eq!(report.servers["linear"].state, State::NeedsSignIn);
        assert_eq!(
            report.servers["broken"].error.as_deref(),
            Some("spawn x ENOENT")
        );

        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), &report.servers).unwrap();
        assert_eq!(load(dir.path()), report.servers);
        assert!(load(&dir.path().join("none")).is_empty());
        assert_eq!(parse("no"), None);
    }
}

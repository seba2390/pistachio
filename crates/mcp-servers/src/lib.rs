//! MCP servers: programs and online services that give the model more tools, over the
//! [Model Context Protocol](https://modelcontextprotocol.io).
//!
//! pi does the talking. This crate has what Pistachio adds:
//!
//! - [`catalog`]: the servers it offers from the start, all off, and the symbols of known ones;
//! - [`file`]: `mcp.json`, pi's own list of servers, edited without losing what else is in it;
//! - [`settings`]: where each is used (chats, Code, not in this folder) and what its tools may do;
//! - [`add`]: what can be pasted to add one (an address, a command, JSON);
//! - [`known`]: how each server was when it was last asked, and its tools;
//! - [`sculta`], [`zword`] and [`ownplayer`]: downloading the built-in local programs;
//! - [`list`]: all of that as the servers Settings and the plug button show;
//! - the pi extension ([`EXTENSION_SOURCE`]) that connects them where they are used, and asks
//!   before a tool changes something.
//!
//! `mcp.json` is shared with pi in a terminal: `enabled` there is "Use in Code" here.

pub mod add;
pub mod catalog;
pub mod file;
pub mod known;
mod latest;
pub mod list;
pub mod ownplayer;
pub mod sculta;
pub mod settings;
pub mod zword;

use std::io;
use std::path::{Path, PathBuf};

pub use catalog::Symbol;
pub use file::McpFile;
pub use known::{Known, State, Tool};
pub use latest::installed;
pub use list::{Place, Server, servers};
pub use settings::{Permission, Settings};

/// The pi extension that connects the servers.
pub const EXTENSION_SOURCE: &str = include_str!("extension.ts");
/// Tells the extension where the settings are.
pub const DIR_ENV: &str = "PISTACHIO_MCP_DIR";
/// `chat`, `code` or `probe` ([`known`]).
pub const MODE_ENV: &str = "PISTACHIO_MCP_MODE";
/// The folder a Code session is for, as [`Settings`] name it.
pub const FOLDER_ENV: &str = "PISTACHIO_MCP_FOLDER";
/// The extension's command: `/pistachio-mcp use a,b` for a chat's servers, `/pistachio-mcp`
/// to read the settings again.
pub const COMMAND: &str = "pistachio-mcp";
/// The status with the names of the servers that are on in a conversation, `a,b`.
pub const STATUS_KEY: &str = "pistachio-mcp";
/// The custom entries a chat keeps its choice in: `{"servers": ["a"]}`.
pub const ENTRY: &str = "pistachio-mcp";
/// The first line of the question before a tool changes something, then the server's name
/// (after the mark every one of Pistachio's questions starts with).
pub const QUESTION_KIND: &str = "mcp:";

/// Writes the extension into `dir` (when it changed) and returns its path.
pub fn install_extension(dir: &Path) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join("extension.ts");
    if std::fs::read_to_string(&path).ok().as_deref() != Some(EXTENSION_SOURCE) {
        std::fs::write(&path, EXTENSION_SOURCE)?;
    }
    Ok(path)
}

/// The names in a [`STATUS_KEY`] status.
pub fn names(status: &str) -> Vec<String> {
    status
        .split(',')
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_extension_uses_the_same_names() {
        for name in [DIR_ENV, MODE_ENV, FOLDER_ENV, known::ONLY_ENV] {
            assert!(EXTENSION_SOURCE.contains(&format!("process.env.{name}")));
        }
        assert!(EXTENSION_SOURCE.contains(&format!("COMMAND = \"{COMMAND}\"")));
        assert!(EXTENSION_SOURCE.contains(&format!("STATUS_KEY = \"{STATUS_KEY}\"")));
        assert!(EXTENSION_SOURCE.contains(&format!("ENTRY = \"{ENTRY}\"")));
        assert!(EXTENSION_SOURCE.contains(&format!("PROBE_KEY = \"{}\"", known::STATUS_KEY)));
        assert!(EXTENSION_SOURCE.contains(&format!("pistachio-gate:{QUESTION_KIND}")));
        assert!(EXTENSION_SOURCE.contains(&format!("READS = \"{}\"", settings::READS)));
        for permission in [Permission::Allow, Permission::Off] {
            assert!(EXTENSION_SOURCE.contains(&format!("=== \"{}\"", permission.as_str())));
        }
        for file in [settings::FILE, settings::ALWAYS_FILE, known::FILE] {
            assert!(EXTENSION_SOURCE.contains(&format!("\"{file}\"")), "{file}");
        }
    }

    #[test]
    fn the_extension_is_written_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = install_extension(&dir.path().join("mcp")).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), EXTENSION_SOURCE);
        let written = path.metadata().unwrap().modified().unwrap();
        install_extension(&dir.path().join("mcp")).unwrap();
        assert_eq!(path.metadata().unwrap().modified().unwrap(), written);
    }

    #[test]
    fn a_status_names_the_servers() {
        assert_eq!(names("a,b"), ["a", "b"]);
        assert_eq!(names(""), Vec::<String>::new());
    }
}

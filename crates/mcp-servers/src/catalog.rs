//! The servers Pistachio offers from the start, and the symbols of the ones it knows.
//!
//! Every one of them is off until the user turns it on: nothing is written to `mcp.json`, and
//! nothing connects or starts before that.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// The symbol of a server, which the app has an icon for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Symbol {
    HuggingFace,
    Context7,
    Sculta,
    SolidCraft,
    Notion,
    Linear,
    Sentry,
    GitHub,
    GitLab,
    Figma,
    Slack,
    Blender,
    /// Any other server.
    Plug,
}

/// A server that is offered from the start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltIn {
    /// Its name in `mcp.json`.
    pub id: &'static str,
    pub name: &'static str,
    /// Where it comes from: its page, to get it or read about it.
    pub site: &'static str,
    /// Its address, or what it is called on this computer, as the list shows it.
    pub detail: &'static str,
    kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// It works without an account, at the first address; the second one asks to sign in.
    Online(&'static str, &'static str),
    Sculta,
    SolidCraft,
}

/// The servers offered from the start, in the order they are listed.
pub const BUILT_IN: [BuiltIn; 4] = [
    BuiltIn {
        id: "huggingface",
        name: "Hugging Face",
        site: "https://huggingface.co/mcp",
        detail: "huggingface.co",
        kind: Kind::Online(
            "https://huggingface.co/mcp",
            "https://huggingface.co/mcp?login",
        ),
    },
    BuiltIn {
        id: "context7",
        name: "Context7",
        site: "https://context7.com",
        detail: "mcp.context7.com",
        kind: Kind::Online(
            "https://mcp.context7.com/mcp",
            "https://mcp.context7.com/mcp/oauth",
        ),
    },
    BuiltIn {
        id: "sculta",
        name: "Sculta",
        site: "https://github.com/wrong-nebula/sculta",
        detail: "sculta-mcp",
        kind: Kind::Sculta,
    },
    BuiltIn {
        id: "solidcraft",
        name: "SolidCraft",
        site: "https://solidcraft.io/download",
        detail: "solidcraft-cli mcp",
        kind: Kind::SolidCraft,
    },
];

/// The built-in server called `id` in `mcp.json`.
pub fn built_in(id: &str) -> Option<&'static BuiltIn> {
    BUILT_IN.iter().find(|server| server.id == id)
}

impl BuiltIn {
    /// It is a service on the internet, not a program here.
    pub fn is_online(&self) -> bool {
        matches!(self.kind, Kind::Online(..))
    }

    /// Its address with an account, for one that works without.
    pub fn with_account(&self) -> Option<&'static str> {
        match self.kind {
            Kind::Online(_, url) => Some(url),
            _ => None,
        }
    }

    /// Its address without an account.
    pub fn without_account(&self) -> Option<&'static str> {
        match self.kind {
            Kind::Online(url, _) => Some(url),
            _ => None,
        }
    }

    /// Its entry for `mcp.json`; `None` while its program isn't on this computer.
    pub fn config(&self, computer: &Computer) -> Option<Value> {
        match self.kind {
            Kind::Online(url, _) => Some(json!({ "url": url })),
            // It writes files: only in the session's folder.
            Kind::Sculta => match computer.find("sculta-mcp") {
                Some(program) => Some(json!({ "command": program, "args": ["--root", "."] })),
                None => computer.find("npx").map(|_| {
                    json!({
                        "command": "npx",
                        "args": ["-y", "-p", "sculta-3d", "sculta-mcp", "--root", "."],
                    })
                }),
            },
            Kind::SolidCraft => computer
                .find("solidcraft-cli")
                .map(|program| json!({ "command": program, "args": ["mcp"] })),
        }
    }
}

/// Where programs are on this computer.
#[derive(Debug, Clone, Default)]
pub struct Computer {
    folders: Vec<PathBuf>,
}

impl Computer {
    /// Looks in `path` (the `PATH` pi gets) and in the folders the installers of the built-in
    /// servers use, which may not be on it.
    pub fn new(path: Option<&std::ffi::OsStr>, home: Option<&Path>) -> Self {
        let mut folders: Vec<PathBuf> =
            path.map_or_default(|path| std::env::split_paths(path).collect());
        if let Some(home) = home {
            if cfg!(windows) {
                let local = home.join("AppData").join("Local");
                folders.push(local.join("sculta").join("bin"));
                folders.push(local.join("Programs").join("SolidCraft"));
            } else {
                folders.push(home.join(".local/bin"));
            }
            if cfg!(target_os = "macos") {
                folders.push(home.join("Applications/SolidCraft.app/Contents/MacOS"));
            }
        }
        if cfg!(target_os = "macos") {
            folders.push("/Applications/SolidCraft.app/Contents/MacOS".into());
        }
        if let Some(programs) = std::env::var_os("ProgramFiles").filter(|_| cfg!(windows)) {
            folders.push(Path::new(&programs).join("SolidCraft"));
        }
        Self { folders }
    }

    /// Looks only in `folders`.
    pub fn with_folders(folders: Vec<PathBuf>) -> Self {
        Self { folders }
    }

    /// The path of `program`.
    fn find(&self, program: &str) -> Option<String> {
        let names: &[&str] = if cfg!(windows) {
            &["exe", "cmd"]
        } else {
            &[""]
        };
        self.folders
            .iter()
            .flat_map(|folder| {
                names
                    .iter()
                    .map(|extension| folder.join(program).with_extension(extension))
            })
            .find(|path| path.is_file())
            .map(|path| path.to_string_lossy().into_owned())
    }
}

/// The symbol of the server called `name` at `address` (a URL, or a command line).
pub fn symbol(name: &str, address: &str) -> Symbol {
    const KNOWN: [(&str, Symbol); 13] = [
        ("huggingface", Symbol::HuggingFace),
        ("hugging-face", Symbol::HuggingFace),
        ("context7", Symbol::Context7),
        ("sculta", Symbol::Sculta),
        ("solidcraft", Symbol::SolidCraft),
        ("notion", Symbol::Notion),
        ("linear", Symbol::Linear),
        ("sentry", Symbol::Sentry),
        ("github", Symbol::GitHub),
        ("gitlab", Symbol::GitLab),
        ("figma", Symbol::Figma),
        ("slack", Symbol::Slack),
        ("blender", Symbol::Blender),
    ];
    let host = crate::list::host(address);
    let place = host.unwrap_or(address).to_lowercase();
    let name = name.to_lowercase();
    // What it is called first: a program's address may name another one (github.com/…/blender).
    let word = |text: &str, known: &str| {
        text.split(|c: char| !c.is_alphanumeric() && c != '-')
            .flat_map(|part| part.split('-').chain([part]))
            .any(|part| part == known)
    };
    KNOWN
        .iter()
        .find(|(known, _)| word(&name, known))
        .or_else(|| KNOWN.iter().find(|(known, _)| word(&place, known)))
        .map_or(Symbol::Plug, |(_, symbol)| *symbol)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn computer(programs: &[&str]) -> (tempfile::TempDir, Computer) {
        let dir = tempfile::tempdir().unwrap();
        for program in programs {
            let mut path = dir.path().join(program);
            if cfg!(windows) {
                path.set_extension("exe");
            }
            std::fs::write(path, "").unwrap();
        }
        let computer = Computer::with_folders(vec![dir.path().to_owned()]);
        (dir, computer)
    }

    #[test]
    fn online_servers_are_always_there() {
        let (_dir, computer) = computer(&[]);
        let config = built_in("huggingface").unwrap().config(&computer);
        assert_eq!(config, Some(json!({ "url": "https://huggingface.co/mcp" })));
    }

    #[test]
    fn programs_are_there_once_installed() {
        let (_dir, none) = computer(&[]);
        assert_eq!(built_in("sculta").unwrap().config(&none), None);
        assert_eq!(built_in("solidcraft").unwrap().config(&none), None);

        let (_dir, npm) = computer(&["npx"]);
        let config = built_in("sculta").unwrap().config(&npm).unwrap();
        assert_eq!(config["command"], "npx");
        assert_eq!(config["args"][3], "sculta-mcp");
        assert_eq!(built_in("solidcraft").unwrap().config(&npm), None);

        // Its own program comes before npm's.
        let (dir, all) = computer(&["npx", "sculta-mcp", "solidcraft-cli"]);
        let config = built_in("sculta").unwrap().config(&all).unwrap();
        let command = config["command"].as_str().unwrap();
        assert!(Path::new(command).starts_with(dir.path()), "{command}");
        assert_eq!(config["args"], json!(["--root", "."]));
        let config = built_in("solidcraft").unwrap().config(&all).unwrap();
        assert_eq!(config["args"], json!(["mcp"]));
    }

    #[test]
    fn symbols_go_by_name_then_address() {
        for (name, address, wanted) in [
            ("hf", "https://huggingface.co/mcp", Symbol::HuggingFace),
            ("notion", "https://mcp.notion.com/mcp", Symbol::Notion),
            ("work", "https://mcp.linear.app/mcp", Symbol::Linear),
            ("blender", "uvx blender-mcp", Symbol::Blender),
            ("3d", "uvx blender-mcp", Symbol::Blender),
            ("my-notion", "npx something", Symbol::Notion),
            ("collinear", "https://example.com/mcp", Symbol::Plug),
            ("files", "npx -y server-filesystem .", Symbol::Plug),
        ] {
            assert_eq!(symbol(name, address), wanted, "{name} {address}");
        }
    }
}

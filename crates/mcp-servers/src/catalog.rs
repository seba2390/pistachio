//! The servers Pistachio offers from the start, and the symbols of the ones it knows.
//!
//! Every one of them is off until the user turns it on: nothing is written to `mcp.json`, and
//! nothing connects or starts before that.

use i18n::mark;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::{ownplayer, sculta, zword};

/// The symbol of a server, which the app has an icon for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Symbol {
    HuggingFace,
    Context7,
    Sculta,
    Zword,
    OwnPlayer,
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
    /// What it does, in a few words.
    pub summary: &'static str,
    /// What it is, a paragraph each.
    pub about: &'static [&'static str],
    /// Its page, to read about it.
    pub site: &'static str,
    /// The page to get its program from.
    pub get: Option<&'static str>,
    /// Its address, or what it is called on this computer, as the list shows it.
    pub detail: &'static str,
    kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// It works without an account, at the first address; the second one asks to sign in.
    Online(&'static str, &'static str),
    Sculta,
    Zword,
    OwnPlayer,
    SolidCraft,
}

/// The servers offered from the start, in the order they are listed.
pub const BUILT_IN: [BuiltIn; 6] = [
    BuiltIn {
        id: "huggingface",
        name: "Hugging Face",
        summary: mark!("Finds models, datasets and papers"),
        about: &[mark!(
            "Finds AI models, datasets, research papers and apps on Hugging Face."
        )],
        site: "https://huggingface.co",
        get: None,
        detail: "huggingface.co",
        kind: Kind::Online(
            "https://huggingface.co/mcp",
            "https://huggingface.co/mcp?login",
        ),
    },
    BuiltIn {
        id: "context7",
        name: "Context7",
        summary: mark!("Looks up library documentation"),
        about: &[mark!(
            "Looks up the current documentation of programming libraries, so the model doesn't \
             rely on old knowledge."
        )],
        site: "https://context7.com",
        get: None,
        detail: "mcp.context7.com",
        kind: Kind::Online(
            "https://mcp.context7.com/mcp",
            "https://mcp.context7.com/mcp/oauth",
        ),
    },
    BuiltIn {
        id: "sculta",
        name: "Sculta",
        summary: mark!("Makes 3D models"),
        about: &[
            mark!("A compact 3D modeling engine built for AI agents, written in pure Rust."),
            mark!(
                "It replaces headless Blender for modeling, booleans and studio previews: one small \
             program instead of a 953 MB install and brittle bpy scripts. The model writes short \
             Sculta-Pipe scripts, picks edges and faces by name, gets strict watertight booleans \
             and snapshots to go back to, and sees its work rendered without a GPU."
            ),
        ],
        site: "https://github.com/wrong-nebula/sculta",
        // Pistachio downloads it.
        get: None,
        detail: "sculta-mcp",
        kind: Kind::Sculta,
    },
    BuiltIn {
        id: "zword",
        name: "Zword",
        summary: mark!("Analyzes and decompiles binaries"),
        about: &[mark!(
            "Analyzes and decompiles binaries, libraries and firmware for AI agents."
        )],
        site: "https://github.com/sai2fast/zword",
        get: Some("https://github.com/sai2fast/zword/releases"),
        detail: "zword-mcp",
        kind: Kind::Zword,
    },
    BuiltIn {
        id: "ownplayer",
        name: "OwnPlayer",
        summary: mark!("Finds songs and builds playlists"),
        about: &[mark!(
            "Finds songs, builds playlists and plays music in OwnPlayer, a native player for the \
             music you own."
        )],
        site: "https://seba2390.github.io/OwnPlayer/",
        get: Some("https://github.com/seba2390/OwnPlayer/releases"),
        detail: "ownplayer --mcp",
        kind: Kind::OwnPlayer,
    },
    BuiltIn {
        id: "solidcraft",
        name: "SolidCraft",
        summary: mark!("Models and measures 3D parts"),
        about: &[
            mark!(
                "Free, open-source parametric 3D CAD for Windows, macOS and Linux, written in Rust."
            ),
            mark!(
                "A free alternative to Fusion 360 with AI agents built in: the model can sketch, \
             model, measure and check parts and assemblies while you watch, and everything stays \
             editable on the timeline. Exports STEP, STL and 3MF."
            ),
        ],
        site: "https://solidcraft.io",
        get: Some("https://solidcraft.io/download"),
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

    /// The address its page is shown as.
    pub fn site_label(&self) -> &'static str {
        self.site.trim_start_matches("https://")
    }

    /// Its entry for `mcp.json`; `None` while its program isn't on this computer.
    pub fn config(&self, computer: &Computer) -> Option<Value> {
        match self.kind {
            Kind::Online(url, _) => Some(json!({ "url": url })),
            // It writes files: only in the session's folder.
            Kind::Sculta => computer
                .downloaded_sculta()
                .map(|(node, script)| json!({ "command": node, "args": [script, "--root", "."] }))
                .or_else(|| {
                    let program = computer.find("sculta-mcp")?;
                    Some(json!({ "command": program, "args": ["--root", "."] }))
                }),
            Kind::Zword => computer
                .downloaded_zword()
                .or_else(|| computer.find("zword-mcp"))
                .map(|program| {
                    let store = zword::store(&computer.zword);
                    json!({
                        "command": program,
                        "args": [
                            "--import-root",
                            ".",
                            "--store",
                            store.to_string_lossy(),
                            "--tools",
                            "compact",
                            "--no-local-session",
                        ],
                    })
                }),
            // Pistachio asks before each of its tools that changes something, so the player may
            // do all it can; it never changes the music files.
            Kind::OwnPlayer => computer
                .downloaded_ownplayer()
                .or_else(|| {
                    computer
                        .find("ownplayer")
                        .filter(|program| ownplayer::installed_has_mcp(Path::new(program)))
                })
                .map(|program| {
                    json!({
                        "command": program,
                        "args": [
                            "--mcp",
                            "--allow-playlists",
                            "--allow-playback",
                            "--allow-library",
                        ],
                    })
                }),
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
    /// Where Sculta is downloaded to ([`sculta`]).
    sculta: PathBuf,
    /// Where Zword is downloaded to ([`zword`]).
    zword: PathBuf,
    /// Where OwnPlayer is downloaded to ([`ownplayer`]).
    ownplayer: PathBuf,
    /// The Node.js Pistachio installs with pi, where there was no recent one.
    server_node: Option<PathBuf>,
}

impl Computer {
    /// Looks in `path` (the `PATH` pi gets) and in the folders the installers of the built-in
    /// servers use, which may not be on it. Each managed server has its own download folder.
    pub fn new(
        path: Option<&std::ffi::OsStr>,
        home: Option<&Path>,
        sculta: PathBuf,
        zword: PathBuf,
        ownplayer: PathBuf,
    ) -> Self {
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
                folders.push(home.join("Applications/OwnPlayer.app/Contents/MacOS"));
            }
        }
        if cfg!(target_os = "macos") {
            folders.push("/Applications/SolidCraft.app/Contents/MacOS".into());
            folders.push("/Applications/OwnPlayer.app/Contents/MacOS".into());
        }
        if let Some(programs) = std::env::var_os("ProgramFiles").filter(|_| cfg!(windows)) {
            folders.push(Path::new(&programs).join("SolidCraft"));
        }
        let server_node = home.map(|home| {
            let node = home.join(".pistachio").join("server").join("node");
            if cfg!(windows) {
                node.join("node.exe")
            } else {
                node.join("bin").join("node")
            }
        });
        Self {
            folders,
            sculta,
            zword,
            ownplayer,
            server_node,
        }
    }

    /// Looks only in `folders` and the managed download folders.
    pub fn with_folders(
        folders: Vec<PathBuf>,
        sculta: PathBuf,
        zword: PathBuf,
        ownplayer: PathBuf,
    ) -> Self {
        Self {
            folders,
            sculta,
            zword,
            ownplayer,
            server_node: None,
        }
    }

    /// The Node.js that can run a server. The one on the `PATH` goes by its name: its folder may
    /// be called after a version that is replaced.
    fn node(&self) -> Option<String> {
        let own = |path: PathBuf| path.to_string_lossy().into_owned();
        self.server_node
            .clone()
            .filter(|path| path.is_file())
            .map(own)
            .or_else(|| self.find("node").map(|_| "node".to_owned()))
            .or_else(|| sculta::own_node(&self.sculta).map(own))
    }

    /// Node.js and the script of the Sculta that was downloaded.
    fn downloaded_sculta(&self) -> Option<(String, String)> {
        let script = sculta::script(&self.sculta)?;
        Some((self.node()?, script.to_string_lossy().into_owned()))
    }

    /// Whether Pistachio downloaded Sculta.
    pub fn has_downloaded_sculta(&self) -> bool {
        sculta::script(&self.sculta).is_some()
    }

    /// What there is to download for Sculta; `None` where it can't run.
    pub fn sculta_download(&self) -> Option<sculta::Download> {
        sculta::Download::new(self.node().is_some())
    }

    fn downloaded_zword(&self) -> Option<String> {
        zword::program(&self.zword).map(|path| path.to_string_lossy().into_owned())
    }

    pub fn has_downloaded_zword(&self) -> bool {
        self.downloaded_zword().is_some()
    }

    fn downloaded_ownplayer(&self) -> Option<String> {
        ownplayer::program(&self.ownplayer).map(|path| path.to_string_lossy().into_owned())
    }

    pub fn has_downloaded_ownplayer(&self) -> bool {
        self.downloaded_ownplayer().is_some()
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
    const KNOWN: [(&str, Symbol); 15] = [
        ("huggingface", Symbol::HuggingFace),
        ("hugging-face", Symbol::HuggingFace),
        ("context7", Symbol::Context7),
        ("sculta", Symbol::Sculta),
        ("zword", Symbol::Zword),
        ("ownplayer", Symbol::OwnPlayer),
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
        let computer = Computer::with_folders(
            vec![dir.path().to_owned()],
            dir.path().join("sculta"),
            dir.path().join("zword"),
            dir.path().join("ownplayer"),
        );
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

        let (dir, all) = computer(&["node", "sculta-mcp", "solidcraft-cli"]);
        let sculta = built_in("sculta").unwrap();
        let config = sculta.config(&all).unwrap();
        let command = config["command"].as_str().unwrap();
        assert!(Path::new(command).starts_with(dir.path()), "{command}");
        assert_eq!(config["args"], json!(["--root", "."]));
        // The one Pistachio downloaded comes first.
        let script = dir.path().join("sculta/app/bin/sculta-mcp.mjs");
        std::fs::create_dir_all(script.parent().unwrap()).unwrap();
        std::fs::write(&script, "").unwrap();
        let config = sculta.config(&all).unwrap();
        assert_eq!(config["command"], "node");
        assert_eq!(config["args"][0], script.to_string_lossy().as_ref());
        assert_eq!(config["args"][1], "--root");
        let config = built_in("solidcraft").unwrap().config(&all).unwrap();
        assert_eq!(config["args"], json!(["mcp"]));
    }

    #[test]
    fn zword_uses_the_installed_mcp_and_the_session_folder() {
        let (_dir, none) = computer(&[]);
        let built_in = built_in("zword").unwrap();
        assert_eq!(built_in.config(&none), None);
        let (dir, computer) = computer(&["zword-mcp"]);
        let external = built_in.config(&computer).unwrap();
        assert_eq!(
            external["args"],
            json!([
                "--import-root",
                ".",
                "--store",
                dir.path().join("zword").join("store").to_string_lossy(),
                "--tools",
                "compact",
                "--no-local-session"
            ])
        );
        assert!(Path::new(external["command"].as_str().unwrap()).starts_with(dir.path()));
        let folder = dir.path().join("zword/app");
        std::fs::create_dir_all(&folder).unwrap();
        let executable = folder.join(if cfg!(windows) {
            "zword-mcp.exe"
        } else {
            "zword-mcp"
        });
        std::fs::write(&executable, "").unwrap();
        assert!(computer.has_downloaded_zword());
        let installed = built_in.config(&computer).unwrap();
        assert_eq!(installed["command"], executable.to_string_lossy().as_ref());
        assert_eq!(installed["args"], external["args"]);
    }

    #[test]
    fn ownplayer_prefers_its_download_and_may_change_what_it_asks_for() {
        let (dir, none) = computer(&[]);
        let built_in = built_in("ownplayer").unwrap();
        assert_eq!(built_in.config(&none), None);
        // Installed elsewhere: its name is that of the download's folder.
        let bin = dir.path().join("bin");
        std::fs::create_dir(&bin).unwrap();
        let mut player = bin.join("ownplayer");
        if cfg!(windows) {
            player.set_extension("exe");
        }
        std::fs::write(&player, "").unwrap();
        let computer = Computer::with_folders(
            vec![bin],
            dir.path().join("sculta"),
            dir.path().join("zword"),
            dir.path().join("ownplayer"),
        );
        let installed = built_in.config(&computer).unwrap();
        assert_eq!(
            installed["args"],
            json!([
                "--mcp",
                "--allow-playlists",
                "--allow-playback",
                "--allow-library"
            ])
        );
        assert_eq!(installed["command"], player.to_string_lossy().as_ref());
        assert!(!computer.has_downloaded_ownplayer());
        let executable = dir
            .path()
            .join("ownplayer/app")
            .join(if cfg!(target_os = "macos") {
                "OwnPlayer.app/Contents/MacOS/ownplayer"
            } else {
                "bin/ownplayer"
            });
        std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
        std::fs::write(&executable, "").unwrap();
        assert!(computer.has_downloaded_ownplayer());
        let downloaded = built_in.config(&computer).unwrap();
        assert_eq!(downloaded["command"], executable.to_string_lossy().as_ref());
        assert_eq!(downloaded["args"], installed["args"]);
    }

    #[test]
    fn sculta_needs_a_node() {
        let (dir, computer) = computer(&[]);
        let bin = dir.path().join("sculta/app/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("sculta-mcp.mjs"), "").unwrap();
        let sculta = built_in("sculta").unwrap();
        assert_eq!(sculta.config(&computer), None);
        assert!(computer.sculta_download().unwrap().node.is_some());

        let name = if cfg!(windows) { "node.exe" } else { "node" };
        let node = dir.path().join("sculta/node/bin").join(name);
        std::fs::create_dir_all(node.parent().unwrap()).unwrap();
        std::fs::write(&node, "").unwrap();
        let config = sculta.config(&computer).unwrap();
        assert_eq!(config["command"], node.to_string_lossy().as_ref());
        assert_eq!(computer.sculta_download().unwrap().node, None);
    }

    #[test]
    fn symbols_go_by_name_then_address() {
        for (name, address, wanted) in [
            ("hf", "https://huggingface.co/mcp", Symbol::HuggingFace),
            ("notion", "https://mcp.notion.com/mcp", Symbol::Notion),
            ("work", "https://mcp.linear.app/mcp", Symbol::Linear),
            ("blender", "uvx blender-mcp", Symbol::Blender),
            ("music", "/usr/bin/ownplayer --mcp", Symbol::OwnPlayer),
            ("3d", "uvx blender-mcp", Symbol::Blender),
            ("my-notion", "npx something", Symbol::Notion),
            ("collinear", "https://example.com/mcp", Symbol::Plug),
            ("files", "npx -y server-filesystem .", Symbol::Plug),
        ] {
            assert_eq!(symbol(name, address), wanted, "{name} {address}");
        }
    }
}

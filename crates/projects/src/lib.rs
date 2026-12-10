//! Projects: named groups of conversations, Chat and Code alike, that share an artifacts
//! folder.
//!
//! A project is a folder of its own under the projects folder
//! (`<agent dir>/pistachio/projects/<id>/`): `project.json` names it and lists its
//! conversations by their pi session files, and `artifacts/` holds what its conversations make
//! (documents, pictures, data), which every conversation in the project can read and change.
//! Session files stay where pi keeps them: a project only points at them.
//!
//! A shared project ([`shared`]) also has its folder in its owner's Google Drive, kept the
//! same as the one here ([`sync`]).

pub mod conversations;
pub mod invitation;
pub mod remote;
pub mod shared;
pub mod sync;
pub mod tracked;

use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// A project's description in its folder.
pub const FILE: &str = "project.json";

/// The folder in a project's folder that its conversations share.
pub const ARTIFACTS: &str = "artifacts";

/// The longest name a project may have, in characters.
pub const MAX_NAME: usize = 80;

/// A project, as saved in its [`FILE`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    /// The name of its folder; never changes.
    #[serde(skip)]
    pub id: String,
    pub name: String,
    /// When it was made, in seconds since 1970.
    #[serde(default)]
    pub created: u64,
    /// Its conversations: pi's session files on this computer.
    #[serde(default)]
    pub sessions: Vec<PathBuf>,
    /// Set when the project is shared through Google Drive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<shared::Shared>,
    /// What joins the project's files (and, shared, its members') by itself.
    #[serde(default)]
    pub sharing: Sharing,
    /// Conversations shared one by one (Share on a conversation), when not all are.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared_sessions: Vec<PathBuf>,
    /// What this version doesn't know (a newer one wrote it), kept for the next save.
    #[serde(flatten)]
    pub unknown: serde_json::Map<String, serde_json::Value>,
}

/// What joins a project by itself. In a shared project, what joins is shared.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sharing {
    /// Its conversations and the files they make.
    Everything,
    /// The files its conversations make.
    Files,
    /// Only what one adds (shares) oneself.
    #[default]
    Manual,
}

impl Sharing {
    /// Whether files the conversations make join by themselves.
    pub fn files(self) -> bool {
        matches!(self, Self::Everything | Self::Files)
    }

    /// Whether the conversations themselves are shared.
    pub fn conversations(self) -> bool {
        self == Self::Everything
    }
}

impl Project {
    /// Whether `session` (a session file) is one of its conversations.
    pub fn contains(&self, session: &Path) -> bool {
        self.sessions.iter().any(|path| path == session)
    }

    /// Whether `session`, one of its conversations, is shared: all are with Everything, else
    /// those shared one by one.
    pub fn shares(&self, session: &Path) -> bool {
        self.contains(session)
            && (self.sharing.conversations() || self.shared_sessions.iter().any(|p| p == session))
    }

    /// The conversations shared with the others; `None` when none are.
    pub fn shared_conversations(&self) -> Option<Vec<PathBuf>> {
        let shared: Vec<PathBuf> = self
            .sessions
            .iter()
            .filter(|session| self.shares(session))
            .cloned()
            .collect();
        (!shared.is_empty()).then_some(shared)
    }
}

/// The projects in one folder.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// `<app dir>/projects`.
    pub fn in_app_dir(app_dir: &Path) -> Self {
        Self::new(app_dir.join("projects"))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The folder of the project `id`.
    pub fn folder(&self, id: &str) -> PathBuf {
        self.dir.join(id)
    }

    /// The artifacts folder of the project `id`.
    pub fn artifacts(&self, id: &str) -> PathBuf {
        self.folder(id).join(ARTIFACTS)
    }

    /// Every project that can be read, oldest first. A folder without a readable
    /// [`FILE`] is skipped (and logged).
    pub fn load(&self) -> Vec<Project> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut projects: Vec<Project> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter_map(|entry| {
                let id = entry.file_name().to_str()?.to_owned();
                let path = entry.path().join(FILE);
                let bytes = std::fs::read(&path).ok()?;
                match serde_json::from_slice::<Project>(&bytes) {
                    Ok(project) => Some(Project { id, ..project }),
                    Err(error) => {
                        log::warn!("skipping the project in {}: {error}", path.display());
                        None
                    }
                }
            })
            .collect();
        projects.sort_by(|a, b| a.created.cmp(&b.created).then_with(|| a.id.cmp(&b.id)));
        projects
    }

    /// Makes a project named `name` (see [`clean_name`]) with an empty artifacts folder.
    pub fn create(&self, name: &str) -> io::Result<Project> {
        let name = clean_name(name).ok_or_else(|| invalid("A project needs a name."))?;
        std::fs::create_dir_all(&self.dir)?;
        let base = slug(&name);
        let id = (0..100)
            .map(|attempt| {
                if attempt == 0 {
                    base.clone()
                } else {
                    format!("{base}-{}", fastrand::u32(1000..10_000))
                }
            })
            .find(|id| !self.folder(id).exists())
            .ok_or_else(|| io::Error::new(io::ErrorKind::AlreadyExists, "no free folder name"))?;
        std::fs::create_dir_all(self.artifacts(&id))?;
        let project = Project {
            id,
            name,
            created: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_secs()),
            sessions: Vec::new(),
            shared: None,
            sharing: Sharing::default(),
            shared_sessions: Vec::new(),
            unknown: serde_json::Map::new(),
        };
        self.save(&project)?;
        Ok(project)
    }

    /// Writes `project`'s [`FILE`] atomically (temp file and rename), and makes sure its
    /// artifacts folder exists.
    pub fn save(&self, project: &Project) -> io::Result<()> {
        let folder = self.folder(&project.id);
        std::fs::create_dir_all(folder.join(ARTIFACTS))?;
        let bytes = serde_json::to_vec_pretty(project).map_err(io::Error::other)?;
        write_atomically(&folder.join(FILE), &bytes)
    }
}

/// `name` trimmed, with its whitespace runs made single spaces and cut to [`MAX_NAME`]
/// characters, or `None` when nothing is left.
pub fn clean_name(name: &str) -> Option<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name: String = name.chars().take(MAX_NAME).collect();
    let name = name.trim_end().to_owned();
    (!name.is_empty()).then_some(name)
}

/// A folder name for a project called `name`: lowercase letters, digits and dashes
/// (`"Q3 Report!"` → `q3-report`), `project` when nothing of it is left.
pub fn slug(name: &str) -> String {
    let mut slug = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
        if slug.len() >= 40 {
            break;
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        "project".to_owned()
    } else {
        slug.to_owned()
    }
}

/// The project that has `session` among its conversations. A side chat whose own file is in
/// no project belongs to its conversation's (`side_chat_of`).
pub fn project_of<'a>(
    projects: &'a [Project],
    session: &Path,
    side_chat_of: Option<&Path>,
) -> Option<&'a Project> {
    projects
        .iter()
        .find(|project| project.contains(session))
        .or_else(|| {
            let parent = side_chat_of?;
            projects.iter().find(|project| project.contains(parent))
        })
}

/// What the agent is told about the project it works in, appended to pi's system prompt: its
/// name only. The project's files are Pistachio's to keep, so the model never hears of them.
pub fn system_prompt(name: &str) -> String {
    format!("This conversation is part of the project \"{name}\".")
}

/// A file in a project's artifacts folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Artifact {
    pub path: PathBuf,
    /// Its path in the artifacts folder (`charts/q3.png`).
    pub name: String,
    pub modified: SystemTime,
    /// How it stands (see [`with_states`]); default until then.
    pub state: FileState,
}

/// How one of a project's files stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FileState {
    /// Added from this computer ([`tracked`]): its source is followed.
    pub tracked: bool,
    /// Tracked, and its source is gone from this computer (the project keeps it).
    pub missing: bool,
    /// Shared project: the copy here is the one in Drive (else it is on its way).
    pub synced: bool,
}

/// Fills in the [`FileState`] of `artifacts`, files of the project in `project_folder`:
/// tracked or not, and, with `shared`, whether the last sync round left them as they are now.
pub fn with_states(project_folder: &Path, shared: bool, artifacts: &mut Artifacts) {
    let tracked = tracked::load(project_folder);
    let missing = tracked::missing(&tracked);
    let synced = if shared {
        remote::load_state(&project_folder.join(shared::SYNC_STATE))
    } else {
        std::collections::BTreeMap::new()
    };
    for artifact in &mut artifacts.recent {
        let in_sync = synced.get(&artifact.name).is_some_and(|last| {
            std::fs::metadata(&artifact.path).is_ok_and(|meta| {
                let modified_ms = meta
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |since| {
                        u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
                    });
                meta.len() == last.size && modified_ms == last.modified_ms
            })
        });
        artifact.state = FileState {
            tracked: tracked.contains_key(&artifact.name),
            missing: missing.contains(&artifact.name),
            synced: in_sync,
        };
    }
}

/// The newest files of an artifacts folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Artifacts {
    /// Newest first, at most the number asked for.
    pub recent: Vec<Artifact>,
    /// How many files there are in all.
    pub total: usize,
}

/// The `limit` newest files in `dir` and its subfolders, leaving out hidden files and
/// folders (`.DS_Store`, `.git`). It stops looking after [`MAX_SCANNED`] entries.
pub fn recent_artifacts(dir: &Path, limit: usize) -> Artifacts {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    let mut scanned = 0;
    while let Some(folder) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            scanned += 1;
            if scanned > MAX_SCANNED {
                break;
            }
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() {
                let modified = entry
                    .metadata()
                    .and_then(|meta| meta.modified())
                    .unwrap_or(UNIX_EPOCH);
                let name = path
                    .strip_prefix(dir)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .into_owned();
                files.push(Artifact {
                    path,
                    name,
                    modified,
                    state: FileState::default(),
                });
            }
        }
    }
    let total = files.len();
    files.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| a.name.cmp(&b.name))
    });
    files.truncate(limit);
    Artifacts {
        recent: files,
        total,
    }
}

/// How many folder entries [`recent_artifacts`] looks at, at most.
pub const MAX_SCANNED: usize = 20_000;

/// Writes `bytes` to `path` through a temporary file beside it, so readers (and Drive for
/// desktop) never see half a file.
pub(crate) fn write_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let name = path
        .file_name()
        .map_or_default(|name| name.to_string_lossy().into_owned());
    let tmp = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, path)
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn creates_saves_and_loads_projects() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("projects"));
        assert_eq!(store.load(), Vec::new());

        let mut first = store.create("  Q3   report ").unwrap();
        assert_eq!(first.id, "q3-report");
        assert_eq!(first.name, "Q3 report");
        assert!(store.artifacts(&first.id).is_dir());
        // Same name again: a folder of its own.
        let second = store.create("Q3 report").unwrap();
        assert_ne!(second.id, first.id);
        assert!(second.id.starts_with("q3-report-"));

        first.sessions.push("/s/a.jsonl".into());
        first.name = "Renamed".into();
        store.save(&first).unwrap();
        let loaded = store.load();
        assert_eq!(loaded.len(), 2);
        let again = loaded
            .iter()
            .find(|project| project.id == first.id)
            .unwrap();
        assert_eq!(again, &first);
        assert!(store.create("   ").is_err());
    }

    #[test]
    fn keeps_what_a_newer_version_wrote_and_skips_unreadable_projects() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        std::fs::create_dir_all(dir.path().join("a")).unwrap();
        std::fs::write(
            dir.path().join("a").join(FILE),
            r#"{"name":"A","sessions":["/s/1.jsonl"],"future":{"drive":"x"}}"#,
        )
        .unwrap();
        std::fs::create_dir_all(dir.path().join("broken")).unwrap();
        std::fs::write(dir.path().join("broken").join(FILE), "not json").unwrap();
        std::fs::create_dir_all(dir.path().join("empty")).unwrap();

        let projects = store.load();
        assert_eq!(projects.len(), 1);
        let project = &projects[0];
        assert_eq!(project.id, "a");
        assert!(project.contains(Path::new("/s/1.jsonl")));
        store.save(project).unwrap();
        let text = std::fs::read_to_string(dir.path().join("a").join(FILE)).unwrap();
        assert!(text.contains("\"drive\""), "{text}");
        assert!(!text.contains("\"id\""), "{text}");
    }

    #[test]
    fn names_and_folder_names() {
        assert_eq!(clean_name(" a \n b "), Some("a b".to_owned()));
        assert_eq!(clean_name(""), None);
        assert_eq!(clean_name(&"x".repeat(200)).unwrap().len(), MAX_NAME);
        assert_eq!(slug("Q3 Report!"), "q3-report");
        assert_eq!(slug("Ærø — trip"), "r-trip");
        assert_eq!(slug("!!!"), "project");
        assert!(slug(&"long name ".repeat(20)).len() <= 40);
    }

    #[test]
    fn side_chats_belong_to_their_conversations_project() {
        let project = |id: &str, sessions: &[&str]| Project {
            id: id.into(),
            name: id.into(),
            created: 0,
            sessions: sessions.iter().map(Into::into).collect(),
            shared: None,
            sharing: Sharing::default(),
            shared_sessions: Vec::new(),
            unknown: serde_json::Map::new(),
        };
        let projects = [project("a", &["/s/1"]), project("b", &["/s/2"])];
        let of = |session: &str, parent: Option<&str>| {
            project_of(&projects, Path::new(session), parent.map(Path::new))
                .map(|project| project.id.as_str())
        };
        assert_eq!(of("/s/2", None), Some("b"));
        assert_eq!(of("/s/3", Some("/s/1")), Some("a"));
        assert_eq!(of("/s/3", None), None);
    }

    #[test]
    fn the_agent_hears_only_the_projects_name() {
        let text = system_prompt("Trip");
        assert!(text.contains("\"Trip\""));
        assert!(!text.contains("artifacts"));
    }

    #[test]
    fn lists_the_newest_artifacts_without_hidden_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("charts")).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        let write = |name: &str, secs: u64| {
            let path = root.join(name);
            std::fs::write(&path, "x").unwrap();
            let time = UNIX_EPOCH + std::time::Duration::from_secs(secs);
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(time)
                .unwrap();
        };
        write("old.md", 100);
        write("charts/q3.png", 300);
        write("new.csv", 200);
        write(".DS_Store", 400);
        write(".git/HEAD", 500);
        let artifacts = recent_artifacts(root, 2);
        assert_eq!(artifacts.total, 3);
        let names: Vec<&str> = artifacts.recent.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["charts/q3.png", "new.csv"]);
        assert_eq!(
            recent_artifacts(&root.join("missing"), 3),
            Artifacts::default()
        );
    }
}

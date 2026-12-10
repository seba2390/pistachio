//! The files one added to a project: each is a file somewhere on this computer (a Code
//! session's folder, a download), copied into the project's files folder ([`crate::ARTIFACTS`])
//! when added and again whenever it changes. In a shared project that folder is what syncs with
//! Drive, so a tracked file is shared, and shared again on every change.
//!
//! - Renamed in its folder: found again by its content, and renamed in the project too.
//! - Deleted on this computer: the project keeps its last copy (and Drive with it).
//! - Removed from the project ([`remove`]): the copy goes, and a shared project's sync then moves
//!   it to Drive's trash. That is the only way a file leaves the project.
//!
//! The list is `tracked.json` in the project's folder: copy name → where it comes from.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::sync::md5_of;

/// The list of tracked files, in a project's folder.
pub const FILE: &str = "tracked.json";

/// A file changing this recently may still be being written: it is copied on a later look.
const SETTLE: Duration = Duration::from_secs(1);

/// Where a tracked file comes from, and what was copied of it last.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub path: PathBuf,
    pub md5: String,
    pub size: u64,
    /// Its last change when it was last looked at, in milliseconds since 1970.
    pub modified_ms: u64,
}

/// A project's tracked files: copy name (its path in the files folder) → source.
pub type Tracked = BTreeMap<String, Source>;

pub fn load(project_folder: &Path) -> Tracked {
    std::fs::read(project_folder.join(FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn save(project_folder: &Path, tracked: &Tracked) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(tracked).map_err(io::Error::other)?;
    crate::write_atomically(&project_folder.join(FILE), &bytes)
}

/// What a look at the tracked files did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// A new or changed copy of the file (copy name).
    Copied(String),
    /// Renamed where it is, so renamed in the project.
    Renamed { from: String, to: String },
    /// Deleted from the project (by another member, through Drive): no longer tracked.
    Dropped(String),
}

/// Adds the file at `source` to the project whose folder is `project_folder` (files in
/// `files`), copying it now. A file already tracked is copied again if it changed. Returns its
/// copy name.
pub fn add(project_folder: &Path, files: &Path, source: &Path) -> io::Result<String> {
    add_as(project_folder, files, source, None)
}

/// [`add`], named `wanted` in the project (`notes/q3.md`) rather than by its file name.
pub fn add_as(
    project_folder: &Path,
    files: &Path,
    source: &Path,
    wanted: Option<&str>,
) -> io::Result<String> {
    let source = std::path::absolute(source)?;
    if !source.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("{} is not a file", source.display()),
        ));
    }
    if source.starts_with(project_folder) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "this file is already one of the project's",
        ));
    }
    let mut tracked = load(project_folder);
    let name = match tracked.iter().find(|(_, known)| known.path == source) {
        Some((name, _)) => name.clone(),
        None => {
            let wanted = wanted
                .filter(|wanted| usable_name(wanted))
                .unwrap_or_else(|| file_name(&source));
            free_name(&tracked, files, wanted)
        }
    };
    let copied = copy(&source, &files.join(&name))?;
    tracked.insert(name.clone(), copied);
    save(project_folder, &tracked)?;
    Ok(name)
}

/// Takes the file `name` out of the project: its copy is deleted (a shared project's sync then
/// trashes it in Drive) and it is no longer tracked. Its source stays.
pub fn remove(project_folder: &Path, files: &Path, name: &str) -> io::Result<()> {
    let path = files.join(name);
    match std::fs::remove_file(&path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut tracked = load(project_folder);
    if tracked.remove(name).is_some() {
        save(project_folder, &tracked)?;
    }
    Ok(())
}

/// Looks at every tracked file: copies the changed ones, follows renames and forgets the ones
/// whose copy was deleted elsewhere.
pub fn refresh(project_folder: &Path, files: &Path) -> io::Result<Vec<Change>> {
    let mut tracked = load(project_folder);
    if tracked.is_empty() {
        return Ok(Vec::new());
    }
    let mut changes = Vec::new();
    let names: Vec<String> = tracked.keys().cloned().collect();
    for name in names {
        let Some(source) = tracked.get(&name).cloned() else {
            continue;
        };
        let copy_path = files.join(&name);
        let stat = stat(&source.path);
        let unchanged = stat.is_some_and(|(size, modified_ms)| {
            size == source.size && modified_ms == source.modified_ms
        });
        if !copy_path.exists() {
            // Its copy was deleted (by a member, through Drive): it left the project, unless
            // it changed here since.
            if stat.is_none() || unchanged || md5_of(&source.path)? == source.md5 {
                tracked.remove(&name);
                changes.push(Change::Dropped(name));
                continue;
            }
        }
        match stat {
            Some(_) if unchanged && copy_path.exists() => {}
            Some((_, modified_ms)) => {
                if settling(modified_ms) {
                    continue;
                }
                let md5 = md5_of(&source.path)?;
                if md5 == source.md5 && copy_path.exists() {
                    // Touched, not changed.
                    let (size, modified_ms) = stat.unwrap_or_default();
                    tracked.insert(
                        name,
                        Source {
                            size,
                            modified_ms,
                            ..source
                        },
                    );
                } else {
                    let copied = copy(&source.path, &copy_path)?;
                    tracked.insert(name.clone(), copied);
                    changes.push(Change::Copied(name));
                }
            }
            None => {
                let Some(found) = find_renamed(&source, &tracked) else {
                    continue;
                };
                // Renamed where it is: the same folder in the project, the new name.
                let renamed = match name.rsplit_once('/') {
                    Some((dir, _)) => format!("{dir}/{}", file_name(&found)),
                    None => file_name(&found).to_owned(),
                };
                let to = free_name(&tracked, files, &renamed);
                if copy_path.exists() {
                    if let Some(parent) = files.join(&to).parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::rename(&copy_path, files.join(&to))?;
                }
                let (size, modified_ms) = stat_of(&found).unwrap_or_default();
                tracked.remove(&name);
                tracked.insert(
                    to.clone(),
                    Source {
                        path: found,
                        md5: source.md5,
                        size,
                        modified_ms,
                    },
                );
                changes.push(Change::Renamed { from: name, to });
            }
        }
    }
    save(project_folder, &tracked)?;
    Ok(changes)
}

/// The copy names whose source is gone from this computer (the project keeps their copy).
pub fn missing(tracked: &Tracked) -> BTreeSet<String> {
    tracked
        .iter()
        .filter(|(_, source)| !source.path.exists())
        .map(|(name, _)| name.clone())
        .collect()
}

/// A file in the deleted source's folder with its content that isn't tracked already: the
/// source renamed.
fn find_renamed(source: &Source, tracked: &Tracked) -> Option<PathBuf> {
    let folder = source.path.parent()?;
    let entries = std::fs::read_dir(folder).ok()?;
    entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .filter(|path| tracked.values().all(|known| known.path != *path))
        .filter(|path| stat_of(path).is_some_and(|(size, _)| size == source.size))
        .find(|path| md5_of(path).is_ok_and(|md5| md5 == source.md5))
}

/// `wanted` if no other tracked file (or untracked copy) has it, else `name (2).ext`, ...
fn free_name(tracked: &Tracked, files: &Path, wanted: &str) -> String {
    let (stem, ext) = match wanted.rfind('.') {
        Some(dot) if dot > 0 => (&wanted[..dot], &wanted[dot..]),
        _ => (wanted, ""),
    };
    (1..10_000_u32)
        .map(|n| {
            if n == 1 {
                wanted.to_owned()
            } else {
                format!("{stem} ({n}){ext}")
            }
        })
        .find(|name| !tracked.contains_key(name) && !files.join(name).exists())
        .unwrap_or_else(|| format!("{stem} ({}){ext}", fastrand::u64(..)))
}

/// Whether `name` can be a path in the files folder: relative, `/`-separated, no hidden or
/// `..` parts.
fn usable_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains('\\')
        && name
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.'))
}

fn file_name(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.starts_with('.'))
        .unwrap_or("file")
}

/// Copies `source` to `dest` through a temporary file, and what was copied.
fn copy(source: &Path, dest: &Path) -> io::Result<Source> {
    let folder = dest.parent().expect("a copy is in the files folder");
    std::fs::create_dir_all(folder)?;
    let name = dest
        .file_name()
        .map_or_default(|name| name.to_string_lossy().into_owned());
    let tmp = folder.join(format!(".{name}.{}.copy", std::process::id()));
    std::fs::copy(source, &tmp)?;
    std::fs::rename(&tmp, dest).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    let (size, modified_ms) = stat_of(source).unwrap_or_default();
    Ok(Source {
        path: source.to_path_buf(),
        md5: md5_of(dest)?,
        size,
        modified_ms,
    })
}

fn stat(path: &Path) -> Option<(u64, u64)> {
    stat_of(path)
}

/// Size and last change (milliseconds since 1970) of the file at `path`.
fn stat_of(path: &Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(path)
        .ok()
        .filter(std::fs::Metadata::is_file)?;
    Some((meta.len(), millis(meta.modified().ok()?)))
}

fn millis(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |since| {
        u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
    })
}

fn settling(modified_ms: u64) -> bool {
    millis(SystemTime::now()).saturating_sub(modified_ms)
        < u64::try_from(SETTLE.as_millis()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    struct Setup {
        _dir: tempfile::TempDir,
        project: PathBuf,
        files: PathBuf,
        work: PathBuf,
    }

    fn setup() -> Setup {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("project");
        let files = project.join("artifacts");
        let work = dir.path().join("work");
        std::fs::create_dir_all(&files).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        Setup {
            _dir: dir,
            project,
            files,
            work,
        }
    }

    /// Writes `text` to `path`, dated about a minute ago (so it isn't still settling). Each
    /// write gets a later time than the one before: two writes of the same length within one
    /// millisecond would otherwise look unchanged, as they did on a fast CI runner.
    fn write(path: &Path, text: &str) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static WRITES: AtomicU64 = AtomicU64::new(0);
        std::fs::write(path, text).unwrap();
        let nth = WRITES.fetch_add(1, Ordering::Relaxed);
        let old = SystemTime::now() - Duration::from_secs(60) + Duration::from_millis(10 * nth);
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(old)
            .unwrap();
    }

    #[test]
    fn adds_copies_and_follows_changes() {
        let s = setup();
        let haiku = s.work.join("haiku.txt");
        write(&haiku, "golden loaf");
        let name = add(&s.project, &s.files, &haiku).unwrap();
        assert_eq!(name, "haiku.txt");
        assert_eq!(
            std::fs::read_to_string(s.files.join("haiku.txt")).unwrap(),
            "golden loaf"
        );
        // Added again: the same entry.
        assert_eq!(add(&s.project, &s.files, &haiku).unwrap(), "haiku.txt");
        assert_eq!(refresh(&s.project, &s.files).unwrap(), vec![]);

        write(&haiku, "warm banana bread");
        assert_eq!(
            refresh(&s.project, &s.files).unwrap(),
            vec![Change::Copied("haiku.txt".into())]
        );
        assert_eq!(
            std::fs::read_to_string(s.files.join("haiku.txt")).unwrap(),
            "warm banana bread"
        );
    }

    #[test]
    fn same_names_from_other_folders_get_their_own() {
        let s = setup();
        std::fs::create_dir_all(s.work.join("b")).unwrap();
        write(&s.work.join("notes.md"), "a");
        write(&s.work.join("b/notes.md"), "b");
        assert_eq!(
            add(&s.project, &s.files, &s.work.join("notes.md")).unwrap(),
            "notes.md"
        );
        assert_eq!(
            add(&s.project, &s.files, &s.work.join("b/notes.md")).unwrap(),
            "notes (2).md"
        );
    }

    #[test]
    fn a_deleted_source_keeps_its_copy() {
        let s = setup();
        let haiku = s.work.join("haiku.txt");
        write(&haiku, "x");
        add(&s.project, &s.files, &haiku).unwrap();
        std::fs::remove_file(&haiku).unwrap();
        assert_eq!(refresh(&s.project, &s.files).unwrap(), vec![]);
        assert!(s.files.join("haiku.txt").exists());
        let tracked = load(&s.project);
        assert_eq!(missing(&tracked), BTreeSet::from(["haiku.txt".to_owned()]));
        // Back again, changed: copied again.
        write(&haiku, "y");
        assert_eq!(
            refresh(&s.project, &s.files).unwrap(),
            vec![Change::Copied("haiku.txt".into())]
        );
    }

    #[test]
    fn follows_a_rename() {
        let s = setup();
        let haiku = s.work.join("haiku.txt");
        write(&haiku, "golden loaf");
        add(&s.project, &s.files, &haiku).unwrap();
        std::fs::rename(&haiku, s.work.join("banana.txt")).unwrap();
        assert_eq!(
            refresh(&s.project, &s.files).unwrap(),
            vec![Change::Renamed {
                from: "haiku.txt".into(),
                to: "banana.txt".into()
            }]
        );
        assert!(!s.files.join("haiku.txt").exists());
        assert!(s.files.join("banana.txt").exists());
        assert_eq!(
            load(&s.project)["banana.txt"].path,
            s.work.join("banana.txt")
        );
    }

    #[test]
    fn removing_deletes_the_copy_only() {
        let s = setup();
        let haiku = s.work.join("haiku.txt");
        write(&haiku, "x");
        add(&s.project, &s.files, &haiku).unwrap();
        remove(&s.project, &s.files, "haiku.txt").unwrap();
        assert!(haiku.exists());
        assert!(!s.files.join("haiku.txt").exists());
        assert!(load(&s.project).is_empty());
    }

    #[test]
    fn a_copy_deleted_through_drive_drops_the_file() {
        let s = setup();
        let haiku = s.work.join("haiku.txt");
        write(&haiku, "x");
        add(&s.project, &s.files, &haiku).unwrap();
        std::fs::remove_file(s.files.join("haiku.txt")).unwrap();
        assert_eq!(
            refresh(&s.project, &s.files).unwrap(),
            vec![Change::Dropped("haiku.txt".into())]
        );
        assert!(load(&s.project).is_empty());
    }

    #[test]
    fn keeps_a_given_path_in_the_project() {
        let s = setup();
        std::fs::create_dir_all(s.work.join("src")).unwrap();
        write(&s.work.join("src/main.rs"), "fn main() {}");
        let name = add_as(
            &s.project,
            &s.files,
            &s.work.join("src/main.rs"),
            Some("src/main.rs"),
        )
        .unwrap();
        assert_eq!(name, "src/main.rs");
        assert!(s.files.join("src/main.rs").exists());
        // Nothing outside the files folder, nor hidden.
        write(&s.work.join("a.txt"), "x");
        for bad in ["../a.txt", "/a.txt", ".env", "x/../a.txt"] {
            let name = add_as(&s.project, &s.files, &s.work.join("a.txt"), Some(bad)).unwrap();
            assert_eq!(name, "a.txt", "{bad}");
            remove(&s.project, &s.files, &name).unwrap();
        }
    }

    #[test]
    fn refuses_folders_and_the_projects_own_files() {
        let s = setup();
        assert!(add(&s.project, &s.files, &s.work).is_err());
        write(&s.files.join("own.txt"), "x");
        assert!(add(&s.project, &s.files, &s.files.join("own.txt")).is_err());
    }
}

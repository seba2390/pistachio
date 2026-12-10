//! A copy of someone else's session that one continues as one's own ("Copy to continue").

use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::side_chat::{iso_time, uuid_v7};

/// The folder pi keeps the sessions of `cwd` in, under `sessions` (pi's own naming:
/// `/Users/ann/notes` is `--Users-ann-notes--`).
pub fn folder_for(sessions: &Path, cwd: &Path) -> PathBuf {
    let text = cwd.to_string_lossy();
    let safe: String = text
        .trim_start_matches(['/', '\\'])
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':') {
                '-'
            } else {
                c
            }
        })
        .collect();
    sessions.join(format!("--{safe}--"))
}

/// Copies the session at `source` as a new session in `cwd` (its file in pi's folder for
/// `cwd` under `sessions`): a new id and time, the same history. Returns the new file.
///
/// # Errors
/// When `source` can't be read, has no session header, or the copy can't be written.
pub fn copy_to_continue(source: &Path, sessions: &Path, cwd: &Path) -> io::Result<PathBuf> {
    let text = std::fs::read_to_string(source)?;
    let (first, rest) = text.split_once('\n').unwrap_or((text.as_str(), ""));
    let mut header: serde_json::Map<String, serde_json::Value> = serde_json::from_str(first)
        .ok()
        .filter(|header: &serde_json::Map<_, _>| {
            header.get("type").and_then(|kind| kind.as_str()) == Some("session")
        })
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "not a session file"))?;
    let now = SystemTime::now();
    let id = uuid_v7(now);
    let time = iso_time(now);
    header.insert("id".into(), id.clone().into());
    header.insert("timestamp".into(), time.clone().into());
    header.insert("cwd".into(), cwd.to_string_lossy().into_owned().into());
    let folder = folder_for(sessions, cwd);
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(format!("{}_{id}.jsonl", time.replace([':', '.'], "-")));
    let mut copy = serde_json::Value::Object(header).to_string();
    copy.push('\n');
    copy.push_str(rest);
    std::fs::write(&path, copy)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_folders_like_pi() {
        assert_eq!(
            folder_for(Path::new("/s"), Path::new("/private/tmp/a b/c")),
            Path::new("/s/--private-tmp-a b-c--")
        );
    }

    #[test]
    fn copies_with_a_new_header() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("theirs.jsonl");
        std::fs::write(
            &source,
            "{\"type\":\"session\",\"version\":3,\"id\":\"old\",\"timestamp\":\"t\",\"cwd\":\"/x\"}\n\
             {\"type\":\"message\",\"id\":\"1\"}\n",
        )
        .unwrap();
        let sessions = dir.path().join("sessions");
        let cwd = dir.path().join("chat");
        let copy = copy_to_continue(&source, &sessions, &cwd).unwrap();
        assert!(copy.starts_with(folder_for(&sessions, &cwd)));
        let text = std::fs::read_to_string(&copy).unwrap();
        let mut lines = text.lines();
        let header: serde_json::Value = serde_json::from_str(lines.next().unwrap()).unwrap();
        assert_ne!(header["id"], "old");
        assert_eq!(header["version"], 3);
        assert_eq!(header["cwd"], cwd.to_string_lossy().as_ref());
        assert_eq!(lines.next(), Some("{\"type\":\"message\",\"id\":\"1\"}"));
        assert!(copy_to_continue(&copy.with_extension("none"), &sessions, &cwd).is_err());
    }
}

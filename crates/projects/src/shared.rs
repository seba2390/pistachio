//! A shared project's folder in Google Drive, beyond a local project's `project.json` and
//! `artifacts/`:
//!
//! ```text
//! members/<email>.json      each member's name, written by that member
//! conversations/<email>/    each member's pi session files (pi --session-dir)
//! ```
//!
//! Each member writes only their own member file and conversations folder, so Drive for desktop
//! never has two people changing one file; the artifacts are the only files everyone changes.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The folder with a file per member.
pub const MEMBERS: &str = "members";

/// The folder with a folder of session files per member.
pub const CONVERSATIONS: &str = "conversations";

/// What makes a project shared, saved in its `project.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shared {
    /// The id of the project's folder in Google Drive (what invitations point at).
    pub folder_id: String,
    /// The Google account (email) of the member who made it and shares it.
    pub owner: String,
}

/// A member of a shared project, as written in `members/<email>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub email: String,
    /// The name shown for them; their email when empty.
    #[serde(default)]
    pub name: String,
    /// When they joined, in seconds since 1970.
    #[serde(default)]
    pub joined: u64,
    /// What this version doesn't know (a newer one wrote it), kept for the next save.
    #[serde(flatten)]
    pub unknown: serde_json::Map<String, serde_json::Value>,
}

impl Member {
    /// The name to show: their name, else their email.
    pub fn label(&self) -> &str {
        if self.name.trim().is_empty() {
            &self.email
        } else {
            &self.name
        }
    }
}

/// `email` made a file or folder name, or `None` when it can't be one (no `@`, a path
/// separator, or a leading dot). Emails are kept as they are, lowercased.
pub fn email_key(email: &str) -> Option<String> {
    let email = email.trim().to_lowercase();
    let usable = email.contains('@')
        && !email.starts_with('.')
        && !email
            .chars()
            .any(|c| matches!(c, '/' | '\\' | ':') || c.is_control() || c.is_whitespace());
    usable.then_some(email)
}

/// The folder `email`'s pi keeps their conversations of the project in `folder` in.
pub fn conversations_dir(folder: &Path, email: &str) -> Option<PathBuf> {
    Some(folder.join(CONVERSATIONS).join(email_key(email)?))
}

/// The members of the project in `folder`, by email. Unreadable member files are skipped.
pub fn members(folder: &Path) -> Vec<Member> {
    let Ok(entries) = std::fs::read_dir(folder.join(MEMBERS)) else {
        return Vec::new();
    };
    let mut members: Vec<Member> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let key = path.file_stem()?.to_str()?.to_owned();
            if path.extension()? != "json" || email_key(&key).as_deref() != Some(key.as_str()) {
                return None;
            }
            let bytes = std::fs::read(&path).ok()?;
            match serde_json::from_slice::<Member>(&bytes) {
                // The file's name is the email that counts.
                Ok(member) => Some(Member {
                    email: key,
                    ..member
                }),
                Err(error) => {
                    log::warn!("skipping the member in {}: {error}", path.display());
                    None
                }
            }
        })
        .collect();
    members.sort_by(|a, b| a.email.cmp(&b.email));
    members
}

/// Writes `member`'s file in the project in `folder` and makes their conversations folder.
pub fn join(folder: &Path, member: &Member) -> io::Result<()> {
    let key = email_key(&member.email)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "not an email address"))?;
    let members = folder.join(MEMBERS);
    std::fs::create_dir_all(&members)?;
    std::fs::create_dir_all(folder.join(CONVERSATIONS).join(&key))?;
    let member = Member {
        email: key.clone(),
        ..member.clone()
    };
    let bytes = serde_json::to_vec_pretty(&member).map_err(io::Error::other)?;
    crate::write_atomically(&members.join(format!("{key}.json")), &bytes)
}

/// Each member's conversations folder in the project in `folder` that exists, by email: the
/// folders pi's session files are listed from.
pub fn conversation_dirs(folder: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(folder.join(CONVERSATIONS)) else {
        return Vec::new();
    };
    let mut dirs: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            (email_key(&name).as_deref() == Some(name.as_str())).then(|| (name, entry.path()))
        })
        .collect();
    dirs.sort();
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn member(email: &str, name: &str) -> Member {
        Member {
            email: email.to_owned(),
            name: name.to_owned(),
            joined: 1,
            unknown: serde_json::Map::new(),
        }
    }

    #[test]
    fn emails_make_safe_names() {
        assert_eq!(
            email_key(" Ann@Example.com "),
            Some("ann@example.com".to_owned())
        );
        assert_eq!(email_key("ann"), None);
        assert_eq!(email_key("../x@y"), None);
        assert_eq!(email_key(".x@y"), None);
        assert_eq!(email_key("a b@c"), None);
        assert_eq!(email_key("a\\b@c"), None);
    }

    #[test]
    fn members_join_and_list_their_conversations() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        join(folder, &member("Bo@Example.org", "Bo")).unwrap();
        join(folder, &member("ann@example.com", "")).unwrap();
        // Someone else's stray files are left out.
        std::fs::write(folder.join(MEMBERS).join("notes.txt"), "x").unwrap();
        std::fs::write(folder.join(MEMBERS).join("bad@x.json"), "{").unwrap();
        std::fs::create_dir_all(folder.join(CONVERSATIONS).join(".tmp")).unwrap();

        let members = members(folder);
        let emails: Vec<&str> = members.iter().map(|m| m.email.as_str()).collect();
        assert_eq!(emails, ["ann@example.com", "bo@example.org"]);
        assert_eq!(members[0].label(), "ann@example.com");
        assert_eq!(members[1].label(), "Bo");

        let dirs = conversation_dirs(folder);
        assert_eq!(
            dirs,
            [
                (
                    "ann@example.com".to_owned(),
                    folder.join("conversations/ann@example.com")
                ),
                (
                    "bo@example.org".to_owned(),
                    folder.join("conversations/bo@example.org")
                ),
            ]
        );
        assert_eq!(
            conversations_dir(folder, "Ann@Example.com"),
            Some(folder.join("conversations/ann@example.com"))
        );
        assert!(join(folder, &member("nobody", "")).is_err());
    }
}

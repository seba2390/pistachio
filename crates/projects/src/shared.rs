//! Shared projects: a project whose folder is also in its owner's Google Drive, shared with
//! the people they invite. Pistachio keeps the copy on each member's computer and the folder in
//! Drive the same through Drive's API ([`crate::sync`]): nobody needs Drive for desktop.
//!
//! The folder in Drive:
//!
//! ```text
//! <project name>/           shared with every member, who may change it
//!   artifacts/              what the members' conversations make, shared by all
//!   members/<email>.json    written by each member when they join
//! ```
//!
//! An invitation is Pistachio's own email from the inviter's Gmail ([`crate::invitation`]), or
//! when that can't be sent, Google's own sharing email with the link in its message. Its link
//! goes to Pistachio's join page, which opens `pistachio://join?project=<folder id>`.

use serde::{Deserialize, Serialize};

/// The folder in Drive with a file per member who joined.
pub const MEMBERS: &str = "members";

/// The file in the project's folder here with what both sides had after the last sync.
pub const SYNC_STATE: &str = "sync.json";

/// The mark Pistachio puts on its folders in Drive (an `appProperties` key).
pub const DRIVE_MARK: &str = "pistachio";

/// The web page an invitation links to; it opens Pistachio.
pub const JOIN_PAGE: &str = "https://seba2390.github.io/pistachio/join.html";

/// The address the join page opens.
pub const JOIN_URL: &str = "pistachio://join";

/// What makes a project shared, saved in its `project.json`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Shared {
    /// The id of the project's folder in Drive (what invitations point at).
    pub folder_id: String,
    /// The Google account (email) the folder belongs to.
    pub owner: String,
    /// The ids of its `artifacts` and `members` folders in Drive.
    #[serde(default)]
    pub artifacts_id: String,
    #[serde(default)]
    pub members_id: String,
    /// The people it is shared with, as last read from Drive (shown while offline).
    #[serde(default)]
    pub members: Vec<Member>,
    /// The Google account (email) this computer made or joined it with; empty in projects
    /// from before it was kept.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub account: String,
}

/// Someone a shared project is shared with.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Member {
    pub email: String,
    /// The name Google has for them; empty when it has none.
    #[serde(default)]
    pub name: String,
    /// Whether they have joined from Pistachio (else they are invited).
    #[serde(default)]
    pub joined: bool,
    /// Whether the Drive folder is theirs.
    #[serde(default)]
    pub owner: bool,
    /// Whether they may only read (they get the files; what they add isn't shared).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reader: bool,
}

/// What a member may do in a shared project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Access {
    /// Get the files, and see who is in it.
    Read,
    /// Also add, change and remove files.
    #[default]
    Write,
}

impl Access {
    /// Their role on the Drive folder.
    pub fn role(self) -> &'static str {
        match self {
            Self::Read => "reader",
            Self::Write => "writer",
        }
    }

    /// The access a Drive role gives.
    pub fn of_role(role: &str) -> Self {
        match role {
            "owner" | "organizer" | "fileOrganizer" | "writer" => Self::Write,
            _ => Self::Read,
        }
    }
}

impl Shared {
    /// Whether the project is Google account `email`'s here: the account it was made or joined
    /// with, or, when that wasn't kept, its owner or one of its members.
    pub fn belongs_to(&self, email: &str) -> bool {
        let email = email.trim().to_lowercase();
        if !self.account.is_empty() {
            return self.account.to_lowercase() == email;
        }
        self.owner.to_lowercase() == email
            || self.members.iter().any(|member| member.email == email)
    }

    /// Whether `email` may change the project's files: yes unless the members as last read
    /// say they only read.
    pub fn can_write(&self, email: &str) -> bool {
        let email = email.trim().to_lowercase();
        !self
            .members
            .iter()
            .any(|member| member.email == email && member.reader)
    }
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

    /// The letter on their face in the sidebar.
    pub fn initial(&self) -> String {
        self.label()
            .chars()
            .find(|c| c.is_alphanumeric())
            .map_or_else(|| "?".to_owned(), |c| c.to_uppercase().collect())
    }
}

/// A member's file in `members/`, written when they join.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MemberFile {
    pub email: String,
    #[serde(default)]
    pub name: String,
    /// When they joined, in seconds since 1970.
    #[serde(default)]
    pub joined: u64,
}

/// `email` lowercased and trimmed, or `None` when it can't be an address (or a file name).
pub fn email_key(email: &str) -> Option<String> {
    let email = email.trim().to_lowercase();
    let (user, domain) = email.split_once('@')?;
    let usable = !user.is_empty()
        && !user.starts_with('.')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains('@')
        && !email.chars().any(|c| {
            matches!(c, '/' | '\\' | ':' | '<' | '>' | '"' | ',' | ';')
                || c.is_control()
                || c.is_whitespace()
        });
    usable.then_some(email)
}

/// The addresses in `text` (pasted from anywhere: separated by commas, semicolons, spaces or
/// lines, maybe as `Name <address>`), lowercased, without repeats; and the words with an `@`
/// that aren't addresses.
pub fn parse_emails(text: &str) -> (Vec<String>, Vec<String>) {
    let mut emails: Vec<String> = Vec::new();
    let mut invalid = Vec::new();
    for word in text.split(|c: char| matches!(c, ',' | ';') || c.is_whitespace()) {
        let word = word.trim_matches(|c: char| matches!(c, '<' | '>' | '"' | '\'' | '(' | ')'));
        if word.is_empty() {
            continue;
        }
        match email_key(word) {
            Some(email) if !emails.contains(&email) => emails.push(email),
            Some(_) => {}
            // Words without an `@` are names around the addresses (`Ann <ann@...>`).
            None if !word.contains('@') => {}
            None => invalid.push(word.to_owned()),
        }
    }
    (emails, invalid)
}

/// Whether `id` can be a Drive id (letters, digits, `-` and `_`).
pub fn is_drive_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 200
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

/// The link in an invitation to the project whose Drive folder is `folder_id`.
pub fn join_link(folder_id: &str) -> String {
    format!("{JOIN_PAGE}?project={folder_id}")
}

/// The Drive folder an opened join address (`pistachio://join?project=...`, or the join
/// page's own address) is for.
pub fn join_target(url: &str) -> Option<String> {
    let (base, query) = url.trim().split_once('?')?;
    let base = base.trim_end_matches('/');
    if !base.eq_ignore_ascii_case(JOIN_URL) && base != JOIN_PAGE {
        return None;
    }
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == "project")
        .map(|(_, id)| id.to_owned())
        .filter(|id| is_drive_id(id))
}

/// The message in Google Drive's sharing email, when Pistachio can't send its own invitation
/// (Google adds who shares and the folder's name).
pub fn invite_message(project: &str, folder_id: &str) -> String {
    format!(
        "Join \"{project}\" in Pistachio, to share its files and work on them together:\n{}\n\n\
         No Pistachio yet? Get it at https://seba2390.github.io/pistachio/",
        join_link(folder_id)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn tells_addresses() {
        assert_eq!(
            email_key(" Ann@Example.com "),
            Some("ann@example.com".to_owned())
        );
        for bad in [
            "ann", "../x@y.z", ".x@y.z", "a b@c.d", "a\\b@c.d", "a@b", "@b.c", "a@b@c.d", "a@.c",
        ] {
            assert_eq!(email_key(bad), None, "{bad}");
        }
    }

    #[test]
    fn reads_pasted_addresses() {
        let (emails, invalid) =
            parse_emails("Ann <ann@example.com>, bo@uni.dk; BO@uni.dk\ncarl@x.org  nonsense");
        assert_eq!(emails, ["ann@example.com", "bo@uni.dk", "carl@x.org"]);
        assert_eq!(invalid, Vec::<String>::new());
        let (emails, invalid) = parse_emails("ann@example.com oops@");
        assert_eq!(emails, ["ann@example.com"]);
        assert_eq!(invalid, ["oops@"]);
    }

    #[test]
    fn join_links_go_both_ways() {
        let link = join_link("1AbC_d-9");
        assert_eq!(
            link,
            "https://seba2390.github.io/pistachio/join.html?project=1AbC_d-9"
        );
        assert_eq!(join_target(&link).as_deref(), Some("1AbC_d-9"));
        assert_eq!(
            join_target("pistachio://join?project=1AbC").as_deref(),
            Some("1AbC")
        );
        assert_eq!(
            join_target("pistachio://join/?x=1&project=1AbC").as_deref(),
            Some("1AbC")
        );
        assert_eq!(join_target("pistachio://join?project=../etc"), None);
        assert_eq!(join_target("pistachio://other?project=1AbC"), None);
        assert_eq!(
            join_target("https://evil.example/join.html?project=1AbC"),
            None
        );
        assert!(invite_message("Thesis", "1AbC").contains(&join_link("1AbC")));
    }

    #[test]
    fn labels_members() {
        let member = Member {
            email: "ann@example.com".into(),
            ..Member::default()
        };
        assert_eq!(member.label(), "ann@example.com");
        assert_eq!(member.initial(), "A");
        let named = Member {
            name: "  ".into(),
            ..member.clone()
        };
        assert_eq!(named.label(), "ann@example.com");
        let named = Member {
            name: "Øjvind".into(),
            ..member
        };
        assert_eq!(named.initial(), "Ø");
    }

    #[test]
    fn readers_cannot_write() {
        let member = |email: &str, reader| Member {
            email: email.into(),
            reader,
            ..Member::default()
        };
        let shared = Shared {
            members: vec![member("ann@x.dk", false), member("bo@x.dk", true)],
            ..Shared::default()
        };
        assert!(shared.can_write("Ann@x.dk"));
        assert!(!shared.can_write(" BO@x.dk"));
        // Not (yet) among the members read: may write, Drive decides.
        assert!(shared.can_write("cy@x.dk"));
        assert_eq!(Access::of_role("writer"), Access::Write);
        assert_eq!(Access::of_role("commenter"), Access::Read);
        assert_eq!(Access::Read.role(), "reader");
    }

    #[test]
    fn belongs_to_the_account_it_was_joined_with() {
        let older = Shared {
            owner: "ann@x.dk".into(),
            members: vec![Member {
                email: "bo@x.dk".into(),
                ..Member::default()
            }],
            ..Shared::default()
        };
        assert!(older.belongs_to("Ann@x.dk"));
        assert!(older.belongs_to("bo@x.dk"));
        assert!(!older.belongs_to("cy@x.dk"));
        let joined = Shared {
            account: "bo@x.dk".into(),
            ..older
        };
        assert!(joined.belongs_to(" BO@x.dk"));
        assert!(!joined.belongs_to("ann@x.dk"));
    }
}

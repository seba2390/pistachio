//! A shared project's conversations, when its members share them ("Everything").
//!
//! Each member's conversations are copied into `conversations/<their email>/` (on a device of
//! one's own: `<their key>/`) in the project's folder here and synced with the same folder in
//! Drive or on that device (`conversations/` beside `artifacts/`).
//! The others' folders only come down: a teammate's conversation is read here, never changed;
//! "Copy to continue" makes a conversation of one's own from it.

use std::path::{Path, PathBuf};

use crate::remote::{Remote, RemoteEntry, Round, run_round};
use crate::sync::Direction;

/// The folder (here and in Drive) the conversations are in.
pub const DIR: &str = "conversations";
/// The folder in the project's folder with each member's sync state.
const STATE_DIR: &str = "conversations-sync";

/// A teammate's conversation, downloaded here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theirs {
    /// Whose it is (their email).
    pub email: String,
    pub path: PathBuf,
}

/// Syncs the conversations of the project whose folder is `project_folder` and Drive folder
/// `folder_id`. `mine`: this member's conversations when they share them (`None`: they don't,
/// and what they shared before leaves Drive). `me` is their email; `who` names them in
/// conflict copies. Returns how their own folder's round went.
pub fn sync(
    remote: &dyn Remote,
    project_folder: &Path,
    folder_id: &str,
    me: &str,
    mine: Option<&[PathBuf]>,
    can_write: bool,
    who: &str,
) -> anyhow::Result<Round> {
    let me = me.trim().to_lowercase();
    let local = project_folder.join(DIR);
    let state = project_folder.join(STATE_DIR);
    std::fs::create_dir_all(&state)?;
    let top = remote
        .list(folder_id)?
        .into_iter()
        .find(|entry| entry.folder && entry.name == DIR);
    let top = match (top, mine.is_some() && can_write) {
        (Some(top), _) => top,
        (None, true) => remote.create_folder(DIR, folder_id)?,
        // Nobody shares conversations yet.
        (None, false) => {
            remove_others(&local, &me, &[]);
            return Ok(Round::default());
        }
    };
    let members: Vec<RemoteEntry> = remote
        .list(&top.id)?
        .into_iter()
        .filter(|entry| entry.folder && !entry.name.starts_with('.'))
        .collect();
    let mut round = Round::default();
    let own = members.iter().find(|entry| entry.name == me);
    match (mine.filter(|_| can_write), own) {
        (Some(mine), own) => {
            let dir = local.join(&me);
            stage(&dir, mine)?;
            let own = match own {
                Some(own) => own.clone(),
                None => remote.create_folder(&me, &top.id)?,
            };
            round = run_round(
                remote,
                &dir,
                &own.id,
                &state.join(format!("{me}.json")),
                Direction::Both,
                who,
            )?;
        }
        // Not shared (any more): what was shared leaves Drive.
        (None, own) => {
            if let Some(own) = own.filter(|_| can_write) {
                remote.trash(&own.id)?;
            }
            let _ = std::fs::remove_dir_all(local.join(&me));
            let _ = std::fs::remove_file(state.join(format!("{me}.json")));
        }
    }
    let mut theirs = Vec::new();
    for member in members.iter().filter(|entry| entry.name != me) {
        if !crate::shared::is_member_id(&member.name) {
            continue;
        }
        run_round(
            remote,
            &local.join(&member.name),
            &member.id,
            &state.join(format!("{}.json", member.name)),
            Direction::Down,
            who,
        )?;
        theirs.push(member.name.clone());
    }
    remove_others(&local, &me, &theirs);
    Ok(round)
}

/// Copies `sessions` into `dir` (by file name) when they changed, and removes what else is
/// there.
fn stage(dir: &Path, sessions: &[PathBuf]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut names = Vec::new();
    for session in sessions {
        let Some(name) = session.file_name() else {
            continue;
        };
        let Ok(meta) = std::fs::metadata(session) else {
            continue;
        };
        names.push(name.to_owned());
        let copy = dir.join(name);
        let same = std::fs::metadata(&copy).is_ok_and(|there| {
            there.len() == meta.len() && there.modified().ok() == meta.modified().ok()
        });
        if !same {
            std::fs::copy(session, &copy)?;
            if let Ok(modified) = meta.modified() {
                let _ = std::fs::File::options()
                    .write(true)
                    .open(&copy)
                    .and_then(|file| file.set_modified(modified));
            }
        }
    }
    for entry in std::fs::read_dir(dir)?.flatten() {
        if !names.contains(&entry.file_name()) && entry.path().is_file() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(())
}

/// Removes the downloaded folders of members not in `theirs` (and not `me`).
fn remove_others(local: &Path, me: &str, theirs: &[String]) {
    let Ok(entries) = std::fs::read_dir(local) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name != me && !theirs.contains(&name) && entry.path().is_dir() {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// The teammates' conversations downloaded for the project whose folder is `project_folder`
/// (not `me`'s own).
pub fn theirs(project_folder: &Path, me: &str) -> Vec<Theirs> {
    let me = me.trim().to_lowercase();
    let Ok(members) = std::fs::read_dir(project_folder.join(DIR)) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for member in members.flatten() {
        let email = member.file_name().to_string_lossy().into_owned();
        if email == me || !member.path().is_dir() {
            continue;
        }
        let Ok(files) = std::fs::read_dir(member.path()) else {
            continue;
        };
        for file in files.flatten() {
            let path = file.path();
            if path.extension().is_some_and(|ext| ext == "jsonl") {
                found.push(Theirs {
                    email: email.clone(),
                    path,
                });
            }
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

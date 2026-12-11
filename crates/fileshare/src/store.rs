//! What the server keeps, in its folder:
//!
//! ```text
//! server.json              who owns the device (may make projects)
//! key                      the server's secret key (see main.rs)
//! projects/<id>/
//!   project.json           its name, owner, members and invitations
//!   files/                 its files, as the members see them
//!   uploads/               files on their way in, moved into files/ once whole
//!   trash/                 what was deleted, for 30 days
//! trash/                   deleted projects, for 30 days
//! ```
//!
//! Every file and folder is opened through a [`Dir`] handle to the project's folder, with a
//! path checked by [`crate::names`]: neither `..` nor a link can lead out of it. Each request
//! names who asks (their key, from the connection), and each method checks it against the
//! project's members first.

use std::collections::HashMap;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use cap_std::ambient_authority;
use cap_std::fs::{Dir, OpenOptions};
use md5::{Digest as _, Md5};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use crate::names;
use crate::protocol::{
    Access, Entry, ErrorCode, Invitation, Member, ProjectInfo, Response, ServerError,
};
use crate::{hex, now, random_hex};

const SERVER_FILE: &str = "server.json";
const PROJECTS: &str = "projects";
const PROJECT_FILE: &str = "project.json";
const FILES: &str = "files";
const UPLOADS: &str = "uploads";
const TRASH: &str = "trash";

/// How long what is deleted is kept.
pub const TRASH_DAYS: u64 = 30;
/// How long an invitation works.
pub const INVITE_DAYS: u64 = 7;
/// The largest file, unless the server is told otherwise.
pub const MAX_FILE: u64 = 4 << 30;

const DAY: u64 = 24 * 60 * 60;

type Result<T> = std::result::Result<T, ServerError>;

/// The server's folder.
pub struct Store {
    root: PathBuf,
    dir: Dir,
    /// Held while `server.json` or a `project.json` is read and changed.
    lock: Mutex<()>,
    /// Files' MD5s by project and path, while their size and time stay the same.
    md5s: Mutex<HashMap<(String, String), Hashed>>,
    /// The largest file a member may put.
    pub max_file: u64,
    /// How long deleted files are kept.
    pub trash_days: u64,
}

/// What the device's owner chose for the server (`init`); read when it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Settings {
    /// The largest file a member may put, in bytes ([`MAX_FILE`] when not set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_file: Option<u64>,
    /// How many days deleted files are kept ([`TRASH_DAYS`] when not set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trash_days: Option<u64>,
}

#[derive(Clone)]
struct Hashed {
    len: u64,
    modified: Option<SystemTime>,
    md5: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct ServerFile {
    /// The keys of the device's owners.
    #[serde(default)]
    owners: Vec<String>,
    #[serde(default, flatten)]
    settings: Settings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ProjectFile {
    name: String,
    owner: String,
    #[serde(default)]
    owner_name: String,
    #[serde(default)]
    created: u64,
    /// Everyone but the owner.
    #[serde(default)]
    members: Vec<Member>,
    #[serde(default)]
    invites: Vec<InviteRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct InviteRecord {
    id: String,
    /// The secret's SHA-256: the secret itself isn't kept.
    secret_sha256: String,
    name: String,
    access: Access,
    expires: u64,
}

/// What may be done in a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Need {
    Read,
    Write,
    Own,
}

/// A file on its way in ([`Store::begin_put`]).
pub struct Upload {
    pub file: std::fs::File,
    project: String,
    path: String,
    size: u64,
    temp: String,
    project_dir: Dir,
}

impl Upload {
    /// How many bytes are expected.
    pub fn size(&self) -> u64 {
        self.size
    }
}

impl Store {
    /// The store in `root`, made if it isn't there.
    pub fn open(root: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(root.join(PROJECTS))?;
        std::fs::create_dir_all(root.join(TRASH))?;
        let dir = Dir::open_ambient_dir(root, ambient_authority())?;
        let mut store = Self {
            root: root.to_path_buf(),
            dir,
            lock: Mutex::new(()),
            md5s: Mutex::new(HashMap::new()),
            max_file: MAX_FILE,
            trash_days: TRASH_DAYS,
        };
        let settings = store.server_file().settings;
        store.max_file = settings.max_file.unwrap_or(MAX_FILE);
        store.trash_days = settings.trash_days.unwrap_or(TRASH_DAYS);
        Ok(store)
    }

    /// What the owner chose for the server in `root`, as it will be at its next start.
    pub fn settings_in(root: &Path) -> Settings {
        std::fs::read(root.join(SERVER_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<ServerFile>(&bytes).ok())
            .map_or_else(Settings::default, |file| file.settings)
    }

    /// Changes what the owner chose; `None` keeps a setting. Returns whether anything changed
    /// (the server reads them when it starts).
    pub fn set_settings(&self, settings: Settings) -> io::Result<bool> {
        let _guard = self.locked();
        let mut file = self.server_file();
        let old = file.settings;
        if let Some(max_file) = settings.max_file {
            file.settings.max_file = Some(max_file.max(1 << 20));
        }
        if let Some(days) = settings.trash_days {
            file.settings.trash_days = Some(days.clamp(1, 3650));
        }
        if file.settings == old {
            return Ok(false);
        }
        write_json(&self.dir, SERVER_FILE, &file)?;
        Ok(true)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn locked(&self) -> MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // The device's owners.

    fn server_file(&self) -> ServerFile {
        self.dir
            .read(SERVER_FILE)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Lets the Pistachio with `key` make projects here.
    pub fn add_owner(&self, key: &str) -> io::Result<()> {
        if !is_key(key) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a key"));
        }
        let _guard = self.locked();
        let mut file = self.server_file();
        if !file.owners.iter().any(|owner| owner == key) {
            file.owners.push(key.to_owned());
        }
        write_json(&self.dir, SERVER_FILE, &file)
    }

    pub fn is_device_owner(&self, key: &str) -> bool {
        self.server_file().owners.iter().any(|owner| owner == key)
    }

    // Projects.

    fn project_ids(&self) -> Vec<String> {
        let Ok(entries) = self.dir.read_dir(PROJECTS) else {
            return Vec::new();
        };
        let mut ids: Vec<String> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|id| is_project_id(id))
            .collect();
        ids.sort();
        ids
    }

    fn project_dir(&self, id: &str) -> Result<Dir> {
        if !is_project_id(id) {
            return Err(no_project());
        }
        self.dir
            .open_dir(format!("{PROJECTS}/{id}"))
            .map_err(|_| no_project())
    }

    fn read_project(dir: &Dir) -> Result<ProjectFile> {
        let bytes = dir.read(PROJECT_FILE).map_err(|_| no_project())?;
        serde_json::from_slice(&bytes).map_err(ServerError::internal)
    }

    /// Project `id`'s folder and file, when `peer` may do what `need` says in it.
    fn open_project(&self, peer: &str, id: &str, need: Need) -> Result<(Dir, ProjectFile)> {
        let dir = self.project_dir(id)?;
        let project = Self::read_project(&dir)?;
        let have = if project.owner == peer {
            Need::Own
        } else {
            match project.members.iter().find(|member| member.key == peer) {
                Some(member) if member.access == Access::Write => Need::Write,
                Some(_) => Need::Read,
                // Not told apart from a project that isn't here.
                None => return Err(no_project()),
            }
        };
        if have < need {
            return Err(ServerError::forbidden(match need {
                Need::Own => "Only the project's owner can do that.",
                _ => "You can only read this project's files.",
            }));
        }
        Ok((dir, project))
    }

    fn info(id: &str, project: &ProjectFile, peer: &str) -> Option<ProjectInfo> {
        let (owner, access) = if project.owner == peer {
            (true, Access::Write)
        } else {
            let member = project.members.iter().find(|member| member.key == peer)?;
            (false, member.access)
        };
        Some(ProjectInfo {
            id: id.to_owned(),
            name: project.name.clone(),
            access,
            owner,
        })
    }

    /// Who the server is to `peer`, and the projects they are in.
    pub fn hello(&self, peer: &str) -> Response {
        let projects = self
            .project_ids()
            .into_iter()
            .filter_map(|id| {
                let dir = self.project_dir(&id).ok()?;
                let project = Self::read_project(&dir).ok()?;
                Self::info(&id, &project, peer)
            })
            .collect();
        Response::Hello {
            version: crate::VERSION.to_owned(),
            device_owner: self.is_device_owner(peer),
            projects,
        }
    }

    /// Makes project `name`, owned by `peer` (one of the device's owners).
    pub fn create_project(&self, peer: &str, name: &str, owner_name: &str) -> Result<ProjectInfo> {
        if !self.is_device_owner(peer) {
            return Err(ServerError::forbidden(
                "Only this device's owner can make projects on it.",
            ));
        }
        let name = clean_text(name, 200);
        if name.is_empty() {
            return Err(ServerError::new(
                ErrorCode::Invalid,
                "The project needs a name.",
            ));
        }
        let id = random_hex(8);
        let path = format!("{PROJECTS}/{id}");
        self.dir.create_dir(&path)?;
        let dir = self.dir.open_dir(&path)?;
        for sub in [FILES, UPLOADS, TRASH] {
            dir.create_dir(sub)?;
        }
        let project = ProjectFile {
            name,
            owner: peer.to_owned(),
            owner_name: clean_name(owner_name),
            created: now(),
            members: Vec::new(),
            invites: Vec::new(),
        };
        write_json(&dir, PROJECT_FILE, &project)?;
        Ok(Self::info(&id, &project, peer).expect("the owner"))
    }

    /// Deletes project `id` (its owner only): its folder goes to the server's trash.
    pub fn delete_project(&self, peer: &str, id: &str) -> Result<()> {
        let _guard = self.locked();
        self.open_project(peer, id, Need::Own)?;
        let to = format!("{}-{}", now(), id);
        self.dir.rename(
            format!("{PROJECTS}/{id}"),
            &self.dir,
            format!("{TRASH}/{to}"),
        )?;
        self.forget_md5s(id, "");
        Ok(())
    }

    // Files.

    /// What is directly in folder `path` of project `id`.
    pub fn list(&self, peer: &str, id: &str, path: &str) -> Result<Vec<Entry>> {
        let parts = names::parts(path)?;
        let (dir, _) = self.open_project(peer, id, Need::Read)?;
        let files = dir.open_dir(FILES)?;
        let folder = if parts.is_empty() {
            files.try_clone()?
        } else {
            files.open_dir(parts.join("/"))?
        };
        let mut entries = Vec::new();
        for entry in folder.entries()? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if names::check_name(&name).is_err() {
                continue;
            }
            let kind = entry.file_type()?;
            // Links are never followed, nor shown.
            if kind.is_symlink() {
                continue;
            }
            let full = names::join(&parts.join("/"), &name);
            if kind.is_dir() {
                entries.push(Entry {
                    name,
                    folder: true,
                    md5: None,
                    size: 0,
                });
            } else if kind.is_file() {
                let meta = entry.metadata()?;
                let md5 = self.md5_of(&files, id, &full, &meta)?;
                entries.push(Entry {
                    name,
                    folder: false,
                    md5: Some(md5),
                    size: meta.len(),
                });
            }
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }

    fn md5_of(
        &self,
        files: &Dir,
        id: &str,
        path: &str,
        meta: &cap_std::fs::Metadata,
    ) -> Result<String> {
        let key = (id.to_owned(), path.to_owned());
        let modified = meta
            .modified()
            .ok()
            .map(cap_std::time::SystemTime::into_std);
        let cached = self
            .md5s
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .cloned();
        if let Some(cached) = cached
            && cached.len == meta.len()
            && cached.modified == modified
        {
            return Ok(cached.md5);
        }
        let mut file = files.open(path)?;
        let mut hasher = Md5::new();
        let mut buf = vec![0u8; 1 << 16];
        loop {
            let read = file.read(&mut buf)?;
            if read == 0 {
                break;
            }
            hasher.update(&buf[..read]);
        }
        let md5 = hex(&hasher.finalize());
        self.md5s
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                key,
                Hashed {
                    len: meta.len(),
                    modified,
                    md5: md5.clone(),
                },
            );
        Ok(md5)
    }

    fn forget_md5s(&self, id: &str, prefix: &str) {
        self.md5s
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(project, path), _| {
                project != id
                    || !(prefix.is_empty()
                        || path == prefix
                        || path.starts_with(&format!("{prefix}/")))
            });
    }

    /// Makes folder `path` of project `id`, and the folders it is in.
    pub fn make_folder(&self, peer: &str, id: &str, path: &str) -> Result<Entry> {
        let parts = names::parts(path)?;
        let Some(name) = parts.last() else {
            return Err(ServerError::new(
                ErrorCode::Invalid,
                "The folder needs a name.",
            ));
        };
        let (dir, _) = self.open_project(peer, id, Need::Write)?;
        dir.open_dir(FILES)?.create_dir_all(parts.join("/"))?;
        Ok(Entry {
            name: (*name).to_owned(),
            folder: true,
            md5: None,
            size: 0,
        })
    }

    /// Starts writing file `path` of project `id`, `size` bytes: they go to a file in
    /// `uploads/` first, which [`Self::finish_put`] moves into place once whole.
    pub fn begin_put(&self, peer: &str, id: &str, path: &str, size: u64) -> Result<Upload> {
        let parts = names::parts(path)?;
        if parts.is_empty() {
            return Err(ServerError::new(
                ErrorCode::Invalid,
                "The file needs a name.",
            ));
        }
        if size > self.max_file {
            return Err(ServerError::new(
                ErrorCode::TooLarge,
                format!(
                    "Files can be at most {} MB on this device.",
                    self.max_file >> 20
                ),
            ));
        }
        let (dir, _) = self.open_project(peer, id, Need::Write)?;
        let files = dir.open_dir(FILES)?;
        let path = parts.join("/");
        if files.metadata(&path).is_ok_and(|meta| meta.is_dir()) {
            return Err(ServerError::new(
                ErrorCode::Invalid,
                "A folder has that name.",
            ));
        }
        if parts.len() > 1 {
            files.create_dir_all(parts[..parts.len() - 1].join("/"))?;
        }
        dir.create_dir_all(UPLOADS)?;
        let temp = format!("{UPLOADS}/{}-{}", now(), random_hex(8));
        let file = dir
            .open_with(&temp, OpenOptions::new().write(true).create_new(true))?
            .into_std();
        Ok(Upload {
            file,
            project: id.to_owned(),
            path,
            size,
            temp,
            project_dir: dir,
        })
    }

    /// Moves an upload into place once all its bytes came (`written`, with MD5 `md5`).
    pub fn finish_put(&self, upload: Upload, written: u64, md5: String) -> Result<Entry> {
        if written != upload.size {
            self.abort_put(upload);
            return Err(ServerError::new(
                ErrorCode::Invalid,
                "The file came incomplete.",
            ));
        }
        upload.file.sync_all()?;
        let Upload {
            file,
            project,
            path,
            temp,
            project_dir,
            ..
        } = upload;
        drop(file);
        let files = project_dir.open_dir(FILES)?;
        if let Err(error) = project_dir.rename(&temp, &files, &path) {
            let _ = project_dir.remove_file(&temp);
            return Err(error.into());
        }
        let meta = files.metadata(&path)?;
        self.md5s
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                (project, path.clone()),
                Hashed {
                    len: meta.len(),
                    modified: meta
                        .modified()
                        .ok()
                        .map(cap_std::time::SystemTime::into_std),
                    md5: md5.clone(),
                },
            );
        Ok(Entry {
            name: path.rsplit('/').next().unwrap_or(&path).to_owned(),
            folder: false,
            md5: Some(md5),
            size: meta.len(),
        })
    }

    /// Drops an upload that didn't finish.
    pub fn abort_put(&self, upload: Upload) {
        let Upload {
            file,
            temp,
            project_dir,
            ..
        } = upload;
        drop(file);
        let _ = project_dir.remove_file(&temp);
    }

    /// File `path` of project `id`, to read, and its size.
    pub fn open_file(&self, peer: &str, id: &str, path: &str) -> Result<(std::fs::File, u64)> {
        let parts = names::parts(path)?;
        if parts.is_empty() {
            return Err(ServerError::new(ErrorCode::Invalid, "That is a folder."));
        }
        let (dir, _) = self.open_project(peer, id, Need::Read)?;
        let files = dir.open_dir(FILES)?;
        let path = parts.join("/");
        let meta = files.symlink_metadata(&path)?;
        if !meta.is_file() {
            return Err(ServerError::new(ErrorCode::Invalid, "That isn't a file."));
        }
        let file = files.open(&path)?.into_std();
        let len = file.metadata()?.len();
        Ok((file, len))
    }

    /// Moves file or folder `path` of project `id` to its trash.
    pub fn trash(&self, peer: &str, id: &str, path: &str) -> Result<()> {
        let parts = names::parts(path)?;
        let Some(name) = parts.last() else {
            return Err(ServerError::new(
                ErrorCode::Invalid,
                "That is the whole project.",
            ));
        };
        let (dir, _) = self.open_project(peer, id, Need::Write)?;
        let files = dir.open_dir(FILES)?;
        dir.create_dir_all(TRASH)?;
        let trash = dir.open_dir(TRASH)?;
        let path = parts.join("/");
        files.rename(&path, &trash, format!("{}-{}-{name}", now(), random_hex(4)))?;
        self.forget_md5s(id, &path);
        Ok(())
    }

    /// Deletes what has been in the trashes for longer than they are kept, and uploads that
    /// never finished.
    pub fn purge(&self) {
        let now = now();
        let old = |name: &str, days: u64| {
            name.split('-')
                .next()
                .and_then(|time| time.parse::<u64>().ok())
                .is_some_and(|time| time + days * DAY < now)
        };
        let purge_in = |dir: &Dir, days: u64| {
            let Ok(entries) = dir.entries() else {
                return;
            };
            for entry in entries.flatten() {
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                if !old(&name, days) {
                    continue;
                }
                let gone = match entry.file_type() {
                    Ok(kind) if kind.is_dir() => dir.remove_dir_all(&name),
                    _ => dir.remove_file(&name),
                };
                if let Err(error) = gone {
                    log::warn!("deleting {name} from the trash: {error}");
                }
            }
        };
        if let Ok(trash) = self.dir.open_dir(TRASH) {
            purge_in(&trash, self.trash_days);
        }
        for id in self.project_ids() {
            let Ok(dir) = self.project_dir(&id) else {
                continue;
            };
            if let Ok(trash) = dir.open_dir(TRASH) {
                purge_in(&trash, self.trash_days);
            }
            if let Ok(uploads) = dir.open_dir(UPLOADS) {
                purge_in(&uploads, 1);
            }
        }
    }

    // Members.

    /// Project `id`'s members, and its invitations for the owner.
    pub fn members(&self, peer: &str, id: &str) -> Result<(Vec<Member>, Vec<Invitation>)> {
        let (_, project) = self.open_project(peer, id, Need::Read)?;
        let mut members = vec![Member {
            key: project.owner.clone(),
            name: project.owner_name.clone(),
            access: Access::Write,
            owner: true,
            joined: project.created,
        }];
        let mut rest = project.members.clone();
        rest.sort_by(|a, b| (a.name.to_lowercase(), &a.key).cmp(&(b.name.to_lowercase(), &b.key)));
        members.extend(rest);
        let now = now();
        let invites = if project.owner == peer {
            project
                .invites
                .iter()
                .filter(|invite| invite.expires > now)
                .map(|invite| Invitation {
                    id: invite.id.clone(),
                    name: invite.name.clone(),
                    access: invite.access,
                    expires: invite.expires,
                })
                .collect()
        } else {
            Vec::new()
        };
        Ok((members, invites))
    }

    /// Changes project `id`'s file with `change`, when `peer` may do what `need` says.
    fn change<T>(
        &self,
        peer: &str,
        id: &str,
        need: Need,
        change: impl FnOnce(&mut ProjectFile) -> Result<T>,
    ) -> Result<T> {
        let _guard = self.locked();
        let (dir, mut project) = self.open_project(peer, id, need)?;
        let now = now();
        project.invites.retain(|invite| invite.expires > now);
        let out = change(&mut project)?;
        write_json(&dir, PROJECT_FILE, &project)?;
        Ok(out)
    }

    /// A new invitation to project `id` (its owner only); returns it and its secret.
    pub fn invite(
        &self,
        peer: &str,
        id: &str,
        name: &str,
        access: Access,
    ) -> Result<(Invitation, String)> {
        let secret = random_hex(16);
        let record = InviteRecord {
            id: random_hex(6),
            secret_sha256: sha256(&secret),
            name: clean_text(name, 100),
            access,
            expires: now() + INVITE_DAYS * DAY,
        };
        let invitation = Invitation {
            id: record.id.clone(),
            name: record.name.clone(),
            access,
            expires: record.expires,
        };
        self.change(peer, id, Need::Own, |project| {
            if project.invites.len() >= 100 {
                return Err(ServerError::new(
                    ErrorCode::Invalid,
                    "There are too many invitations waiting. Cancel some first.",
                ));
            }
            project.invites.push(record);
            Ok(())
        })?;
        Ok((invitation, secret))
    }

    pub fn cancel_invite(&self, peer: &str, id: &str, invite: &str) -> Result<()> {
        self.change(peer, id, Need::Own, |project| {
            project.invites.retain(|record| record.id != invite);
            Ok(())
        })
    }

    /// The project with an invitation whose secret is `secret`, still working.
    fn find_invite(&self, secret: &str) -> Result<(String, Dir, ProjectFile, InviteRecord)> {
        let hash = sha256(secret.trim());
        let now = now();
        for id in self.project_ids() {
            let Ok(dir) = self.project_dir(&id) else {
                continue;
            };
            let Ok(project) = Self::read_project(&dir) else {
                continue;
            };
            if let Some(invite) = project
                .invites
                .iter()
                .find(|invite| invite.secret_sha256 == hash && invite.expires > now)
                .cloned()
            {
                return Ok((id, dir, project, invite));
            }
        }
        Err(ServerError::new(
            ErrorCode::Expired,
            "This invitation was used, cancelled or is more than a week old. Ask for a new one.",
        ))
    }

    /// What invitation `secret` is to.
    pub fn peek(&self, secret: &str) -> Result<Response> {
        let (id, _, project, invite) = self.find_invite(secret)?;
        Ok(Response::Invitation {
            project: id,
            project_name: project.name,
            owner_name: project.owner_name,
            access: invite.access,
        })
    }

    /// Uses invitation `secret`: `peer` becomes a member, as `name`. An invitation works once.
    pub fn redeem(&self, peer: &str, secret: &str, name: &str) -> Result<ProjectInfo> {
        let _guard = self.locked();
        let (id, dir, mut project, invite) = self.find_invite(secret)?;
        project.invites.retain(|record| record.id != invite.id);
        if project.owner != peer {
            let name = clean_name(name);
            match project.members.iter_mut().find(|member| member.key == peer) {
                Some(member) => {
                    member.name = name;
                    member.access = invite.access;
                }
                None => project.members.push(Member {
                    key: peer.to_owned(),
                    name,
                    access: invite.access,
                    owner: false,
                    joined: now(),
                }),
            }
        }
        write_json(&dir, PROJECT_FILE, &project)?;
        Ok(Self::info(&id, &project, peer).expect("a member now"))
    }

    pub fn set_access(&self, peer: &str, id: &str, member: &str, access: Access) -> Result<()> {
        self.change(peer, id, Need::Own, |project| {
            let found = project
                .members
                .iter_mut()
                .find(|record| record.key == member)
                .ok_or_else(|| ServerError::not_found("They aren't in the project."))?;
            found.access = access;
            Ok(())
        })
    }

    pub fn remove(&self, peer: &str, id: &str, member: &str) -> Result<()> {
        self.change(peer, id, Need::Own, |project| {
            let before = project.members.len();
            project.members.retain(|record| record.key != member);
            if project.members.len() == before {
                return Err(ServerError::not_found("They aren't in the project."));
            }
            Ok(())
        })
    }

    pub fn leave(&self, peer: &str, id: &str) -> Result<()> {
        self.change(peer, id, Need::Read, |project| {
            if project.owner == peer {
                return Err(ServerError::new(
                    ErrorCode::Invalid,
                    "The owner can't leave the project; delete it instead.",
                ));
            }
            project.members.retain(|record| record.key != peer);
            Ok(())
        })
    }
}

fn no_project() -> ServerError {
    ServerError::forbidden("This project isn't on this device, or you aren't in it.")
}

/// Whether `id` can be a project's id (what [`Store::create_project`] makes).
fn is_project_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether `key` can be a Pistachio's key (64 hex digits, lowercase).
pub fn is_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn sha256(text: &str) -> String {
    use sha2::Digest as _;
    hex(&Sha256::digest(text.as_bytes()))
}

/// `text` trimmed, without control characters, at most `max` characters.
fn clean_text(text: &str, max: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(max)
        .collect()
}

fn clean_name(name: &str) -> String {
    let name = clean_text(name, 100);
    if name.is_empty() {
        "Someone".to_owned()
    } else {
        name
    }
}

/// Writes `value` to `name` in `dir`, never half: a file beside it first, then moved over it.
fn write_json<T: Serialize>(dir: &Dir, name: &str, value: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    let temp = format!("{name}.{}.tmp", random_hex(4));
    {
        let mut file = dir.open_with(&temp, OpenOptions::new().write(true).create_new(true))?;
        io::Write::write_all(&mut file, &bytes)?;
        file.sync_all()?;
    }
    dir.rename(&temp, dir, name).inspect_err(|_| {
        let _ = dir.remove_file(&temp);
    })
}

/// How long to wait between purges.
pub const PURGE_EVERY: Duration = Duration::from_secs(DAY);

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use pretty_assertions::assert_eq;

    use super::*;

    const ANN: &str = "aa00000000000000000000000000000000000000000000000000000000000000";
    const BO: &str = "bb00000000000000000000000000000000000000000000000000000000000000";
    const CY: &str = "cc00000000000000000000000000000000000000000000000000000000000000";

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("share")).unwrap();
        store.add_owner(ANN).unwrap();
        (dir, store)
    }

    fn put(store: &Store, peer: &str, id: &str, path: &str, bytes: &[u8]) -> Result<Entry> {
        let mut upload = store.begin_put(peer, id, path, bytes.len() as u64)?;
        upload.file.write_all(bytes).unwrap();
        store.finish_put(upload, bytes.len() as u64, hex(&Md5::digest(bytes)))
    }

    fn read(store: &Store, peer: &str, id: &str, path: &str) -> Result<Vec<u8>> {
        let (mut file, _) = store.open_file(peer, id, path)?;
        let mut out = Vec::new();
        file.read_to_end(&mut out).unwrap();
        Ok(out)
    }

    #[test]
    fn the_owner_makes_projects_and_others_cannot() {
        let (_dir, store) = store();
        let project = store.create_project(ANN, " Thesis ", "Ann").unwrap();
        assert_eq!(project.name, "Thesis");
        assert!(project.owner);
        let refused = store.create_project(BO, "Mine", "Bo").unwrap_err();
        assert_eq!(refused.code, ErrorCode::Forbidden);
        let Response::Hello {
            projects,
            device_owner,
            ..
        } = store.hello(ANN)
        else {
            panic!()
        };
        assert!(device_owner);
        assert_eq!(projects, vec![project.clone()]);
        let Response::Hello {
            projects,
            device_owner,
            ..
        } = store.hello(BO)
        else {
            panic!()
        };
        assert!(!device_owner);
        assert_eq!(projects, Vec::<ProjectInfo>::new());
    }

    #[test]
    fn files_go_in_and_come_out() {
        let (_dir, store) = store();
        let id = store.create_project(ANN, "P", "Ann").unwrap().id;
        let entry = put(&store, ANN, &id, "artifacts/plots/a.png", b"png!").unwrap();
        assert_eq!(
            entry.md5.as_deref(),
            Some(hex(&Md5::digest(b"png!")).as_str())
        );
        assert_eq!(
            read(&store, ANN, &id, "artifacts/plots/a.png").unwrap(),
            b"png!"
        );
        let top = store.list(ANN, &id, "").unwrap();
        assert_eq!(top.len(), 1);
        assert!(top[0].folder && top[0].name == "artifacts");
        let inside = store.list(ANN, &id, "artifacts/plots").unwrap();
        assert_eq!(inside[0].md5, entry.md5);
        // Over the old one.
        put(&store, ANN, &id, "artifacts/plots/a.png", b"new").unwrap();
        assert_eq!(
            read(&store, ANN, &id, "artifacts/plots/a.png").unwrap(),
            b"new"
        );
        assert_eq!(
            store.list(ANN, &id, "artifacts/plots").unwrap()[0].md5,
            Some(hex(&Md5::digest(b"new")))
        );
        store.make_folder(ANN, &id, "conversations/x").unwrap();
        store.trash(ANN, &id, "artifacts").unwrap();
        let top: Vec<String> = store
            .list(ANN, &id, "")
            .unwrap()
            .into_iter()
            .map(|entry| entry.name)
            .collect();
        assert_eq!(top, ["conversations"]);
        assert_eq!(
            store
                .open_file(ANN, &id, "artifacts/plots/a.png")
                .unwrap_err()
                .code,
            ErrorCode::NotFound
        );
    }

    #[test]
    fn an_incomplete_upload_leaves_nothing() {
        let (dir, store) = store();
        let id = store.create_project(ANN, "P", "Ann").unwrap().id;
        let mut upload = store.begin_put(ANN, &id, "a.txt", 10).unwrap();
        upload.file.write_all(b"abc").unwrap();
        assert!(store.finish_put(upload, 3, String::new()).is_err());
        assert_eq!(store.list(ANN, &id, "").unwrap(), Vec::<Entry>::new());
        let uploads = dir.path().join("share/projects").join(&id).join(UPLOADS);
        assert_eq!(std::fs::read_dir(uploads).unwrap().count(), 0);
        let too_big = store
            .begin_put(ANN, &id, "big", store.max_file + 1)
            .err()
            .unwrap();
        assert_eq!(too_big.code, ErrorCode::TooLarge);
    }

    #[test]
    fn nothing_leads_out_of_the_project() {
        let (dir, store) = store();
        let id = store.create_project(ANN, "P", "Ann").unwrap().id;
        let other = store.create_project(ANN, "Q", "Ann").unwrap().id;
        put(&store, ANN, &other, "secret.txt", b"other project").unwrap();
        std::fs::write(dir.path().join("outside.txt"), b"outside").unwrap();
        for path in [
            "../project.json",
            "../../server.json",
            &format!("../../{other}/files/secret.txt"),
            "/etc/passwd",
            "..",
        ] {
            assert!(store.open_file(ANN, &id, path).is_err(), "{path}");
            assert!(put(&store, ANN, &id, path, b"x").is_err(), "{path}");
            assert!(store.list(ANN, &id, path).is_err(), "{path}");
            assert!(store.trash(ANN, &id, path).is_err(), "{path}");
        }
        // A link put there by someone with access to the device is neither shown nor followed.
        #[cfg(unix)]
        {
            let files = dir.path().join("share/projects").join(&id).join(FILES);
            std::os::unix::fs::symlink(dir.path().join("outside.txt"), files.join("link.txt"))
                .unwrap();
            std::os::unix::fs::symlink(dir.path(), files.join("up")).unwrap();
            assert_eq!(store.list(ANN, &id, "").unwrap(), Vec::<Entry>::new());
            assert!(store.open_file(ANN, &id, "link.txt").is_err());
            assert!(store.open_file(ANN, &id, "up/outside.txt").is_err());
            assert!(put(&store, ANN, &id, "up/planted.txt", b"x").is_err());
            assert!(!dir.path().join("planted.txt").exists());
        }
        // Project ids are checked too.
        for bad in ["..", "../projects", "0123456789abcdef/../x"] {
            assert!(store.list(ANN, bad, "").is_err());
        }
        assert_eq!(
            std::fs::read(dir.path().join("outside.txt")).unwrap(),
            b"outside"
        );
    }

    #[test]
    fn an_invitation_lets_one_key_in_once() {
        let (_dir, store) = store();
        let id = store.create_project(ANN, "Trip", "Ann").unwrap().id;
        // Not a member: as if the project weren't there.
        assert_eq!(
            store.list(BO, &id, "").unwrap_err().code,
            ErrorCode::Forbidden
        );
        assert!(store.invite(BO, &id, "Cy", Access::Read).is_err());
        let (invite, secret) = store.invite(ANN, &id, "Bo", Access::Read).unwrap();
        assert_eq!(invite.name, "Bo");
        let Response::Invitation {
            project_name,
            owner_name,
            access,
            ..
        } = store.peek(&secret).unwrap()
        else {
            panic!()
        };
        assert_eq!(
            (project_name.as_str(), owner_name.as_str()),
            ("Trip", "Ann")
        );
        assert_eq!(access, Access::Read);
        let info = store.redeem(BO, &secret, "Bo B").unwrap();
        assert_eq!((info.access, info.owner), (Access::Read, false));
        // Used: it doesn't let anyone else in.
        assert_eq!(
            store.redeem(CY, &secret, "Cy").unwrap_err().code,
            ErrorCode::Expired
        );
        assert_eq!(
            store.list(CY, &id, "").unwrap_err().code,
            ErrorCode::Forbidden
        );
        // The secret isn't kept, only its hash.
        let file =
            std::fs::read_to_string(store.root().join(PROJECTS).join(&id).join(PROJECT_FILE))
                .unwrap();
        assert!(!file.contains(&secret));
        // A reader reads, and can't write.
        put(&store, ANN, &id, "a.txt", b"a").unwrap();
        assert_eq!(read(&store, BO, &id, "a.txt").unwrap(), b"a");
        assert_eq!(
            put(&store, BO, &id, "b.txt", b"b").unwrap_err().code,
            ErrorCode::Forbidden
        );
        assert_eq!(
            store.trash(BO, &id, "a.txt").unwrap_err().code,
            ErrorCode::Forbidden
        );
        store.set_access(ANN, &id, BO, Access::Write).unwrap();
        put(&store, BO, &id, "b.txt", b"b").unwrap();
        let (members, invites) = store.members(BO, &id).unwrap();
        assert_eq!(members.len(), 2);
        assert!(members[0].owner && members[0].name == "Ann");
        assert_eq!(members[1].name, "Bo B");
        assert_eq!(invites, Vec::<Invitation>::new());
        // Removed: out at once.
        store.remove(ANN, &id, BO).unwrap();
        assert_eq!(
            read(&store, BO, &id, "a.txt").unwrap_err().code,
            ErrorCode::Forbidden
        );
    }

    #[test]
    fn invitations_can_be_cancelled_and_members_leave() {
        let (_dir, store) = store();
        let id = store.create_project(ANN, "Trip", "Ann").unwrap().id;
        let (invite, secret) = store.invite(ANN, &id, "", Access::Write).unwrap();
        assert_eq!(store.members(ANN, &id).unwrap().1, vec![invite.clone()]);
        store.cancel_invite(ANN, &id, &invite.id).unwrap();
        assert!(store.peek(&secret).is_err());
        let (_, secret) = store.invite(ANN, &id, "", Access::Write).unwrap();
        store.redeem(BO, &secret, "  ").unwrap();
        assert_eq!(store.members(ANN, &id).unwrap().0[1].name, "Someone");
        store.leave(BO, &id).unwrap();
        assert!(store.list(BO, &id, "").is_err());
        assert!(store.leave(ANN, &id).is_err());
        assert!(store.delete_project(BO, &id).is_err());
        store.delete_project(ANN, &id).unwrap();
        assert!(store.list(ANN, &id, "").is_err());
    }

    #[test]
    fn the_owners_settings_hold_from_the_next_start() {
        let (_dir, store) = store();
        assert_eq!((store.max_file, store.trash_days), (MAX_FILE, TRASH_DAYS));
        let settings = Settings {
            max_file: Some(10 << 20),
            trash_days: Some(7),
        };
        assert!(store.set_settings(settings).unwrap());
        assert!(!store.set_settings(settings).unwrap());
        // Unchanged until it starts again; the owners are kept.
        assert_eq!(store.max_file, MAX_FILE);
        let store = Store::open(store.root()).unwrap();
        assert_eq!((store.max_file, store.trash_days), (10 << 20, 7));
        assert!(store.is_device_owner(ANN));
    }

    #[test]
    fn the_trash_is_emptied_after_30_days() {
        let (_dir, store) = store();
        let id = store.create_project(ANN, "P", "Ann").unwrap().id;
        put(&store, ANN, &id, "a.txt", b"a").unwrap();
        store.trash(ANN, &id, "a.txt").unwrap();
        let trash = store.root().join(PROJECTS).join(&id).join(TRASH);
        std::fs::write(trash.join("1000-ab12-old.txt"), b"old").unwrap();
        store.purge();
        let left: Vec<String> = std::fs::read_dir(&trash)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(left.len(), 1);
        assert!(left[0].ends_with("-a.txt"));
    }
}

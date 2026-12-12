//! Shared projects in the app: making one (its folder in the owner's Google Drive), inviting
//! people, joining from an invitation, and keeping every shared project's artifacts the same as
//! Drive's, in the background (see `projects::shared` and `projects::remote`).

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use google::gmail::{Email, Inline};
use google::oauth::{self, Cancelled, SignIn};
use google::{Account, Drive, Gmail, Session};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::{App, AppContext as _, Global};
use projects::invitation::{self, LOGO_ID, LOGO_PNG};
use projects::remote::{Remote, RemoteEntry, Round, run_round};
use projects::shared::{self, DRIVE_MARK, MEMBERS, Member, MemberFile, Shared};
use projects::sync::Direction;

use crate::projects::Projects;
use crate::projects::google::Google;

/// How often shared projects sync while Pistachio is open.
const SYNC_EVERY: Duration = Duration::from_secs(30);

/// How long Google's page asking to send invitations from Gmail may take; after that, Google
/// Drive sends them.
const GMAIL_CONSENT_TIMEOUT: Duration = Duration::from_mins(3);

#[derive(Default)]
pub struct SharedProjects {
    /// A round is under way (one at a time).
    syncing: bool,
    /// Another round was asked for while one ran.
    again: bool,
    /// Why the last round of a project (by id) failed.
    errors: HashMap<String, String>,
    /// An invitation opened while signed out: joined once signed in.
    pending_join: Option<String>,
    /// The account the errors are about (another one starts afresh).
    account: Option<String>,
}

/// What stops a shared project from syncing, and what the user can do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub text: String,
    pub fix: Fix,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    /// Sign in to Google (in Settings, where Google's button is).
    SignIn,
    /// Sync again now.
    TryAgain,
}

/// Why shared project `project` isn't syncing, if it isn't: signed out (in a build that can
/// sign in), or its last round failed.
pub fn problem(project: &projects::Project, cx: &App) -> Option<Problem> {
    let shared = project.shared.as_ref()?;
    let google = cx.try_global::<Google>()?;
    if shared.hosted.is_none() && google.available() && google.account().is_none() {
        if google.signing_in() {
            return None;
        }
        // After a failed sign-in, or when Google signed the account out, why.
        let text = google.error().map_or_else(
            || "Sign in with Google to sync this project.".into(),
            |error| {
                let mut chars = error.chars();
                chars
                    .next()
                    .map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
            },
        );
        return Some(Problem {
            text,
            fix: Fix::SignIn,
        });
    }
    let text = cx.try_global::<SharedProjects>()?.error(&project.id)?;
    Some(Problem {
        text: text.to_owned(),
        fix: Fix::TryAgain,
    })
}

impl Global for SharedProjects {}

impl SharedProjects {
    /// Why project `id`'s last sync failed, if it did, said plainly.
    pub fn error(&self, id: &str) -> Option<&str> {
        self.errors.get(id).map(String::as_str)
    }
}

pub fn init(cx: &mut App) {
    cx.set_global(Google::load());
    cx.set_global(SharedProjects::default());
    if cfg!(test) {
        return;
    }
    crate::projects::hosted::init(cx);
    // Signing in finishes an invitation opened while signed out. Another account starts
    // afresh: the last one's problems are no longer about it, and it syncs at once.
    cx.observe_global::<Google>(|cx| {
        let email = cx
            .global::<Google>()
            .account()
            .map(|account| account.email.clone());
        let this = cx.default_global::<SharedProjects>();
        if this.account == email {
            return;
        }
        this.account.clone_from(&email);
        this.errors.clear();
        if email.is_some() {
            if let Some(folder) = cx.default_global::<SharedProjects>().pending_join.take() {
                join(cx, &folder);
            }
            sync_all(cx);
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        loop {
            cx.update(sync_all);
            cx.background_executor().timer(SYNC_EVERY).await;
        }
    })
    .detach();
}

/// Drive as the [`Remote`] a sync round works with.
struct DriveRemote(Drive);

impl Remote for DriveRemote {
    fn list(&self, folder: &str) -> anyhow::Result<Vec<RemoteEntry>> {
        Ok(self
            .0
            .list_children(folder)?
            .into_iter()
            .map(entry)
            .collect())
    }

    fn create_folder(&self, name: &str, parent: &str) -> anyhow::Result<RemoteEntry> {
        self.0.create_folder(name, Some(parent), &[]).map(entry)
    }

    fn upload(&self, name: &str, parent: &str, path: &Path) -> anyhow::Result<RemoteEntry> {
        self.0
            .upload_file(name, parent, mime(path), path)
            .map(entry)
    }

    fn update(&self, id: &str, path: &Path) -> anyhow::Result<RemoteEntry> {
        self.0.update_file(id, mime(path), path).map(entry)
    }

    fn download(&self, id: &str, dest: &Path) -> anyhow::Result<()> {
        self.0.download_to(id, dest)
    }

    fn trash(&self, id: &str) -> anyhow::Result<()> {
        self.0.trash(id).map(drop)
    }
}

fn entry(file: google::drive::File) -> RemoteEntry {
    RemoteEntry {
        folder: file.is_folder(),
        md5: file.md5_checksum,
        id: file.id,
        name: file.name,
    }
}

/// The type Drive is told a file has, so that its previews work.
fn mime(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map_or_default(str::to_ascii_lowercase);
    match ext.as_str() {
        "txt" | "log" => "text/plain",
        "md" | "markdown" => "text/markdown",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "json" => "application/json",
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

/// One shared project's part in a sync round.
struct Job {
    id: String,
    shared: Shared,
    artifacts: std::path::PathBuf,
    state: std::path::PathBuf,
    /// The project's folder here.
    folder: std::path::PathBuf,
    /// Its conversations, when this member shares them.
    conversations: Option<Vec<std::path::PathBuf>>,
}

/// Starts a sync round of every shared project (or asks for another after the one under way):
/// those in Drive when signed in to Google, and those on devices of one's own.
pub fn sync_all(cx: &mut App) {
    let google = cx.global::<Google>();
    let drive = google.drive().zip(google.account().cloned());
    let fileshare = cx
        .try_global::<crate::projects::hosted::Fileshare>()
        .cloned()
        .unwrap_or_default();
    let who = crate::projects::hosted::my_name(cx);
    let projects = cx.global::<Projects>();
    let jobs: Vec<Job> = projects
        .list()
        .iter()
        .filter_map(|project| {
            let shared = project.shared.clone()?;
            if shared.hosted.is_none() {
                // Another account's projects wait until it signs in again.
                let (_, me) = drive.as_ref()?;
                if !shared.belongs_to(&me.email) {
                    return None;
                }
            }
            let folder = projects.folder(&project.id)?;
            Some(Job {
                artifacts: projects.artifacts(&project.id)?,
                state: folder.join(shared::SYNC_STATE),
                folder,
                conversations: project.shared_conversations(),
                id: project.id.clone(),
                shared,
            })
        })
        .collect();
    if jobs.is_empty() {
        return;
    }
    let this = cx.default_global::<SharedProjects>();
    if this.syncing {
        this.again = true;
        return;
    }
    this.syncing = true;
    cx.spawn(async move |cx| {
        let results = cx
            .background_spawn(async move {
                jobs.into_iter()
                    .map(|job| {
                        let result = if job.shared.hosted.is_some() {
                            crate::projects::hosted::sync_one(
                                &fileshare,
                                &crate::projects::hosted::Job {
                                    shared: &job.shared,
                                    artifacts: &job.artifacts,
                                    state: &job.state,
                                    folder: &job.folder,
                                    conversations: job.conversations.as_deref(),
                                    who: &who,
                                },
                            )
                            .map_err(Failure::Hosted)
                        } else {
                            let (drive, me) = drive.as_ref().expect("Drive projects need it");
                            sync_one(drive, &job, me).map_err(Failure::Drive)
                        };
                        (job.id, result)
                    })
                    .collect::<Vec<_>>()
            })
            .await;
        cx.update(|cx| synced(results, cx));
    })
    .detach();
}

/// Why a project's part of a round failed: from Drive, or from a device of one's own.
enum Failure {
    Drive(anyhow::Error),
    Hosted(anyhow::Error),
}

fn sync_one(drive: &Drive, job: &Job, me: &Account) -> anyhow::Result<(Round, Vec<Member>)> {
    if job.shared.artifacts_id.is_empty() {
        anyhow::bail!("its folder in Google Drive is incomplete");
    }
    let remote = DriveRemote(drive.clone());
    let round = run_round(
        &remote,
        &job.artifacts,
        &job.shared.artifacts_id,
        &job.state,
        // Who only reads gets the files; what they change here isn't shared.
        if job.shared.can_write(&me.email) {
            Direction::Both
        } else {
            Direction::Down
        },
        me.label(),
    )?;
    let can_write = job.shared.can_write(&me.email);
    let talks = projects::conversations::sync(
        &remote,
        &job.folder,
        &job.shared.folder_id,
        &me.email,
        job.conversations.as_deref(),
        can_write,
        me.label(),
    )
    .map_err(|error| error.context("sharing conversations"))?;
    if talks.changed() {
        log::info!(
            "synced project {}'s conversations: {} up, {} down",
            job.id,
            talks.uploaded,
            talks.downloaded
        );
    }
    if round.changed() {
        log::info!(
            "synced project {}: {} up, {} down, {} deleted, {} conflicts",
            job.id,
            round.uploaded,
            round.downloaded,
            round.deleted,
            round.conflicts
        );
    }
    let members = members(drive, &job.shared)?;
    Ok((round, members))
}

/// A project's id, and how its part of a round went.
type Outcome = (String, Result<(Round, Vec<Member>), Failure>);

fn synced(results: Vec<Outcome>, cx: &mut App) {
    for (id, result) in results {
        match result {
            Ok((round, members)) => {
                cx.default_global::<SharedProjects>().errors.remove(&id);
                if let Some(error) = round.errors.first() {
                    cx.default_global::<SharedProjects>()
                        .errors
                        .insert(id.clone(), error.clone());
                }
                set_members(cx, &id, members);
            }
            Err(failure) => {
                let problem = match failure {
                    Failure::Drive(error) => {
                        log::warn!("syncing project {id}: {error:#}");
                        Google::check_signed_out(&error, cx);
                        sync_problem(&error)
                    }
                    Failure::Hosted(error) => {
                        log::warn!("syncing project {id}: {error:#}");
                        crate::projects::hosted::sync_problem(&error)
                    }
                };
                let new = cx
                    .default_global::<SharedProjects>()
                    .errors
                    .insert(id.clone(), problem.clone())
                    .is_none();
                // Said once, when the project starts failing; the sidebar shows it until a
                // round succeeds.
                if new && let Some(project) = cx.global::<Projects>().get(&id) {
                    let text = format!("Couldn't sync \"{}\": {problem}", project.name);
                    notify(cx, Notification::warning(text));
                }
            }
        }
    }
    let this = cx.default_global::<SharedProjects>();
    this.syncing = false;
    if std::mem::take(&mut this.again) {
        sync_all(cx);
    }
    cx.refresh_windows();
}

pub(crate) fn set_members(cx: &mut App, id: &str, members: Vec<Member>) {
    let Some(mut shared) = cx
        .global::<Projects>()
        .get(id)
        .and_then(|p| p.shared.clone())
    else {
        return;
    };
    if shared.members != members {
        shared.members = members;
        Projects::set_shared(cx, id, Some(shared));
    }
}

/// Who the project is shared with, from Drive: the folder's people, and who of them joined.
fn members(drive: &Drive, shared: &Shared) -> anyhow::Result<Vec<Member>> {
    let joined: HashSet<String> = if shared.members_id.is_empty() {
        HashSet::new()
    } else {
        drive
            .list_children(&shared.members_id)?
            .into_iter()
            .filter_map(|file| Some(file.name.strip_suffix(".json")?.to_lowercase()))
            .collect()
    };
    let mut members: Vec<Member> = drive
        .permissions(&shared.folder_id)?
        .into_iter()
        .filter(|permission| permission.kind == "user")
        .filter_map(|permission| {
            let email = shared::email_key(permission.email_address.as_deref()?)?;
            let owner = permission.role == "owner";
            Some(Member {
                joined: owner || joined.contains(&email),
                reader: shared::Access::of_role(&permission.role) == shared::Access::Read,
                name: permission.display_name.unwrap_or_default(),
                email,
                owner,
                ..Member::default()
            })
        })
        .collect();
    members.sort_by(|a, b| (!a.owner, !a.joined, &a.email).cmp(&(!b.owner, !b.joined, &b.email)));
    Ok(members)
}

/// Pistachio's folder in the user's My Drive, made the first time.
fn pistachio_folder(drive: &Drive) -> anyhow::Result<String> {
    let query = format!(
        "'root' in parents and trashed = false and mimeType = '{}' and \
         appProperties has {{ key='{DRIVE_MARK}' and value='root' }}",
        google::drive::FOLDER_MIME
    );
    if let Some(folder) = drive.search(&query)?.into_iter().next() {
        return Ok(folder.id);
    }
    Ok(drive
        .create_folder("Pistachio", None, &[(DRIVE_MARK, "root")])?
        .id)
}

/// Writes `me`'s file in the project's `members` folder, if it isn't there.
fn add_member_file(drive: &Drive, members_id: &str, me: &Account) -> anyhow::Result<()> {
    let name = format!("{}.json", me.email.to_lowercase());
    if drive
        .list_children(members_id)?
        .iter()
        .any(|file| file.name == name)
    {
        return Ok(());
    }
    let file = MemberFile {
        email: me.email.to_lowercase(),
        name: me.name.clone(),
        joined: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs()),
    };
    let bytes = serde_json::to_vec_pretty(&file)?;
    drive.upload(&name, members_id, "application/json", &bytes, &[])?;
    Ok(())
}

/// Makes the project's folders in Drive.
fn make_folders(drive: &Drive, name: &str, me: &Account) -> anyhow::Result<Shared> {
    let root = pistachio_folder(drive)?;
    let folder = drive.create_folder(name, Some(&root), &[(DRIVE_MARK, "project")])?;
    let artifacts = drive.create_folder(
        projects::ARTIFACTS,
        Some(&folder.id),
        &[(DRIVE_MARK, "artifacts")],
    )?;
    let members = drive.create_folder(MEMBERS, Some(&folder.id), &[(DRIVE_MARK, "members")])?;
    add_member_file(drive, &members.id, me)?;
    Ok(Shared {
        folder_id: folder.id,
        owner: me.email.to_lowercase(),
        artifacts_id: artifacts.id,
        members_id: members.id,
        members: vec![Member {
            email: me.email.to_lowercase(),
            name: me.name.clone(),
            joined: true,
            owner: true,
            reader: false,
            ..Member::default()
        }],
        account: me.email.to_lowercase(),
        hosted: None,
    })
}

/// Makes a shared project named `name`: here first, then its folder in Drive. `made` hears
/// its id and name as soon as it is made here; `done` hears the id once it is shared, or why
/// it couldn't be (then it stays a local project, or isn't made at all when `made` wasn't
/// called).
pub fn create(
    cx: &mut App,
    name: &str,
    made: impl FnOnce(String, String, &mut App),
    done: impl FnOnce(Result<String, String>, &mut App) + 'static,
) {
    let google = cx.global::<Google>();
    let (Some(drive), Some(me)) = (google.drive(), google.account().cloned()) else {
        done(Err("Sign in with Google first.".into()), cx);
        return;
    };
    let project = match Projects::create(cx, name) {
        Ok(project) => project,
        Err(error) => return done(Err(error), cx),
    };
    let (id, name) = (project.id.clone(), project.name.clone());
    made(id.clone(), name.clone(), cx);
    cx.spawn(async move |cx| {
        let result = cx
            .background_spawn(async move { make_folders(&drive, &name, &me) })
            .await;
        cx.update(|cx| match result {
            Ok(shared) => {
                Projects::set_shared(cx, &id, Some(shared));
                sync_all(cx);
                done(Ok(id), cx);
            }
            Err(error) => {
                Google::check_signed_out(&error, cx);
                done(Err(format!("{error:#}")), cx);
            }
        });
    })
    .detach();
}

/// Whether `project` is listed: a shared one only with the Google account it belongs to, and
/// none after signing out, until someone signs in. When Google signed the account out, they
/// stay, with Sign in.
pub fn shown(project: &projects::Project, cx: &App) -> bool {
    let (Some(shared), Some(google)) = (&project.shared, cx.try_global::<Google>()) else {
        return true;
    };
    if shared.hosted.is_some() {
        return true;
    }
    match google.account() {
        Some(me) => shared.belongs_to(&me.email),
        None => !google.logged_out(),
    }
}

/// How conversation `session` (on this computer) is shared, when it is in a shared project
/// this account may write to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionShare {
    pub project: String,
    pub project_name: String,
    pub shared: bool,
    /// The project shares every conversation (Everything): this one can't be shared alone.
    pub everything: bool,
}

pub fn session_share(session: &Path, cx: &App) -> Option<SessionShare> {
    let project = cx.try_global::<Projects>()?.of(session, None)?;
    if project.shared.is_none()
        || !project.contains(session)
        || !shown(project, cx)
        || !can_write(project, cx)
    {
        return None;
    }
    Some(SessionShare {
        project: project.id.clone(),
        project_name: project.name.clone(),
        shared: project.shares(session),
        everything: project.sharing.conversations(),
    })
}

/// Shares conversation `session` of project `id` with its members (or stops), and syncs.
pub fn share_session(cx: &mut App, id: &str, session: &Path, shared: bool) {
    Projects::set_session_shared(cx, id, session, shared);
    sync_all(cx);
    cx.refresh_windows();
}

/// Whether this Google account may change shared project `id`'s files (yes for a project
/// that isn't shared).
pub fn can_write(project: &projects::Project, cx: &App) -> bool {
    let Some(shared) = &project.shared else {
        return true;
    };
    if shared.hosted.is_some() {
        return shared.can_write("");
    }
    cx.try_global::<Google>()
        .and_then(|google| google.account())
        .is_none_or(|me| shared.can_write(&me.email))
}

/// Gives member `email` of shared project `id` `access`. `done` hears how it went.
pub fn set_access(
    cx: &mut App,
    id: &str,
    email: String,
    access: shared::Access,
    done: impl FnOnce(Result<(), String>, &mut App) + 'static,
) {
    if is_hosted(cx, id) {
        return crate::projects::hosted::set_access(cx, id, email, access, done);
    }
    change_member(cx, id, email, done, move |drive, folder, permission| {
        drive.set_role(folder, permission, access.role())
    });
}

/// Takes member `email` out of shared project `id` (their access to the Drive folder ends).
/// They leave the list at once; Drive follows in the background, and they come back if it
/// refuses.
pub fn remove_member(
    cx: &mut App,
    id: &str,
    email: String,
    done: impl FnOnce(Result<(), String>, &mut App) + 'static,
) {
    let before = cx
        .global::<Projects>()
        .get(id)
        .and_then(|project| project.shared.as_ref())
        .map(|shared| shared.members.clone());
    if let Some(before) = &before {
        let rest = before
            .iter()
            .filter(|member| member.email != email)
            .cloned()
            .collect();
        set_members(cx, id, rest);
    }
    let project = id.to_owned();
    let done = move |result: Result<(), String>, cx: &mut App| {
        if result.is_err()
            && let Some(before) = before
        {
            set_members(cx, &project, before);
        }
        done(result, cx);
    };
    if is_hosted(cx, id) {
        return crate::projects::hosted::remove(cx, id, email, done);
    }
    change_member(cx, id, email, done, |drive, folder, permission| {
        drive.unshare(folder, permission)
    });
}

/// Whether project `id` is on a device of one's own.
pub fn is_hosted(cx: &App, id: &str) -> bool {
    cx.global::<Projects>()
        .get(id)
        .and_then(|project| project.shared.as_ref())
        .is_some_and(|shared| shared.hosted.is_some())
}

/// Does `change` to member `email`'s permission on project `id`'s Drive folder, then reads the
/// members again.
fn change_member(
    cx: &mut App,
    id: &str,
    email: String,
    done: impl FnOnce(Result<(), String>, &mut App) + 'static,
    change: impl FnOnce(&Drive, &str, &str) -> anyhow::Result<()> + Send + 'static,
) {
    let Some(drive) = cx.global::<Google>().drive() else {
        done(Err("Sign in with Google first.".into()), cx);
        return;
    };
    let Some(shared) = cx
        .global::<Projects>()
        .get(id)
        .and_then(|project| project.shared.clone())
    else {
        return;
    };
    let id = id.to_owned();
    cx.spawn(async move |cx| {
        let result = cx
            .background_spawn(async move {
                let permission = drive
                    .permissions(&shared.folder_id)?
                    .into_iter()
                    .find(|permission| {
                        permission
                            .email_address
                            .as_deref()
                            .and_then(shared::email_key)
                            .as_deref()
                            == Some(email.as_str())
                    })
                    .ok_or_else(|| anyhow::anyhow!("{email} isn't in the project"))?;
                change(&drive, &shared.folder_id, &permission.id)?;
                members(&drive, &shared)
            })
            .await;
        cx.update(|cx| match result {
            Ok(members) => {
                set_members(cx, &id, members);
                done(Ok(()), cx);
            }
            Err(error) => {
                Google::check_signed_out(&error, cx);
                done(Err(friendly(&error)), cx);
            }
        });
    })
    .detach();
}

/// Shares project `id` with `emails`, with `access`, and emails them Pistachio's invitation
/// from the inviter's Gmail (the first time, Google's page asks them to allow it), else Google
/// Drive's sharing email. `done` hears how many were invited, or the first failure.
pub fn invite(
    cx: &mut App,
    id: &str,
    emails: Vec<String>,
    access: shared::Access,
    done: impl FnOnce(Result<usize, String>, &mut App) + 'static,
) {
    let google = cx.global::<Google>();
    let (Some(drive), Some(session), Some(client)) =
        (google.drive(), google.session(), google.client())
    else {
        done(Err("Sign in with Google first.".into()), cx);
        return;
    };
    let Some(project) = cx.global::<Projects>().get(id).cloned() else {
        return;
    };
    let Some(shared) = project.shared.clone() else {
        done(Err("This project isn't shared.".into()), cx);
        return;
    };
    let id = id.to_owned();
    cx.spawn(async move |cx| {
        let gmail = gmail_session(session, client, cx).await;
        let result = cx
            .background_spawn(async move {
                let sender = gmail.as_ref().map(|session| {
                    (
                        Gmail::new(session.clone()),
                        session.account().label().to_owned(),
                        session.account().email.clone(),
                    )
                });
                let mut gmail = sender.as_ref().map(|(gmail, name, from)| {
                    let letter = invitation::invitation(
                        &project.name,
                        &shared.folder_id,
                        name,
                        from,
                        access,
                    );
                    (gmail, letter)
                });
                let message = shared::invite_message(&project.name, &shared.folder_id);
                let (folder, role) = (shared.folder_id.as_str(), access.role());
                for email in &emails {
                    let Some((sender, letter)) = &gmail else {
                        drive.share(folder, email, role, Some(&message))?;
                        continue;
                    };
                    let permission = match drive.share(folder, email, role, None) {
                        Ok(permission) => permission,
                        // No Google account: only Drive's email lets them in.
                        Err(error) if google::drive::needs_email(&error) => {
                            drive.share(folder, email, role, Some(&message))?;
                            continue;
                        }
                        Err(error) => return Err(error),
                    };
                    if let Err(error) = sender.send(&invitation_email(email, letter)) {
                        log::warn!("the invitation from Gmail failed, Drive sends it: {error:#}");
                        gmail = None;
                        // Shared again with Drive's email, which only a new share sends.
                        drive.unshare(folder, &permission.id)?;
                        drive.share(folder, email, role, Some(&message))?;
                    }
                }
                Ok::<_, anyhow::Error>((emails.len(), members(&drive, &shared)?))
            })
            .await;
        cx.update(|cx| match result {
            Ok((count, members)) => {
                set_members(cx, &id, members);
                done(Ok(count), cx);
            }
            Err(error) => {
                Google::check_signed_out(&error, cx);
                done(Err(friendly(&error)), cx);
            }
        });
    })
    .detach();
}

/// The session to send invitations from Gmail with, asking the account to allow it the first
/// time (in the browser); `None` when Google Drive sends them instead.
async fn gmail_session(
    session: Arc<Session>,
    client: google::Client,
    cx: &mut gpui_kit::AsyncApp,
) -> Option<Arc<Session>> {
    if session.account().gmail_declined {
        return None;
    }
    let granted = {
        let session = session.clone();
        cx.background_spawn(async move { session.granted(oauth::GMAIL_SEND_SCOPE) })
            .await
    };
    match granted {
        Ok(true) => return Some(session),
        Ok(false) => {}
        Err(error) => {
            log::warn!("can't tell whether Pistachio may send email: {error:#}");
            return None;
        }
    }
    let sign_in = SignIn::start_gmail(&client, &session.account().email)
        .inspect_err(|error| log::warn!("asking to send email: {error:#}"))
        .ok()?;
    cx.update(|cx| {
        cx.open_url(sign_in.url());
        notify(
            cx,
            Notification::info(
                "To send your invitation from your Gmail, allow it on Google's page in your browser.",
            ),
        );
    });
    let allowed = cx
        .background_spawn(
            async move { session.allow_gmail(sign_in, GMAIL_CONSENT_TIMEOUT, || false) },
        )
        .await;
    match allowed {
        Ok(session) => {
            let session = Arc::new(session);
            cx.update(|cx| Google::update_session(session.clone(), cx));
            Some(session)
        }
        Err(error) if error.is::<Cancelled>() => {
            cx.update(Google::decline_gmail);
            None
        }
        Err(error) => {
            log::warn!("allowing Pistachio to send email: {error:#}");
            None
        }
    }
}

/// `letter`, to `to`, with the logo in it.
fn invitation_email(to: &str, letter: &invitation::Invitation) -> Email {
    Email {
        to: to.to_owned(),
        subject: letter.subject.clone(),
        text: letter.text.clone(),
        html: letter.html.clone(),
        inline: vec![Inline {
            id: LOGO_ID.to_owned(),
            mime: "image/png".to_owned(),
            file_name: "pistachio.png".to_owned(),
            bytes: LOGO_PNG.to_vec(),
        }],
    }
}

/// Why a sync round failed, said plainly.
fn sync_problem(error: &anyhow::Error) -> String {
    if google::is_signed_out(error) {
        "Google signed you out. Sign in again to sync.".into()
    } else if google::is_unreachable(error) {
        "Can't reach Google Drive. Pistachio keeps trying.".into()
    } else {
        friendly(error)
    }
}

/// Syncs every shared project now ("Try again").
pub fn sync_now(cx: &mut App) {
    sync_all(cx);
}

/// A Drive error said plainly where it can be.
fn friendly(error: &anyhow::Error) -> String {
    let api = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<google::ApiError>());
    match api {
        Some(api) if api.status == 404 => {
            "Google Drive can't find this project. Ask its owner to invite this Google account."
                .into()
        }
        Some(api) if api.status == 403 => format!("Google Drive didn't allow it: {}", api.message),
        _ => format!("{error:#}"),
    }
}

/// Joins the shared project whose Drive folder is `folder_id` (from an invitation's link).
pub fn join(cx: &mut App, folder_id: &str) {
    if !shared::is_drive_id(folder_id) {
        return;
    }
    show_projects(cx);
    let google = cx.global::<Google>();
    if !google.available() {
        notify(
            cx,
            Notification::error("This version of Pistachio can't join shared projects."),
        );
        return;
    }
    let (Some(drive), Some(me)) = (google.drive(), google.account().cloned()) else {
        cx.default_global::<SharedProjects>().pending_join = Some(folder_id.to_owned());
        notify(
            cx,
            Notification::info("Sign in with Google in your browser to join the project."),
        );
        Google::sign_in(cx);
        return;
    };
    // Already in with this account. Another account on this computer joins on its own (the
    // link doesn't say who opened it, so say how).
    if let Some(project) = cx
        .global::<Projects>()
        .by_drive_folder(folder_id, &me.email)
    {
        notify(
            cx,
            Notification::info(format!(
                "{} is already in \"{}\". To join with another Google account, log out (by \
                 your name at the bottom of the sidebar) and open the invitation again.",
                me.email, project.name
            )),
        );
        return;
    }
    // Asked first: any page or message can open a join link, and joining downloads the
    // project's files (and shares what is added to it).
    let folder_id = folder_id.to_owned();
    cx.spawn(async move |cx| {
        let looked_up = {
            let (drive, folder_id) = (drive.clone(), folder_id.clone());
            cx.background_spawn(async move { invitation_of(&drive, &folder_id) })
                .await
        };
        cx.update(|cx| match looked_up {
            Ok((name, owner)) => ask_to_join(cx, name, owner, drive, folder_id, me),
            Err(error) => {
                Google::check_signed_out(&error, cx);
                notify(
                    cx,
                    Notification::error(format!("Couldn't join the project. {}", friendly(&error))),
                );
            }
        });
    })
    .detach();
}

/// The name of the Drive folder `folder_id` and its owner's address, if Drive tells.
fn invitation_of(drive: &Drive, folder_id: &str) -> anyhow::Result<(String, Option<String>)> {
    let folder = drive.get(folder_id)?;
    let owner = drive
        .permissions(folder_id)
        .ok()
        .and_then(|permissions| {
            permissions
                .into_iter()
                .find(|permission| permission.role == "owner")
        })
        .and_then(|permission| permission.email_address);
    Ok((folder.name, owner))
}

/// Asks whether to join the project `name` (shared by `owner`), and joins it on yes.
fn ask_to_join(
    cx: &mut App,
    name: String,
    owner: Option<String>,
    drive: Drive,
    folder_id: String,
    me: Account,
) {
    let Some(handle) = cx
        .active_window()
        .or_else(|| cx.windows().into_iter().next())
    else {
        return;
    };
    let description = format!(
        "{} shared it with you. Its files download to this computer, and what you add to it is \
         shared with its members.",
        owner.as_deref().unwrap_or("Someone")
    );
    let _ = handle.update(cx, move |_, window, cx| {
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (drive, folder_id, me) = (drive.clone(), folder_id.clone(), me.clone());
            alert
                .title(format!("Join \u{201c}{name}\u{201d}?"))
                .description(description.clone())
                .confirm()
                .ok_text("Join")
                .on_ok(move |_, _, cx| {
                    join_now(cx, drive.clone(), folder_id.clone(), me.clone());
                    true
                })
        });
    });
}

/// Adds `me` to the project in `folder_id` and makes it here.
fn join_now(cx: &mut App, drive: Drive, folder_id: String, me: Account) {
    cx.spawn(async move |cx| {
        let result = cx
            .background_spawn(async move { joined_folders(&drive, &folder_id, &me) })
            .await;
        cx.update(|cx| match result {
            Ok((name, shared)) => match Projects::create(cx, &name) {
                Ok(project) => {
                    Projects::set_shared(cx, &project.id, Some(shared));
                    sync_all(cx);
                    notify(cx, Notification::info(format!("You joined \"{name}\".")));
                }
                Err(error) => notify(cx, Notification::error(error)),
            },
            Err(error) => {
                Google::check_signed_out(&error, cx);
                notify(
                    cx,
                    Notification::error(format!("Couldn't join the project. {}", friendly(&error))),
                );
            }
        });
    })
    .detach();
}

/// The shared project in the Drive folder `folder_id`: its name and folders, with `me` added
/// to its members.
fn joined_folders(
    drive: &Drive,
    folder_id: &str,
    me: &Account,
) -> anyhow::Result<(String, Shared)> {
    let folder = drive.get(folder_id)?;
    let children = drive.list_children(folder_id)?;
    let find = |name: &str| {
        children
            .iter()
            .find(|file| file.is_folder() && file.name == name)
            .map(|file| file.id.clone())
    };
    let (Some(artifacts_id), Some(members_id)) = (find(projects::ARTIFACTS), find(MEMBERS)) else {
        anyhow::bail!("\"{}\" isn't a Pistachio project", folder.name);
    };
    add_member_file(drive, &members_id, me)?;
    let mut shared = Shared {
        folder_id: folder_id.to_owned(),
        owner: String::new(),
        artifacts_id,
        members_id,
        members: Vec::new(),
        account: me.email.to_lowercase(),
        hosted: None,
    };
    shared.members = members(drive, &shared)?;
    shared.owner = shared
        .members
        .iter()
        .find(|member| member.owner)
        .map_or_default(|member| member.email.clone());
    Ok((folder.name, shared))
}

/// Shows `notification` in the window in front.
pub(crate) fn notify(cx: &mut App, notification: Notification) {
    let Some(handle) = cx
        .active_window()
        .or_else(|| cx.windows().into_iter().next())
    else {
        return;
    };
    let _ = handle.update(cx, |_, window, cx| {
        window.push_notification(notification, cx);
    });
}

/// Shows the sidebar's Projects tab.
fn show_projects(cx: &mut App) {
    if let Some(handle) = cx
        .active_window()
        .or_else(|| cx.windows().into_iter().next())
    {
        // After the next frame: a link that started Pistachio comes before its window is drawn.
        let _ = handle.update(cx, |_, window, _| {
            window.on_next_frame(|window, cx| {
                window.dispatch_action(Box::new(crate::app::actions::ShowProjects), cx);
            });
            window.refresh();
        });
    }
}

/// Handles an address Pistachio was asked to open (`pistachio://join?project=...`).
pub fn open_url(cx: &mut App, url: &str) {
    if let Some(link) = fileshare::invite::parse(url) {
        show_projects(cx);
        crate::projects::hosted::join(cx, link);
        return;
    }
    match shared::join_target(url) {
        Some(folder) => join(cx, &folder),
        None => log::info!("ignoring the address {url}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui_kit::test]
    fn logging_out_hides_the_accounts_shared_projects(cx: &mut gpui_kit::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let store = projects::Store::new(dir.path().join("projects"));
        let account = |email: &str| Account {
            email: email.into(),
            name: "Ann".into(),
            refresh_token: "token".into(),
            gmail_declined: false,
        };
        cx.update(|cx| {
            cx.set_global(Projects::with_store(Some(store)));
            cx.set_global(Google::signed_in_for_test(account("ann@x.dk"), dir.path()));
            let local = Projects::create(cx, "Local").unwrap();
            let mine = Projects::create(cx, "Mine").unwrap();
            let theirs = Projects::create(cx, "Theirs").unwrap();
            let shared = |account: &str| Shared {
                account: account.into(),
                ..Shared::default()
            };
            Projects::set_shared(cx, &mine.id, Some(shared("ann@x.dk")));
            Projects::set_shared(cx, &theirs.id, Some(shared("bo@x.dk")));
            let shown_ids = |cx: &App| -> Vec<String> {
                let projects = cx.global::<Projects>();
                projects
                    .list()
                    .iter()
                    .filter(|project| shown(project, cx))
                    .map(|project| project.id.clone())
                    .collect()
            };
            let mut ids = shown_ids(cx);
            ids.sort();
            let mut expected = vec![local.id.clone(), mine.id.clone()];
            expected.sort();
            assert_eq!(ids, expected);

            Google::sign_out(cx);
            assert!(cx.global::<Google>().logged_out());
            assert_eq!(shown_ids(cx), vec![local.id.clone()]);
        });
        // Still hidden after a restart, until someone signs in.
        assert!(dir.path().join("google").join("signed-out").exists());
    }

    #[gpui_kit::test]
    fn each_account_has_its_own_copy_of_a_drive_folder(cx: &mut gpui_kit::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let store = projects::Store::new(dir.path().join("projects"));
        cx.update(|cx| {
            cx.set_global(Projects::with_store(Some(store)));
            let ann = Projects::create(cx, "Lightning").unwrap();
            let bo = Projects::create(cx, "Lightning").unwrap();
            assert_ne!(ann.id, bo.id);
            let shared = |account: &str| Shared {
                folder_id: "folder".into(),
                account: account.into(),
                ..Shared::default()
            };
            Projects::set_shared(cx, &ann.id, Some(shared("ann@x.dk")));
            let projects = cx.global::<Projects>();
            let found = |email: &str| {
                projects
                    .by_drive_folder("folder", email)
                    .map(|project| project.id.clone())
            };
            assert_eq!(found("ann@x.dk"), Some(ann.id.clone()));
            // Bo on the same computer isn't in it yet, so his link joins him.
            assert_eq!(found("bo@x.dk"), None);
            Projects::set_shared(cx, &bo.id, Some(shared("bo@x.dk")));
            let projects = cx.global::<Projects>();
            let found = |email: &str| {
                projects
                    .by_drive_folder("folder", email)
                    .map(|project| project.id.clone())
            };
            assert_eq!(found("bo@x.dk"), Some(bo.id.clone()));
            assert_eq!(found("ann@x.dk"), Some(ann.id.clone()));
        });
    }

    #[gpui_kit::test]
    fn a_conversation_is_shared_on_its_own(cx: &mut gpui_kit::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let store = projects::Store::new(dir.path().join("projects"));
        let session = Path::new("/s/1.jsonl");
        cx.update(|cx| {
            cx.set_global(Projects::with_store(Some(store)));
            let ann = Account {
                email: "ann@x.dk".into(),
                name: "Ann".into(),
                refresh_token: "token".into(),
                gmail_declined: false,
            };
            cx.set_global(Google::signed_in_for_test(ann, dir.path()));
            let project = Projects::create(cx, "Trip").unwrap();
            Projects::add_session(cx, &project.id, session);
            // Not shared: nothing to share.
            assert_eq!(session_share(session, cx), None);
            Projects::set_shared(
                cx,
                &project.id,
                Some(Shared {
                    account: "ann@x.dk".into(),
                    ..Shared::default()
                }),
            );
            let share = session_share(session, cx).unwrap();
            assert!(!share.shared && !share.everything);
            Projects::set_session_shared(cx, &project.id, session, true);
            assert!(session_share(session, cx).unwrap().shared);
            let shared = cx.global::<Projects>().get(&project.id).unwrap().clone();
            assert_eq!(
                shared.shared_conversations(),
                Some(vec![session.to_path_buf()])
            );
            // Out of the project, it is no longer shared.
            Projects::remove_sessions(cx, &[session.to_path_buf()]);
            let left = cx.global::<Projects>().get(&project.id).unwrap().clone();
            assert_eq!(left.shared_sessions, Vec::<std::path::PathBuf>::new());
            assert_eq!(left.shared_conversations(), None);
        });
    }

    #[test]
    fn says_why_a_sync_failed_plainly() {
        let offline = anyhow::Error::from(ureq::Error::HostNotFound).context("listing");
        assert_eq!(
            sync_problem(&offline),
            "Can't reach Google Drive. Pistachio keeps trying."
        );
        let gone = anyhow::Error::from(google::ApiError {
            status: 404,
            reason: "notFound".into(),
            message: "File not found".into(),
        });
        assert!(sync_problem(&gone).starts_with("Google Drive can't find this project."));
    }

    #[test]
    fn tells_drive_the_type() {
        assert_eq!(mime(Path::new("a/B.PNG")), "image/png");
        assert_eq!(mime(Path::new("notes.md")), "text/markdown");
        assert_eq!(mime(Path::new("data")), "application/octet-stream");
    }
}

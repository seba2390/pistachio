//! The sandbox on Windows: a restricted copy of the user's own access token.
//!
//! Windows has no sandbox an ordinary user can put one program in the way Seatbelt or
//! bubblewrap do, but it can run a program with a *restricted token*: the user's token with a
//! second list of SIDs (the restricting SIDs) that every access is checked against as well. A file
//! opens only when both the user and one of those SIDs may open it. The list is:
//!
//! - a SID of the project's own ([`capability_sid`]), which Pistachio adds to the permissions of
//!   the folders the rules open ([`plan`]): the project and what may be changed get read and
//!   write, what may be read inside the home folder gets read;
//! - Everyone, Users and RESTRICTED, which the system's own folders (Windows, Program Files) and
//!   the registry already allow to read, so programs and their libraries load;
//! - the logon session's SID, which the desktop and the session's objects allow.
//!
//! The home folder allows only the user, the system and administrators, so it stays private
//! except for what the rules open in it, and keys and logins in it stay hidden (a hidden path
//! inside an opened folder is denied to the project's SID). Administrator rights, when the user
//! has them, are only used to deny, and privileges are dropped. A job object ends everything the
//! command started when the helper ends.
//!
//! What it can't do: block the network for one program (that needs administrator rights for a
//! firewall rule), so commands keep it ([`crate::Status::network`] is `false`), and the
//! permissions it adds stay on the folders (they name only this project's SID, which no other
//! process has). The first command in a big folder waits while Windows writes the permission to
//! everything in it; later ones don't.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::policy::Policy;

/// What the project's SID gets on a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    Read,
    Write,
    Deny,
}

/// One permission the project's SID needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub path: PathBuf,
    pub access: Access,
}

/// The SID of commands in `project`, made from a hash of its path: the same every time and for
/// no other folder. It has the form of an account's (`S-1-5-21-…`, four numbers): Windows takes
/// no capability SID (`S-1-15-3-…`, an app container's) among a restricted token's SIDs.
pub fn capability_sid(project: &Path) -> String {
    let key = project.to_string_lossy().to_lowercase();
    let hash = Sha256::digest(format!("pistachio-sandbox\0{key}").as_bytes());
    let parts: Vec<String> = hash
        .as_chunks::<4>()
        .0
        .iter()
        .take(4)
        .map(|chunk| u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]).to_string())
        .collect();
    format!("S-1-5-21-{}", parts.join("-"))
}

/// A short name for the project's own files (its temporary folder, what was granted).
pub fn short_id(project: &Path) -> String {
    let hash = Sha256::digest(project.to_string_lossy().to_lowercase().as_bytes());
    hash.iter().take(8).fold(String::new(), |mut text, byte| {
        use std::fmt::Write as _;
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// The project's temporary folder, in place of the user's (which is in the home folder and
/// holds other programs' files): `<sandbox dir>/windows/temp/<id>`.
pub fn temp_dir(dir: &Path, project: &Path) -> PathBuf {
    dir.join("windows").join("temp").join(short_id(project))
}

/// The permissions `policy` needs, given the project's temporary folder `temp`. The system's
/// temporary folders are left out (`temp` takes their place), and so is what doesn't exist:
/// a folder made later is granted on the next command. Hidden paths are denied only inside a
/// folder that is granted, since elsewhere in the home folder nothing is.
pub fn plan(policy: &Policy, temp: &Path, system_temp: &[PathBuf]) -> Vec<Grant> {
    let mut grants: Vec<Grant> = Vec::new();
    let add = |path: &Path, access: Access, grants: &mut Vec<Grant>| {
        if !path.exists() || grants.iter().any(|grant| same(&grant.path, path)) {
            return;
        }
        grants.push(Grant {
            path: path.to_path_buf(),
            access,
        });
    };
    add(temp, Access::Write, &mut grants);
    for path in &policy.writable {
        if system_temp.iter().any(|system| same(system, path)) {
            continue;
        }
        add(path, Access::Write, &mut grants);
    }
    for path in &policy.readable {
        add(path, Access::Read, &mut grants);
    }
    let granted: Vec<PathBuf> = grants.iter().map(|grant| grant.path.clone()).collect();
    for hidden in &policy.hidden {
        if granted.iter().any(|root| inside(hidden, root)) {
            add(hidden, Access::Deny, &mut grants);
        }
    }
    grants
}

/// What was granted before and is no longer wanted: to take back.
pub fn stale(before: &[Grant], now: &[Grant]) -> Vec<PathBuf> {
    before
        .iter()
        .filter(|old| !now.iter().any(|new| same(&new.path, &old.path)))
        .map(|old| old.path.clone())
        .collect()
}

/// Windows compares paths without case.
fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

fn inside(path: &Path, root: &Path) -> bool {
    let (path, root) = (
        path.to_string_lossy().to_lowercase(),
        root.to_string_lossy().to_lowercase(),
    );
    let root = root.trim_end_matches(['\\', '/']);
    path == root || path.starts_with(&format!("{root}\\")) || path.starts_with(&format!("{root}/"))
}

/// What was granted to a project's SID: `<sandbox dir>/windows/grants/<id>.json`.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Record {
    pub sid: String,
    pub grants: Vec<Grant>,
}

impl Record {
    pub fn path(dir: &Path, project: &Path) -> PathBuf {
        dir.join("windows")
            .join("grants")
            .join(format!("{}.json", short_id(project)))
    }

    pub fn load(dir: &Path, project: &Path) -> Self {
        std::fs::read_to_string(Self::path(dir, project))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Saves it whole or not at all (helpers may run at the same time).
    pub fn save(&self, dir: &Path, project: &Path) -> std::io::Result<()> {
        let path = Self::path(dir, project);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(
            &temp,
            serde_json::to_vec(self).map_err(std::io::Error::other)?,
        )?;
        std::fs::rename(temp, path)
    }
}

/// One argument as Windows programs split their command line (the rules of the C runtime's
/// `CommandLineToArgvW`): quoted when it has spaces, tabs or quotes or is empty; backslashes
/// doubled only before a quote.
pub fn quote_arg(arg: &OsStr, out: &mut String) {
    let arg = arg.to_string_lossy();
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\u{b}', '"']) {
        out.push_str(&arg);
        return;
    }
    out.push('"');
    let mut backslashes = 0;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            other => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                out.push(other);
                backslashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
}

/// The command line of `program` with `args`.
pub fn command_line(program: &OsStr, args: &[OsString]) -> String {
    let mut line = String::new();
    quote_arg(program, &mut line);
    for arg in args {
        line.push(' ');
        quote_arg(arg, &mut line);
    }
    line
}

/// The environment `base` with `changes` (`None` removes), names compared without case and
/// sorted as Windows wants them.
pub fn environment(
    base: impl IntoIterator<Item = (OsString, OsString)>,
    changes: impl IntoIterator<Item = (OsString, Option<OsString>)>,
) -> Vec<(OsString, OsString)> {
    let mut vars: Vec<(OsString, OsString)> = base.into_iter().collect();
    for (name, value) in changes {
        let key = name.to_string_lossy().to_uppercase();
        vars.retain(|(existing, _)| existing.to_string_lossy().to_uppercase() != key);
        if let Some(value) = value {
            vars.push((name, value));
        }
    }
    vars.sort_by_key(|(name, _)| name.to_string_lossy().to_uppercase());
    vars
}

/// `program` found the way a shell would: as it is when it names a folder, else in `path`'s
/// folders with the extensions of `pathext`.
pub fn find_program(program: &OsStr, path: Option<&OsStr>, pathext: Option<&OsStr>) -> PathBuf {
    let given = Path::new(program);
    if given.components().count() > 1 || given.is_absolute() {
        return given.to_path_buf();
    }
    let extensions: Vec<String> = pathext
        .map(|exts| {
            exts.to_string_lossy()
                .split(';')
                .filter(|ext| !ext.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .filter(|exts: &Vec<String>| !exts.is_empty())
        .unwrap_or_else(|| vec![".COM".into(), ".EXE".into(), ".BAT".into(), ".CMD".into()]);
    let has_extension = given.extension().is_some();
    for folder in path.map(std::env::split_paths).into_iter().flatten() {
        let candidate = folder.join(given);
        if has_extension && candidate.is_file() {
            return candidate;
        }
        for ext in &extensions {
            let mut name = candidate.clone().into_os_string();
            name.push(ext);
            let with = PathBuf::from(name);
            if with.is_file() {
                return with;
            }
        }
    }
    given.to_path_buf()
}

/// Runs `command` (its program, arguments, folder and environment changes) under `policy` and
/// returns its exit code.
#[cfg(windows)]
pub fn run(command: &std::process::Command, policy: &Policy, dir: &Path) -> i32 {
    let project = &policy.project;
    let temp = temp_dir(dir, project);
    let _ = std::fs::create_dir_all(&temp);
    let sid = capability_sid(project);
    let system_temp = [crate::paths::resolve(&std::env::temp_dir())];
    let wanted = plan(policy, &temp, &system_temp);
    let mut record = Record::load(dir, project);
    if record.sid != sid {
        record = Record {
            sid: sid.clone(),
            grants: Vec::new(),
        };
    }
    for path in stale(&record.grants, &wanted) {
        if let Err(error) = sys::revoke(&path, &sid) {
            eprintln!(
                "Pistachio's sandbox: {} could not be closed again: {error}",
                path.display()
            );
        }
    }
    let mut granted = Vec::new();
    for grant in wanted {
        let done = record.grants.contains(&grant);
        if done || sys::grant(&grant, &sid).is_ok() {
            granted.push(grant);
        }
        // A folder Windows keeps no permissions for (a FAT drive) is open to everyone anyway.
    }
    record.grants = granted;
    let _ = record.save(dir, project);

    let mut changes: Vec<(OsString, Option<OsString>)> = command
        .get_envs()
        .map(|(name, value)| (name.to_owned(), value.map(OsStr::to_owned)))
        .collect();
    for name in ["TEMP", "TMP", "TMPDIR"] {
        changes.push((name.into(), Some(temp.clone().into_os_string())));
    }
    let env = environment(std::env::vars_os(), changes);
    let lookup = |wanted: &str| {
        env.iter()
            .find(|(name, _)| name.to_string_lossy().eq_ignore_ascii_case(wanted))
            .map(|(_, value)| value.as_os_str())
    };
    let program = find_program(command.get_program(), lookup("PATH"), lookup("PATHEXT"));
    let args: Vec<OsString> = command.get_args().map(OsStr::to_owned).collect();
    let cwd = command
        .get_current_dir()
        .map_or_else(|| project.clone(), Path::to_path_buf);
    match sys::spawn_and_wait(&sid, &program, &args, &cwd, &env) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("{}: {error}", program.display());
            127
        }
    }
}

/// Whether restricted tokens work here: `cmd /c exit 7` in one, from the Windows folder.
#[cfg(windows)]
pub fn works() -> Result<(), String> {
    let windows =
        std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let cmd = windows.join("System32").join("cmd.exe");
    let env = environment(std::env::vars_os(), []);
    let sid = capability_sid(Path::new("pistachio-sandbox-check"));
    match sys::spawn_and_wait(&sid, &cmd, &["/c".into(), "exit 7".into()], &windows, &env) {
        Ok(7) => Ok(()),
        Ok(code) => Err(format!(
            "a test command in it ended with {code} instead of 7"
        )),
        Err(error) => Err(format!("a test command could not start in it: {error}")),
    }
}

#[cfg(windows)]
// Win32 calls: each is given buffers of the size it asked for, freed after; counts and sizes are
// small (a few SIDs, handles and bytes), so the casts to Windows' integer types don't truncate.
#[allow(
    unsafe_code,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap
)]
mod sys {
    use std::ffi::{OsStr, OsString, c_void};
    use std::io;
    use std::os::windows::ffi::OsStrExt as _;
    use std::path::Path;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_SUCCESS, GENERIC_ALL, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE,
        LocalFree, SetHandleInformation, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSidToSidW, DENY_ACCESS, EXPLICIT_ACCESS_W, GetNamedSecurityInfoW,
        REVOKE_ACCESS, SE_FILE_OBJECT, SET_ACCESS, SetEntriesInAclW, SetNamedSecurityInfoW,
        TRUSTEE_IS_SID, TRUSTEE_IS_UNKNOWN, TRUSTEE_W,
    };
    use windows_sys::Win32::Security::{
        ACL, ACL_REVISION, AddAccessAllowedAce, CreateRestrictedToken, DACL_SECURITY_INFORMATION,
        DISABLE_MAX_PRIVILEGE, GetLengthSid, GetTokenInformation, InitializeAcl, NO_INHERITANCE,
        PSECURITY_DESCRIPTOR, PSID, SID_AND_ATTRIBUTES, SUB_CONTAINERS_AND_OBJECTS_INHERIT,
        SetTokenInformation, TOKEN_ADJUST_DEFAULT, TOKEN_ASSIGN_PRIMARY, TOKEN_DEFAULT_DACL,
        TOKEN_DUPLICATE, TOKEN_GROUPS, TOKEN_QUERY, TOKEN_USER, TokenDefaultDacl, TokenGroups,
        TokenUser,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_ALL_ACCESS, FILE_DELETE_CHILD, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ,
        FILE_GENERIC_WRITE,
    };
    use windows_sys::Win32::System::Console::{
        GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    use windows_sys::Win32::System::Threading::{
        CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW,
        DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
        GetExitCodeProcess, INFINITE, InitializeProcThreadAttributeList,
        LPPROC_THREAD_ATTRIBUTE_LIST, OpenProcessToken, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
        PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW,
        TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
    };

    use super::{Access, Grant};

    /// A group's attribute that marks the logon session's SID.
    const SE_GROUP_LOGON_ID: u32 = 0xC000_0000;

    fn wide(text: &OsStr) -> Vec<u16> {
        text.encode_wide().chain(std::iter::once(0)).collect()
    }

    /// The last Windows error, saying which call it came from.
    fn failed(call: &str) -> io::Error {
        let error = io::Error::last_os_error();
        io::Error::new(error.kind(), format!("{call}: {error}"))
    }

    /// A handle closed when dropped.
    struct Owned(HANDLE);

    impl Drop for Owned {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                unsafe { CloseHandle(self.0) };
            }
        }
    }

    /// Memory Windows allocated with `LocalAlloc`, freed when dropped.
    struct Local(*mut c_void);

    impl Drop for Local {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { LocalFree(self.0) };
            }
        }
    }

    /// A SID from its text (`S-1-…`).
    fn sid(text: &str) -> io::Result<Local> {
        let mut sid: PSID = null_mut();
        let text = wide(OsStr::new(text));
        if unsafe { ConvertStringSidToSidW(text.as_ptr(), &raw mut sid) } == 0 {
            return Err(failed("ConvertStringSidToSidW"));
        }
        Ok(Local(sid))
    }

    fn check(error: u32) -> io::Result<()> {
        if error == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(error as i32))
        }
    }

    /// Changes what `trustee` has on `path` in one entry of its permissions.
    fn set(path: &Path, entry: &mut EXPLICIT_ACCESS_W) -> io::Result<()> {
        let name = wide(path.as_os_str());
        let mut dacl: *mut ACL = null_mut();
        let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
        check(unsafe {
            GetNamedSecurityInfoW(
                name.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                &raw mut dacl,
                null_mut(),
                &raw mut descriptor,
            )
        })?;
        let _descriptor = Local(descriptor);
        let mut updated: *mut ACL = null_mut();
        check(unsafe { SetEntriesInAclW(1, entry, dacl, &raw mut updated) })?;
        let _updated = Local(updated.cast());
        // Windows passes inheritable entries on to everything already in a folder.
        check(unsafe {
            SetNamedSecurityInfoW(
                name.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                updated,
                null(),
            )
        })
    }

    fn entry(sid: PSID, permissions: u32, mode: i32, folder: bool) -> EXPLICIT_ACCESS_W {
        EXPLICIT_ACCESS_W {
            grfAccessPermissions: permissions,
            grfAccessMode: mode,
            grfInheritance: if folder {
                SUB_CONTAINERS_AND_OBJECTS_INHERIT
            } else {
                NO_INHERITANCE
            },
            Trustee: TRUSTEE_W {
                pMultipleTrustee: null_mut(),
                MultipleTrusteeOperation: 0,
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_UNKNOWN,
                ptstrName: sid.cast(),
            },
        }
    }

    /// Gives the project's SID what `grant` says on its path.
    pub fn grant(grant: &Grant, sid_text: &str) -> io::Result<()> {
        let sid = sid(sid_text)?;
        let folder = grant.path.is_dir();
        let (permissions, mode) = match grant.access {
            Access::Read => (FILE_GENERIC_READ | FILE_GENERIC_EXECUTE, SET_ACCESS),
            Access::Write => (
                FILE_GENERIC_READ
                    | FILE_GENERIC_WRITE
                    | FILE_GENERIC_EXECUTE
                    | DELETE
                    | if folder { FILE_DELETE_CHILD } else { 0 },
                SET_ACCESS,
            ),
            Access::Deny => (FILE_ALL_ACCESS, DENY_ACCESS),
        };
        set(&grant.path, &mut entry(sid.0, permissions, mode, folder))
    }

    /// Takes back everything the project's SID has on `path`.
    pub fn revoke(path: &Path, sid_text: &str) -> io::Result<()> {
        if !path.exists() {
            return Ok(());
        }
        let sid = sid(sid_text)?;
        set(path, &mut entry(sid.0, 0, REVOKE_ACCESS, path.is_dir()))
    }

    /// A token's information of one class, in a buffer of the size it needs.
    fn token_info(token: HANDLE, class: i32) -> io::Result<Vec<u64>> {
        let mut size = 0u32;
        unsafe { GetTokenInformation(token, class, null_mut(), 0, &raw mut size) };
        let mut buffer = vec![0u64; (size as usize).div_ceil(8).max(1)];
        if unsafe {
            GetTokenInformation(
                token,
                class,
                buffer.as_mut_ptr().cast(),
                size,
                &raw mut size,
            )
        } == 0
        {
            return Err(failed("GetTokenInformation"));
        }
        Ok(buffer)
    }

    /// The user's token restricted to the project's SID, Everyone, Users, RESTRICTED and the
    /// logon session, with privileges and administrator rights dropped, and a default
    /// permission for what the command creates that the restricted check lets it open again.
    fn restricted_token(project_sid: PSID) -> io::Result<Owned> {
        let mut own: HANDLE = null_mut();
        if unsafe {
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT,
                &raw mut own,
            )
        } == 0
        {
            return Err(failed("OpenProcessToken"));
        }
        let own = Owned(own);
        let user_info = token_info(own.0, TokenUser)?;
        let user: PSID = unsafe { (*user_info.as_ptr().cast::<TOKEN_USER>()).User.Sid };
        let groups_info = token_info(own.0, TokenGroups)?;
        let logon: Option<PSID> = unsafe {
            let groups = &*groups_info.as_ptr().cast::<TOKEN_GROUPS>();
            std::slice::from_raw_parts(groups.Groups.as_ptr(), groups.GroupCount as usize)
                .iter()
                .find(|group| group.Attributes & SE_GROUP_LOGON_ID == SE_GROUP_LOGON_ID)
                .map(|group| group.Sid)
        };
        let everyone = sid("S-1-1-0")?;
        let users = sid("S-1-5-32-545")?;
        let restricted = sid("S-1-5-12")?;
        let system = sid("S-1-5-18")?;
        let administrators = sid("S-1-5-32-544")?;
        let mut restricting = vec![project_sid, everyone.0, users.0, restricted.0];
        restricting.extend(logon);
        let restricting: Vec<SID_AND_ATTRIBUTES> = restricting
            .into_iter()
            .map(|sid| SID_AND_ATTRIBUTES {
                Sid: sid,
                Attributes: 0,
            })
            .collect();
        let disabled = [SID_AND_ATTRIBUTES {
            Sid: administrators.0,
            Attributes: 0,
        }];
        let mut token: HANDLE = null_mut();
        if unsafe {
            CreateRestrictedToken(
                own.0,
                DISABLE_MAX_PRIVILEGE,
                disabled.len() as u32,
                disabled.as_ptr(),
                0,
                null(),
                restricting.len() as u32,
                restricting.as_ptr(),
                &raw mut token,
            )
        } == 0
        {
            return Err(failed("CreateRestrictedToken"));
        }
        let token = Owned(token);

        // What the command creates (pipes, its own processes' objects) is open to the user, the
        // project's SID, the logon session and the system, so both checks pass for it.
        let mut owners = vec![user, project_sid, system.0];
        owners.extend(logon);
        let size = 8 + owners
            .iter()
            .map(|sid| 8 + unsafe { GetLengthSid(*sid) })
            .sum::<u32>();
        let mut acl = vec![0u64; (size as usize).div_ceil(8)];
        let acl_ptr: *mut ACL = acl.as_mut_ptr().cast();
        if unsafe { InitializeAcl(acl_ptr, size, ACL_REVISION) } == 0 {
            return Err(failed("InitializeAcl"));
        }
        for owner in owners {
            if unsafe { AddAccessAllowedAce(acl_ptr, ACL_REVISION, GENERIC_ALL, owner) } == 0 {
                return Err(failed("AddAccessAllowedAce"));
            }
        }
        let default = TOKEN_DEFAULT_DACL {
            DefaultDacl: acl_ptr,
        };
        if unsafe {
            SetTokenInformation(
                token.0,
                TokenDefaultDacl,
                (&raw const default).cast(),
                size_of::<TOKEN_DEFAULT_DACL>() as u32,
            )
        } == 0
        {
            return Err(failed("SetTokenInformation"));
        }
        Ok(token)
    }

    /// The environment block: `NAME=value\0…\0\0` in UTF-16.
    fn environment_block(env: &[(OsString, OsString)]) -> Vec<u16> {
        let mut block = Vec::new();
        for (name, value) in env {
            block.extend(name.encode_wide());
            block.push(u16::from(b'='));
            block.extend(value.encode_wide());
            block.push(0);
        }
        if block.is_empty() {
            block.push(0);
        }
        block.push(0);
        block
    }

    /// Starts `program` with the restricted token, in a job that ends it and everything it
    /// starts when this process ends, with this process's standard input and output, and waits
    /// for it.
    pub fn spawn_and_wait(
        sid_text: &str,
        program: &Path,
        args: &[OsString],
        cwd: &Path,
        env: &[(OsString, OsString)],
    ) -> io::Result<i32> {
        let project_sid = sid(sid_text)?;
        let token = restricted_token(project_sid.0)?;

        let job = Owned(unsafe { CreateJobObjectW(null(), null()) });
        if job.0.is_null() {
            return Err(failed("CreateJobObjectW"));
        }
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        } == 0
        {
            return Err(failed("SetInformationJobObject"));
        }

        // Only the standard handles are passed on.
        let std_handles: Vec<HANDLE> = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE]
            .into_iter()
            .map(|which| unsafe { GetStdHandle(which) })
            .collect();
        let mut inherit: Vec<HANDLE> = Vec::new();
        for &handle in &std_handles {
            if handle.is_null() || handle == INVALID_HANDLE_VALUE || inherit.contains(&handle) {
                continue;
            }
            if unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) }
                != 0
            {
                inherit.push(handle);
            }
        }

        let mut size = 0usize;
        unsafe { InitializeProcThreadAttributeList(null_mut(), 1, 0, &raw mut size) };
        let mut attributes = vec![0u64; size.div_ceil(8)];
        let list: LPPROC_THREAD_ATTRIBUTE_LIST = attributes.as_mut_ptr().cast();
        if unsafe { InitializeProcThreadAttributeList(list, 1, 0, &raw mut size) } == 0 {
            return Err(failed("InitializeProcThreadAttributeList"));
        }
        struct List(LPPROC_THREAD_ATTRIBUTE_LIST);
        impl Drop for List {
            fn drop(&mut self) {
                unsafe { DeleteProcThreadAttributeList(self.0) };
            }
        }
        let _list = List(list);
        if !inherit.is_empty()
            && unsafe {
                UpdateProcThreadAttribute(
                    list,
                    0,
                    PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                    inherit.as_ptr().cast(),
                    inherit.len() * size_of::<HANDLE>(),
                    null_mut(),
                    null(),
                )
            } == 0
        {
            return Err(failed("UpdateProcThreadAttribute"));
        }

        let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        startup.StartupInfo.hStdInput = std_handles[0];
        startup.StartupInfo.hStdOutput = std_handles[1];
        startup.StartupInfo.hStdError = std_handles[2];
        startup.lpAttributeList = list;

        let mut line = wide(OsStr::new(&super::command_line(program.as_os_str(), args)));
        let application = wide(program.as_os_str());
        let directory = wide(cwd.as_os_str());
        let block = environment_block(env);
        let mut process: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        let mut start = |extended: bool| {
            let flags = CREATE_UNICODE_ENVIRONMENT | CREATE_SUSPENDED | CREATE_NO_WINDOW;
            startup.StartupInfo.cb = if extended {
                size_of::<STARTUPINFOEXW>()
            } else {
                size_of::<STARTUPINFOW>()
            } as u32;
            unsafe {
                CreateProcessAsUserW(
                    token.0,
                    application.as_ptr(),
                    line.as_mut_ptr(),
                    null(),
                    null(),
                    i32::from(!inherit.is_empty()),
                    if extended {
                        flags | EXTENDED_STARTUPINFO_PRESENT
                    } else {
                        flags
                    },
                    block.as_ptr().cast(),
                    directory.as_ptr(),
                    &raw const startup.StartupInfo,
                    &raw mut process,
                )
            }
        };
        if start(true) == 0 {
            let error = failed("CreateProcessAsUserW");
            // Some standard handles (a console's, say) can't be in a list of handles to pass
            // on: then it inherits what this process lets inherit, which is little, as this
            // helper starts with only its standard handles.
            if error.raw_os_error() != Some(87) || inherit.is_empty() {
                return Err(error);
            }
            eprintln!("pistachio sandbox: {error}; starting it without a handle list");
            if start(false) == 0 {
                return Err(failed("CreateProcessAsUserW (without a handle list)"));
            }
        }
        let child = Owned(process.hProcess);
        let thread = Owned(process.hThread);
        if unsafe { AssignProcessToJobObject(job.0, child.0) } == 0 {
            let error = failed("AssignProcessToJobObject");
            unsafe { TerminateProcess(child.0, 1) };
            return Err(error);
        }
        unsafe { ResumeThread(thread.0) };
        drop(thread);
        if unsafe { WaitForSingleObject(child.0, INFINITE) } != WAIT_OBJECT_0 {
            return Err(failed("WaitForSingleObject"));
        }
        let mut code = 0u32;
        if unsafe { GetExitCodeProcess(child.0, &raw mut code) } == 0 {
            return Err(failed("GetExitCodeProcess"));
        }
        Ok(code as i32)
    }

    /// Which SIDs Windows takes among a restricted token's, one at a time (printed with
    /// `--nocapture`; it fails only if the project's own kind is refused).
    #[cfg(test)]
    #[test]
    fn which_sids_a_restricted_token_takes() {
        let mut own: HANDLE = null_mut();
        assert_ne!(
            unsafe {
                OpenProcessToken(
                    GetCurrentProcess(),
                    TOKEN_DUPLICATE | TOKEN_QUERY,
                    &raw mut own,
                )
            },
            0
        );
        let own = Owned(own);
        let try_one = |text: &str| -> Result<(), io::Error> {
            let one = sid(text)?;
            let restricting = [SID_AND_ATTRIBUTES {
                Sid: one.0,
                Attributes: 0,
            }];
            let mut token: HANDLE = null_mut();
            if unsafe {
                CreateRestrictedToken(
                    own.0,
                    DISABLE_MAX_PRIVILEGE,
                    0,
                    null(),
                    0,
                    null(),
                    1,
                    restricting.as_ptr(),
                    &raw mut token,
                )
            } == 0
            {
                return Err(failed("CreateRestrictedToken"));
            }
            drop(Owned(token));
            Ok(())
        };
        let project = super::capability_sid(Path::new(r"C:\project"));
        for text in [
            project.as_str(),
            "S-1-15-3-1024-1-2-3-4-5-6-7-8",
            "S-1-1-0",
            "S-1-5-32-545",
            "S-1-5-12",
        ] {
            eprintln!("restricting SID {text}: {:?}", try_one(text));
        }
        try_one(&project).expect("the project's SID is taken");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Network;

    fn policy(project: &Path) -> Policy {
        Policy {
            project: project.to_path_buf(),
            private: Vec::new(),
            readable: Vec::new(),
            writable: vec![project.to_path_buf()],
            hidden: Vec::new(),
            network: Network::On,
            proxy: None,
        }
    }

    #[test]
    fn each_project_has_its_own_sid() {
        let a = capability_sid(Path::new(r"C:\Users\ana\one"));
        assert!(a.starts_with("S-1-5-21-"));
        assert_eq!(a.split('-').count(), 8);
        assert_eq!(a, capability_sid(Path::new(r"C:\USERS\ana\ONE")));
        assert_ne!(a, capability_sid(Path::new(r"C:\Users\ana\two")));
    }

    #[test]
    fn the_plan_opens_what_exists_and_denies_hidden_paths_inside_it() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path();
        let (project, temp, system_temp, home) = (
            root.join("project"),
            root.join("own-temp"),
            root.join("system-temp"),
            root.join("home"),
        );
        for folder in [&project, &temp, &system_temp, &home.join(".ssh")] {
            std::fs::create_dir_all(folder).expect("mkdir");
        }
        let mut policy = policy(&project);
        policy.writable.push(system_temp.clone());
        policy.writable.push(root.join("not-there"));
        policy.readable.push(home.clone());
        policy.hidden.push(home.join(".ssh"));
        policy.hidden.push(root.join("elsewhere/.aws"));
        let grants = plan(&policy, &temp, std::slice::from_ref(&system_temp));
        assert_eq!(
            grants,
            vec![
                Grant {
                    path: temp,
                    access: Access::Write
                },
                Grant {
                    path: project,
                    access: Access::Write
                },
                Grant {
                    path: home.clone(),
                    access: Access::Read
                },
                Grant {
                    path: home.join(".ssh"),
                    access: Access::Deny
                },
            ]
        );
    }

    #[test]
    fn what_is_no_longer_wanted_is_taken_back() {
        let grant = |path: &str| Grant {
            path: PathBuf::from(path),
            access: Access::Read,
        };
        assert_eq!(
            stale(
                &[grant(r"C:\a"), grant(r"C:\b")],
                &[grant(r"c:\A"), grant(r"C:\c")]
            ),
            vec![PathBuf::from(r"C:\b")]
        );
    }

    #[test]
    fn arguments_are_quoted_the_way_programs_split_them() {
        let line = command_line(
            OsStr::new(r"C:\Program Files\Git\bin\bash.exe"),
            &[
                "-c".into(),
                r#"echo "hi" && ls C:\dir\"#.into(),
                String::new().into(),
                r"plain\path".into(),
            ],
        );
        assert_eq!(
            line,
            r#""C:\Program Files\Git\bin\bash.exe" -c "echo \"hi\" && ls C:\dir\\" "" plain\path"#
        );
    }

    #[test]
    fn the_environment_changes_without_case_and_is_sorted() {
        let env = environment(
            [
                ("Path".into(), "a".into()),
                ("TEMP".into(), "old".into()),
                ("SECRET".into(), "x".into()),
            ],
            [
                ("PATH".into(), Some("b".into())),
                ("secret".into(), None),
                ("temp".into(), Some("new".into())),
            ],
        );
        assert_eq!(
            env,
            vec![
                (OsString::from("PATH"), OsString::from("b")),
                (OsString::from("temp"), OsString::from("new")),
            ]
        );
    }

    #[test]
    fn programs_are_found_on_the_path_with_their_extension() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::write(dir.path().join("tool.EXE"), "").expect("write");
        let found = find_program(
            OsStr::new("tool"),
            Some(dir.path().as_os_str()),
            Some(OsStr::new(".COM;.EXE")),
        );
        assert_eq!(found, dir.path().join("tool.EXE"));
        assert_eq!(
            find_program(OsStr::new("missing"), Some(dir.path().as_os_str()), None),
            PathBuf::from("missing")
        );
    }
}

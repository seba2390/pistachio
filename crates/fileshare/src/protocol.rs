//! What the app and the server say to each other. Each request gets a stream of its own on the
//! connection: the request as a frame (its length as four bytes, big-endian, then JSON); for
//! [`Request::Put`] the file's bytes after it. The answer is a frame too, and for
//! [`Request::Get`] the file's bytes after it.

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};

/// The largest frame (a request or an answer, not the file bytes after it).
pub const MAX_FRAME: u32 = 4 << 20;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    /// Who the server is, and the projects the one asking is in.
    Hello,
    /// A new project (the device's owners only); its maker is its owner.
    CreateProject {
        name: String,
        owner_name: String,
    },
    /// Deletes a project (its owner only). Its folder goes to the server's trash.
    DeleteProject {
        project: String,
    },
    /// What is directly in folder `path` (`""`: the project's top folder).
    List {
        project: String,
        path: String,
    },
    /// Makes folder `path`, and the folders it is in.
    MakeFolder {
        project: String,
        path: String,
    },
    /// Writes file `path` with the `size` bytes after the request (making its folders).
    Put {
        project: String,
        path: String,
        size: u64,
    },
    /// Reads file `path`: [`Response::File`], then its bytes.
    Get {
        project: String,
        path: String,
    },
    /// Moves file or folder `path` to the server's trash (kept 30 days).
    Trash {
        project: String,
        path: String,
    },
    /// The members, and (for the owner) the invitations not used yet.
    Members {
        project: String,
    },
    /// A new invitation (the owner only): its secret is said once.
    Invite {
        project: String,
        /// Who it is for, to show among the members while it waits.
        name: String,
        access: Access,
    },
    CancelInvite {
        project: String,
        invite: String,
    },
    /// What an invitation is to, without using it.
    Peek {
        secret: String,
    },
    /// Uses an invitation: the one asking becomes a member, as `name`.
    Redeem {
        secret: String,
        name: String,
    },
    /// Changes a member's access (the owner only).
    SetAccess {
        project: String,
        member: String,
        access: Access,
    },
    /// Takes a member out (the owner only).
    Remove {
        project: String,
        member: String,
    },
    /// Leaves a project.
    Leave {
        project: String,
    },
}

impl Request {
    /// The project it is about, if one.
    pub fn project(&self) -> Option<&str> {
        match self {
            Self::DeleteProject { project }
            | Self::List { project, .. }
            | Self::MakeFolder { project, .. }
            | Self::Put { project, .. }
            | Self::Get { project, .. }
            | Self::Trash { project, .. }
            | Self::Members { project }
            | Self::Invite { project, .. }
            | Self::CancelInvite { project, .. }
            | Self::SetAccess { project, .. }
            | Self::Remove { project, .. }
            | Self::Leave { project } => Some(project),
            Self::Hello | Self::CreateProject { .. } | Self::Peek { .. } | Self::Redeem { .. } => {
                None
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case")]
pub enum Response {
    Hello {
        version: String,
        /// Whether the one asking may make projects here.
        device_owner: bool,
        projects: Vec<ProjectInfo>,
    },
    Project(ProjectInfo),
    Entries {
        entries: Vec<Entry>,
    },
    Entry(Entry),
    /// A file's size; its bytes follow.
    File {
        size: u64,
    },
    Members {
        members: Vec<Member>,
        invites: Vec<Invitation>,
    },
    /// A new invitation, with its secret (said only now).
    Invited {
        invite: Invitation,
        secret: String,
    },
    /// What an invitation is to.
    Invitation {
        project: String,
        project_name: String,
        owner_name: String,
        access: Access,
    },
    Done,
    Error(ServerError),
}

/// A project, as one of its members sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectInfo {
    pub id: String,
    pub name: String,
    /// The access of the one asking.
    pub access: Access,
    /// Whether the one asking owns it.
    pub owner: bool,
}

/// A file or folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    pub folder: bool,
    /// Files only: their MD5, as lowercase hex.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub md5: Option<String>,
    #[serde(default)]
    pub size: u64,
}

/// What a member may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    /// Get the files and see who is in it.
    Read,
    /// Also add, change and remove files.
    #[default]
    Write,
}

/// Someone in a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    /// Their Pistachio's key (hex): who they are to the server.
    pub key: String,
    pub name: String,
    pub access: Access,
    #[serde(default)]
    pub owner: bool,
    /// When they joined, in seconds since 1970.
    #[serde(default)]
    pub joined: u64,
}

/// An invitation not used yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invitation {
    pub id: String,
    /// Who it is for.
    pub name: String,
    pub access: Access,
    /// When it stops working, in seconds since 1970.
    pub expires: u64,
}

/// Why the server refused or failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerError {
    pub code: ErrorCode,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// Not in the project, or not allowed to do this in it.
    Forbidden,
    NotFound,
    /// A path, name or request that can't be used.
    Invalid,
    TooLarge,
    /// An invitation that was used, cancelled or is too old.
    Expired,
    /// Something went wrong on the server.
    Internal,
    /// A code from a newer server.
    #[serde(other)]
    Unknown,
}

impl ServerError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Forbidden, message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::NotFound, message)
    }

    pub fn internal(error: impl std::fmt::Display) -> Self {
        Self::new(ErrorCode::Internal, error.to_string())
    }
}

impl std::fmt::Display for ServerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ServerError {}

impl From<std::io::Error> for ServerError {
    fn from(error: std::io::Error) -> Self {
        match error.kind() {
            std::io::ErrorKind::NotFound => Self::not_found("it isn't there"),
            std::io::ErrorKind::PermissionDenied => Self::forbidden(error.to_string()),
            _ => Self::internal(error),
        }
    }
}

/// Writes `value` as a frame.
pub async fn write_frame<W: AsyncWrite + Unpin, T: Serialize>(
    out: &mut W,
    value: &T,
) -> anyhow::Result<()> {
    let bytes = serde_json::to_vec(value)?;
    let len = u32::try_from(bytes.len())
        .ok()
        .filter(|len| *len <= MAX_FRAME)
        .ok_or_else(|| anyhow::anyhow!("the message is too large"))?;
    out.write_all(&len.to_be_bytes()).await?;
    out.write_all(&bytes).await?;
    Ok(())
}

/// Reads a frame as a `T`.
pub async fn read_frame<R: AsyncRead + Unpin, T: for<'de> Deserialize<'de>>(
    input: &mut R,
) -> anyhow::Result<T> {
    let mut len = [0u8; 4];
    input.read_exact(&mut len).await?;
    let len = u32::from_be_bytes(len);
    anyhow::ensure!(len <= MAX_FRAME, "the message is too large");
    let mut bytes = vec![0u8; len as usize];
    input.read_exact(&mut bytes).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_read_as_written() {
        let put = Request::Put {
            project: "p".into(),
            path: "a/b.txt".into(),
            size: 3,
        };
        let json = serde_json::to_string(&put).unwrap();
        assert_eq!(
            json,
            r#"{"op":"put","project":"p","path":"a/b.txt","size":3}"#
        );
        assert_eq!(serde_json::from_str::<Request>(&json).unwrap(), put);
        let error: ServerError =
            serde_json::from_str(r#"{"code":"from_the_future","message":"x"}"#).unwrap();
        assert_eq!(error.code, ErrorCode::Unknown);
    }

    #[tokio::test]
    async fn frames_go_through_and_big_ones_are_refused() {
        let (mut a, mut b) = tokio::io::duplex(1 << 16);
        write_frame(&mut a, &Request::Hello).await.unwrap();
        let read: Request = read_frame(&mut b).await.unwrap();
        assert_eq!(read, Request::Hello);
        a.write_all(&(MAX_FRAME + 1).to_be_bytes()).await.unwrap();
        assert!(read_frame::<_, Request>(&mut b).await.is_err());
    }
}

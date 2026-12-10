//! The Google Drive v3 calls a shared project makes: folders, listing, uploading and
//! downloading files, and sharing.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::sync::Arc;

use anyhow::Context as _;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::oauth::{bearer, random_string};
use crate::{TokenSource, http};

pub const API: &str = "https://www.googleapis.com/drive/v3";
pub const UPLOAD_API: &str = "https://www.googleapis.com/upload/drive/v3";
pub const FOLDER_MIME: &str = "application/vnd.google-apps.folder";

/// The fields read for every file.
const FILE_FIELDS: &str =
    "id,name,mimeType,modifiedTime,md5Checksum,size,parents,appProperties,trashed";

/// A file or folder in Drive.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct File {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub mime_type: String,
    /// RFC 3339, as Drive gives it.
    #[serde(default)]
    pub modified_time: String,
    /// Only for files with content (not folders or Google Docs).
    #[serde(default)]
    pub md5_checksum: Option<String>,
    /// Bytes, as a string (Drive's way); see [`File::size`].
    #[serde(default)]
    pub size: Option<String>,
    #[serde(default)]
    pub parents: Vec<String>,
    /// Pistachio's own marks on the file.
    #[serde(default)]
    pub app_properties: BTreeMap<String, String>,
    #[serde(default)]
    pub trashed: bool,
}

impl File {
    pub fn is_folder(&self) -> bool {
        self.mime_type == FOLDER_MIME
    }

    pub fn size(&self) -> Option<u64> {
        self.size.as_deref()?.parse().ok()
    }
}

/// Who a file is shared with, and how.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Permission {
    pub id: String,
    /// `user`, `group`, `domain` or `anyone`.
    #[serde(default, rename = "type")]
    pub kind: String,
    /// `owner`, `writer`, `commenter` or `reader`.
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub email_address: Option<String>,
    #[serde(default)]
    pub display_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileList {
    #[serde(default)]
    files: Vec<File>,
    #[serde(default)]
    next_page_token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PermissionList {
    #[serde(default)]
    permissions: Vec<Permission>,
    #[serde(default)]
    next_page_token: Option<String>,
}

/// Drive, as the account `tokens` hands out tokens for.
#[derive(Clone)]
pub struct Drive {
    tokens: Arc<dyn TokenSource>,
    agent: ureq::Agent,
    api: String,
    upload_api: String,
}

impl std::fmt::Debug for Drive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Drive")
            .field("api", &self.api)
            .finish_non_exhaustive()
    }
}

impl Drive {
    pub fn new(tokens: Arc<dyn TokenSource>) -> Self {
        Self::at(tokens, API, UPLOAD_API)
    }

    /// Drive at other addresses (a stand-in server in tests).
    pub fn at(tokens: Arc<dyn TokenSource>, api: &str, upload_api: &str) -> Self {
        Self {
            tokens,
            agent: http::agent(),
            api: api.trim_end_matches('/').to_owned(),
            upload_api: upload_api.trim_end_matches('/').to_owned(),
        }
    }

    fn auth(&self) -> anyhow::Result<String> {
        Ok(bearer(&self.tokens.access_token()?))
    }

    /// One file's details.
    pub fn get(&self, id: &str) -> anyhow::Result<File> {
        let response = self
            .agent
            .get(format!("{}/files/{}", self.api, segment(id)))
            .header("Authorization", self.auth()?)
            .query("fields", FILE_FIELDS)
            .query("supportsAllDrives", "true")
            .call();
        http::json(response).with_context(|| format!("reading Drive file {id}"))
    }

    /// Makes a folder in `parent` (the user's My Drive when `None`).
    pub fn create_folder(
        &self,
        name: &str,
        parent: Option<&str>,
        properties: &[(&str, &str)],
    ) -> anyhow::Result<File> {
        let metadata = metadata(name, FOLDER_MIME, parent, properties);
        let response = self
            .agent
            .post(format!("{}/files", self.api))
            .header("Authorization", self.auth()?)
            .header("Content-Type", "application/json; charset=UTF-8")
            .query("fields", FILE_FIELDS)
            .query("supportsAllDrives", "true")
            .send(metadata.to_string());
        http::json(response).with_context(|| format!("making the Drive folder {name}"))
    }

    /// Everything directly in `folder` that isn't in the trash.
    pub fn list_children(&self, folder: &str) -> anyhow::Result<Vec<File>> {
        self.search(&format!(
            "'{}' in parents and trashed = false",
            quote(folder)
        ))
    }

    /// The files a Drive search `query` finds (see [`quote`] for putting text in one).
    pub fn search(&self, query: &str) -> anyhow::Result<Vec<File>> {
        let fields = format!("nextPageToken,files({FILE_FIELDS})");
        let mut files = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let mut request = self
                .agent
                .get(format!("{}/files", self.api))
                .header("Authorization", self.auth()?)
                .query("q", query)
                .query("fields", &fields)
                .query("pageSize", "1000")
                .query("supportsAllDrives", "true")
                .query("includeItemsFromAllDrives", "true");
            if let Some(token) = &page {
                request = request.query("pageToken", token);
            }
            let list: FileList = http::json(request.call()).context("listing a Drive folder")?;
            files.extend(list.files);
            match list.next_page_token {
                Some(token) if !token.is_empty() => page = Some(token),
                _ => return Ok(files),
            }
        }
    }

    /// Uploads a new file `name` into `parent`.
    pub fn upload(
        &self,
        name: &str,
        parent: &str,
        mime: &str,
        bytes: &[u8],
        properties: &[(&str, &str)],
    ) -> anyhow::Result<File> {
        let boundary = format!("pistachio-{}", random_string(18));
        let metadata = metadata(name, mime, Some(parent), properties);
        let body = multipart(&boundary, &metadata, mime, bytes);
        let response = self
            .agent
            .post(format!("{}/files", self.upload_api))
            .header("Authorization", self.auth()?)
            .header(
                "Content-Type",
                format!("multipart/related; boundary={boundary}"),
            )
            .query("uploadType", "multipart")
            .query("fields", FILE_FIELDS)
            .query("supportsAllDrives", "true")
            .send(body);
        http::json(response).with_context(|| format!("uploading {name} to Drive"))
    }

    /// Replaces the content of the file `id`.
    pub fn update(&self, id: &str, mime: &str, bytes: &[u8]) -> anyhow::Result<File> {
        let response = self
            .agent
            .patch(format!("{}/files/{}", self.upload_api, segment(id)))
            .header("Authorization", self.auth()?)
            .header("Content-Type", mime)
            .query("uploadType", "media")
            .query("fields", FILE_FIELDS)
            .query("supportsAllDrives", "true")
            .send(bytes);
        http::json(response).with_context(|| format!("updating Drive file {id}"))
    }

    /// Uploads the file at `path` as a new file `name` into `parent`, streamed, whatever its
    /// size (Drive's resumable upload, in one go).
    pub fn upload_file(
        &self,
        name: &str,
        parent: &str,
        mime: &str,
        path: &Path,
    ) -> anyhow::Result<File> {
        let metadata = metadata(name, mime, Some(parent), &[]);
        let response = self
            .agent
            .post(format!("{}/files", self.upload_api))
            .header("Authorization", self.auth()?)
            .header("Content-Type", "application/json; charset=UTF-8")
            .header("X-Upload-Content-Type", mime)
            .query("uploadType", "resumable")
            .query("supportsAllDrives", "true")
            .send(metadata.to_string());
        let session = upload_session(response).with_context(|| format!("uploading {name}"))?;
        self.send_file(&session, path)
            .with_context(|| format!("uploading {name}"))
    }

    /// Uploads the file at `path` over the file `id`, streamed.
    pub fn update_file(&self, id: &str, mime: &str, path: &Path) -> anyhow::Result<File> {
        let response = self
            .agent
            .patch(format!("{}/files/{}", self.upload_api, segment(id)))
            .header("Authorization", self.auth()?)
            .header("Content-Type", "application/json; charset=UTF-8")
            .header("X-Upload-Content-Type", mime)
            .query("uploadType", "resumable")
            .query("supportsAllDrives", "true")
            .send("{}");
        let session = upload_session(response).with_context(|| format!("updating {id}"))?;
        self.send_file(&session, path)
            .with_context(|| format!("updating Drive file {id}"))
    }

    /// Sends the file at `path` to an upload session (ureq sets its length).
    fn send_file(&self, session: &str, path: &Path) -> anyhow::Result<File> {
        let file = std::fs::File::open(path)?;
        let separator = if session.contains('?') { '&' } else { '?' };
        let response = self
            .agent
            .put(format!("{session}{separator}fields={FILE_FIELDS}"))
            .send(file);
        http::json(response)
    }

    /// Renames the file `id`.
    pub fn rename(&self, id: &str, name: &str) -> anyhow::Result<File> {
        self.patch_metadata(id, &json!({ "name": name }), &[])
    }

    /// Moves the file `id` to the trash (Drive keeps it there for 30 days).
    pub fn trash(&self, id: &str) -> anyhow::Result<File> {
        self.patch_metadata(id, &json!({ "trashed": true }), &[])
    }

    fn patch_metadata(
        &self,
        id: &str,
        metadata: &serde_json::Value,
        query: &[(&str, &str)],
    ) -> anyhow::Result<File> {
        let response = self
            .agent
            .patch(format!("{}/files/{}", self.api, segment(id)))
            .header("Authorization", self.auth()?)
            .header("Content-Type", "application/json; charset=UTF-8")
            .query("fields", FILE_FIELDS)
            .query("supportsAllDrives", "true")
            .query_pairs(query.iter().copied())
            .send(metadata.to_string());
        http::json(response).with_context(|| format!("changing Drive file {id}"))
    }

    /// Downloads the file `id` to `dest` (through a temporary file beside it, so `dest` is
    /// never half-written).
    pub fn download_to(&self, id: &str, dest: &Path) -> anyhow::Result<()> {
        let mut response = self
            .agent
            .get(format!("{}/files/{}", self.api, segment(id)))
            .header("Authorization", self.auth()?)
            .query("alt", "media")
            .query("supportsAllDrives", "true")
            .call()?;
        let status = response.status().as_u16();
        if !response.status().is_success() {
            let body = response.body_mut().read_to_string().unwrap_or_default();
            return Err(http::ApiError::parse(status, &body).into());
        }
        let dir = dest.parent().context("a download needs a folder")?;
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join(format!(".pistachio-download-{}", random_string(9)));
        let result = (|| -> io::Result<()> {
            let mut file = std::fs::File::create(&tmp)?;
            io::copy(&mut response.into_body().into_reader(), &mut file)?;
            file.sync_all()?;
            std::fs::rename(&tmp, dest)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result.with_context(|| format!("downloading Drive file {id} to {}", dest.display()))
    }

    /// Shares the file `id` with `email` as `role` (`writer` for a member). With `message`,
    /// Google emails them its sharing email with `message` in it; without, no email (see
    /// [`needs_email`]).
    pub fn share(
        &self,
        id: &str,
        email: &str,
        role: &str,
        message: Option<&str>,
    ) -> anyhow::Result<Permission> {
        let mut request = self
            .agent
            .post(format!("{}/files/{}/permissions", self.api, segment(id)))
            .header("Authorization", self.auth()?)
            .header("Content-Type", "application/json; charset=UTF-8")
            .query(
                "sendNotificationEmail",
                if message.is_some() { "true" } else { "false" },
            )
            .query("fields", "id,type,role,emailAddress,displayName")
            .query("supportsAllDrives", "true");
        if let Some(message) = message {
            request = request.query("emailMessage", message);
        }
        let body = json!({ "type": "user", "role": role, "emailAddress": email });
        http::json(request.send(body.to_string())).with_context(|| format!("sharing with {email}"))
    }

    /// Who the file `id` is shared with.
    pub fn permissions(&self, id: &str) -> anyhow::Result<Vec<Permission>> {
        let mut permissions = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let mut request = self
                .agent
                .get(format!("{}/files/{}/permissions", self.api, segment(id)))
                .header("Authorization", self.auth()?)
                .query(
                    "fields",
                    "nextPageToken,permissions(id,type,role,emailAddress,displayName)",
                )
                .query("supportsAllDrives", "true");
            if let Some(token) = &page {
                request = request.query("pageToken", token);
            }
            let list: PermissionList =
                http::json(request.call()).context("reading who a Drive file is shared with")?;
            permissions.extend(list.permissions);
            match list.next_page_token {
                Some(token) if !token.is_empty() => page = Some(token),
                _ => return Ok(permissions),
            }
        }
    }

    /// Changes the role `permission` gives on the file `id` (`reader`, `writer`).
    pub fn set_role(&self, id: &str, permission: &str, role: &str) -> anyhow::Result<()> {
        let response = self
            .agent
            .patch(format!(
                "{}/files/{}/permissions/{}",
                self.api,
                segment(id),
                segment(permission)
            ))
            .header("Authorization", self.auth()?)
            .header("Content-Type", "application/json; charset=UTF-8")
            .query("supportsAllDrives", "true")
            .send(json!({ "role": role }).to_string());
        http::text(response)
            .map(drop)
            .context("changing a member's access to a Drive file")
    }

    /// Stops sharing the file `id` through `permission` (removes a member).
    pub fn unshare(&self, id: &str, permission: &str) -> anyhow::Result<()> {
        let response = self
            .agent
            .delete(format!(
                "{}/files/{}/permissions/{}",
                self.api,
                segment(id),
                segment(permission)
            ))
            .header("Authorization", self.auth()?)
            .query("supportsAllDrives", "true")
            .call();
        http::text(response)
            .map(drop)
            .context("removing a member from a Drive file")
    }
}

/// The address of the upload session Drive opened (its `Location`).
fn upload_session(
    response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> anyhow::Result<String> {
    let mut response = response?;
    let status = response.status().as_u16();
    if !response.status().is_success() {
        let body = response.body_mut().read_to_string().unwrap_or_default();
        return Err(http::ApiError::parse(status, &body).into());
    }
    response
        .headers()
        .get("location")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
        .context("Drive opened no upload session")
}

/// A new file's metadata.
fn metadata(
    name: &str,
    mime: &str,
    parent: Option<&str>,
    properties: &[(&str, &str)],
) -> serde_json::Value {
    let mut metadata = json!({ "name": name, "mimeType": mime });
    if let Some(parent) = parent {
        metadata["parents"] = json!([parent]);
    }
    if !properties.is_empty() {
        let properties: BTreeMap<_, _> = properties.iter().copied().collect();
        metadata["appProperties"] = json!(properties);
    }
    metadata
}

/// A `multipart/related` upload body: the metadata, then the content.
fn multipart(boundary: &str, metadata: &serde_json::Value, mime: &str, bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(bytes.len() + 512);
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{metadata}\r\n\
             --{boundary}\r\nContent-Type: {mime}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

/// `text` inside single quotes of a Drive search query.
pub fn quote(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\'', "\\'")
}

/// `id` as one path segment.
fn segment(id: &str) -> String {
    id.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// Whether sharing without an email failed because Google must send one: the address has no
/// Google account, so Drive's email is how they get in.
pub fn needs_email(error: &anyhow::Error) -> bool {
    error
        .chain()
        .filter_map(|cause| cause.downcast_ref::<http::ApiError>())
        .any(|api| api.reason == "invalidSharingRequest")
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn reads_files() {
        let file: File = serde_json::from_str(
            r#"{"id": "1", "name": "a.txt", "mimeType": "text/plain", "size": "12",
                "md5Checksum": "abc", "modifiedTime": "2026-12-09T20:00:00.000Z",
                "parents": ["p"], "appProperties": {"pistachio": "artifact"}}"#,
        )
        .unwrap();
        assert_eq!(file.size(), Some(12));
        assert!(!file.is_folder());
        assert_eq!(file.app_properties["pistachio"], "artifact");
        let folder: File = serde_json::from_str(&format!(
            r#"{{"id": "2", "name": "f", "mimeType": "{FOLDER_MIME}"}}"#
        ))
        .unwrap();
        assert!(folder.is_folder());
        assert_eq!(folder.size(), None);
    }

    #[test]
    fn writes_metadata() {
        assert_eq!(
            metadata("n", FOLDER_MIME, Some("p"), &[("pistachio", "project")]),
            json!({
                "name": "n",
                "mimeType": FOLDER_MIME,
                "parents": ["p"],
                "appProperties": {"pistachio": "project"},
            })
        );
        assert_eq!(
            metadata("n", "text/plain", None, &[]),
            json!({"name": "n", "mimeType": "text/plain"})
        );
    }

    #[test]
    fn builds_multipart_bodies() {
        let body = multipart("B", &json!({"name": "a"}), "text/plain", b"hi");
        assert_eq!(
            String::from_utf8(body).unwrap(),
            "--B\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{\"name\":\"a\"}\r\n\
             --B\r\nContent-Type: text/plain\r\n\r\nhi\r\n--B--\r\n"
        );
    }

    #[test]
    fn quotes_queries_and_segments() {
        assert_eq!(quote(r"it's a\b"), r"it\'s a\\b");
        assert_eq!(segment("a/b c"), "a%2Fb%20c");
        assert_eq!(segment("1AbC-_x"), "1AbC-_x");
    }
}

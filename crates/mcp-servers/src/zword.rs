//! Downloading the latest stable Zword engine release into Pistachio's own folder.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

pub use python_env::InstallError;
use python_env::fetch::{ChecksumOf, Pinned, download_file, download_tar_exact, unpack};
use python_env::io;

use crate::latest;

const LATEST: &str = "https://api.github.com/repos/sai2fast/zword/releases/latest";
const RELEASE: &str = "https://github.com/sai2fast/zword/releases/download";

/// The supported platforms. Intel Macs can still use a manually installed server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Download {
    os: &'static str,
    arch: &'static str,
    target: &'static str,
}

const BUILDS: [Download; 5] = [
    Download {
        os: "macos",
        arch: "aarch64",
        target: "aarch64-apple-darwin",
    },
    Download {
        os: "linux",
        arch: "aarch64",
        target: "aarch64-unknown-linux-gnu",
    },
    Download {
        os: "linux",
        arch: "x86_64",
        target: "x86_64-unknown-linux-gnu",
    },
    Download {
        os: "windows",
        arch: "aarch64",
        target: "aarch64-pc-windows-msvc",
    },
    Download {
        os: "windows",
        arch: "x86_64",
        target: "x86_64-pc-windows-msvc",
    },
];

/// The exact stable release asset selected before asking the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub size: u64,
    url: String,
    folder: String,
    sha256: String,
}

impl Download {
    pub fn new() -> Option<Self> {
        Self::for_platform(std::env::consts::OS, std::env::consts::ARCH)
    }

    fn for_platform(os: &str, arch: &str) -> Option<Self> {
        BUILDS
            .iter()
            .copied()
            .find(|build| build.os == os && build.arch == arch)
    }

    fn folder(self, version: &str) -> String {
        format!("zword-v{version}-{}", self.target)
    }

    fn asset_name(self, version: &str) -> String {
        let extension = if self.os == "windows" {
            "zip"
        } else {
            "tar.gz"
        };
        format!("{}.{extension}", self.folder(version))
    }

    fn release(self, value: &serde_json::Value) -> Result<Release, InstallError> {
        let invalid =
            || latest::failed("GitHub did not report a supported, verifiable Zword release");
        if value["draft"].as_bool() != Some(false) || value["prerelease"].as_bool() != Some(false) {
            return Err(invalid());
        }
        let version = value["tag_name"]
            .as_str()
            .and_then(|tag| tag.strip_prefix('v'))
            .filter(|v| latest::stable_version(v))
            .ok_or_else(invalid)?;
        let name = self.asset_name(version);
        let url = format!("{RELEASE}/v{version}/{name}");
        let mut assets = value["assets"]
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .filter(|asset| asset["name"] == name);
        let asset = assets.next().ok_or_else(|| {
            latest::failed(format!(
                "Zword {version} has no download for {}",
                self.target
            ))
        })?;
        if assets.next().is_some()
            || asset["browser_download_url"] != url
            || asset["state"] != "uploaded"
        {
            return Err(invalid());
        }
        let size = latest::size(&asset["size"], latest::MAX_ARCHIVE).ok_or_else(invalid)?;
        let sha256 = latest::sha256(&asset["digest"]).ok_or_else(invalid)?;
        Ok(Release {
            version: version.into(),
            size,
            url,
            folder: self.folder(version),
            sha256,
        })
    }

    pub fn resolve(self) -> Result<Release, InstallError> {
        self.release(&latest::json(LATEST)?)
    }
}

/// How far a download is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

fn server_name() -> &'static str {
    if cfg!(windows) {
        "zword-mcp.exe"
    } else {
        "zword-mcp"
    }
}

/// Where Zword keeps its analysis and copies of the files it read. Without it, that would be a
/// `.zword` folder in the session's folder, in the middle of the user's project.
pub fn store(root: &Path) -> PathBuf {
    root.join("store")
}

/// The server downloaded into Pistachio's folder; only present once the installation is complete.
pub fn program(root: &Path) -> Option<PathBuf> {
    Some(root.join("app").join(server_name())).filter(|path| path.is_file())
}

/// Deletes what was downloaded into `root`, and the [`store`].
pub fn remove(root: &Path) -> std::io::Result<()> {
    python_env::remove(root)
}

fn wanted(path: &Path) -> bool {
    [
        "zword",
        "zword-mcp",
        "zword.exe",
        "zword-mcp.exe",
        "LICENSE",
        "THIRD-PARTY-NOTICES.txt",
    ]
    .iter()
    .any(|name| path == Path::new(name))
}

/// Extract only the engine, MCP executable and license notices, never links or arbitrary paths.
fn unzip(archive: &Path, into: &Path, folder: &str) -> std::io::Result<()> {
    let mut zip =
        zip::ZipArchive::new(std::fs::File::open(archive)?).map_err(std::io::Error::other)?;
    let mut total = 0u64;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(std::io::Error::other)?;
        let Some(name) = entry.enclosed_name() else {
            continue;
        };
        let Ok(name) = name.strip_prefix(folder) else {
            continue;
        };
        if !entry.is_file() || !wanted(name) {
            continue;
        }
        let remaining = latest::MAX_UNPACKED - total;
        if entry.size() > remaining {
            return Err(std::io::Error::other("Zword archive is too large"));
        }
        let mut out = std::fs::File::create(into.join(name))?;
        let copied = std::io::copy(
            &mut std::io::Read::take(&mut entry, remaining + 1),
            &mut out,
        )?;
        if copied > remaining || copied != entry.size() {
            return Err(std::io::Error::other("Zword archive size mismatch"));
        }
        total += copied;
    }
    Ok(())
}

pub fn install(
    root: &Path,
    download: Download,
    release: &Release,
    cancel: &AtomicBool,
    progress: &dyn Fn(Progress),
) -> Result<(), InstallError> {
    let partial = root.join("partial");
    python_env::remove(&partial).map_err(io("Deleting", &partial))?;
    let result = install_from(root, &partial, download, release, cancel, progress);
    let _ = python_env::remove(&partial);
    result
}

fn install_from(
    root: &Path,
    partial: &Path,
    download: Download,
    release: &Release,
    cancel: &AtomicBool,
    progress: &dyn Fn(Progress),
) -> Result<(), InstallError> {
    let app = partial.join("app");
    std::fs::create_dir_all(&app).map_err(io("Writing", &app))?;
    let url = &release.url;
    let bytes = &mut |done| {
        progress(Progress {
            done,
            total: release.size,
        });
    };
    if download.os == "windows" {
        let path = partial.join("archive.zip");
        download_file(
            Pinned {
                url,
                size: release.size,
                sha256: &release.sha256,
            },
            &path,
            cancel,
            bytes,
        )?;
        unzip(&path, &app, &release.folder).map_err(io("Unpacking Zword into", &app))?;
    } else {
        let tar = download_tar_exact(
            url,
            &release.sha256,
            ChecksumOf::Compressed,
            release.size,
            cancel,
            bytes,
        )?;
        unpack(&tar, &app, wanted).map_err(io("Unpacking Zword into", &app))?;
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(InstallError::Cancelled);
    }
    if !app.join(server_name()).is_file() {
        return Err(InstallError::Failed(
            "The Zword archive has no MCP executable".into(),
        ));
    }
    let installed = root.join("app");
    python_env::remove(&installed).map_err(io("Deleting", &installed))?;
    std::fs::rename(&app, &installed).map_err(io("Writing", &installed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn fixture(download: Download) -> serde_json::Value {
        let name = download.asset_name("9.2.3");
        serde_json::json!({
            "tag_name":"v9.2.3", "draft":false, "prerelease":false,
            "assets":[{"name":name, "state":"uploaded", "size":12345,
                "digest":format!("sha256:{}", "a".repeat(64)),
                "browser_download_url":format!("{RELEASE}/v9.2.3/{name}")}]
        })
    }

    #[test]
    fn supported_platforms_select_the_latest_asset() {
        assert!(Download::for_platform("macos", "x86_64").is_none());
        for build in BUILDS {
            assert_eq!(Download::for_platform(build.os, build.arch), Some(build));
            let value = fixture(build);
            let release = build.release(&value).unwrap();
            assert_eq!(release.version, "9.2.3");
            assert_eq!(release.size, 12345);
            assert!(release.url.contains("/v9.2.3/zword-v9.2.3-"));
            assert_eq!(release.sha256, "a".repeat(64));
            for (path, bad) in [
                ("/draft", serde_json::json!(true)),
                ("/prerelease", serde_json::json!(true)),
                ("/tag_name", serde_json::json!("v9.2.3-rc1")),
                ("/assets/0/digest", serde_json::json!(null)),
                (
                    "/assets/0/browser_download_url",
                    serde_json::json!("https://example.com"),
                ),
                ("/assets/0/size", serde_json::json!(u64::MAX)),
                ("/assets/0/name", serde_json::json!("other")),
            ] {
                let mut changed = value.clone();
                *changed.pointer_mut(path).unwrap() = bad;
                assert!(build.release(&changed).is_err());
            }
        }
    }

    #[test]
    fn zip_extracts_only_the_expected_files() {
        use zip::write::SimpleFileOptions;
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("archive.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        for name in [
            "top/zword-mcp.exe",
            "top/LICENSE",
            "top/other.exe",
            "outside/zword.exe",
            "top/../escape",
        ] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(b"test").unwrap();
        }
        zip.finish().unwrap();
        let into = dir.path().join("app");
        std::fs::create_dir(&into).unwrap();
        unzip(&archive, &into, "top").unwrap();
        assert_eq!(std::fs::read(into.join("zword-mcp.exe")).unwrap(), b"test");
        assert!(into.join("LICENSE").is_file());
        assert_eq!(std::fs::read_dir(&into).unwrap().count(), 2);
    }

    #[test]
    #[ignore = "downloads the latest Zword engine"]
    fn installs_and_removes() {
        let Some(download) = Download::new() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("zword");
        assert!(program(&root).is_none());
        let last = std::cell::Cell::new(0);
        let release = download.resolve().unwrap();
        install(
            &root,
            download,
            &release,
            &AtomicBool::new(false),
            &|progress| {
                assert!(progress.done >= last.get() && progress.total == release.size);
                last.set(progress.done);
            },
        )
        .unwrap();
        assert_eq!(last.get(), release.size);
        let work = dir.path().join("work");
        std::fs::create_dir(&work).unwrap();
        let mut server = std::process::Command::new(program(&root).unwrap())
            .arg("--store")
            .arg(store(&root))
            .args([
                "--import-root",
                ".",
                "--tools",
                "compact",
                "--no-local-session",
            ])
            .current_dir(&work)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let hello = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#;
        writeln!(server.stdin.as_mut().unwrap(), "{hello}").unwrap();
        let output = server.wait_with_output().unwrap();
        assert!(String::from_utf8_lossy(&output.stdout).contains("zword"));
        assert!(store(&root).is_dir());
        assert_eq!(std::fs::read_dir(&work).unwrap().count(), 0);
        remove(&root).unwrap();
        assert!(!root.exists());
    }
}

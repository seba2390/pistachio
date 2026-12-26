//! Downloading a pinned Zword engine release into Pistachio's own folder.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

pub use python_env::InstallError;
use python_env::fetch::{ChecksumOf, Pinned, download_file, download_tar, unpack};
use python_env::io;

pub const VERSION: &str = "0.2.5";
const RELEASE: &str = "https://github.com/sai2fast/zword/releases/download";

/// The prebuilt engine packages of this release. There is no Intel Mac package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Download {
    os: &'static str,
    arch: &'static str,
    target: &'static str,
    pub size: u64,
    pub disk_size: u64,
    sha256: &'static str,
}

const BUILDS: [Download; 5] = [
    Download {
        os: "macos",
        arch: "aarch64",
        target: "aarch64-apple-darwin",
        size: 38_437_544,
        disk_size: 82_240_222,
        sha256: "be095a1e6ee9e0220cc4798cc6e281562cf40120f0dddf8f93090127fb41c4cb",
    },
    Download {
        os: "linux",
        arch: "aarch64",
        target: "aarch64-unknown-linux-gnu",
        size: 38_576_417,
        disk_size: 81_045_861,
        sha256: "77dfb61b38a12565730e562115a5029bff701066d9a419c15929f4558772b5d6",
    },
    Download {
        os: "linux",
        arch: "x86_64",
        target: "x86_64-unknown-linux-gnu",
        size: 42_446_853,
        disk_size: 94_441_684,
        sha256: "629ab21285400414a206c38cf0936c2ee6cacd3bc3f67350c75b5992e72218c9",
    },
    Download {
        os: "windows",
        arch: "aarch64",
        target: "aarch64-pc-windows-msvc",
        size: 40_646_971,
        disk_size: 101_958_794,
        sha256: "e2f68002f36c05fbd74a64e99162eb62cda54a14b821f02b73dd5f88b38980f1",
    },
    Download {
        os: "windows",
        arch: "x86_64",
        target: "x86_64-pc-windows-msvc",
        size: 42_475_008,
        disk_size: 115_006_601,
        sha256: "4e2518cd4dcf91865cba6732dd13a2447f99c79b7c43e81b143d1ae109327eb6",
    },
];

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

    fn folder(self) -> String {
        format!("zword-v{VERSION}-{}", self.target)
    }

    fn url(self) -> String {
        let extension = if self.os == "windows" {
            "zip"
        } else {
            "tar.gz"
        };
        format!("{RELEASE}/v{VERSION}/{}.{extension}", self.folder())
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
        let mut out = std::fs::File::create(into.join(name))?;
        std::io::copy(&mut entry, &mut out)?;
    }
    Ok(())
}

pub fn install(
    root: &Path,
    download: Download,
    cancel: &AtomicBool,
    progress: &dyn Fn(Progress),
) -> Result<(), InstallError> {
    let partial = root.join("partial");
    python_env::remove(&partial).map_err(io("Deleting", &partial))?;
    let result = install_from(root, &partial, download, cancel, progress);
    let _ = python_env::remove(&partial);
    result
}

fn install_from(
    root: &Path,
    partial: &Path,
    download: Download,
    cancel: &AtomicBool,
    progress: &dyn Fn(Progress),
) -> Result<(), InstallError> {
    let app = partial.join("app");
    std::fs::create_dir_all(&app).map_err(io("Writing", &app))?;
    let url = download.url();
    let bytes = &mut |done| {
        progress(Progress {
            done,
            total: download.size,
        });
    };
    if download.os == "windows" {
        let path = partial.join("archive.zip");
        download_file(
            Pinned {
                url: &url,
                size: download.size,
                sha256: download.sha256,
            },
            &path,
            cancel,
            bytes,
        )?;
        unzip(&path, &app, &download.folder()).map_err(io("Unpacking Zword into", &app))?;
    } else {
        let tar = download_tar(&url, download.sha256, ChecksumOf::Compressed, cancel, bytes)?;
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

    #[test]
    fn supported_platforms_have_pinned_assets() {
        assert!(Download::for_platform("macos", "x86_64").is_none());
        for build in BUILDS {
            assert_eq!(Download::for_platform(build.os, build.arch), Some(build));
            assert_eq!(build.sha256.len(), 64);
            assert!(build.disk_size > build.size);
            assert!(
                build
                    .url()
                    .contains(&format!("/v{VERSION}/zword-v{VERSION}-"))
            );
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
    #[ignore = "downloads the pinned Zword engine"]
    fn installs_and_removes() {
        let Some(download) = Download::new() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("zword");
        assert!(program(&root).is_none());
        let last = std::cell::Cell::new(0);
        install(&root, download, &AtomicBool::new(false), &|progress| {
            assert!(progress.done >= last.get() && progress.total == download.size);
            last.set(progress.done);
        })
        .unwrap();
        assert_eq!(last.get(), download.size);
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

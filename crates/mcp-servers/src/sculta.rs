//! Downloading Sculta, and Node.js where it is missing, into Pistachio's own folder.
//!
//! Sculta is one npm package without dependencies, so it is unpacked as it is: npm isn't needed
//! and nothing of it runs while it is installed. The package is resolved from npm's stable latest tag and checked against its SHA-512.
//! The optional Node.js runtime remains pinned.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::latest;
use base64::Engine as _;
pub use python_env::InstallError;
use python_env::fetch::{
    ChecksumOf, Pinned, download_file, download_tar, download_tar_exact, unpack,
};
use python_env::io;

const REGISTRY: &str = "https://registry.npmjs.org/sculta-3d";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub license: String,
    pub size: u64,
    pub disk_size: u64,
    url: String,
    sha512: String,
}

fn package(value: &serde_json::Value) -> Result<Release, InstallError> {
    let invalid = || latest::failed("npm did not report a supported, verifiable Sculta release");
    let version = value["version"]
        .as_str()
        .filter(|v| latest::stable_version(v))
        .ok_or_else(invalid)?;
    // Sculta switched from GPL to MIT in 0.6.0.
    let license = value["license"]
        .as_str()
        .filter(|s| matches!(*s, "MIT" | "GPL-3.0" | "GPL-3.0-only" | "GPL-3.0-or-later"))
        .ok_or_else(invalid)?;
    let url = format!("{REGISTRY}/-/sculta-3d-{version}.tgz");
    if value["name"] != "sculta-3d"
        || value["dist"]["tarball"] != url
        || ["dependencies", "optionalDependencies", "peerDependencies"]
            .iter()
            .any(|key| {
                let item = &value[*key];
                !item.is_null() && !item.as_object().is_some_and(|obj| obj.is_empty())
            })
    {
        return Err(invalid());
    }
    let integrity = value["dist"]["integrity"]
        .as_str()
        .and_then(|s| s.strip_prefix("sha512-"))
        .ok_or_else(invalid)?;
    let digest = base64::engine::general_purpose::STANDARD
        .decode(integrity)
        .map_err(|_| invalid())?;
    if digest.len() != 64 {
        return Err(invalid());
    }
    let disk_size =
        latest::size(&value["dist"]["unpackedSize"], latest::MAX_UNPACKED).ok_or_else(invalid)?;
    Ok(Release {
        version: version.into(),
        license: license.into(),
        size: 0,
        disk_size,
        url,
        sha512: python_env::fetch::hex(&digest),
    })
}

/// Only fetch metadata and one byte to discover the exact compressed size.
pub fn resolve() -> Result<Release, InstallError> {
    let mut release = package(&latest::json(&format!("{REGISTRY}/latest"))?)?;
    let response = latest::agent()
        .get(&release.url)
        .header("Range", "bytes=0-0")
        .call()
        .map_err(|e| latest::failed(format!("Sculta package size: {e}")))?;
    let invalid = || latest::failed("npm did not report the Sculta package size");
    let size = if response.status().as_u16() == 206 {
        response
            .headers()
            .get("content-range")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("bytes 0-0/"))
    } else if response.status().as_u16() == 200 {
        response
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
    } else {
        None
    };
    release.size = size
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|n| *n > 0 && *n <= latest::MAX_ARCHIVE)
        .ok_or_else(invalid)?;
    Ok(release)
}

/// Node.js for one kind of computer.
#[derive(Debug, PartialEq, Eq)]
pub struct Node {
    os: &'static str,
    arch: &'static str,
    /// In the version's folder: an archive with the program, or (Windows) the program.
    file: &'static str,
    pub size: u64,
    pub disk_size: u64,
    sha256: &'static str,
}

pub const NODE_VERSION: &str = "22.24.0";

const NODES: [Node; 6] = [
    Node {
        os: "macos",
        arch: "aarch64",
        file: "node-v22.24.0-darwin-arm64.tar.gz",
        size: 50_034_294,
        disk_size: 113_275_181,
        sha256: "3c50870c74752340f1413be9b5005f1b1d71dbbe8e1a890a9425568614a75b5b",
    },
    Node {
        os: "macos",
        arch: "x86_64",
        file: "node-v22.24.0-darwin-x64.tar.gz",
        size: 51_311_203,
        disk_size: 116_080_813,
        sha256: "c31d8e8e0312aa534472f9bbc08745cc00df11ec32038a29a52c34a486478741",
    },
    Node {
        os: "linux",
        arch: "aarch64",
        file: "node-v22.24.0-linux-arm64.tar.gz",
        size: 56_725_471,
        disk_size: 122_333_461,
        sha256: "c43161714546e5d65752727747aa2cec49248b03429bc26d406a8c1b097cee85",
    },
    Node {
        os: "linux",
        arch: "x86_64",
        file: "node-v22.24.0-linux-x64.tar.gz",
        size: 56_917_695,
        disk_size: 124_866_853,
        sha256: "041b90ba23e6cdf953295aa9eb437e4eba1e161eb492d52b63c1860ae428a463",
    },
    Node {
        os: "windows",
        arch: "aarch64",
        file: "win-arm64/node.exe",
        size: 77_331_272,
        disk_size: 77_331_272,
        sha256: "9f698fb1ce34f5441dda74f36bc1cc3a8ccc0b602117db17fc6c96544d6ed0ac",
    },
    Node {
        os: "windows",
        arch: "x86_64",
        file: "win-x64/node.exe",
        size: 87_428_936,
        disk_size: 87_428_936,
        sha256: "f691be7921d1e32d13307f3ed4ef16958d2ea36b69586c5a51043cbd220ca825",
    },
];

/// The Node.js for this computer.
fn node() -> Option<&'static Node> {
    NODES
        .iter()
        .find(|node| node.os == std::env::consts::OS && node.arch == std::env::consts::ARCH)
}

/// What there is to download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Download {
    /// Where the computer has no Node.js.
    pub node: Option<&'static Node>,
}

impl Download {
    /// `None` when Sculta can't run on this computer.
    pub fn new(has_node: bool) -> Option<Self> {
        if has_node {
            return Some(Self { node: None });
        }
        node().map(|node| Self { node: Some(node) })
    }

    pub fn size(self, release: &Release) -> u64 {
        release.size + self.node.map_or(0, |node| node.size)
    }

    pub fn disk_size(self, release: &Release) -> u64 {
        release.disk_size + self.node.map_or(0, |node| node.disk_size)
    }
}

/// How far a download is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// What is being downloaded.
    pub what: &'static str,
    pub done: u64,
    pub total: u64,
}

/// The MCP server in the Sculta downloaded into `root`, if it was.
pub fn script(root: &Path) -> Option<PathBuf> {
    // The folder is complete once it has its name.
    Some(root.join("app").join("bin").join("sculta-mcp.mjs")).filter(|path| path.is_file())
}

/// The Node.js downloaded into `root`, if it was.
pub fn own_node(root: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) { "node.exe" } else { "node" };
    Some(root.join("node").join("bin").join(name)).filter(|path| path.is_file())
}

/// Deletes what was downloaded into `root`.
pub fn remove(root: &Path) -> std::io::Result<()> {
    python_env::remove(root)
}

/// Downloads `download` into `root`. Blocks.
pub fn install(
    root: &Path,
    download: Download,
    release: &Release,
    cancel: &AtomicBool,
    progress: &dyn Fn(Progress),
) -> Result<(), InstallError> {
    let partial = root.join("partial");
    python_env::remove(&partial).map_err(io("Deleting", &partial))?;
    let done = install_from(root, &partial, download, release, cancel, progress);
    // Nothing is there anymore unless it failed or was cancelled.
    let _ = python_env::remove(&partial);
    done
}

fn install_from(
    root: &Path,
    partial: &Path,
    download: Download,
    release: &Release,
    cancel: &AtomicBool,
    progress: &dyn Fn(Progress),
) -> Result<(), InstallError> {
    let total = download.size(release);
    let mut before = 0;
    if let Some(node) = download.node {
        let url = format!("https://nodejs.org/dist/v{NODE_VERSION}/{}", node.file);
        let bytes = &mut |done| {
            progress(Progress {
                what: "Node.js",
                done,
                total,
            });
        };
        if node.os == "windows" {
            let file = Pinned {
                url: &url,
                size: node.size,
                sha256: node.sha256,
            };
            download_file(file, &partial.join("bin/node.exe"), cancel, bytes)?;
        } else {
            let tar = download_tar(&url, node.sha256, ChecksumOf::Compressed, cancel, bytes)?;
            unpack(&tar, partial, |path| {
                path == Path::new("bin/node") || path == Path::new("LICENSE")
            })
            .map_err(io("Unpacking Node.js into", partial))?;
        }
        put(partial, &root.join("node"))?;
        before = node.size;
    }
    let tar = download_tar_exact(
        &release.url,
        &release.sha512,
        ChecksumOf::CompressedSha512,
        release.size,
        cancel,
        &mut |done| {
            progress(Progress {
                what: "Sculta",
                done: before + done,
                total,
            });
        },
    )?;
    unpack(&tar, partial, |_| true).map_err(io("Unpacking Sculta into", partial))?;
    if !partial.join("bin/sculta-mcp.mjs").is_file() {
        return Err(latest::failed("The Sculta package has no MCP script"));
    }
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(InstallError::Cancelled);
    }
    put(partial, &root.join("app"))
}

/// Moves the finished folder `from` to `to`, in the place of one that is there.
fn put(from: &Path, to: &Path) -> Result<(), InstallError> {
    python_env::remove(to).map_err(io("Deleting", to))?;
    std::fs::rename(from, to).map_err(io("Writing", to))
}

/// Exercise the same metadata checks in the download dialog tests without contacting npm.
#[cfg(any(test, feature = "test-support"))]
pub fn release_for_tests() -> Result<Release, InstallError> {
    let value = serde_json::json!({
        "name": "sculta-3d", "version": "0.6.0", "license": "MIT",
        "dist": { "tarball": format!("{REGISTRY}/-/sculta-3d-0.6.0.tgz"),
            "integrity": format!("sha512-{}", base64::engine::general_purpose::STANDARD.encode([1u8; 64])),
            "unpackedSize": 3000 }
    });
    let mut release = package(&value)?;
    release.size = 1000;
    Ok(release)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_published_license() {
        assert_eq!(release_for_tests().unwrap().license, "MIT");
    }

    #[test]
    fn rejects_untrusted_package_metadata() {
        let valid = serde_json::json!({
            "name":"sculta-3d", "version":"9.2.3", "license":"GPL-3.0",
            "dist":{"tarball":format!("{REGISTRY}/-/sculta-3d-9.2.3.tgz"),
            "integrity":format!("sha512-{}", base64::engine::general_purpose::STANDARD.encode([1u8; 64])),
            "unpackedSize":3000}
        });
        let release = package(&valid).unwrap();
        assert_eq!(release.version, "9.2.3");
        assert_eq!(release.license, "GPL-3.0");
        for (path, bad) in [
            ("/version", serde_json::json!("../evil")),
            (
                "/dist/tarball",
                serde_json::json!("https://example.com/evil"),
            ),
            ("/dist/integrity", serde_json::json!("sha512-invalid")),
            ("/dist/unpackedSize", serde_json::json!(u64::MAX)),
            ("/license", serde_json::json!("UNLICENSED")),
        ] {
            let mut changed = valid.clone();
            *changed.pointer_mut(path).unwrap() = bad;
            assert!(package(&changed).is_err());
        }
    }

    #[test]
    fn node_is_downloaded_only_where_it_is_missing() {
        let release = release_for_tests().unwrap();
        let with = Download::new(true).unwrap();
        assert_eq!(
            (with.size(&release), with.disk_size(&release)),
            (release.size, release.disk_size)
        );
        let without = Download::new(false).expect("tests run where Sculta does");
        assert_eq!(without.size(&release), release.size + node().unwrap().size);
        assert!(without.disk_size(&release) > without.size(&release));
    }

    #[test]
    fn every_node_is_the_pinned_version() {
        for node in &NODES {
            assert_eq!(node.sha256.len(), 64);
            assert!(node.disk_size >= node.size);
            let windows = node.file.ends_with("/node.exe");
            assert_eq!(windows, node.os == "windows");
            assert!(windows || node.file.contains(&format!("v{NODE_VERSION}-")));
        }
    }

    #[test]
    #[ignore = "downloads Sculta and Node.js"]
    fn installs_and_removes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("sculta");
        assert!(script(&root).is_none());
        let last = std::cell::Cell::new(0);
        let download = Download::new(false).unwrap();
        let release = resolve().unwrap();
        install(
            &root,
            download,
            &release,
            &AtomicBool::new(false),
            &|progress| {
                assert!(progress.done >= last.get() && progress.total == download.size(&release));
                last.set(progress.done);
            },
        )
        .unwrap();
        assert_eq!(last.get(), download.size(&release));
        let (node, script) = (own_node(&root).unwrap(), script(&root).unwrap());
        let mut server = std::process::Command::new(node)
            .arg(script)
            .args(["--root", "."])
            .current_dir(dir.path())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let hello = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#;
        std::io::Write::write_all(
            server.stdin.as_mut().unwrap(),
            format!("{hello}\n").as_bytes(),
        )
        .unwrap();
        let output = server.wait_with_output().unwrap();
        let answer = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(answer.contains("sculta"), "{answer}");
        remove(&root).unwrap();
        assert!(!root.exists());
    }
}

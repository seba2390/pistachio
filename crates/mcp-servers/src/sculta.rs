//! Downloading Sculta, and Node.js where it is missing, into Pistachio's own folder.
//!
//! Sculta is one npm package without dependencies, so it is unpacked as it is: npm isn't needed
//! and nothing of it runs while it is installed. All files are pinned and checked against a
//! SHA-256.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

pub use python_env::InstallError;
use python_env::fetch::{ChecksumOf, Pinned, download_file, download_tar, unpack};
use python_env::io;

pub const VERSION: &str = "0.5.1";
pub const SIZE: u64 = 1_358_593;
pub const DISK_SIZE: u64 = 3_363_306;
const URL: &str = "https://registry.npmjs.org/sculta-3d/-/sculta-3d-0.5.1.tgz";
const SHA256: &str = "07fe23af72bcc8f5af3820520cb3b142917b3b7a678d0deaf8663b57b9b193f1";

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

    pub fn size(self) -> u64 {
        SIZE + self.node.map_or(0, |node| node.size)
    }

    pub fn disk_size(self) -> u64 {
        DISK_SIZE + self.node.map_or(0, |node| node.disk_size)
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
    cancel: &AtomicBool,
    progress: &dyn Fn(Progress),
) -> Result<(), InstallError> {
    let partial = root.join("partial");
    python_env::remove(&partial).map_err(io("Deleting", &partial))?;
    let done = install_from(root, &partial, download, cancel, progress);
    // Nothing is there anymore unless it failed or was cancelled.
    let _ = python_env::remove(&partial);
    done
}

fn install_from(
    root: &Path,
    partial: &Path,
    download: Download,
    cancel: &AtomicBool,
    progress: &dyn Fn(Progress),
) -> Result<(), InstallError> {
    let total = download.size();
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
    let tar = download_tar(URL, SHA256, ChecksumOf::Compressed, cancel, &mut |done| {
        progress(Progress {
            what: "Sculta",
            done: before + done,
            total,
        });
    })?;
    unpack(&tar, partial, |_| true).map_err(io("Unpacking Sculta into", partial))?;
    put(partial, &root.join("app"))
}

/// Moves the finished folder `from` to `to`, in the place of one that is there.
fn put(from: &Path, to: &Path) -> Result<(), InstallError> {
    python_env::remove(to).map_err(io("Deleting", to))?;
    std::fs::rename(from, to).map_err(io("Writing", to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_is_downloaded_only_where_it_is_missing() {
        let with = Download::new(true).unwrap();
        assert_eq!((with.size(), with.disk_size()), (SIZE, DISK_SIZE));
        let without = Download::new(false).expect("tests run where Sculta does");
        assert_eq!(without.size(), SIZE + node().unwrap().size);
        assert!(without.disk_size() > without.size());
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
        install(&root, download, &AtomicBool::new(false), &|progress| {
            assert!(progress.done >= last.get() && progress.total == download.size());
            last.set(progress.done);
        })
        .unwrap();
        assert_eq!(last.get(), download.size());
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

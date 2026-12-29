//! Downloading the latest stable OwnPlayer release into Pistachio's own folder.
//!
//! The player is its own MCP server: `ownplayer --mcp` forwards the model's calls to the player
//! in Agent Mode, and starts its window when it isn't open.

use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

pub use python_env::InstallError;
use python_env::fetch::{ChecksumOf, Pinned, download_file, download_tar_exact, unpack};
use python_env::io;

use crate::latest;

const LATEST: &str = "https://api.github.com/repos/seba2390/OwnPlayer/releases/latest";
const RELEASE: &str = "https://github.com/seba2390/OwnPlayer/releases/download";
/// The first release with `--mcp`.
const FIRST: [u64; 3] = [0, 9, 0];
/// The folder the macOS zip holds.
const BUNDLE: &str = "OwnPlayer.app";

/// The supported platforms. Elsewhere there is no build of OwnPlayer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Download {
    os: &'static str,
    arch: &'static str,
    platform: &'static str,
}

const BUILDS: [Download; 2] = [
    Download {
        os: "macos",
        arch: "aarch64",
        platform: "macos-arm64",
    },
    Download {
        os: "linux",
        arch: "x86_64",
        platform: "linux-x86_64",
    },
];

/// The exact stable release asset selected before asking the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub size: u64,
    url: String,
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

    fn asset_name(self, version: &str) -> String {
        let extension = if self.os == "macos" { "zip" } else { "tar.gz" };
        format!("OwnPlayer-{version}-{}.{extension}", self.platform)
    }

    fn release(self, value: &serde_json::Value) -> Result<Release, InstallError> {
        let invalid =
            || latest::failed("GitHub did not report a supported, verifiable OwnPlayer release");
        if value["draft"].as_bool() != Some(false) || value["prerelease"].as_bool() != Some(false) {
            return Err(invalid());
        }
        let version = value["tag_name"]
            .as_str()
            .and_then(|tag| tag.strip_prefix('v'))
            .filter(|v| latest::stable_version(v))
            .ok_or_else(invalid)?;
        if !has_mcp(version) {
            return Err(latest::failed(format!(
                "OwnPlayer {version} has no MCP server; it needs 0.9.0 or later"
            )));
        }
        let name = self.asset_name(version);
        let url = format!("{RELEASE}/v{version}/{name}");
        let mut assets = value["assets"]
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .filter(|asset| asset["name"] == name);
        let asset = assets.next().ok_or_else(|| {
            latest::failed(format!(
                "OwnPlayer {version} has no download for {}",
                self.platform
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
            sha256,
        })
    }

    pub fn resolve(self) -> Result<Release, InstallError> {
        self.release(&latest::json(LATEST)?)
    }
}

/// Whether `version` (a stable one) is [`FIRST`] or later.
fn has_mcp(version: &str) -> bool {
    let parts: Vec<u64> = version.split('.').filter_map(|p| p.parse().ok()).collect();
    parts.as_slice() >= FIRST.as_slice()
}

/// Whether an installed `program` has the MCP server. A macOS app says its version in its
/// `Info.plist`; elsewhere there is nothing quick to read, and the program is taken as it is.
pub fn installed_has_mcp(program: &Path) -> bool {
    let Some(contents) = program.parent().and_then(Path::parent) else {
        return true;
    };
    let Ok(plist) = std::fs::read_to_string(contents.join("Info.plist")) else {
        return true;
    };
    bundle_version(&plist).is_some_and(|version| has_mcp(&version))
}

fn bundle_version(plist: &str) -> Option<String> {
    let after = plist
        .split("<key>CFBundleShortVersionString</key>")
        .nth(1)?;
    let value = after.trim_start().strip_prefix("<string>")?;
    Some(value.split('<').next()?.trim().to_owned())
}

/// How far a download is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

/// The player in the unpacked download: in the app bundle on macOS, the launcher on Linux.
fn player() -> PathBuf {
    if cfg!(target_os = "macos") {
        Path::new(BUNDLE).join("Contents/MacOS/ownplayer")
    } else {
        Path::new("bin").join("ownplayer")
    }
}

/// The player downloaded into Pistachio's folder; only present once the installation is
/// complete.
pub fn program(root: &Path) -> Option<PathBuf> {
    Some(root.join("app").join(player())).filter(|path| path.is_file())
}

/// Deletes what was downloaded into `root`. The library and playlists stay in OwnPlayer's own
/// folder.
pub fn remove(root: &Path) -> std::io::Result<()> {
    python_env::remove(root)
}

/// Whether a zip entry is within the bundle, and doesn't lead out of it.
fn in_bundle(name: &Path) -> bool {
    name.strip_prefix(BUNDLE).is_ok_and(|inside| {
        !inside.as_os_str().is_empty()
            && inside
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
    })
}

/// Extracts every regular file of the signed app bundle as it is, with its permissions. Links,
/// paths that lead out and anything beside the bundle are left out.
fn unzip(archive: &Path, into: &Path) -> std::io::Result<()> {
    let mut zip =
        zip::ZipArchive::new(std::fs::File::open(archive)?).map_err(std::io::Error::other)?;
    let mut total = 0u64;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(std::io::Error::other)?;
        // As it is written: an absolute path is left out, not made relative.
        let name = match entry.name() {
            Ok(name) if entry.enclosed_name().is_some() => PathBuf::from(name.as_ref()),
            _ => continue,
        };
        if !in_bundle(&name) || !entry.is_file() {
            continue;
        }
        let remaining = latest::MAX_UNPACKED - total;
        if entry.size() > remaining {
            return Err(std::io::Error::other("OwnPlayer archive is too large"));
        }
        let target = into.join(&name);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = std::fs::File::create(&target)?;
        let copied = std::io::copy(
            &mut std::io::Read::take(&mut entry, remaining + 1),
            &mut out,
        )?;
        if copied > remaining || copied != entry.size() {
            return Err(std::io::Error::other("OwnPlayer archive size mismatch"));
        }
        total += copied;
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt as _;
            out.set_permissions(std::fs::Permissions::from_mode(mode & 0o777))?;
        }
    }
    Ok(())
}

/// Unpacks the Linux build's folder, with its permissions (the launcher and the player run).
fn untar(tar: &[u8], into: &Path) -> std::io::Result<()> {
    unpack(tar, into, |_| true)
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
    if download.os == "macos" {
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
        unzip(&path, &app).map_err(io("Unpacking OwnPlayer into", &app))?;
    } else {
        let tar = download_tar_exact(
            url,
            &release.sha256,
            ChecksumOf::Compressed,
            release.size,
            cancel,
            bytes,
        )?;
        untar(&tar, &app).map_err(io("Unpacking OwnPlayer into", &app))?;
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(InstallError::Cancelled);
    }
    if !app.join(player()).is_file() {
        return Err(InstallError::Failed(
            "The OwnPlayer archive has no player".into(),
        ));
    }
    let installed = root.join("app");
    python_env::remove(&installed).map_err(io("Deleting", &installed))?;
    std::fs::rename(&app, &installed).map_err(io("Writing", &installed))
}

#[cfg(test)]
mod tests {

    #[test]
    fn an_installed_app_older_than_the_mcp_server_is_passed_over() {
        let dir = tempfile::tempdir().unwrap();
        let macos = dir.path().join("OwnPlayer.app/Contents/MacOS");
        std::fs::create_dir_all(&macos).unwrap();
        let program = macos.join("ownplayer");
        let plist = |v: &str| {
            format!("<dict>\n  <key>CFBundleShortVersionString</key><string>{v}</string>\n</dict>")
        };
        std::fs::write(macos.parent().unwrap().join("Info.plist"), plist("0.8.0")).unwrap();
        assert!(!installed_has_mcp(&program));
        std::fs::write(macos.parent().unwrap().join("Info.plist"), plist("0.9.0")).unwrap();
        assert!(installed_has_mcp(&program));
        assert!(installed_has_mcp(Path::new("/usr/bin/ownplayer")));
    }
    use super::*;
    use std::io::Write as _;

    fn fixture(download: Download, version: &str) -> serde_json::Value {
        let name = download.asset_name(version);
        serde_json::json!({
            "tag_name":format!("v{version}"), "draft":false, "prerelease":false,
            "assets":[{"name":name, "state":"uploaded", "size":12345,
                "digest":format!("sha256:{}", "a".repeat(64)),
                "browser_download_url":format!("{RELEASE}/v{version}/{name}")}]
        })
    }

    #[test]
    fn supported_platforms_select_the_latest_asset() {
        for (os, arch) in [
            ("macos", "x86_64"),
            ("linux", "aarch64"),
            ("windows", "x86_64"),
        ] {
            assert!(Download::for_platform(os, arch).is_none(), "{os} {arch}");
        }
        for build in BUILDS {
            assert_eq!(Download::for_platform(build.os, build.arch), Some(build));
            let value = fixture(build, "9.2.3");
            let release = build.release(&value).unwrap();
            assert_eq!(release.version, "9.2.3");
            assert_eq!(release.size, 12345);
            assert!(release.url.ends_with(&format!(
                "/v9.2.3/OwnPlayer-9.2.3-{}.{}",
                build.platform,
                if build.os == "macos" { "zip" } else { "tar.gz" }
            )));
            assert_eq!(release.sha256, "a".repeat(64));
            for (path, bad) in [
                ("/draft", serde_json::json!(true)),
                ("/prerelease", serde_json::json!(true)),
                ("/tag_name", serde_json::json!("v9.2.3-rc1")),
                ("/assets/0/digest", serde_json::json!(null)),
                ("/assets/0/state", serde_json::json!("starter")),
                (
                    "/assets/0/browser_download_url",
                    serde_json::json!("https://example.com"),
                ),
                ("/assets/0/size", serde_json::json!(u64::MAX)),
                ("/assets/0/name", serde_json::json!("other")),
            ] {
                let mut changed = value.clone();
                *changed.pointer_mut(path).unwrap() = bad;
                assert!(build.release(&changed).is_err(), "{path}");
            }
        }
    }

    #[test]
    fn only_releases_with_the_mcp_server_are_taken() {
        let build = BUILDS[0];
        for version in ["0.9.0", "0.10.0", "1.0.0"] {
            assert!(build.release(&fixture(build, version)).is_ok(), "{version}");
        }
        for version in ["0.8.9", "0.8.0", "0.1.12"] {
            let error = build.release(&fixture(build, version)).unwrap_err();
            assert!(error.to_string().contains("0.9.0 or later"), "{error}");
        }
    }

    #[test]
    fn zip_extracts_the_whole_bundle_and_nothing_else() {
        use zip::write::SimpleFileOptions;
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("archive.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        let options = SimpleFileOptions::default();
        zip.add_directory("OwnPlayer.app/Contents/MacOS/", options)
            .unwrap();
        for (name, mode) in [
            ("OwnPlayer.app/Contents/MacOS/ownplayer", 0o755),
            ("OwnPlayer.app/Contents/_CodeSignature/CodeResources", 0o644),
            ("OwnPlayer.app/Contents/Resources/clmr-mtt-v1.onnx", 0o644),
            ("__MACOSX/OwnPlayer.app/._Info.plist", 0o644),
            ("Other.app/Contents/MacOS/other", 0o755),
            ("OwnPlayer.app/../escape", 0o644),
            ("OwnPlayer.app/Contents/../../escape", 0o644),
            ("/OwnPlayer.app/absolute", 0o644),
        ] {
            zip.start_file(name, options.unix_permissions(mode))
                .unwrap();
            zip.write_all(name.as_bytes()).unwrap();
        }
        zip.add_symlink("OwnPlayer.app/Contents/link", "/etc/passwd", options)
            .unwrap();
        zip.finish().unwrap();
        let into = dir.path().join("app");
        std::fs::create_dir(&into).unwrap();
        unzip(&archive, &into).unwrap();

        let program = into.join("OwnPlayer.app/Contents/MacOS/ownplayer");
        assert_eq!(
            std::fs::read(&program).unwrap(),
            b"OwnPlayer.app/Contents/MacOS/ownplayer"
        );
        let mut files = Vec::new();
        let mut folders = vec![into.clone()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    files.push(path.strip_prefix(&into).unwrap().to_owned());
                }
            }
        }
        files.sort();
        assert_eq!(
            files,
            [
                "OwnPlayer.app/Contents/MacOS/ownplayer",
                "OwnPlayer.app/Contents/Resources/clmr-mtt-v1.onnx",
                "OwnPlayer.app/Contents/_CodeSignature/CodeResources",
            ]
            .map(PathBuf::from)
        );
        assert!(!dir.path().join("escape").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&program), 0o755);
            assert_eq!(
                mode(&into.join("OwnPlayer.app/Contents/Resources/clmr-mtt-v1.onnx")),
                0o644
            );
        }
    }

    #[test]
    fn tar_extracts_the_whole_folder_and_nothing_else() {
        let mut builder = tar::Builder::new(Vec::new());
        let mut add = |path: &str, mode: u32, kind: tar::EntryType, link: Option<&str>| {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(kind);
            header.set_size(if kind.is_file() { path.len() as u64 } else { 0 });
            header.set_mode(mode);
            // Set directly: `set_path` refuses paths that lead out.
            header.as_gnu_mut().unwrap().name[..path.len()].copy_from_slice(path.as_bytes());
            if let Some(link) = link {
                header.set_link_name(link).unwrap();
            }
            header.set_cksum();
            let data: &[u8] = if kind.is_file() { path.as_bytes() } else { b"" };
            builder.append(&header, data).unwrap();
        };
        let regular = tar::EntryType::Regular;
        add("OwnPlayer-9.2.3/", 0o755, tar::EntryType::Directory, None);
        add("OwnPlayer-9.2.3/bin/ownplayer", 0o755, regular, None);
        add(
            "OwnPlayer-9.2.3/lib/ownplayer/ownplayer",
            0o755,
            regular,
            None,
        );
        add(
            "OwnPlayer-9.2.3/lib/ownplayer/assets/a.onnx",
            0o644,
            regular,
            None,
        );
        add("OwnPlayer-9.2.3/../escape", 0o644, regular, None);
        add(
            "OwnPlayer-9.2.3/bin/link",
            0o777,
            tar::EntryType::Symlink,
            Some("/etc/passwd"),
        );
        let tar = builder.into_inner().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let into = dir.path().join("app");
        std::fs::create_dir(&into).unwrap();
        untar(&tar, &into).unwrap();

        if cfg!(not(target_os = "macos")) {
            assert!(program(dir.path()).is_some());
        }
        assert!(into.join("bin/ownplayer").is_file());
        assert!(into.join("lib/ownplayer/ownplayer").is_file());
        assert!(into.join("lib/ownplayer/assets/a.onnx").is_file());
        assert!(!into.join("bin/link").exists() && !dir.path().join("escape").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&into.join("bin/ownplayer")), 0o755);
            assert_eq!(mode(&into.join("lib/ownplayer/assets/a.onnx")), 0o644);
        }
    }

    #[test]
    #[ignore = "downloads the latest OwnPlayer"]
    fn installs_and_removes() {
        let Some(download) = Download::new() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("ownplayer");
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
        // Only the help: `--mcp` would open the player.
        let output = std::process::Command::new(program(&root).unwrap())
            .arg("--help")
            .output()
            .unwrap();
        let help = [output.stdout, output.stderr].concat();
        assert!(String::from_utf8_lossy(&help).contains("--mcp"));
        #[cfg(target_os = "macos")]
        {
            let bundle = root.join("app").join(BUNDLE);
            let verified = std::process::Command::new("codesign")
                .args(["--verify", "--deep", "--strict"])
                .arg(&bundle)
                .status()
                .unwrap();
            assert!(verified.success());
        }
        remove(&root).unwrap();
        assert!(!root.exists());
    }
}

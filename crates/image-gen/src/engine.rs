//! The engine that makes the pictures: [stable-diffusion.cpp](https://github.com/leejet/stable-diffusion.cpp)
//! (MIT), from its own release builds, one per kind of computer. Like the models, it is
//! downloaded on request: each archive pinned and checked against the SHA-256 GitHub records
//! for it.
//!
//! The builds need a recent system: macOS 26 (the Mac build's minimum), and on Linux glibc 2.43
//! (built on Ubuntu 26.04). Windows builds have no such limit; the CPU one picks its kernels at
//! run time, from SSE4.2 to AVX-512.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use local_models::hardware::{Hardware, Os};

/// The release every build comes from.
pub const RELEASE: &str = "master-1154-3d0df00";
/// Its commit.
pub const COMMIT: &str = "3d0df004429e5fe2f3bd0005873721ece7c0a3ea";

/// One archive of a build.
#[derive(Debug)]
pub struct Archive {
    pub name: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

impl Archive {
    pub fn url(&self) -> String {
        format!(
            "https://github.com/leejet/stable-diffusion.cpp/releases/download/{RELEASE}/{}",
            self.name
        )
    }
}

/// A build of the engine for one kind of computer.
#[derive(Debug)]
pub struct EngineBuild {
    /// Stable id, also the folder name: the release and the platform.
    pub id: &'static str,
    /// The platform, as [`Hardware::platforms`] names it (`macos-arm64-metal`).
    pub platform: &'static str,
    /// What it computes on, in words.
    pub runs_on: &'static str,
    pub archives: &'static [Archive],
}

impl EngineBuild {
    pub fn size(&self) -> u64 {
        self.archives.iter().map(|archive| archive.size).sum()
    }

    /// The folder its programs are unpacked to, in its download folder.
    pub fn bin_dir(dir: &Path) -> PathBuf {
        dir.join("bin")
    }
}

pub static BUILDS: &[EngineBuild] = &[
    EngineBuild {
        id: "sd-1154-macos-arm64-metal",
        platform: "macos-arm64-metal",
        runs_on: "Apple silicon's graphics (Metal)",
        archives: &[Archive {
            name: "sd-master-3d0df00-bin-Darwin-macOS-26.7.2-arm64.zip",
            size: 39_944_847,
            sha256: "243e03001eafb206a47a9e121117a252d530aba9c0f31f5f48e55fdfdcedfd77",
        }],
    },
    EngineBuild {
        id: "sd-1154-windows-x64-cuda",
        platform: "windows-x64-cuda",
        runs_on: "the NVIDIA graphics card (CUDA 12)",
        archives: &[
            Archive {
                name: "sd-master-3d0df00-bin-win-cuda12-x64.zip",
                size: 428_095_090,
                sha256: "2b9a7c1e5ae7592e80a2928c92f26be31507dad35c2665d9fb3f6f0a9d84bced",
            },
            Archive {
                name: "cudart-sd-bin-win-cu12-x64.zip",
                size: 563_452_046,
                sha256: "fe20366827d357c00797eebb58244dddab7fd9a348d70090c3871004c320f38d",
            },
        ],
    },
    EngineBuild {
        id: "sd-1154-windows-x64-vulkan",
        platform: "windows-x64-vulkan",
        runs_on: "the graphics card (Vulkan)",
        archives: &[Archive {
            name: "sd-master-3d0df00-bin-win-vulkan-x64.zip",
            size: 31_161_251,
            sha256: "13a4b64326c9019aab4292ade1304aef61175f9d9bcf95ff7ea7cda98e9af942",
        }],
    },
    EngineBuild {
        id: "sd-1154-windows-x64-cpu",
        platform: "windows-x64-cpu",
        runs_on: "the processor",
        archives: &[Archive {
            name: "sd-master-3d0df00-bin-win-cpu-x64.zip",
            size: 19_140_921,
            sha256: "d0e72f55010c233624710cce14687c1ef1a4ed22fe35b4d0b086b2b015b34a78",
        }],
    },
    EngineBuild {
        id: "sd-1154-linux-x64-vulkan",
        platform: "linux-x64-vulkan",
        runs_on: "the graphics card (Vulkan)",
        archives: &[Archive {
            name: "sd-master-3d0df00-bin-Linux-Ubuntu-26.04-x86_64-vulkan.zip",
            size: 44_137_973,
            sha256: "68216cd228df8035453d09f2b14c0fbe986b2051fe8ea55b23f1138c3feaf38d",
        }],
    },
    EngineBuild {
        id: "sd-1154-linux-x64-cpu",
        platform: "linux-x64-cpu",
        runs_on: "the processor",
        archives: &[Archive {
            name: "sd-master-3d0df00-bin-Linux-Ubuntu-26.04-x86_64.zip",
            size: 30_975_929,
            sha256: "a8b008b051b4046b24c787826b1d40952a359c58499b25309abde6b9521a4037",
        }],
    },
];

pub fn build(id: &str) -> Option<&'static EngineBuild> {
    BUILDS.iter().find(|build| build.id == id)
}

/// The oldest glibc the Linux builds run with.
const GLIBC: (u32, u32) = (2, 43);
/// The oldest macOS the Mac build runs on.
const MACOS: (u32, u32) = (26, 0);

/// The build for this computer, or why there is none. `glibc` is the C library's version on
/// Linux ([`glibc_version`]).
pub fn for_hardware(
    hardware: &Hardware,
    glibc: Option<(u32, u32)>,
) -> Result<&'static EngineBuild, String> {
    match hardware.os {
        Os::Macos if !hardware.arm64 => {
            return Err("Image generation needs a Mac with Apple silicon.".into());
        }
        Os::Macos => {
            if let Some(version) = hardware.os_version.filter(|version| *version < MACOS) {
                return Err(format!(
                    "The image engine needs macOS {} or newer; this Mac has macOS {}.{}.",
                    MACOS.0, version.0, version.1
                ));
            }
        }
        Os::Linux => match glibc {
            Some(version) if version < GLIBC => {
                return Err(format!(
                    "The image engine's Linux builds need glibc {}.{} or newer (Ubuntu 26.04); \
                     this system has {}.{}.",
                    GLIBC.0, GLIBC.1, version.0, version.1
                ));
            }
            None => {
                return Err("The image engine's Linux builds need glibc (not found).".into());
            }
            Some(_) => {}
        },
        Os::Windows => {}
    }
    hardware
        .platforms()
        .iter()
        .find_map(|(platform, _)| BUILDS.iter().find(|build| build.platform == platform))
        .ok_or_else(|| "There is no build of the image engine for this computer yet.".into())
}

/// The C library's version on Linux (`ldd --version`'s first line ends with it).
pub fn glibc_version() -> Option<(u32, u32)> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let output = platform::command("ldd").arg("--version").output().ok()?;
    parse_glibc(&String::from_utf8_lossy(&output.stdout))
}

fn parse_glibc(text: &str) -> Option<(u32, u32)> {
    let line = text.lines().next()?;
    let version = line.split_whitespace().last()?;
    let mut parts = version.split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// The server's program in `bin`.
pub fn server_program(bin: &Path) -> PathBuf {
    bin.join(if cfg!(windows) {
        "sd-server.exe"
    } else {
        "sd-server"
    })
}

/// Unpacks `build`'s archives, downloaded into `dir`, to `dir/bin` (once), and returns that
/// folder.
pub fn unpack(dir: &Path, build: &EngineBuild) -> io::Result<PathBuf> {
    let bin = EngineBuild::bin_dir(dir);
    if server_program(&bin).is_file() {
        return Ok(bin);
    }
    let partial = dir.join("bin.partial");
    if partial.exists() {
        fs::remove_dir_all(&partial)?;
    }
    fs::create_dir_all(&partial)?;
    for archive in build.archives {
        extract(&dir.join(archive.name), &partial)?;
    }
    if !server_program(&partial).is_file() {
        return Err(io::Error::other(
            "the engine's archive has no sd-server program",
        ));
    }
    if bin.exists() {
        fs::remove_dir_all(&bin)?;
    }
    fs::rename(&partial, &bin)?;
    Ok(bin)
}

/// Extracts the zip archive `path` into `to`, keeping Unix permissions and refusing entries that
/// would land outside it.
fn extract(path: &Path, to: &Path) -> io::Result<()> {
    let file = fs::File::open(path)?;
    let mut zip = zip::ZipArchive::new(file).map_err(io::Error::other)?;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(io::Error::other)?;
        let Some(name) = entry.enclosed_name() else {
            continue;
        };
        let target = to.join(name);
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = fs::File::create(&target)?;
        io::copy(&mut entry, &mut out)?;
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(&target, fs::Permissions::from_mode(mode & 0o755))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{BUILDS, parse_glibc};

    #[test]
    fn builds_are_pinned() {
        for build in BUILDS {
            assert!(build.id.ends_with(build.platform), "{}", build.id);
            for archive in build.archives {
                assert_eq!(archive.sha256.len(), 64);
                assert!(archive.size > 0);
                assert!(archive.url().contains(super::RELEASE));
            }
        }
    }

    #[test]
    fn reads_the_glibc_version() {
        assert_eq!(
            parse_glibc("ldd (Ubuntu GLIBC 2.39-0ubuntu8.4) 2.39\nCopyright"),
            Some((2, 39))
        );
        assert_eq!(parse_glibc("ldd (GNU libc) 2.43"), Some((2, 43)));
        assert_eq!(parse_glibc(""), None);
    }
}

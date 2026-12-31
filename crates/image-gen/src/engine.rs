//! The engine that makes the pictures: [stable-diffusion.cpp](https://github.com/leejet/stable-diffusion.cpp)
//! (MIT), from its own release builds, one per kind of computer. Like the models, it is
//! downloaded on request: each archive pinned and checked against the SHA-256 GitHub records
//! for it.
//!
//! Intel Macs have no upstream build: theirs is built from the same commit by Pistachio's
//! `.github/workflows/image-engine.yml` (macOS 11 and newer, on the processor, with every CPU
//! variant ggml has) and downloaded from Pistachio's own pre-release ([`Host::Pistachio`]).
//!
//! The upstream builds need a recent system: macOS 26 (the Apple silicon build's minimum), and on
//! Linux glibc 2.39 (built on Ubuntu 24.04). Windows builds have no such limit; the CPU one picks its kernels at
//! run time, from SSE4.2 to AVX-512.

use i18n::{mark, tr};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use local_models::hardware::{Hardware, Os};

/// The release every build comes from.
pub const RELEASE: &str = "master-1352-400a530";
/// Its commit.
pub const COMMIT: &str = "400a53052b71177602590abfb33f8a39829d7d0a";

/// Where an archive is downloaded from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Host {
    /// stable-diffusion.cpp's own release.
    Upstream,
    /// Pistachio's pre-release `image-engine-<RELEASE>`, for computers upstream has no build
    /// for (Intel Macs): the same commit, built by `.github/workflows/image-engine.yml`.
    Pistachio,
}

/// One archive of a build.
#[derive(Debug)]
pub struct Archive {
    pub name: &'static str,
    pub size: u64,
    pub sha256: &'static str,
    pub host: Host,
}

impl Archive {
    pub fn url(&self) -> String {
        match self.host {
            Host::Upstream => format!(
                "https://github.com/leejet/stable-diffusion.cpp/releases/download/{RELEASE}/{}",
                self.name
            ),
            Host::Pistachio => format!(
                "https://github.com/seba2390/pistachio/releases/download/image-engine-{RELEASE}/{}",
                self.name
            ),
        }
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
        id: "sd-1352-macos-arm64-metal",
        platform: "macos-arm64-metal",
        runs_on: mark!("Apple silicon's graphics (Metal)"),
        archives: &[Archive {
            name: "sd-master-400a530-bin-Darwin-macOS-26.7.3-arm64.zip",
            size: 49_982_121,
            sha256: "102e391f5a3cebfba1c31aa78d00bf3f26a6f5fcb013e5100797234af396a904",
            host: Host::Upstream,
        }],
    },
    EngineBuild {
        id: "sd-1352-macos-x64-cpu",
        platform: "macos-x64-cpu",
        runs_on: mark!("the processor"),
        archives: &[Archive {
            name: "sd-master-400a530-bin-Darwin-macOS-11.0-x86_64.zip",
            size: 28_999_613,
            sha256: "d8a8d75636f460760700d2bc65215d6e8a4d900e908a8df8006860346bf08601",
            host: Host::Pistachio,
        }],
    },
    EngineBuild {
        id: "sd-1352-windows-x64-cuda",
        platform: "windows-x64-cuda",
        runs_on: mark!("the NVIDIA graphics card (CUDA 12)"),
        archives: &[
            Archive {
                name: "sd-master-400a530-bin-win-cuda12-x64.zip",
                size: 469_140_199,
                sha256: "5418d1f04722f90dcbe6355371769899b677ada42e02af088ad62c6f86093b54",
                host: Host::Upstream,
            },
            Archive {
                name: "cudart-sd-bin-win-cu12-x64.zip",
                size: 563_452_046,
                sha256: "fe20366827d357c00797eebb58244dddab7fd9a348d70090c3871004c320f38d",
                host: Host::Upstream,
            },
        ],
    },
    EngineBuild {
        id: "sd-1352-windows-x64-vulkan",
        platform: "windows-x64-vulkan",
        runs_on: mark!("the graphics card (Vulkan)"),
        archives: &[Archive {
            name: "sd-master-400a530-bin-win-vulkan-x64.zip",
            size: 23_999_917,
            sha256: "8deed846e8ca3d3aff009f64bbde37b23719b9484e8fd091382640bfecce694a",
            host: Host::Upstream,
        }],
    },
    EngineBuild {
        id: "sd-1352-windows-x64-cpu",
        platform: "windows-x64-cpu",
        runs_on: mark!("the processor"),
        archives: &[Archive {
            name: "sd-master-400a530-bin-win-cpu-x64.zip",
            size: 21_088_491,
            sha256: "3e33a8c40f7527dcf2a9e0942f44df200529badc1ba7e747c3bc023dcd7e4be0",
            host: Host::Upstream,
        }],
    },
    EngineBuild {
        id: "sd-1352-linux-x64-vulkan",
        platform: "linux-x64-vulkan",
        runs_on: mark!("the graphics card (Vulkan)"),
        archives: &[Archive {
            name: "sd-master-400a530-bin-Linux-Ubuntu-24.04-x86_64-vulkan.zip",
            size: 40_653_433,
            sha256: "62a5d3f3913ec80cda499c2d2bd52e6d2e49eff6aa021dfbb2a5aa2bb8193d61",
            host: Host::Upstream,
        }],
    },
    EngineBuild {
        id: "sd-1352-linux-x64-cpu",
        platform: "linux-x64-cpu",
        runs_on: mark!("the processor"),
        archives: &[Archive {
            name: "sd-master-400a530-bin-Linux-Ubuntu-24.04-x86_64.zip",
            size: 35_499_266,
            sha256: "d4ea6a1a1e3d98ae55efb136ea62c1e86406547896766fc14dd75cc75e9393dd",
            host: Host::Upstream,
        }],
    },
];

pub fn build(id: &str) -> Option<&'static EngineBuild> {
    BUILDS.iter().find(|build| build.id == id)
}

/// The oldest glibc the Linux builds run with.
const GLIBC: (u32, u32) = (2, 39);
/// The oldest macOS the Apple silicon build runs on.
const MACOS: (u32, u32) = (26, 0);

/// The build for this computer, or why there is none. `glibc` is the C library's version on
/// Linux ([`glibc_version`]).
pub fn for_hardware(
    hardware: &Hardware,
    glibc: Option<(u32, u32)>,
) -> Result<&'static EngineBuild, String> {
    match hardware.os {
        // Intel Macs: Pistachio's own build, from macOS 11 like the app.
        Os::Macos if !hardware.arm64 => {}
        Os::Macos => {
            if let Some(version) = hardware.os_version.filter(|version| *version < MACOS) {
                return Err(tr!(
                    "The image engine needs macOS {} or newer; this Mac has macOS {}.{}.",
                    MACOS.0,
                    version.0,
                    version.1
                ));
            }
        }
        Os::Linux => match glibc {
            Some(version) if version < GLIBC => {
                return Err(tr!(
                    "The image engine's Linux builds need glibc {}.{} or newer (Ubuntu 24.04); \
                     this system has {}.{}.",
                    GLIBC.0,
                    GLIBC.1,
                    version.0,
                    version.1
                ));
            }
            None => {
                return Err(tr!("The image engine's Linux builds need glibc (not found).").into());
            }
            Some(_) => {}
        },
        Os::Windows => {}
    }
    hardware
        .platforms()
        .iter()
        .find_map(|(platform, _)| BUILDS.iter().find(|build| build.platform == platform))
        .ok_or_else(|| tr!("There is no build of the image engine for this computer yet.").into())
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

    fn mac(arm64: bool, version: (u32, u32)) -> local_models::hardware::Hardware {
        local_models::hardware::Hardware {
            os: local_models::hardware::Os::Macos,
            arm64,
            os_version: Some(version),
            cpu: String::new(),
            apple: None,
            gpu_cores: None,
            ram: 16_000_000_000,
            gpu: None,
            avx512: false,
            free_disk: None,
            tools: vec![],
        }
    }

    /// Intel Macs get Pistachio's own build, on any macOS the app runs on; Apple silicon
    /// upstream's, from macOS 26.
    #[test]
    fn each_mac_gets_its_build() {
        let intel = super::for_hardware(&mac(false, (11, 7)), None).unwrap();
        assert_eq!(intel.platform, "macos-x64-cpu");
        assert!(
            intel
                .archives
                .iter()
                .all(|a| a.host == super::Host::Pistachio)
        );
        assert!(
            intel.archives[0].url().starts_with(
                "https://github.com/seba2390/pistachio/releases/download/image-engine-"
            )
        );
        let silicon = super::for_hardware(&mac(true, (26, 1)), None).unwrap();
        assert_eq!(silicon.platform, "macos-arm64-metal");
        assert!(super::for_hardware(&mac(true, (15, 7)), None).is_err());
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

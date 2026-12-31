//! What is downloaded: pinned versions and checksums. `script/update-searxng.sh` moves uv's.

pub const UV_VERSION: &str = "0.14.0";
/// uv knows the checksums of the Pythons it downloads.
pub const PYTHON_VERSION: &str = "3.13.18";

/// What differs between computers.
#[derive(Debug, PartialEq, Eq)]
pub struct Platform {
    /// As in the name of uv's archive.
    pub target: &'static str,
    pub uv_sha256: &'static str,
    /// Download sizes in bytes; the last is only shown.
    pub uv_size: u64,
    pub python_size: u64,
}

pub static PLATFORMS: &[Platform] = &[
    Platform {
        target: "aarch64-apple-darwin",
        uv_sha256: "9f29a3f22aff771cb5695eb5e3f77e359177e6d09ea0278b0aa3928ec6b63fb1",
        uv_size: 14_761_448,
        python_size: 25_479_437,
    },
    Platform {
        target: "x86_64-apple-darwin",
        uv_sha256: "07fdb9ee2c47f75a690aa112499a47795d16f4d4c6003e1fb039d129a7f75f45",
        uv_size: 17_705_571,
        python_size: 25_250_783,
    },
    Platform {
        target: "x86_64-unknown-linux-gnu",
        uv_sha256: "5ef099434875a9c9178db4c6d058b829f9b0619aaf9258ee38dec848acc216b9",
        uv_size: 17_300_110,
        python_size: 35_596_130,
    },
    Platform {
        target: "aarch64-unknown-linux-gnu",
        uv_sha256: "8c02faed8eca1fba99194a9ee56c4795ff78d894bb28559cc2898257d7a88fef",
        uv_size: 16_372_297,
        python_size: 29_683_231,
    },
];

/// This computer's; `None` where there is none (Windows, and Linux without glibc).
pub fn platform() -> Option<&'static Platform> {
    let system = if cfg!(target_os = "macos") {
        "apple-darwin"
    } else if cfg!(all(target_os = "linux", target_env = "gnu")) {
        "unknown-linux-gnu"
    } else {
        return None;
    };
    let target = format!("{}-{system}", std::env::consts::ARCH);
    PLATFORMS.iter().find(|platform| platform.target == target)
}

impl Platform {
    pub fn uv_url(&self) -> String {
        format!(
            "https://github.com/astral-sh/uv/releases/download/{UV_VERSION}/uv-{}.tar.gz",
            self.target
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uv_is_pinned() {
        for platform in PLATFORMS {
            assert_eq!(platform.uv_sha256.len(), 64);
            assert!(platform.uv_sha256.chars().all(|c| c.is_ascii_hexdigit()));
            let name = format!("uv-{}.tar.gz", platform.target);
            assert!(platform.uv_url().ends_with(&name));
        }
    }

    #[test]
    fn macos_and_linux_have_a_platform() {
        assert_eq!(
            platform().is_some(),
            cfg!(any(target_os = "macos", target_os = "linux"))
        );
    }
}

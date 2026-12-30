//! Release metadata is fetched only on request, from the publishers' fixed endpoints.
use python_env::InstallError;
use python_env::io;
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

/// Which version a downloaded program is, in its folder.
const VERSION_FILE: &str = ".pistachio-version";

pub(crate) const MAX_ARCHIVE: u64 = 64 * 1024 * 1024;
pub(crate) const MAX_UNPACKED: u64 = 256 * 1024 * 1024;

pub(crate) fn failed(message: impl Into<String>) -> InstallError {
    InstallError::Failed(message.into())
}

pub(crate) fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent("pistachio")
        .max_redirects(0)
        .build()
        .new_agent()
}

pub(crate) fn json(url: &str) -> Result<Value, InstallError> {
    let mut response = agent()
        .get(url)
        .header("Cache-Control", "no-cache")
        .call()
        .map_err(|e| failed(format!("{url}: {e}")))?;
    let body = response
        .body_mut()
        .with_config()
        .limit(2 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| failed(format!("{url}: {e}")))?;
    serde_json::from_str(&body).map_err(|e| failed(format!("{url}: {e}")))
}

/// The upstream stable versions use three numeric components. Reject path syntax and pre-releases.
pub(crate) fn stable_version(version: &str) -> bool {
    let parts: Vec<_> = version.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.len() <= 10
                && p.bytes().all(|b| b.is_ascii_digit())
                && (p.len() == 1 || !p.starts_with('0'))
        })
}

pub(crate) fn size(value: &Value, limit: u64) -> Option<u64> {
    value.as_u64().filter(|n| *n > 0 && *n <= limit)
}

pub(crate) fn sha256(value: &Value) -> Option<String> {
    let hash = value.as_str()?.strip_prefix("sha256:")?;
    (hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| hash.to_ascii_lowercase())
}

/// The version of the program downloaded into `root`; `None` for one from before it was kept.
pub fn installed(root: &Path) -> Option<String> {
    let version = std::fs::read_to_string(root.join("app").join(VERSION_FILE)).ok()?;
    Some(version.trim().to_owned())
}

/// Puts the finished folder `app` with the program's `version` into `root`, in the place of an
/// older one.
pub(crate) fn put_app(app: &Path, version: &str, root: &Path) -> Result<(), InstallError> {
    let file = app.join(VERSION_FILE);
    std::fs::write(&file, version).map_err(io("Writing", &file))?;
    put(app, &root.join("app"))
}

/// Moves the finished folder `from` to `to`, in the place of one that is there. That one stays as
/// it was when it can't be replaced, such as while Windows runs a program in it.
pub(crate) fn put(from: &Path, to: &Path) -> Result<(), InstallError> {
    let old = to.with_extension("old");
    python_env::remove(&old).map_err(io("Deleting", &old))?;
    let replaces = to.exists();
    if replaces {
        std::fs::rename(to, &old).map_err(io("Replacing", to))?;
    }
    if let Err(error) = std::fs::rename(from, to) {
        if replaces {
            let _ = std::fs::rename(&old, to);
        }
        return Err(io("Writing", to)(error));
    }
    // One that can't be deleted yet is deleted by the next update.
    let _ = python_env::remove(&old);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_takes_the_place_of_the_older_one_or_leaves_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        std::fs::create_dir(&root).unwrap();
        assert_eq!(installed(&root), None);
        for version in ["1.0.0", "1.1.0"] {
            let app = dir.path().join("new");
            std::fs::create_dir(&app).unwrap();
            std::fs::write(app.join(version), "").unwrap();
            put_app(&app, version, &root).unwrap();
            assert_eq!(installed(&root).as_deref(), Some(version));
        }
        assert!(!root.join("app/1.0.0").exists() && !root.join("app.old").exists());
        // Nothing to put there: what is there stays.
        assert!(put(&dir.path().join("none"), &root.join("app")).is_err());
        assert_eq!(installed(&root).as_deref(), Some("1.1.0"));
    }
}

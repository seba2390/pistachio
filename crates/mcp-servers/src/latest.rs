//! Release metadata is fetched only on request, from the publishers' fixed endpoints.
use python_env::InstallError;
use serde_json::Value;
use std::time::Duration;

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

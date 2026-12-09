//! The HTTP agent for Google's APIs, and reading their answers and errors.

use std::time::Duration;

use serde::de::DeserializeOwned;
use ureq::Body;
use ureq::http::Response;

/// The most a JSON answer may be (a long folder listing is a few MB at most).
const MAX_JSON: u64 = 32 * 1024 * 1024;

pub(crate) fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(90)))
        // Google's error answers carry the reason: read them instead of failing on the status.
        .http_status_as_error(false)
        .build()
        .new_agent()
}

/// An error answer from Google.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    pub status: u16,
    /// Google's short reason (`invalid_grant`, `notFound`, `PERMISSION_DENIED`...), or empty.
    pub reason: String,
    pub message: String,
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = if self.message.is_empty() {
            &self.reason
        } else {
            &self.message
        };
        write!(f, "Google answered {}: {message}", self.status)
    }
}

impl std::error::Error for ApiError {}

impl ApiError {
    /// Reads both of Google's error shapes: OAuth's `{"error": "...", "error_description": "..."}`
    /// and the APIs' `{"error": {"message": "...", "errors": [{"reason": "..."}], "status": "..."}}`.
    pub(crate) fn parse(status: u16, body: &str) -> Self {
        let json: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
        let text = |value: &serde_json::Value| value.as_str().unwrap_or_default().to_owned();
        let (reason, message) = match &json["error"] {
            serde_json::Value::String(reason) => (reason.clone(), text(&json["error_description"])),
            error @ serde_json::Value::Object(_) => {
                let reason = error["errors"][0]["reason"]
                    .as_str()
                    .or_else(|| error["status"].as_str())
                    .unwrap_or_default()
                    .to_owned();
                (reason, text(&error["message"]))
            }
            _ => (String::new(), body.trim().chars().take(300).collect()),
        };
        Self {
            status,
            reason,
            message,
        }
    }
}

/// The body of a successful answer, or the error Google gave.
pub(crate) fn text(response: Result<Response<Body>, ureq::Error>) -> anyhow::Result<String> {
    let mut response = response?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_JSON)
        .read_to_string()?;
    if response.status().is_success() {
        Ok(body)
    } else {
        Err(ApiError::parse(status, &body).into())
    }
}

/// A successful answer read as `T`, or the error Google gave.
pub(crate) fn json<T: DeserializeOwned>(
    response: Result<Response<Body>, ureq::Error>,
) -> anyhow::Result<T> {
    Ok(serde_json::from_str(&text(response)?)?)
}

/// `error`'s Google error, if it is one.
pub(crate) fn api_error(error: &anyhow::Error) -> Option<&ApiError> {
    error.downcast_ref::<ApiError>()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn reads_oauth_errors() {
        let error = ApiError::parse(
            400,
            r#"{"error": "invalid_grant", "error_description": "Token has been expired or revoked."}"#,
        );
        assert_eq!(error.reason, "invalid_grant");
        assert_eq!(error.message, "Token has been expired or revoked.");
    }

    #[test]
    fn reads_api_errors() {
        let error = ApiError::parse(
            404,
            r#"{"error": {"code": 404, "message": "File not found: x.", "errors": [{"reason": "notFound"}], "status": "NOT_FOUND"}}"#,
        );
        assert_eq!(error.reason, "notFound");
        assert_eq!(error.message, "File not found: x.");
        let error = ApiError::parse(
            403,
            r#"{"error": {"message": "No", "status": "PERMISSION_DENIED"}}"#,
        );
        assert_eq!(error.reason, "PERMISSION_DENIED");
    }

    #[test]
    fn keeps_other_bodies_short() {
        let error = ApiError::parse(502, &"x".repeat(1000));
        assert_eq!(error.message.len(), 300);
        assert_eq!(
            error.to_string(),
            format!("Google answered 502: {}", "x".repeat(300))
        );
    }
}

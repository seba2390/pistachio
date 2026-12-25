//! Google for shared projects: signing in from the desktop ([`oauth`]), keeping the signed-in
//! account ([`account`]), the Google Drive calls a shared project makes ([`drive`]), and
//! Pistachio's own invitation email, sent from the inviter's Gmail ([`gmail`]).
//!
//! There is no server of Pistachio's own in between: the app talks to Google directly, as the
//! "Desktop app" OAuth client of the Pistachio project in Google Cloud. A shared project is a
//! folder in its owner's Drive, shared with the members it invites.

use i18n::tr;

pub mod account;
pub mod drive;
pub mod gmail;
mod http;
pub mod oauth;

pub use account::{Account, AccountFile, Session};
pub use drive::Drive;
pub use gmail::Gmail;
pub use http::ApiError;

/// The environment variable (at build time, or at run time for a local build) with the client id.
pub const CLIENT_ID_VAR: &str = "PISTACHIO_GOOGLE_CLIENT_ID";
/// The same for the client secret.
pub const CLIENT_SECRET_VAR: &str = "PISTACHIO_GOOGLE_CLIENT_SECRET";

/// The OAuth client Pistachio signs in as.
///
/// A desktop app's client secret is not a secret (Google says so: anyone can read it from the
/// app), so it is built in; the release reads both from the repository's secrets only to keep
/// them out of the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    pub id: String,
    pub secret: String,
}

impl Client {
    /// The client built into this binary, or for a build without one, the one in the
    /// environment. `None` when there is neither: then sharing is unavailable.
    pub fn configured() -> Option<Self> {
        Some(Self {
            id: pick(option_env!("PISTACHIO_GOOGLE_CLIENT_ID"), CLIENT_ID_VAR)?,
            secret: pick(
                option_env!("PISTACHIO_GOOGLE_CLIENT_SECRET"),
                CLIENT_SECRET_VAR,
            )?,
        })
    }
}

fn pick(built: Option<&'static str>, var: &str) -> Option<String> {
    built
        .map(str::to_owned)
        .or_else(|| std::env::var(var).ok())
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// Hands out a valid access token for Google's APIs (refreshing it when it runs out).
pub trait TokenSource: Send + Sync {
    fn access_token(&self) -> anyhow::Result<String>;
}

/// The account was signed out at Google (access removed, password changed, or the refresh token
/// expired): signing in again is the only way on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignedOut;

impl std::fmt::Display for SignedOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(tr!("Google signed this account out; sign in again"))
    }
}

impl std::error::Error for SignedOut {}

/// Whether `error` (from any call here) means the account must sign in again.
pub fn is_signed_out(error: &anyhow::Error) -> bool {
    error.downcast_ref::<SignedOut>().is_some()
}

/// Whether `error` (from any call here) means Google couldn't be reached at all: no network, a
/// name that didn't resolve, a timeout. Google's own refusals are not.
pub fn is_unreachable(error: &anyhow::Error) -> bool {
    error
        .chain()
        .any(|cause| cause.downcast_ref::<ureq::Error>().is_some())
}

#[cfg(test)]
mod unreachable_tests {
    use super::{is_signed_out, is_unreachable};

    #[test]
    fn tells_an_unreachable_google_from_its_refusals() {
        let offline = anyhow::Error::from(ureq::Error::HostNotFound).context("listing a folder");
        assert!(is_unreachable(&offline));
        assert!(!is_signed_out(&offline));
        let refused = anyhow::Error::from(crate::http::ApiError {
            status: 404,
            reason: "notFound".into(),
            message: "File not found".into(),
        });
        assert!(!is_unreachable(&refused));
    }
}

//! The signed-in Google account: saved (its refresh token, readable only by the user) so that
//! Pistachio stays signed in, and a [`Session`] that hands out access tokens.

use i18n::tr;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use serde::{Deserialize, Serialize};

use crate::oauth::{self, SignIn};
use crate::{Client, TokenSource};

/// An access token is renewed this long before it runs out.
const RENEW_BEFORE: Duration = Duration::from_secs(120);

/// The account Pistachio is signed in to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub email: String,
    #[serde(default)]
    pub name: String,
    pub refresh_token: String,
    /// They said no to Pistachio sending invitations from their Gmail: Google Drive sends them,
    /// and Pistachio doesn't ask again (until they sign in again).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gmail_declined: bool,
}

impl Account {
    /// The name to show: the account's name, else its email.
    pub fn label(&self) -> &str {
        if self.name.trim().is_empty() {
            &self.email
        } else {
            &self.name
        }
    }
}

/// Where the account is saved: `<app dir>/google/account.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountFile {
    path: PathBuf,
}

impl AccountFile {
    pub fn in_app_dir(dir: &Path) -> Self {
        Self {
            path: dir.join("google").join("account.json"),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The saved account; `None` when signed out (or the file can't be read).
    pub fn load(&self) -> Option<Account> {
        let text = std::fs::read_to_string(&self.path).ok()?;
        serde_json::from_str(&text)
            .inspect_err(|error| log::warn!("can't read {}: {error}", self.path.display()))
            .ok()
    }

    /// Saves `account`, readable only by the user.
    pub fn save(&self, account: &Account) -> io::Result<()> {
        let dir = self.path.parent().expect("the account file has a folder");
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join(format!(".account-{}.json", std::process::id()));
        let json = serde_json::to_vec_pretty(account).map_err(io::Error::other)?;
        write_private(&tmp, &json)?;
        std::fs::rename(&tmp, &self.path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
    }

    pub fn remove(&self) -> io::Result<()> {
        match std::fs::remove_file(&self.path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }
}

#[cfg(unix)]
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// On Windows the user's profile folder is already theirs alone.
#[cfg(not(unix))]
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    std::fs::write(path, bytes)
}

/// An access token, when it runs out, and the scopes it carries (space-separated).
#[derive(Debug)]
struct Access {
    token: String,
    expires: Instant,
    scope: String,
}

impl Access {
    fn new(tokens: oauth::Tokens) -> Self {
        Self {
            expires: Instant::now() + Duration::from_secs(tokens.expires_in),
            token: tokens.access_token,
            scope: tokens.scope,
        }
    }
}

/// A signed-in account, handing out access tokens for Google's APIs.
#[derive(Debug)]
pub struct Session {
    client: Client,
    account: Account,
    access: Mutex<Option<Access>>,
}

impl Session {
    /// The session for a saved account (its first access token is fetched when first needed).
    pub fn new(client: Client, account: Account) -> Self {
        Self {
            client,
            account,
            access: Mutex::new(None),
        }
    }

    /// Finishes `sign_in` (see [`SignIn::wait`]): trades the code for tokens and reads who
    /// signed in. Fails when the user didn't allow Drive on Google's consent page.
    pub fn sign_in(
        client: Client,
        sign_in: SignIn,
        timeout: Duration,
        cancelled: impl Fn() -> bool,
    ) -> anyhow::Result<Self> {
        let grant = sign_in.wait(timeout, cancelled)?;
        let tokens = oauth::exchange(&client, &grant)?;
        if !tokens.granted(oauth::DRIVE_SCOPE) {
            bail!(
                "{}",
                tr!(
                    "Google Drive access wasn't allowed, and Pistachio shares projects through it. \
                 Sign in again and allow it."
                )
            );
        }
        let refresh_token = tokens
            .refresh_token
            .clone()
            .context("Google gave no refresh token")?;
        let user = oauth::user_info(&tokens.access_token)?;
        let account = Account {
            email: user.email,
            name: user.name,
            refresh_token,
            gmail_declined: false,
        };
        Ok(Self {
            client,
            account,
            access: Mutex::new(Some(Access::new(tokens))),
        })
    }

    /// Finishes `sign_in` from [`SignIn::start_gmail`]: the same account, now also allowed to
    /// send email. [`oauth::Cancelled`] when they said no at Google.
    pub fn allow_gmail(
        &self,
        sign_in: SignIn,
        timeout: Duration,
        cancelled: impl Fn() -> bool,
    ) -> anyhow::Result<Self> {
        let grant = sign_in.wait(timeout, cancelled)?;
        let tokens = oauth::exchange(&self.client, &grant)?;
        if !tokens.granted(oauth::GMAIL_SEND_SCOPE) {
            return Err(oauth::Cancelled.into());
        }
        let user = oauth::user_info(&tokens.access_token)?;
        if !user.email.eq_ignore_ascii_case(&self.account.email) {
            bail!(
                "{}",
                tr!(
                    "Google answered for {}, not {}",
                    user.email,
                    self.account.email
                )
            );
        }
        let account = Account {
            refresh_token: tokens
                .refresh_token
                .clone()
                .unwrap_or_else(|| self.account.refresh_token.clone()),
            gmail_declined: false,
            ..self.account.clone()
        };
        Ok(Self {
            client: self.client.clone(),
            account,
            access: Mutex::new(Some(Access::new(tokens))),
        })
    }

    /// Whether the account allows `scope` (asking Google for a token if there is none yet).
    pub fn granted(&self, scope: &str) -> anyhow::Result<bool> {
        self.access_token()?;
        let access = self
            .access
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(access
            .as_ref()
            .is_some_and(|access| access.scope.split_whitespace().any(|s| s == scope)))
    }

    pub fn account(&self) -> &Account {
        &self.account
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    /// Tells Google to forget the account's tokens (best effort).
    pub fn sign_out(self) {
        if let Err(error) = oauth::revoke(&self.account.refresh_token) {
            log::info!("revoking the Google sign-in: {error:#}");
        }
    }
}

impl TokenSource for Session {
    fn access_token(&self) -> anyhow::Result<String> {
        // Held through the refresh, so that threads needing a token at once refresh it once.
        let mut access = self
            .access
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(current) = access.as_ref()
            && Instant::now() + RENEW_BEFORE < current.expires
        {
            return Ok(current.token.clone());
        }
        let tokens = oauth::refresh(&self.client, &self.account.refresh_token)?;
        let token = tokens.access_token.clone();
        *access = Some(Access::new(tokens));
        Ok(token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn account() -> Account {
        Account {
            email: "a@example.com".into(),
            name: "A".into(),
            refresh_token: "r".into(),
            gmail_declined: false,
        }
    }

    #[test]
    fn saves_loads_and_removes() {
        let dir = tempfile::tempdir().unwrap();
        let file = AccountFile::in_app_dir(dir.path());
        assert_eq!(file.load(), None);
        file.save(&account()).unwrap();
        assert_eq!(file.load(), Some(account()));
        file.remove().unwrap();
        file.remove().unwrap();
        assert_eq!(file.load(), None);
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_can_read_it() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let file = AccountFile::in_app_dir(dir.path());
        file.save(&account()).unwrap();
        let mode = std::fs::metadata(file.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn labels_by_name_else_email() {
        assert_eq!(account().label(), "A");
        assert_eq!(
            Account {
                name: " ".into(),
                ..account()
            }
            .label(),
            "a@example.com"
        );
    }

    #[test]
    fn hands_out_a_token_until_it_runs_out() {
        let client = Client {
            id: "i".into(),
            secret: "s".into(),
        };
        let session = Session::new(client, account());
        *session.access.lock().unwrap() = Some(Access {
            token: "token".into(),
            expires: Instant::now() + Duration::from_secs(3600),
            scope: format!("{} {}", oauth::DRIVE_SCOPE, oauth::GMAIL_SEND_SCOPE),
        });
        assert_eq!(session.access_token().unwrap(), "token");
        assert!(session.granted(oauth::GMAIL_SEND_SCOPE).unwrap());
        assert!(!session.granted("email").unwrap());
    }

    #[test]
    fn reads_accounts_saved_before_gmail() {
        let saved = r#"{"email": "a@example.com", "name": "A", "refresh_token": "r"}"#;
        let account: Account = serde_json::from_str(saved).unwrap();
        assert_eq!(account, self::account());
        assert!(!serde_json::to_string(&account).unwrap().contains("gmail"));
    }
}

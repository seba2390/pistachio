//! The signed-in Google account: saved (its refresh token, readable only by the user) so that
//! Pistachio stays signed in, and a [`Session`] that hands out access tokens.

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

/// A signed-in account, handing out access tokens for Google's APIs.
#[derive(Debug)]
pub struct Session {
    client: Client,
    account: Account,
    access: Mutex<Option<(String, Instant)>>,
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
                "Google Drive access wasn't allowed, and Pistachio shares projects through it. \
                 Sign in again and allow it."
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
        };
        let expires = Instant::now() + Duration::from_secs(tokens.expires_in);
        Ok(Self {
            client,
            account,
            access: Mutex::new(Some((tokens.access_token, expires))),
        })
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
        if let Some((token, expires)) = access.as_ref()
            && Instant::now() + RENEW_BEFORE < *expires
        {
            return Ok(token.clone());
        }
        let tokens = oauth::refresh(&self.client, &self.account.refresh_token)?;
        let expires = Instant::now() + Duration::from_secs(tokens.expires_in);
        *access = Some((tokens.access_token.clone(), expires));
        Ok(tokens.access_token)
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
        let later = Instant::now() + Duration::from_secs(3600);
        *session.access.lock().unwrap() = Some(("token".into(), later));
        assert_eq!(session.access_token().unwrap(), "token");
    }
}

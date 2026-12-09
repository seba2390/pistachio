//! Google Drive for desktop on this computer: where it keeps the user's Drive, and under which
//! Google account.
//!
//! Shared projects live in the user's Drive, and Drive for desktop syncs them; Pistachio only
//! reads and writes ordinary files there (see `docs/design/shared-projects.md`).
//!
//! - macOS: every signed-in account is a folder `~/Library/CloudStorage/GoogleDrive-<email>/`,
//!   with the Drive itself in `My Drive/` inside it.
//! - Windows: Drive for desktop mounts a drive (`G:` by default) with `My Drive\` at its root;
//!   the account doesn't show in the path.
//! - Linux: Google makes no Drive for desktop, so there is none.

use std::path::{Path, PathBuf};

/// The folder in the user's Drive that holds their shared projects, and shortcuts to the ones
/// shared with them.
pub const PISTACHIO_FOLDER: &str = "Pistachio";

/// The name of the Drive's own folder ("My Drive") in each account's folder.
const MY_DRIVE: &str = "My Drive";

/// macOS: the prefix of each account's folder in `~/Library/CloudStorage`.
const ACCOUNT_PREFIX: &str = "GoogleDrive-";

/// One Google account's Drive, as Drive for desktop keeps it on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveRoot {
    /// The Google account (its email), when the path tells it.
    pub account: Option<String>,
    /// Its "My Drive" folder.
    pub my_drive: PathBuf,
}

impl DriveRoot {
    /// `My Drive/Pistachio`: the user's shared projects, and shortcuts to others'.
    pub fn projects_dir(&self) -> PathBuf {
        self.my_drive.join(PISTACHIO_FOLDER)
    }
}

/// The Drives that Drive for desktop keeps on this computer (none when it isn't installed or
/// nobody is signed in to it).
pub fn roots() -> Vec<DriveRoot> {
    if cfg!(target_os = "macos") {
        dirs::home_dir().map_or_default(|home| {
            roots_in_cloud_storage(&home.join("Library").join("CloudStorage"))
        })
    } else if cfg!(windows) {
        let drives = ('D'..='Z').map(|letter| PathBuf::from(format!("{letter}:\\")));
        roots_on_drives(drives)
    } else {
        Vec::new()
    }
}

/// macOS: the accounts' Drives in `cloud_storage` (`~/Library/CloudStorage`), by email.
pub fn roots_in_cloud_storage(cloud_storage: &Path) -> Vec<DriveRoot> {
    let Ok(entries) = std::fs::read_dir(cloud_storage) else {
        return Vec::new();
    };
    let mut roots: Vec<DriveRoot> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let account = name.strip_prefix(ACCOUNT_PREFIX)?;
            let my_drive = entry.path().join(MY_DRIVE);
            my_drive.is_dir().then(|| DriveRoot {
                account: account.contains('@').then(|| account.to_owned()),
                my_drive,
            })
        })
        .collect();
    roots.sort_by(|a, b| a.my_drive.cmp(&b.my_drive));
    roots
}

/// Windows: the mounted drives among `drives` that have a "My Drive" folder at their root.
pub fn roots_on_drives(drives: impl Iterator<Item = PathBuf>) -> Vec<DriveRoot> {
    drives
        .map(|drive| drive.join(MY_DRIVE))
        .filter(|my_drive| my_drive.is_dir())
        .map(|my_drive| DriveRoot {
            account: None,
            my_drive,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn finds_each_accounts_drive_on_macos() {
        let dir = tempfile::tempdir().unwrap();
        let storage = dir.path();
        for folder in [
            "GoogleDrive-ann@example.com/My Drive",
            "GoogleDrive-bo@example.org/My Drive",
            // Still being set up: no Drive yet.
            "GoogleDrive-new@example.com",
            "OneDrive-Personal/Documents",
            "Dropbox",
        ] {
            std::fs::create_dir_all(storage.join(folder)).unwrap();
        }
        let roots = roots_in_cloud_storage(storage);
        assert_eq!(
            roots,
            [
                DriveRoot {
                    account: Some("ann@example.com".to_owned()),
                    my_drive: storage.join("GoogleDrive-ann@example.com/My Drive"),
                },
                DriveRoot {
                    account: Some("bo@example.org".to_owned()),
                    my_drive: storage.join("GoogleDrive-bo@example.org/My Drive"),
                },
            ]
        );
        assert_eq!(
            roots[0].projects_dir(),
            storage.join("GoogleDrive-ann@example.com/My Drive/Pistachio")
        );
        assert_eq!(roots_in_cloud_storage(&storage.join("missing")), []);
    }

    #[test]
    fn finds_mounted_drives_on_windows() {
        let dir = tempfile::tempdir().unwrap();
        let g = dir.path().join("G");
        let h = dir.path().join("H");
        std::fs::create_dir_all(g.join("My Drive")).unwrap();
        std::fs::create_dir_all(&h).unwrap();
        let roots = roots_on_drives([g.clone(), h].into_iter());
        assert_eq!(
            roots,
            [DriveRoot {
                account: None,
                my_drive: g.join("My Drive"),
            }]
        );
    }
}

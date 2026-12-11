//! Which paths a request may name: relative, `/`-separated, and only names any system keeps as
//! they are. Hidden names (a leading `.`) are refused too: they are the server's own (uploads on
//! their way), and Pistachio doesn't sync them.

use crate::protocol::{ErrorCode, ServerError};

/// The longest name of one file or folder.
const MAX_NAME: usize = 255;
/// The longest path.
const MAX_PATH: usize = 4096;
/// The most folders deep.
const MAX_DEPTH: usize = 64;

/// The parts of `path` (`""` is the project's top folder: no parts), or why it can't be used.
pub fn parts(path: &str) -> Result<Vec<&str>, ServerError> {
    if path.is_empty() {
        return Ok(Vec::new());
    }
    if path.len() > MAX_PATH {
        return Err(invalid("the path is too long"));
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() > MAX_DEPTH {
        return Err(invalid("the path is too deep"));
    }
    for part in &parts {
        check_name(part)?;
    }
    Ok(parts)
}

/// Whether `name` can be one file or folder's name.
pub fn check_name(name: &str) -> Result<(), ServerError> {
    if name.is_empty() {
        return Err(invalid("a name is empty"));
    }
    if name.len() > MAX_NAME {
        return Err(invalid("a name is too long"));
    }
    if name.starts_with('.') {
        return Err(invalid("names may not start with a dot"));
    }
    // Windows drops trailing dots and spaces, which would make two names one.
    if name.ends_with(' ') || name.ends_with('.') {
        return Err(invalid("names may not end with a space or a dot"));
    }
    if name.chars().any(|c| {
        c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
    }) {
        return Err(invalid("a name has a character that isn't allowed"));
    }
    // Names Windows keeps for devices, with any extension.
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let reserved = ["CON", "PRN", "AUX", "NUL"]
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device))
        || ["COM", "LPT"].iter().any(|device| {
            stem.len() == 4
                && stem[..3].eq_ignore_ascii_case(device)
                && stem.as_bytes()[3].is_ascii_digit()
        });
    if reserved {
        return Err(invalid("that name is reserved on Windows"));
    }
    Ok(())
}

fn invalid(message: &str) -> ServerError {
    ServerError::new(ErrorCode::Invalid, message)
}

/// `parent/name`, or `name` in the top folder.
pub fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{parent}/{name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_plain_relative_paths() {
        assert_eq!(parts("").unwrap(), Vec::<&str>::new());
        assert_eq!(
            parts("artifacts/plot 1.png").unwrap(),
            ["artifacts", "plot 1.png"]
        );
        assert_eq!(parts("æøå/notes.md").unwrap(), ["æøå", "notes.md"]);
    }

    #[test]
    fn refuses_what_could_lead_out_or_clash() {
        for bad in [
            "..",
            "a/../b",
            "./a",
            "/etc/passwd",
            "a//b",
            "a/",
            "a\\..\\b",
            "C:/x",
            "a\0b",
            ".ssh/id_ed25519",
            "a/.upload-1",
            "con",
            "Nul.txt",
            "lpt1",
            "COM9.log",
            "trailing.",
            "trailing ",
            "a\nb",
        ] {
            assert!(parts(bad).is_err(), "{bad:?}");
        }
        assert!(parts(&"a/".repeat(70)).is_err());
        assert!(parts(&"x".repeat(256)).is_err());
        // Close to a reserved name is fine.
        assert!(parts("console.txt").is_ok());
        assert!(parts("com10").is_ok());
    }

    #[test]
    fn joins() {
        assert_eq!(join("", "a"), "a");
        assert_eq!(join("a/b", "c"), "a/b/c");
    }
}

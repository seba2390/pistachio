//! Text formatting helpers for the views.

use i18n::tr;
use std::path::{MAIN_SEPARATOR, Path};
use std::time::{Duration, SystemTime};

use gpui_kit::SharedString;

/// `text` with its shortcuts, written as macOS writes them ("Files (⌘⇧E)"), as this system
/// writes them ("Files (Ctrl+Shift+E)").
pub fn keys(text: &'static str) -> SharedString {
    if cfg!(target_os = "macos") {
        text.into()
    } else {
        spelled_keys(text).into()
    }
}

fn spelled_keys(text: &str) -> String {
    text.replace("⌘ ", "⌘")
        .replace("⌥-", "⌥")
        .replace('⌘', "Ctrl+")
        .replace('⌥', "Alt+")
        .replace('⇧', "Shift+")
}

/// `~/code/app` style display of a path.
pub fn short_path(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~{MAIN_SEPARATOR}{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// "now", "5m", "3h", "2d", "4w" — compact like sidebar timestamps.
pub fn relative_time(then: SystemTime, now: SystemTime) -> String {
    let elapsed = now.duration_since(then).unwrap_or(Duration::ZERO).as_secs();
    match elapsed {
        0..60 => tr!("now").to_owned(),
        60..3_600 => tr!("{}m", elapsed / 60),
        3_600..86_400 => tr!("{}h", elapsed / 3_600),
        86_400..604_800 => tr!("{}d", elapsed / 86_400),
        _ => tr!("{}w", elapsed / 604_800),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_are_spelled_out_where_there_is_no_command_key() {
        for (mac, other) in [
            ("Files (⌘⇧E)", "Files (Ctrl+Shift+E)"),
            ("Toggle side panel (⌘⌥B)", "Toggle side panel (Ctrl+Alt+B)"),
            ("Zoom in (⌘ +)", "Zoom in (Ctrl++)"),
            ("Mention in chat (⌥-click)", "Mention in chat (Alt+click)"),
            (
                "Previous match (⇧Enter, ⌘⇧G)",
                "Previous match (Shift+Enter, Ctrl+Shift+G)",
            ),
        ] {
            assert_eq!(spelled_keys(mac), other);
        }
    }

    #[test]
    fn short_paths() {
        let home = Path::new("/home/u");
        assert_eq!(
            short_path(Path::new("/home/u/code/app"), Some(home)),
            "~/code/app"
        );
        assert_eq!(short_path(Path::new("/home/u"), Some(home)), "~");
        assert_eq!(short_path(Path::new("/srv/x"), Some(home)), "/srv/x");
    }

    #[test]
    fn relative_times() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(10_000_000);
        let ago = |secs| now - Duration::from_secs(secs);
        assert_eq!(relative_time(ago(5), now), "now");
        assert_eq!(relative_time(ago(300), now), "5m");
        assert_eq!(relative_time(ago(7_200), now), "2h");
        assert_eq!(relative_time(ago(200_000), now), "2d");
        assert_eq!(relative_time(ago(2_000_000), now), "3w");
    }
}

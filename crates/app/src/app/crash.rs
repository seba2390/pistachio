//! Crash reports. A panic leaves a report in `<app dir>/crashes/`; the next start offers to
//! report it on GitHub, as an issue the user sees and posts themself (see
//! `window::update_prompt`). Nothing is sent by the app.
//!
//! Only Rust panics are caught: a crash in native code (a graphics driver, a C library) ends
//! the process without running the hook.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use updates::CURRENT_VERSION;

const NEW_ISSUE_URL: &str = "https://github.com/seba2390/pistachio/issues/new";
/// Reports kept; older ones are deleted.
const KEEP: usize = 10;
/// GitHub and browsers cut longer addresses.
const MAX_URL: usize = 8000;
/// The longest message the issue quotes.
const MAX_MESSAGE: usize = 1000;
/// A report that was shown and answered ends in this instead of `.txt`.
const HANDLED: &str = ".handled.txt";

/// The folder reports are kept in.
pub fn dir() -> Option<PathBuf> {
    pi_sessions::app_dir().map(|dir| dir.join("crashes"))
}

/// Writes a report for every panic from now on, then lets the panic go on as before (the
/// message still reaches stderr). Call once, early.
pub fn install_hook() {
    let Some(dir) = dir() else {
        return;
    };
    let home = dirs::home_dir();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let message = payload
            .downcast_ref::<&str>()
            .map(|text| (*text).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(no message)".to_owned());
        let location = info.location().map_or_else(String::new, |at| {
            format!("{}:{}:{}", at.file(), at.line(), at.column())
        });
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_owned();
        let backtrace = std::backtrace::Backtrace::force_capture().to_string();
        let report = Report {
            version: CURRENT_VERSION.to_owned(),
            system: format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH),
            time: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_secs()),
            thread,
            location,
            message,
            backtrace,
            path: None,
        }
        .redacted(home.as_deref());
        // A report that can't be written is lost; the panic goes on either way.
        let saved = report.save(&dir);
        // The log says what led up to it, and where the report is.
        log::error!(
            "Pistachio crashed in thread {} at {}: {}{}",
            report.thread,
            report.location,
            report.message.lines().next().unwrap_or_default(),
            saved
                .ok()
                .and_then(|path| path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned()))
                .map_or_else(String::new, |name| format!(" (report: crashes/{name})")),
        );
        crate::app::logfile::flush(std::time::Duration::from_millis(500));
        previous(info);
    }));
}

/// One panic, as written to its file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub version: String,
    /// The system and processor, like `macos (aarch64)`.
    pub system: String,
    /// Seconds since 1970, UTC.
    pub time: u64,
    pub thread: String,
    /// Where it panicked: `file:line:column`.
    pub location: String,
    pub message: String,
    pub backtrace: String,
    /// The file it was read from.
    pub path: Option<PathBuf>,
}

impl Report {
    /// The home folder written as `~`, everywhere: paths say who the user is.
    fn redacted(mut self, home: Option<&Path>) -> Self {
        let Some(home) = home.map(|home| home.to_string_lossy().into_owned()) else {
            return self;
        };
        if home.len() < 2 {
            return self;
        }
        for text in [&mut self.location, &mut self.message, &mut self.backtrace] {
            *text = text.replace(&home, "~");
        }
        self
    }

    /// Writes the report as a new file in `dir`, and deletes the oldest beyond [`KEEP`].
    fn save(&self, dir: &Path) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(format!("{:012}-{}.txt", self.time, std::process::id()));
        std::fs::write(&path, self.to_text())?;
        prune(dir);
        Ok(path)
    }

    /// The report as a person reads it (and as it is saved).
    pub fn to_text(&self) -> String {
        format!(
            "Pistachio crash report\nVersion: {}\nSystem: {}\nTime: {}\nThread: {}\n\
             Location: {}\n\nMessage:\n{}\n\nBacktrace:\n{}\n",
            self.version,
            self.system,
            utc(self.time),
            self.thread,
            self.location,
            self.message.trim_end(),
            self.backtrace.trim_end(),
        )
    }

    /// Reads a report written by [`Self::save`].
    fn parse(text: &str, time: u64) -> Option<Self> {
        let (head, rest) = text.split_once("\n\nMessage:\n")?;
        let (message, backtrace) = rest.split_once("\n\nBacktrace:\n")?;
        let field = |name: &str| {
            head.lines()
                .find_map(|line| line.strip_prefix(name)?.strip_prefix(": "))
                .unwrap_or_default()
                .to_owned()
        };
        head.starts_with("Pistachio crash report").then(|| Self {
            version: field("Version"),
            system: field("System"),
            time,
            thread: field("Thread"),
            location: field("Location"),
            message: message.to_owned(),
            backtrace: backtrace.trim_end().to_owned(),
            path: None,
        })
    }

    /// The first line of the message, shortened, for a title.
    pub fn summary(&self) -> String {
        shorten(self.message.lines().next().unwrap_or_default(), 80)
    }

    /// The address of a new GitHub issue with this report filled in, at most [`MAX_URL`]
    /// long: frames from the end of the backtrace are left out until it fits. `os` is the
    /// system's version and `installed` how Pistachio was installed, as far as they are known.
    pub fn issue_url(&self, os: Option<&str>, installed: &str) -> String {
        let frames = frames(&self.backtrace);
        let title = encode(&format!("Crash: {}", self.summary()));
        let url = |shown: usize| {
            let body = encode(&self.issue_body(&frames, shown, os, installed));
            format!("{NEW_ISSUE_URL}?title={title}&body={body}")
        };
        // The most frames that fit: more frames never make it shorter.
        let (mut fits, mut too_many) = (0, frames.len() + 1);
        if url(frames.len()).len() <= MAX_URL {
            fits = frames.len();
        } else {
            while too_many - fits > 1 {
                let middle = fits + (too_many - fits) / 2;
                if url(middle).len() <= MAX_URL {
                    fits = middle;
                } else {
                    too_many = middle;
                }
            }
        }
        url(fits)
    }

    fn issue_body(
        &self,
        frames: &[String],
        shown: usize,
        os: Option<&str>,
        installed: &str,
    ) -> String {
        let mut body = String::from(
            "**What were you doing when it crashed?**\n\n\n\n**Crash report** (written by \
             Pistachio; your home folder is shown as `~`)\n\n",
        );
        let system = match os {
            Some(os) => format!("{} {os}", self.system),
            None => self.system.clone(),
        };
        let _ = writeln!(body, "- Version: {}", self.version);
        let _ = writeln!(body, "- System: {system}");
        let _ = writeln!(body, "- Installed: {installed}");
        let _ = writeln!(body, "- Thread: {}", self.thread);
        let _ = writeln!(body, "- Where: `{}`", self.location);
        let _ = write!(
            body,
            "\nMessage:\n```text\n{}\n```\n",
            shorten(self.message.trim_end(), MAX_MESSAGE)
        );
        if shown > 0 {
            let _ = write!(
                body,
                "\nBacktrace:\n```text\n{}\n```\n",
                frames[..shown].join("\n")
            );
        }
        let left_out = frames.len() - shown;
        if left_out > 0 {
            let file = self
                .path
                .as_ref()
                .and_then(|path| path.file_name())
                .map_or_else(String::new, |name| {
                    format!(" (`{}`)", name.to_string_lossy())
                });
            let _ = writeln!(
                body,
                "\n{left_out} more frames are in the full report{file} in \
                 `~/.pi/agent/pistachio/crashes/`."
            );
        }
        body
    }
}

/// The newest report in `dir` that hasn't been shown and answered yet.
pub fn unreported(dir: &Path) -> Option<Report> {
    let mut files = reports(dir);
    files.retain(|path| !path.to_string_lossy().ends_with(HANDLED));
    let path = files.pop()?;
    let text = std::fs::read_to_string(&path).ok()?;
    let time = path
        .file_name()?
        .to_str()?
        .split('-')
        .next()?
        .parse()
        .unwrap_or(0);
    let mut report = Report::parse(&text, time)?;
    report.path = Some(path);
    Some(report)
}

/// The report was shown and answered (reported or dismissed): it isn't offered again. All
/// older unanswered ones are dropped with it, so one crash is offered once.
pub fn mark_handled(report: &Report) {
    let Some(path) = &report.path else {
        return;
    };
    let Some(dir) = path.parent() else {
        return;
    };
    for file in reports(dir) {
        let name = file.to_string_lossy().into_owned();
        if name.ends_with(HANDLED) || file > *path {
            continue;
        }
        let handled = format!("{}{HANDLED}", name.trim_end_matches(".txt"));
        if let Err(error) = std::fs::rename(&file, &handled) {
            log::warn!("could not mark {} as reported: {error}", file.display());
        }
    }
}

/// The report files in `dir`, oldest first (their names start with the time).
fn reports(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    Path::new(name).extension().is_some_and(|ext| ext == "txt")
                        && name.starts_with(|c: char| c.is_ascii_digit())
                })
        })
        .collect();
    files.sort();
    files
}

/// Deletes all but the newest [`KEEP`] reports.
fn prune(dir: &Path) {
    let files = reports(dir);
    for old in &files[..files.len().saturating_sub(KEEP)] {
        let _ = std::fs::remove_file(old);
    }
}

/// The frames of a backtrace that say where in Pistachio it happened: the panic machinery,
/// the standard library and this hook are left out. One line each: the function, and its
/// file and line when the build has them.
fn frames(backtrace: &str) -> Vec<String> {
    let mut frames: Vec<(String, Option<String>)> = Vec::new();
    for line in backtrace.lines() {
        let line = line.trim();
        if let Some(at) = line.strip_prefix("at ") {
            if let Some((_, place)) = frames.last_mut()
                && place.is_none()
            {
                *place = Some(at.to_owned());
            }
        } else if let Some((number, symbol)) = line.split_once(": ")
            && !number.is_empty()
            && number.chars().all(|c| c.is_ascii_digit())
        {
            frames.push((without_hash(symbol).to_owned(), None));
        }
    }
    // Everything up to the panic machinery is the hook and the backtrace itself.
    let start = frames
        .iter()
        .rposition(|(symbol, _)| {
            ["panicking", "rust_begin_unwind", "begin_panic"]
                .iter()
                .any(|machinery| symbol.contains(machinery))
        })
        .map_or(0, |at| at + 1);
    frames
        .into_iter()
        .skip(start)
        .filter(|(symbol, place)| {
            let in_std = place
                .as_deref()
                .is_some_and(|place| place.starts_with("/rustc/"));
            !is_noise(symbol) && !in_std
        })
        .map(|(symbol, place)| match place {
            Some(place) => format!("{symbol} ({place})"),
            None => symbol,
        })
        .collect()
}

/// `foo::bar::h0123456789abcdef` without its hash.
fn without_hash(symbol: &str) -> &str {
    match symbol.rsplit_once("::h") {
        Some((name, hash)) if hash.len() == 16 && hash.chars().all(|c| c.is_ascii_hexdigit()) => {
            name
        }
        _ => symbol,
    }
}

fn is_noise(symbol: &str) -> bool {
    const NOISE: [&str; 12] = [
        "std::",
        "core::",
        "alloc::",
        "<std::",
        "<core::",
        "<alloc::",
        "backtrace::",
        "rust_begin_unwind",
        "__rust",
        "pistachio::app::crash::",
        "<unknown>",
        "__pthread",
    ];
    NOISE.iter().any(|noise| symbol.starts_with(noise))
        || matches!(
            symbol,
            "_start" | "start" | "main" | "__libc_start_main" | "start_thread" | "clone" | "clone3"
        )
}

/// At most `max` characters, with `…` when cut.
fn shorten(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

/// Percent-encoding for a query parameter: everything but letters, digits and `-_.~`.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// `2026-11-30 14:05:09 UTC`.
fn utc(seconds: u64) -> String {
    let days = seconds / 86_400;
    let rest = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// Days since 1970-01-01 as a date (Howard Hinnant's algorithm).
pub(crate) fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

/// The system's version, for a report: `sw_vers` on macOS, `/etc/os-release` on Linux.
pub fn os_version() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let output = std::process::Command::new("sw_vers")
            .arg("-productVersion")
            .output()
            .ok()?;
        let version = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        (!version.is_empty()).then_some(version)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let release = std::fs::read_to_string("/etc/os-release").ok()?;
        release.lines().find_map(|line| {
            let name = line.strip_prefix("PRETTY_NAME=")?;
            Some(name.trim_matches('"').to_owned())
        })
    }
    #[cfg(windows)]
    {
        None
    }
}

/// How this copy was installed, for a report.
pub fn installed() -> String {
    use updates::install::Install;
    match updates::install::detect() {
        Ok(Install::MacApp { brew: Some(_), .. }) => "Homebrew".into(),
        Ok(Install::MacApp { brew: None, .. }) => "app bundle".into(),
        Ok(Install::Deb) => ".deb package".into(),
        Ok(Install::Rpm) => ".rpm package".into(),
        Ok(Install::LinuxBinary {
            install_script: true,
            ..
        }) => "tarball (install.sh)".into(),
        Ok(Install::LinuxBinary { .. }) => "binary".into(),
        Ok(Install::Windows { .. }) => "Windows".into(),
        Err(why) if cfg!(debug_assertions) => format!("development build ({why})"),
        Err(_) => "unknown".into(),
    }
}

/// In debug builds, `PISTACHIO_OPEN=crash` panics on purpose, to try the report.
pub fn crash_on_purpose() {
    #[cfg(debug_assertions)]
    panic!("a crash on purpose (PISTACHIO_OPEN=crash)");
}

#[cfg(test)]
mod tests {
    use super::*;

    const BACKTRACE: &str = "   0: std::backtrace_rs::backtrace::libunwind::trace
             at /rustc/abc/library/std/src/../../backtrace/src/backtrace/libunwind.rs:117:9
   1: std::backtrace::Backtrace::force_capture
   2: pistachio::app::crash::install_hook::{{closure}}
             at /Users/me/pistachio/crates/app/src/crash.rs:50:25
   3: std::panicking::rust_panic_with_hook
   4: core::panicking::panic_fmt
   5: pistachio::chat::session::PiSession::submit::h0123456789abcdef
             at /Users/me/pistachio/crates/app/src/chat/session.rs:812:13
   6: <gpui::app::App as gpui::AppContext>::update
   7: main
   8: __libc_start_main";

    fn sample() -> Report {
        Report {
            version: "0.6.5".into(),
            system: "macos (aarch64)".into(),
            time: 1_796_000_000,
            thread: "main".into(),
            location: "/Users/me/pistachio/crates/app/src/chat/session.rs:812:13".into(),
            message: "index out of bounds in /Users/me/notes.md".into(),
            backtrace: BACKTRACE.into(),
            path: None,
        }
    }

    fn decode(text: &str) -> String {
        let bytes = text.as_bytes();
        let mut out = Vec::new();
        let mut at = 0;
        while at < bytes.len() {
            if bytes[at] == b'%' {
                let hex = std::str::from_utf8(&bytes[at + 1..at + 3]).unwrap();
                out.push(u8::from_str_radix(hex, 16).unwrap());
                at += 3;
            } else {
                out.push(bytes[at]);
                at += 1;
            }
        }
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn the_home_folder_becomes_a_tilde() {
        let report = sample().redacted(Some(Path::new("/Users/me")));
        let text = report.to_text();
        assert!(!text.contains("/Users/me"), "{text}");
        assert!(text.contains("~/pistachio/crates/app/src/chat/session.rs:812:13"));
        assert!(text.contains("index out of bounds in ~/notes.md"));
        // No home folder known, or one too short to be one: nothing changes.
        assert_eq!(sample().redacted(None), sample());
        assert_eq!(sample().redacted(Some(Path::new("/"))), sample());
    }

    #[test]
    fn the_backtrace_keeps_the_frames_that_matter() {
        assert_eq!(
            frames(BACKTRACE),
            [
                "pistachio::chat::session::PiSession::submit \
                 (/Users/me/pistachio/crates/app/src/chat/session.rs:812:13)",
                "<gpui::app::App as gpui::AppContext>::update",
            ]
        );
        assert_eq!(frames(""), Vec::<String>::new());
    }

    /// Newer compilers name frames shortly (`{closure#0}`), without their crate: the hook's own
    /// frames are found by where the panic machinery ends.
    #[test]
    fn short_frame_names_drop_the_hook_too() {
        let backtrace = "   2: <std::backtrace::Backtrace>::create
             at /rustc/0ef1/library/std/src/backtrace.rs:331:13
   3: {closure#0}
             at ./crates/app/src/crash.rs:51:25
   5: std::panicking::panic_with_hook
             at /rustc/0ef1/library/std/src/panicking.rs:819:13
   8: __rustc::rust_begin_unwind
             at /rustc/0ef1/library/std/src/panicking.rs:676:5
   9: core::panicking::panic_fmt
  10: crash_on_purpose
             at ./crates/app/src/crash.rs:456:5
  11: open_panels
             at ./crates/app/src/window.rs:534:28
  30: call_once<(&mut gpui::app::App), dyn core::ops::function::FnOnce<(&mut gpui::app::App), Output=()>, alloc::alloc::Global>
             at /rustc/0ef1/library/alloc/src/boxed.rs:2206:9
  42: <unknown>";
        assert_eq!(
            frames(backtrace),
            [
                "crash_on_purpose (./crates/app/src/crash.rs:456:5)",
                "open_panels (./crates/app/src/window.rs:534:28)",
            ]
        );
    }

    #[test]
    fn the_issue_is_filled_in() {
        let url = sample()
            .redacted(Some(Path::new("/Users/me")))
            .issue_url(Some("26.1"), "Homebrew");
        let query = url.strip_prefix(NEW_ISSUE_URL).unwrap();
        let (title, body) = query
            .strip_prefix("?title=")
            .unwrap()
            .split_once("&body=")
            .unwrap();
        assert_eq!(decode(title), "Crash: index out of bounds in ~/notes.md");
        let body = decode(body);
        for expected in [
            "- Version: 0.6.5",
            "- System: macos (aarch64) 26.1",
            "- Installed: Homebrew",
            "- Where: `~/pistachio/crates/app/src/chat/session.rs:812:13`",
            "PiSession::submit",
        ] {
            assert!(body.contains(expected), "{expected} in {body}");
        }
        assert!(!body.contains("/Users/me"));
        assert!(!body.contains("more frames"));
    }

    #[test]
    fn a_long_backtrace_is_cut_to_fit_the_address() {
        let mut backtrace = String::new();
        for at in 0..2000 {
            let _ = writeln!(
                backtrace,
                "{at:4}: pistachio::deep::frame_number_{at}\n      at src/deep.rs:{at}:1"
            );
        }
        let long = Report {
            backtrace,
            message: "x".repeat(5000),
            path: Some(PathBuf::from("/tmp/000001796000-42.txt")),
            ..sample()
        };
        let url = long.issue_url(None, "binary");
        assert!(url.len() <= MAX_URL, "{}", url.len());
        let body = decode(url.split_once("&body=").unwrap().1);
        assert!(body.contains("frame_number_0 "), "the first frames stay");
        assert!(body.contains("more frames are in the full report (`000001796000-42.txt`)"));
        assert!(body.contains(&format!("{}…", "x".repeat(MAX_MESSAGE))));
    }

    #[test]
    fn reports_are_saved_offered_once_and_pruned() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(unreported(dir.path()), None);
        for at in 0..12 {
            Report {
                time: 1_000 + at,
                ..sample()
            }
            .save(dir.path())
            .unwrap();
        }
        assert_eq!(reports(dir.path()).len(), KEEP);
        let newest = unreported(dir.path()).unwrap();
        assert_eq!(newest.time, 1_011);
        assert_eq!(newest.message, sample().message);
        assert_eq!(newest.backtrace, BACKTRACE);
        assert_eq!(newest.location, sample().location);
        mark_handled(&newest);
        assert_eq!(unreported(dir.path()), None, "older ones go with it");
        // A new crash is offered again.
        Report {
            time: 2_000,
            ..sample()
        }
        .save(dir.path())
        .unwrap();
        assert_eq!(unreported(dir.path()).unwrap().time, 2_000);
    }

    #[test]
    fn times_read_as_dates() {
        assert_eq!(utc(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(utc(1_796_046_309), "2026-11-30 13:45:09 UTC");
        assert_eq!(utc(951_782_400), "2000-02-29 00:00:00 UTC");
    }

    #[test]
    fn encoding_keeps_only_safe_characters() {
        assert_eq!(encode("a b&c=d/é"), "a%20b%26c%3Dd%2F%C3%A9");
        assert_eq!(shorten("abcdef", 3), "abc…");
        assert_eq!(shorten("ab", 3), "ab");
    }
}

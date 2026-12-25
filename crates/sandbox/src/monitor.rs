//! `monitor`: the model watches a command in the background and is woken when its output needs
//! it (Settings → Tools → Code, off unless switched on). The extension runs the command through
//! the helper, like `bash`, and wakes the model with a custom message ([`KEY`]) when a line
//! matches, when the command exits or when it times out. It reports the watchers to the app in a
//! `setWidget` ([`KEY`]) whose one line is [`MARK`] and a [`State`] as JSON, and stops one when
//! the app runs [`stop_command`].

use i18n::tr;
use serde::Deserialize;

/// The tool's name, and the name of the command that stops a watcher.
pub const TOOL: &str = "monitor";
/// Where the extension offers it: it stops a watched command's process group, which Windows
/// doesn't have.
pub const SUPPORTED: bool = cfg!(unix);
/// The widget the state comes in, and the custom type of the messages that wake the model.
pub const KEY: &str = "pistachio-monitor";
/// How the widget's line starts.
pub const MARK: &str = "pistachio-monitor:";

/// The session's watchers, running and recently ended.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct State {
    pub watchers: Vec<Watcher>,
    /// Something happened that will wake the model once it is idle and the hour allows it.
    #[serde(default)]
    pub pending: bool,
    /// Wake-ups in the last hour, and how many an hour may have.
    #[serde(default)]
    pub wakes_used: u32,
    #[serde(default)]
    pub wakes_limit: u32,
    /// While the hour's wake-ups are used up: when the next one may come (ms since the epoch).
    #[serde(default)]
    pub paused_until: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Watcher {
    pub id: String,
    pub label: String,
    pub command: String,
    /// The pattern a line must match to wake the model; `None` wakes it only at the end.
    #[serde(default)]
    pub wake_on: Option<String>,
    /// When it started and ended (ms since the epoch).
    pub started_at: u64,
    #[serde(default)]
    pub ended_at: Option<u64>,
    /// Its time limit.
    #[serde(default)]
    pub minutes: u32,
    pub status: Status,
    /// The exit code, once it exited (`None` when a signal ended it).
    #[serde(default)]
    pub code: Option<i32>,
    /// How often it woke the model.
    #[serde(default)]
    pub wakes: u32,
    /// Its last lines of output.
    #[serde(default)]
    pub tail: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Running,
    Exited,
    Stopped,
    TimedOut,
    Failed,
    #[serde(other)]
    Unknown,
}

impl State {
    /// The state in a widget's lines, if they are one.
    pub fn parse(lines: &[String]) -> Option<Self> {
        let [line] = lines else { return None };
        serde_json::from_str(line.strip_prefix(MARK)?).ok()
    }

    pub fn running(&self) -> impl Iterator<Item = &Watcher> {
        self.watchers
            .iter()
            .filter(|watcher| watcher.status == Status::Running)
    }

    /// Whether pi must stay alive for it: a watcher runs, or a wake-up waits.
    pub fn is_active(&self) -> bool {
        self.pending || self.running().next().is_some()
    }
}

impl Watcher {
    /// How it ended, in a few words; `None` while it runs.
    pub fn outcome(&self) -> Option<String> {
        Some(match self.status {
            Status::Running => return None,
            Status::Exited => match self.code {
                Some(0) => tr!("Finished").to_owned(),
                Some(code) => tr!("Exited with code {code}"),
                None => tr!("Ended by a signal").to_owned(),
            },
            Status::Stopped => tr!("Stopped").to_owned(),
            Status::TimedOut => tr!("Reached its time limit").to_owned(),
            Status::Failed => tr!("Couldn't run").to_owned(),
            Status::Unknown => tr!("Ended").to_owned(),
        })
    }

    /// When it wakes the model, in a few words.
    pub fn wakes_when(&self) -> String {
        match &self.wake_on {
            Some(pattern) => tr!("Wakes on /{pattern}/ or when it ends"),
            None => tr!("Wakes when it ends").to_owned(),
        }
    }
}

/// The prompt that stops watcher `id` (the extension's command; it runs even mid-turn).
pub fn stop_command(id: &str) -> String {
    format!("/{TOOL} stop {id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(json: &str) -> Option<State> {
        State::parse(&[format!("{MARK}{json}")])
    }

    #[test]
    fn reads_the_widget_and_ignores_others() {
        let state = state(
            r#"{"watchers":[{"id":"w1","label":"CI #412","command":"gh run watch 412","wake_on":"failed","started_at":1,"ended_at":null,"minutes":60,"status":"running","code":null,"wakes":0,"tail":["✓ build"]},
                {"id":"w2","label":"dev","command":"npm run dev","started_at":2,"ended_at":3,"status":"exited","code":1,"wakes":1}],
              "pending":false,"wakes_used":1,"wakes_limit":6,"paused_until":null}"#,
        )
        .expect("a state");
        assert_eq!(state.watchers.len(), 2);
        assert_eq!(state.running().count(), 1);
        assert!(state.is_active());
        assert_eq!(
            state.watchers[0].wakes_when(),
            "Wakes on /failed/ or when it ends"
        );
        assert_eq!(state.watchers[0].outcome(), None);
        assert_eq!(
            state.watchers[1].outcome().as_deref(),
            Some("Exited with code 1")
        );
        assert_eq!(state.watchers[1].wakes_when(), "Wakes when it ends");
        assert_eq!(State::parse(&["--- other ---".into()]), None);
        assert_eq!(State::parse(&[]), None);
        assert_eq!(State::parse(&[format!("{MARK}not json")]), None);
    }

    #[test]
    fn a_waiting_wake_up_keeps_it_active() {
        let ended = r#"{"id":"w1","label":"l","command":"c","started_at":1,"status":"timed_out"}"#;
        let idle = state(&format!(r#"{{"watchers":[{ended}]}}"#)).expect("a state");
        assert!(!idle.is_active());
        let waiting =
            state(&format!(r#"{{"watchers":[{ended}],"pending":true}}"#)).expect("a state");
        assert!(waiting.is_active());
        assert_eq!(
            idle.watchers[0].outcome().as_deref(),
            Some("Reached its time limit")
        );
    }

    #[test]
    fn stops_through_the_command() {
        assert_eq!(stop_command("w3"), "/monitor stop w3");
    }
}

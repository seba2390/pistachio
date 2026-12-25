//! The `monitor` tool's wake-ups (Pistachio's sandbox extension): a custom message
//! ([`MESSAGE`]) whose `details.events` say which watchers woke the agent and why. The same
//! message's text is what the model reads.

use i18n::tr;
use serde::Deserialize;
use serde_json::Value;

use crate::model::WakeItem;

/// The custom type of the messages that wake the agent.
pub const MESSAGE: &str = "pistachio-monitor";
/// Lines a wake-up shows under its title.
const LINES: usize = 6;
/// Characters of a line in the title.
const TITLE_LINE: usize = 80;

#[derive(Debug, Deserialize)]
struct Event {
    #[serde(default)]
    label: String,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    code: Option<i64>,
    #[serde(default)]
    lines: Vec<String>,
}

/// The wake-up in a [`MESSAGE`], or `None` for one that woke nothing (a watcher the user
/// stopped, told to the model on its next turn).
pub fn wake(text: &str, details: Option<&Value>) -> Option<WakeItem> {
    let events: Vec<Event> = serde_json::from_value(details?.get("events")?.clone()).ok()?;
    let title = match events.as_slice() {
        [] => return None,
        [event] => tr!("Woken by {}: {}", label(event), why(event)),
        [first, second] => tr!("Woken by {} and {}", label(first), label(second)),
        [first, rest @ ..] => tr!("Woken by {} and {} more watchers", label(first), rest.len()),
    };
    let lines = events
        .iter()
        .flat_map(|event| event.lines.iter())
        .filter(|line| !line.trim().is_empty())
        .take(LINES)
        .cloned()
        .collect();
    Some(WakeItem {
        title,
        lines,
        text: text.to_owned(),
    })
}

fn label(event: &Event) -> &str {
    match event.label.trim() {
        "" => tr!("a watcher"),
        label => label,
    }
}

fn why(event: &Event) -> String {
    match (event.reason.as_str(), event.code) {
        ("exited", Some(0)) => tr!("it finished").to_owned(),
        ("exited", Some(code)) => tr!("it exited with code {code}"),
        ("exited", None) => tr!("it was ended by a signal").to_owned(),
        ("timed_out", _) => tr!("it reached its time limit").to_owned(),
        ("failed", _) => tr!("it couldn't run").to_owned(),
        _ => match event
            .lines
            .iter()
            .rev()
            .find(|line| !line.trim().is_empty())
        {
            Some(line) => short(line.trim()),
            None => tr!("its output matched").to_owned(),
        },
    }
}

fn short(line: &str) -> String {
    if line.chars().count() > TITLE_LINE {
        format!("{}…", line.chars().take(TITLE_LINE).collect::<String>())
    } else {
        line.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn says_who_woke_the_agent_and_why() {
        let one =
            |event: Value| wake("text", Some(&json!({ "events": [event] }))).expect("a wake-up");
        let failed = one(
            json!({"id":"w1","label":"CI #412","reason":"match","lines":["ok","FAILED session::tests::resume"]}),
        );
        assert_eq!(
            failed.title,
            "Woken by CI #412: FAILED session::tests::resume"
        );
        assert_eq!(failed.lines, ["ok", "FAILED session::tests::resume"]);
        assert_eq!(failed.text, "text");
        let done = one(json!({"label":"Build","reason":"exited","code":0,"lines":["done"]}));
        assert_eq!(done.title, "Woken by Build: it finished");
        let exit = one(json!({"label":"Build","reason":"exited","code":2}));
        assert_eq!(exit.title, "Woken by Build: it exited with code 2");
        assert_eq!(
            one(json!({"label":" ","reason":"timed_out"})).title,
            "Woken by a watcher: it reached its time limit"
        );
    }

    #[test]
    fn several_watchers_share_one_title() {
        let events = |n: usize| {
            let events: Vec<Value> = (0..n)
                .map(|i| json!({"label": format!("w{i}"), "reason":"match","lines":["x","x","x","x"]}))
                .collect();
            wake("", Some(&json!({ "events": events }))).expect("a wake-up")
        };
        assert_eq!(events(2).title, "Woken by w0 and w1");
        assert_eq!(events(3).title, "Woken by w0 and 2 more watchers");
        assert_eq!(events(3).lines.len(), LINES);
    }

    #[test]
    fn a_message_without_events_shows_nothing() {
        assert_eq!(
            wake(
                "The user stopped this watcher.",
                Some(&json!({"stopped":"w1"}))
            ),
            None
        );
        assert_eq!(wake("", None), None);
        assert_eq!(wake("", Some(&json!({"events":[]}))), None);
    }
}

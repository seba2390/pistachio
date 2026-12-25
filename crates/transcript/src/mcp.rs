//! Calls of MCP servers' tools (`mcp__<server>__<tool>`), in words: a server names its tools and
//! their arguments as it likes, so this goes by the words in them.

use i18n::{mark, tr};
use serde_json::Value;

/// The server and the tool in a tool's name.
pub fn call(name: &str) -> Option<(&str, &str)> {
    let (server, tool) = name.strip_prefix("mcp__")?.split_once("__")?;
    (!server.is_empty() && !tool.is_empty()).then_some((server, tool))
}

/// Verbs tools are named with, and what they read when they are done.
const VERBS: [(&str, &str); 46] = [
    ("add", mark!("Added")),
    ("append", mark!("Added")),
    ("apply", mark!("Applied")),
    ("archive", mark!("Archived")),
    ("assign", mark!("Assigned")),
    ("build", mark!("Built")),
    ("call", mark!("Called")),
    ("check", mark!("Checked")),
    ("close", mark!("Closed")),
    ("create", mark!("Created")),
    ("delete", mark!("Deleted")),
    ("describe", mark!("Described")),
    ("download", mark!("Downloaded")),
    ("duplicate", mark!("Duplicated")),
    ("edit", mark!("Edited")),
    ("execute", mark!("Ran")),
    ("export", mark!("Exported")),
    ("fetch", mark!("Read")),
    ("find", mark!("Found")),
    ("get", mark!("Read")),
    ("import", mark!("Imported")),
    ("insert", mark!("Inserted")),
    ("inspect", mark!("Inspected")),
    ("list", mark!("Listed")),
    ("load", mark!("Loaded")),
    ("look", mark!("Looked")),
    ("make", mark!("Made")),
    ("measure", mark!("Measured")),
    ("merge", mark!("Merged")),
    ("move", mark!("Moved")),
    ("open", mark!("Opened")),
    ("post", mark!("Posted")),
    ("query", mark!("Searched")),
    ("read", mark!("Read")),
    ("remove", mark!("Removed")),
    ("rename", mark!("Renamed")),
    ("render", mark!("Rendered")),
    ("resolve", mark!("Resolved")),
    ("retrieve", mark!("Read")),
    ("run", mark!("Ran")),
    ("save", mark!("Saved")),
    ("search", mark!("Searched")),
    ("send", mark!("Sent")),
    ("set", mark!("Set")),
    ("update", mark!("Updated")),
    ("write", mark!("Wrote")),
];

/// What a call did: `Created issue` for `create_issue`, `Searched` for `notion-search` of the
/// server `notion`; the tool's own words when none of them is a verb this knows.
pub fn title(server: &str, tool: &str) -> String {
    let all = words(tool);
    let server = words(server);
    // Many servers put their own name in front.
    let own = all.strip_prefix(server.as_slice()).unwrap_or(&all);
    let own = if own.is_empty() { &all } else { own };
    let verb = |word: &String| {
        VERBS
            .iter()
            .find(|(verb, _)| verb == word)
            .map(|(_, done)| i18n::of(done))
    };
    // In front, or behind what it is about (`repo_search`).
    let (done, rest) = if let Some(done) = own.first().and_then(verb) {
        (done.to_owned(), &own[1..])
    } else if let Some(done) = own.last().and_then(verb) {
        (done.to_owned(), &own[..own.len() - 1])
    } else {
        let mut first = own.first().cloned().unwrap_or_default();
        if let Some(letter) = first.get_mut(..1) {
            letter.make_ascii_uppercase();
        }
        (first, own.get(1..).unwrap_or_default())
    };
    std::iter::once(done)
        .chain(rest.iter().cloned())
        .collect::<Vec<_>>()
        .join(" ")
}

fn words(name: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut before = ' ';
    for c in name.chars() {
        let starts_word =
            c.is_ascii_uppercase() && (before.is_ascii_lowercase() || before.is_ascii_digit());
        if starts_word || !c.is_alphanumeric() {
            words.push(String::new());
        }
        if c.is_alphanumeric()
            && let Some(word) = words.last_mut()
        {
            word.extend(c.to_lowercase());
        }
        before = c;
    }
    words.retain(|word| !word.is_empty());
    words
}

/// The arguments that say best what a call is about, in this order.
const TELLING: [&str; 12] = [
    "query", "q", "search", "question", "title", "name", "path", "url", "text", "message",
    "prompt", "id",
];

/// What a call is about: its most telling argument, on one line.
pub fn detail(args: &Value) -> Option<String> {
    let args = args.as_object()?;
    let text = |value: &Value| {
        let text = match value {
            Value::String(text) => text.split_whitespace().collect::<Vec<_>>().join(" "),
            Value::Number(number) => number.to_string(),
            _ => return None,
        };
        (!text.is_empty()).then_some(text)
    };
    TELLING
        .iter()
        .find_map(|key| args.get(*key).and_then(text))
        // Then the first one with words in it (`libraryName`, `issue`).
        .or_else(|| {
            args.values()
                .filter(|value| value.is_string())
                .find_map(text)
        })
        .or_else(|| args.values().find_map(text))
}

/// How much a call found, when its answer is a list: `4 pages`.
pub fn found(output: &str) -> Option<String> {
    let value: Value = serde_json::from_str(output.trim()).ok()?;
    let (count, what) = match &value {
        Value::Array(items) => (items.len(), "results"),
        Value::Object(fields) => {
            let mut lists = fields
                .iter()
                .filter_map(|(key, value)| Some((value.as_array()?.len(), key.as_str())));
            let only = lists.next()?;
            if lists.next().is_some() {
                return None;
            }
            only
        }
        _ => return None,
    };
    // Only names that read well with a number in front.
    let what = if what.ends_with('s') && words(what).len() == 1 {
        what
    } else {
        "results"
    };
    Some(match count {
        0 => tr!("No {what}"),
        1 => format!("1 {}", one(what)),
        n => format!("{n} {what}"),
    })
}

/// `page` for `pages`, `query` for `queries`.
fn one(many: &str) -> String {
    match many.strip_suffix("ies") {
        Some(stem) => format!("{stem}y"),
        None => many.strip_suffix('s').unwrap_or(many).to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use serde_json::json;

    use super::*;

    #[test]
    fn names_have_a_server_and_a_tool() {
        assert_eq!(call("mcp__notion__search"), Some(("notion", "search")));
        assert_eq!(call("mcp__a_b__c__d"), Some(("a_b", "c__d")));
        for name in ["mcp__x", "mcp____x", "read", "mcp__x__"] {
            assert_eq!(call(name), None, "{name}");
        }
    }

    #[test]
    fn titles_say_what_was_done() {
        for (server, tool, wanted) in [
            ("notion", "search", "Searched"),
            ("notion", "notion-search", "Searched"),
            ("notion", "notion-create-pages", "Created pages"),
            ("linear", "get_issue", "Read issue"),
            ("huggingface", "hub_repo_search", "Searched hub repo"),
            ("context7", "resolve_library_id", "Resolved library id"),
            ("context7", "query_docs", "Searched docs"),
            ("blender", "executeCode", "Ran code"),
            ("huggingface", "hf_whoami", "Hf whoami"),
            ("fetch", "fetch", "Read"),
        ] {
            assert_eq!(title(server, tool), wanted, "{server} {tool}");
        }
    }

    #[test]
    fn details_are_the_telling_argument() {
        for (args, wanted) in [
            (
                json!({"limit": 5, "query": "pricing\n now"}),
                Some("pricing now"),
            ),
            (json!({"libraryName": "react"}), Some("react")),
            (json!({"teamId": 4, "title": "Crash"}), Some("Crash")),
            (json!({"n": 3}), Some("3")),
            (json!({"a": {"b": 1}}), None),
            (json!({}), None),
        ] {
            assert_eq!(detail(&args).as_deref(), wanted, "{args}");
        }
    }

    #[test]
    fn lists_are_counted() {
        for (output, wanted) in [
            (r#"{"pages": [1, 2, 3, 4], "more": false}"#, Some("4 pages")),
            (r#"{"queries": [1]}"#, Some("1 query")),
            (r#"{"results": []}"#, Some("No results")),
            (r#"{"data": [1, 2]}"#, Some("2 results")),
            ("[1]", Some("1 result")),
            (r#"{"a": [1], "b": [2]}"#, None),
            ("Some text", None),
        ] {
            assert_eq!(found(output).as_deref(), wanted, "{output}");
        }
    }
}

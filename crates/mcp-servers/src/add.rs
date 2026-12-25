//! What can be pasted to add a server, as its documentation gives it: an address, a command, the
//! JSON for another program, or the `claude mcp add …` line.

use i18n::tr;
use serde_json::{Map, Value, json};

use crate::file::{check_config, check_name};

/// The servers in what was pasted, each with a name no other has (`taken`).
pub fn parse(text: &str, taken: &dyn Fn(&str) -> bool) -> Result<Vec<(String, Value)>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(tr!("Paste an address, a command or JSON.").into());
    }
    let found = if text.starts_with('{') || text.starts_with('"') {
        from_json(text)?
    } else if is_url(text) || is_address(text) {
        vec![from_url(text)]
    } else {
        vec![from_command(split_words(text))?]
    };
    let mut named: Vec<(String, Value)> = Vec::new();
    for (name, config) in found {
        check_config(&name, &config)?;
        let is_taken =
            |name: &str| taken(name) || named.iter().any(|(other, _)| other.as_str() == name);
        let free = if is_taken(&name) {
            (2..=u32::MAX)
                .map(|n| format!("{name}-{n}"))
                .find(|name| !is_taken(name))
                .expect("there is always another number")
        } else {
            name
        };
        named.push((free, config));
    }
    Ok(named)
}

pub(crate) fn is_url(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://"))
        && !text.contains(char::is_whitespace)
        && crate::list::host(text).is_some()
}

/// `mcp.notion.com/mcp`, without its `https://`.
fn is_address(text: &str) -> bool {
    let host = text.split('/').next().unwrap_or_default();
    let (host, port) = host.split_once(':').unwrap_or((host, ""));
    !text.contains(char::is_whitespace)
        && port.chars().all(|c| c.is_ascii_digit())
        && (host == "localhost" && !port.is_empty() || is_domain(host))
}

fn is_domain(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    labels.len() > 1
        && labels.iter().all(|label| {
            !label.is_empty() && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
        // A program's file name is no address.
        && !matches!(labels.last(), Some(&("exe" | "cmd" | "bat" | "sh" | "py" | "js" | "mjs")))
}

fn from_url(text: &str) -> (String, Value) {
    let url = if is_url(text) {
        text.to_owned()
    } else if text.starts_with("localhost") || text.starts_with("127.") {
        format!("http://{text}")
    } else {
        format!("https://{text}")
    };
    (name_of_url(&url), json!({ "url": url }))
}

/// `notion` for `https://mcp.notion.com/mcp`.
fn name_of_url(url: &str) -> String {
    let host = crate::list::host(url).unwrap_or_default();
    let host = host.split(':').next().unwrap_or_default();
    let labels: Vec<&str> = host.split('.').collect();
    if host == "localhost" || labels.iter().all(|label| label.parse::<u8>().is_ok()) {
        return "local".into();
    }
    // Without the end (.com, .co.uk) and what every service has in front.
    let mut end = labels.len().saturating_sub(1).max(1);
    if end > 1 && matches!(labels[end - 1], "co" | "com" | "org") {
        end -= 1;
    }
    let label = labels[..end]
        .iter()
        .rev()
        .find(|label| !matches!(**label, "mcp" | "www" | "api" | "app"))
        .unwrap_or(&labels[0]);
    clean_name(label)
}

fn from_command(words: Vec<String>) -> Result<(String, Value), String> {
    if let Some(at) = words
        .windows(2)
        .position(|pair| pair[0] == "mcp" && pair[1] == "add")
    {
        return from_add_command(&words[at + 2..]);
    }
    program(words, None)
}

/// A program's entry: `KEY=value` words in front are its environment.
fn program(words: Vec<String>, name: Option<String>) -> Result<(String, Value), String> {
    let mut env = Map::new();
    let mut words = words.into_iter().peekable();
    if words.peek().is_some_and(|word| word == "env") {
        words.next();
    }
    while let Some((key, value)) = words.peek().and_then(|word| assignment(word)) {
        env.insert(key, value.into());
        words.next();
    }
    let Some(command) = words.next() else {
        return Err(tr!("Paste an address, a command or JSON.").into());
    };
    let args: Vec<String> = words.collect();
    let name = name.unwrap_or_else(|| name_of_command(&command, &args));
    let mut config = json!({ "command": command });
    if !args.is_empty() {
        config["args"] = args.into();
    }
    if !env.is_empty() {
        config["env"] = Value::Object(env);
    }
    Ok((name, config))
}

fn assignment(word: &str) -> Option<(String, String)> {
    let (key, value) = word.split_once('=')?;
    let is_name = !key.is_empty()
        && !key.starts_with(|c: char| c.is_ascii_digit())
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    is_name.then(|| (key.to_owned(), value.to_owned()))
}

/// The words after `claude mcp add` (codex, gemini and pi have much the same).
fn from_add_command(words: &[String]) -> Result<(String, Value), String> {
    let (mut env, mut headers) = (Map::new(), Map::new());
    let (mut name, mut url) = (None, None);
    let mut rest = Vec::new();
    let mut words = words.iter();
    while let Some(word) = words.next() {
        let (flag, mut given) = match word.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value.to_owned())),
            _ => (word.as_str(), None),
        };
        let mut value = || given.take().or_else(|| words.next().cloned());
        match flag {
            "--" => {
                rest.extend(words.cloned());
                break;
            }
            "--url" => url = value(),
            "-e" | "--env" => {
                if let Some((key, value)) = value().as_deref().and_then(assignment) {
                    env.insert(key, value.into());
                }
            }
            "-H" | "--header" => {
                let header = value().unwrap_or_default();
                if let Some((key, value)) = header.split_once([':', '=']) {
                    headers.insert(key.trim().to_owned(), value.trim().into());
                }
            }
            "-t" | "--transport" | "-s" | "--scope" | "--cwd" | "--description" | "--exposure" => {
                value();
            }
            _ if word.starts_with('-') => {}
            _ if name.is_none() => name = Some(clean_name(word)),
            _ => {
                // The command starts here: its own flags are no flags of `add`.
                rest.push(word.clone());
                rest.extend(words.cloned());
                break;
            }
        }
    }
    let name = name.ok_or(tr!("The command names no server."))?;
    if let [only] = rest.as_slice()
        && is_url(only)
    {
        url = Some(only.clone());
    }
    if let Some(url) = url {
        let mut config = json!({ "url": url });
        if !headers.is_empty() {
            config["headers"] = Value::Object(headers);
        }
        return Ok((name, config));
    }
    let (name, mut config) = program(rest, Some(name))?;
    if !env.is_empty() {
        env.extend(config["env"].as_object().cloned().unwrap_or_default());
        config["env"] = Value::Object(env);
    }
    Ok((name, config))
}

/// `github` for `npx -y @modelcontextprotocol/server-github`.
fn name_of_command(command: &str, args: &[String]) -> String {
    let program = command
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(command)
        .trim_end_matches(".exe")
        .trim_end_matches(".cmd");
    let mut words = args.iter().map(String::as_str);
    let what = match program {
        "npx" | "uvx" | "bunx" | "pnpx" | "pipx" => words
            .filter(|word| !matches!(*word, "run"))
            .find(|word| !word.starts_with('-')),
        // The image: after the flags, some of which have a value.
        "docker" | "podman" => words.rfind(|word| !word.starts_with('-') && !word.contains('=')),
        "node" | "python" | "python3" | "deno" | "bun" | "uv" => {
            words.rfind(|word| !word.starts_with('-') && !matches!(*word, "run" | "."))
        }
        _ => None,
    }
    .unwrap_or(program);
    // Its package without the scope, the version and the file's ending.
    let package = what.rsplit(['/', '\\']).next().unwrap_or(what);
    let package = package.split(['@', ':']).next().unwrap_or(package);
    let package = [".py", ".js", ".mjs", ".ts"]
        .iter()
        .find_map(|end| package.strip_suffix(end))
        .unwrap_or(package);
    let words: Vec<&str> = package
        .split(['-', '_'])
        .filter(|word| !matches!(*word, "mcp" | "server" | ""))
        .collect();
    if words.is_empty() {
        // `@playwright/mcp`: whose it is says more.
        let scope = what.strip_prefix('@').and_then(|what| what.split_once('/'));
        clean_name(scope.map_or(package, |(scope, _)| scope))
    } else {
        clean_name(&words.join("-"))
    }
}

fn clean_name(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let name = name.trim_matches('-');
    if name.is_empty() {
        "server".into()
    } else {
        name.to_owned()
    }
}

/// `{"mcpServers": {…}}`, `{"servers": {…}}`, the servers themselves, with or without the braces
/// around them, or one server's entry.
fn from_json(text: &str) -> Result<Vec<(String, Value)>, String> {
    let wrong = |error: serde_json::Error| tr!("This JSON has a problem: {error}");
    let value: Value = if text.starts_with('"') {
        serde_json::from_str(&format!("{{{}}}", text.trim_end_matches(','))).map_err(wrong)?
    } else {
        serde_json::from_str(text).map_err(wrong)?
    };
    let one = |config: &Value| config["url"].is_string() || config["command"].is_string();
    if one(&value) {
        let name = match value["url"].as_str() {
            Some(url) => name_of_url(url),
            None => {
                let args: Vec<String> = value["args"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|arg| arg.as_str().map(str::to_owned))
                    .collect();
                name_of_command(value["command"].as_str().unwrap_or_default(), &args)
            }
        };
        return Ok(vec![(name, value)]);
    }
    let servers = ["mcpServers", "servers", "mcp_servers"]
        .iter()
        .find_map(|key| value.get(key))
        .or_else(|| value.pointer("/mcp/servers"))
        .unwrap_or(&value);
    let servers = servers
        .as_object()
        .filter(|servers| !servers.is_empty() && servers.values().all(Value::is_object))
        .ok_or(tr!(
            "This JSON names no server: it needs a \"url\" or a \"command\"."
        ))?;
    Ok(servers
        .iter()
        .map(|(name, config)| {
            let name = if check_name(name).is_ok() {
                name.clone()
            } else {
                clean_name(name)
            };
            (name, config.clone())
        })
        .collect())
}

/// A command line's words, as a shell splits them. A backslash only escapes a quote or a space:
/// it is what a Windows path is made of.
pub(crate) fn split_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    // A line that goes on after a backslash is one line.
    let line = line.replace("\\\r\n", " ").replace("\\\n", " ");
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (None, '"' | '\'') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, c) if c.is_whitespace() => words.extend(word.take()),
            (None | Some('"'), '\\') if matches!(chars.peek(), Some('"' | '\'' | ' ')) => {
                word.get_or_insert_default().extend(chars.next());
            }
            (_, c) => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

/// The words as a command line [`split_words`] splits into the same ones.
pub(crate) fn join_words<'a>(words: impl Iterator<Item = &'a str>) -> String {
    words
        .map(|word| {
            let plain = !word.is_empty()
                && !word.contains(|c: char| c.is_whitespace() || c == '"' || c == '\'');
            if plain {
                word.to_owned()
            } else if word.contains('\'') {
                format!("\"{}\"", word.replace('"', "\\\""))
            } else {
                format!("'{word}'")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn one(text: &str) -> (String, Value) {
        let mut found = parse(text, &|_| false).unwrap_or_else(|error| panic!("{text}: {error}"));
        assert_eq!(found.len(), 1, "{text}");
        found.remove(0)
    }

    #[test]
    fn addresses() {
        for (text, name, url) in [
            (
                "https://mcp.notion.com/mcp",
                "notion",
                "https://mcp.notion.com/mcp",
            ),
            (
                " mcp.linear.app/mcp ",
                "linear",
                "https://mcp.linear.app/mcp",
            ),
            (
                "https://huggingface.co/mcp",
                "huggingface",
                "https://huggingface.co/mcp",
            ),
            (
                "https://api.shop.co.uk/mcp",
                "shop",
                "https://api.shop.co.uk/mcp",
            ),
            ("localhost:3000/mcp", "local", "http://localhost:3000/mcp"),
            (
                "http://127.0.0.1:8765/mcp",
                "local",
                "http://127.0.0.1:8765/mcp",
            ),
        ] {
            assert_eq!(
                one(text),
                (name.to_owned(), json!({ "url": url })),
                "{text}"
            );
        }
    }

    #[test]
    fn commands() {
        for (text, name, config) in [
            (
                "uvx blender-mcp",
                "blender",
                json!({"command": "uvx", "args": ["blender-mcp"]}),
            ),
            (
                "npx -y @modelcontextprotocol/server-filesystem '/a b'",
                "filesystem",
                json!({"command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", "/a b"]}),
            ),
            (
                "npx -y @playwright/mcp@latest",
                "playwright",
                json!({"command": "npx", "args": ["-y", "@playwright/mcp@latest"]}),
            ),
            (
                "API_KEY=abc docker run -i --rm -e API_KEY mcp/github",
                "github",
                json!({"command": "docker", "args": ["run", "-i", "--rm", "-e", "API_KEY", "mcp/github"], "env": {"API_KEY": "abc"}}),
            ),
            (
                r"C:\tools\sculta-mcp.exe --root .",
                "sculta",
                json!({"command": r"C:\tools\sculta-mcp.exe", "args": ["--root", "."]}),
            ),
            (
                "python3 my_server.py",
                "my",
                json!({"command": "python3", "args": ["my_server.py"]}),
            ),
        ] {
            assert_eq!(one(text), (name.to_owned(), config), "{text}");
        }
    }

    #[test]
    fn lines_for_other_programs() {
        assert_eq!(
            one("claude mcp add --transport http sentry https://mcp.sentry.dev/mcp"),
            (
                "sentry".into(),
                json!({"url": "https://mcp.sentry.dev/mcp"})
            )
        );
        assert_eq!(
            one("claude mcp add --transport http -s user hub https://x.example/mcp --header \"Authorization: Bearer k\"").0,
            "hub"
        );
        assert_eq!(
            one("claude mcp add airtable --env KEY=v -- npx -y airtable-mcp-server"),
            (
                "airtable".into(),
                json!({"command": "npx", "args": ["-y", "airtable-mcp-server"], "env": {"KEY": "v"}})
            )
        );
        assert_eq!(
            one("pi mcp add docs --url https://d.example/mcp --header X-Key=1"),
            (
                "docs".into(),
                json!({"url": "https://d.example/mcp", "headers": {"X-Key": "1"}})
            )
        );
    }

    #[test]
    fn json_in_every_shape() {
        let config = json!({"command": "uvx", "args": ["blender-mcp"]});
        for text in [
            json!({"mcpServers": {"blender": config}}).to_string(),
            json!({"servers": {"blender": config}}).to_string(),
            json!({"blender": config}).to_string(),
            config.to_string(),
            format!("\"blender\": {config},"),
        ] {
            assert_eq!(one(&text), ("blender".into(), config.clone()), "{text}");
        }
        let both =
            r#"{"mcpServers": {"a": {"url": "https://a.example"}, "My Notes": {"command": "x"}}}"#;
        let names: Vec<String> = parse(both, &|_| false)
            .unwrap()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, ["a", "My-Notes"]);
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let taken = |name: &str| matches!(name, "notion" | "notion-2");
        let found = parse("mcp.notion.com/mcp", &taken).unwrap();
        assert_eq!(found[0].0, "notion-3");
    }

    #[test]
    fn what_is_no_server_says_so() {
        for (text, wanted) in [
            ("  ", "Paste an address"),
            ("{", "problem"),
            ("{\"a\": 1}", "names no server"),
            ("{\"a\": {}}", "needs a \"url\""),
            (
                r#"{"a": {"type": "sse", "url": "https://x.example/sse"}}"#,
                "SSE",
            ),
            ("claude mcp add", "names no server"),
        ] {
            let error = parse(text, &|_| false).unwrap_err();
            assert!(error.contains(wanted), "{text}: {error}");
        }
    }

    #[test]
    fn words_come_back_as_they_were() {
        for words in [
            vec!["a", "b c", ""],
            vec![r"C:\Program Files\x.exe", "it's"],
            vec!["say \"hi\"", "it's \"x\""],
        ] {
            let line = join_words(words.iter().copied());
            assert_eq!(split_words(&line), words, "{line}");
        }
        assert_eq!(split_words("npx \\\n  -y x"), ["npx", "-y", "x"]);
    }
}

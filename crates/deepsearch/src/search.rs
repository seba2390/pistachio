//! Search backends. Each turns a query into [`SearchResult`]s; [`search`] picks the one the
//! config names, and another one when that is blocked. To add a backend: a variant in [`crate::config::BackendKind`], its settings
//! section in [`crate::config::Config`], and a function here.

use std::time::Duration;

use markup5ever_rcdom::{Handle, NodeData, RcDom};
use serde::Serialize;
use serde_json::Value;

use crate::config::{BackendKind, Config};
use crate::extract::{fragment_text, squash};
use crate::http::{backend_agent, local_agent, read_body};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchResult {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

const USER_AGENT: &str = "pistachio-deepsearch";
/// How long a search waits for the SearXNG on this computer, which the app starts with the
/// message that searches.
const LOCAL_START: Duration = Duration::from_secs(15);
/// Search responses larger than this are cut off.
const MAX_RESPONSE: usize = 2_000_000;

/// What a search found, and with which service.
#[derive(Debug)]
pub struct Found {
    pub results: Vec<SearchResult>,
    pub backend: BackendKind,
    /// The services that were tried before it.
    pub switched: Vec<Switched>,
}

/// A service that did not answer, so that another one was asked.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Switched {
    pub from: &'static str,
    pub why: Why,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    /// It refuses automated searches, or so many of them.
    Blocked,
    /// The SearXNG on this computer is not downloaded yet.
    Missing,
    Failed,
}

/// Why a service did not answer.
#[derive(Debug, PartialEq, Eq)]
struct Failure {
    why: Why,
    message: String,
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self {
            why: Why::Failed,
            message,
        }
    }
}

fn blocked(message: impl Into<String>) -> Failure {
    Failure {
        why: Why::Blocked,
        message: message.into(),
    }
}

pub fn search(config: &Config, query: &str, count: usize) -> Result<Found, String> {
    first_that_answers(services(config), |config| search_with(config, query, count))
}

/// The settings for each service to try, in order. None that needs a key unless it was chosen:
/// its searches may cost money.
fn services(config: &Config) -> Vec<Config> {
    let mut services = vec![config.clone()];
    if config.fallback {
        let uses_local = config.backend == BackendKind::Searxng && config.searxng.local;
        let runs = || {
            crate::config::default_dir()
                .is_some_and(|dir| searxng::running_url(&searxng::root_in(&dir)).is_some())
        };
        if !uses_local && runs() {
            let mut local = config.clone();
            local.backend = BackendKind::Searxng;
            local.searxng.local = true;
            services.push(local);
        }
        if config.backend != BackendKind::Duckduckgo {
            services.push(Config {
                backend: BackendKind::Duckduckgo,
                ..config.clone()
            });
        }
    }
    services
}

fn first_that_answers(
    services: Vec<Config>,
    mut search: impl FnMut(&Config) -> Result<Vec<SearchResult>, Failure>,
) -> Result<Found, String> {
    let mut switched = Vec::new();
    let mut errors = Vec::new();
    for config in services {
        match search(&config) {
            Ok(results) => {
                return Ok(Found {
                    results,
                    backend: config.backend,
                    switched,
                });
            }
            Err(failure) => {
                switched.push(Switched {
                    from: backend_name(config.backend),
                    why: failure.why,
                });
                errors.push(failure.message);
            }
        }
    }
    Err(errors.join("\n"))
}

fn search_with(config: &Config, query: &str, count: usize) -> Result<Vec<SearchResult>, Failure> {
    let count = count.clamp(1, 20);
    let mut results = match config.backend {
        BackendKind::Duckduckgo => duckduckgo(config, query)?,
        BackendKind::Searxng => searxng(config, query)?,
        BackendKind::Brave => brave(config, query, count)?,
        BackendKind::Tavily => tavily(config, query, count)?,
    };
    let mut seen = std::collections::HashSet::new();
    results.retain(|result| {
        result.url.starts_with("http") && seen.insert(result.url.trim_end_matches('/').to_owned())
    });
    results.truncate(count);
    Ok(results)
}

pub fn backend_name(kind: BackendKind) -> &'static str {
    match kind {
        BackendKind::Duckduckgo => "DuckDuckGo",
        BackendKind::Searxng => "SearXNG",
        BackendKind::Brave => "Brave Search",
        BackendKind::Tavily => "Tavily",
    }
}

fn get_text(
    config: &Config,
    request: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<(u16, String), String> {
    let name = backend_name(config.backend);
    let mut response = request.map_err(|error| format!("{name} could not be reached: {error}"))?;
    let status = response.status().as_u16();
    let (bytes, _) = read_body(response.body_mut(), MAX_RESPONSE)
        .map_err(|error| format!("{name} response could not be read: {error}"))?;
    Ok((status, String::from_utf8_lossy(&bytes).into_owned()))
}

fn parse_json(config: &Config, status: u16, body: &str) -> Result<Value, Failure> {
    let name = backend_name(config.backend);
    if status == 401 || status == 403 {
        return Err(Failure::from(format!(
            "{name} refused the request (HTTP {status}). Check the API key{}.",
            if config.backend == BackendKind::Searxng {
                " or enable the json format in the instance's settings.yml (search.formats)"
            } else {
                ""
            }
        )));
    }
    if status == 429 {
        return Err(blocked(format!(
            "{name} rate limit reached (HTTP 429). Wait a bit before searching again."
        )));
    }
    if !(200..300).contains(&status) {
        return Err(format!("{name} answered HTTP {status}: {}", snippet(body)).into());
    }
    serde_json::from_str(body)
        .map_err(|error| format!("{name} sent a response that is not JSON ({error})").into())
}

fn snippet(body: &str) -> String {
    squash(&fragment_text(body)).chars().take(200).collect()
}

fn str_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .map_or_default(fragment_text)
}

fn results_from(array: Option<&Value>, title: &str, url: &str, snippet: &str) -> Vec<SearchResult> {
    array
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|item| SearchResult {
            title: str_field(item, title),
            url: item
                .get(url)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            snippet: str_field(item, snippet),
        })
        .collect()
}

fn searxng(config: &Config, query: &str) -> Result<Vec<SearchResult>, Failure> {
    let settings = &config.searxng;
    let (agent, url) = if settings.local {
        let dir = crate::config::default_dir()
            .ok_or_else(|| "The settings folder is unknown.".to_owned())?;
        let root = searxng::root_in(&dir);
        if searxng::installed(&root) == searxng::Installed::No {
            return Err(Failure {
                why: Why::Missing,
                message: "SearXNG is not downloaded yet. Pistachio's Settings → Web search says \
                          how far it is."
                    .into(),
            });
        }
        (
            local_agent(config.search.timeout_secs, USER_AGENT),
            searxng::wait_for_url(&root, LOCAL_START)?,
        )
    } else {
        (
            backend_agent(config.search.timeout_secs, USER_AGENT),
            settings.url.clone(),
        )
    };
    let mut request = agent
        .get(format!("{}/search", url.trim_end_matches('/')))
        .query("q", query)
        .query("format", "json");
    if !settings.engines.trim().is_empty() {
        request = request.query("engines", settings.engines.trim());
    }
    if !settings.language.trim().is_empty() {
        request = request.query("language", settings.language.trim());
    }
    let (status, body) = get_text(config, request.call())?;
    let json = parse_json(config, status, &body)?;
    searxng_results(&json)
}

/// Nothing found because the search engines SearXNG asked did not answer is a failure.
fn searxng_results(json: &Value) -> Result<Vec<SearchResult>, Failure> {
    let results = results_from(json.get("results"), "title", "url", "content");
    // `[["duckduckgo", "CAPTCHA"], ["brave", "Suspended: too many requests"]]`
    let engines: Vec<String> = json
        .get("unresponsive_engines")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|engine| {
            let text = |index: usize| engine.get(index).and_then(Value::as_str);
            Some(format!("{}: {}", text(0)?, text(1).unwrap_or_default()))
        })
        .collect();
    if !results.is_empty() || engines.is_empty() {
        return Ok(results);
    }
    let engines = engines.join(", ");
    let message = format!("SearXNG got no answer from its search engines ({engines}).");
    let refused = ["captcha", "too many requests", "denied", "suspended"];
    let engines = engines.to_lowercase();
    Err(if refused.iter().any(|reason| engines.contains(reason)) {
        blocked(message)
    } else {
        message.into()
    })
}

fn brave(config: &Config, query: &str, count: usize) -> Result<Vec<SearchResult>, Failure> {
    let key = config.brave.resolve().ok_or_else(|| {
        format!(
            "Brave Search needs an API key: set brave.api_key in config.json or the {} \
             environment variable.",
            config.brave.api_key_env
        )
    })?;
    let agent = backend_agent(config.search.timeout_secs, USER_AGENT);
    let request = agent
        .get("https://api.search.brave.com/res/v1/web/search")
        .query("q", query)
        .query("count", count.to_string())
        .header("Accept", "application/json")
        .header("X-Subscription-Token", key)
        .call();
    let (status, body) = get_text(config, request)?;
    let json = parse_json(config, status, &body)?;
    Ok(results_from(
        json.get("web").and_then(|web| web.get("results")),
        "title",
        "url",
        "description",
    ))
}

fn tavily(config: &Config, query: &str, count: usize) -> Result<Vec<SearchResult>, Failure> {
    let key = config.tavily.key().resolve().ok_or_else(|| {
        format!(
            "Tavily needs an API key: set tavily.api_key in config.json or the {} environment \
             variable.",
            config.tavily.api_key_env
        )
    })?;
    let agent = backend_agent(config.search.timeout_secs, USER_AGENT);
    let body = serde_json::json!({
        "query": query,
        "max_results": count,
        "search_depth": config.tavily.search_depth,
    });
    let request = agent
        .post("https://api.tavily.com/search")
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {key}"))
        .send(body.to_string());
    let (status, body) = get_text(config, request)?;
    let json = parse_json(config, status, &body)?;
    Ok(results_from(json.get("results"), "title", "url", "content"))
}

/// `DuckDuckGo`'s no-JavaScript "lite" page (no key; rate limited when used heavily).
fn duckduckgo(config: &Config, query: &str) -> Result<Vec<SearchResult>, Failure> {
    let settings = &config.duckduckgo;
    let safe = match settings.safe_search.as_str() {
        "strict" => "1",
        "off" => "-2",
        _ => "-1",
    };
    let agent = backend_agent(config.search.timeout_secs, &config.fetch.user_agent);
    let request = agent
        .post("https://lite.duckduckgo.com/lite/")
        .header("Referer", "https://lite.duckduckgo.com/")
        .send_form([("q", query), ("kl", settings.region.as_str()), ("kp", safe)]);
    let (status, body) = get_text(config, request)?;
    if matches!(status, 202 | 403 | 429)
        || body.contains("anomaly-modal")
        || body.contains("challenge-form")
    {
        return Err(blocked(
            "DuckDuckGo is blocking these searches (bot check). Pistachio's Settings → Web \
             search has other search services.",
        ));
    }
    if !(200..300).contains(&status) {
        return Err(format!("DuckDuckGo answered HTTP {status}").into());
    }
    Ok(parse_duckduckgo_lite(&body))
}

pub fn parse_duckduckgo_lite(html: &str) -> Vec<SearchResult> {
    use html5ever::tendril::TendrilSink as _;
    let dom =
        html5ever::parse_document(RcDom::default(), html5ever::ParseOpts::default()).one(html);
    let mut results: Vec<SearchResult> = Vec::new();
    walk_lite(&dom.document, &mut results, 0);
    // Ads were kept (with no URL) only so their snippets do not attach to real results.
    results.retain(|result| !result.url.is_empty());
    results
}

fn walk_lite(node: &Handle, results: &mut Vec<SearchResult>, depth: usize) {
    if depth > 200 {
        return;
    }
    if let NodeData::Element { name, attrs, .. } = &node.data {
        let attrs = attrs.borrow();
        let get = |key: &str| {
            attrs
                .iter()
                .find(|attribute| &*attribute.name.local == key)
                .map(|attribute| attribute.value.to_string())
        };
        let class = get("class").unwrap_or_default();
        let has_class = |wanted: &str| class.split_whitespace().any(|word| word == wanted);
        if &*name.local == "a" && has_class("result-link") {
            let href = get("href").unwrap_or_default();
            results.push(SearchResult {
                title: squash(&node_text(node)),
                url: result_url(&href).unwrap_or_default(),
                snippet: String::new(),
            });
            return;
        }
        if has_class("result-snippet") {
            if let Some(last) = results.last_mut()
                && last.snippet.is_empty()
            {
                last.snippet = squash(&node_text(node));
            }
            return;
        }
    }
    for child in node.children.borrow().iter() {
        walk_lite(child, results, depth + 1);
    }
}

/// The target of a result link: `DuckDuckGo`'s redirect (`/l/?uddg=…`) unwrapped, ads dropped.
fn result_url(href: &str) -> Option<String> {
    let absolute = if href.starts_with("//") {
        format!("https:{href}")
    } else {
        href.to_owned()
    };
    let parsed = url::Url::parse(&absolute).ok()?;
    let host = parsed.host_str().unwrap_or_default();
    if host.ends_with("duckduckgo.com") {
        if parsed.path().starts_with("/y.js") {
            return None;
        }
        return parsed
            .query_pairs()
            .find(|(key, _)| key == "uddg")
            .map(|(_, value)| value.into_owned());
    }
    Some(absolute)
}

fn node_text(node: &Handle) -> String {
    let mut text = String::new();
    let mut stack = vec![node.clone()];
    while let Some(node) = stack.pop() {
        if let NodeData::Text { contents } = &node.data {
            text.push_str(&contents.borrow());
        }
        stack.extend(node.children.borrow().iter().rev().cloned());
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn another_service_answers_when_one_is_blocked() {
        let config = Config {
            backend: BackendKind::Brave,
            ..Config::default()
        };
        let services = || {
            let duckduckgo = Config {
                backend: BackendKind::Duckduckgo,
                ..config.clone()
            };
            vec![config.clone(), duckduckgo]
        };
        let found = first_that_answers(services(), |config| match config.backend {
            BackendKind::Brave => Err(blocked("Brave is full.")),
            _ => Ok(Vec::new()),
        })
        .unwrap();
        assert_eq!(found.backend, BackendKind::Duckduckgo);
        assert_eq!(
            serde_json::to_value(&found.switched).unwrap(),
            serde_json::json!([{ "from": "Brave Search", "why": "blocked" }])
        );
        // None answers: what each said.
        let error = first_that_answers(services(), |config| {
            Err(blocked(format!(
                "{} is full.",
                backend_name(config.backend)
            )))
        })
        .unwrap_err();
        assert_eq!(error, "Brave Search is full.\nDuckDuckGo is full.");
    }

    #[test]
    fn only_services_without_a_key_step_in() {
        let kinds = |backend, fallback| -> Vec<BackendKind> {
            let config = Config {
                backend,
                fallback,
                ..Config::default()
            };
            let mut kinds: Vec<_> = services(&config).iter().map(|c| c.backend).collect();
            // Only while one runs on this computer.
            if backend != BackendKind::Searxng {
                kinds.retain(|kind| *kind != BackendKind::Searxng);
            }
            kinds
        };
        let (duckduckgo, tavily) = (BackendKind::Duckduckgo, BackendKind::Tavily);
        assert_eq!(kinds(tavily, true), [tavily, duckduckgo]);
        assert_eq!(kinds(tavily, false), [tavily]);
        assert_eq!(kinds(duckduckgo, true), [duckduckgo]);
    }

    #[test]
    fn blocked_engines_of_searxng_are_not_no_results() {
        let why = |json| searxng_results(&json).map_err(|failure| failure.why);
        let captcha = serde_json::json!([["duckduckgo", "CAPTCHA"]]);
        assert_eq!(
            why(serde_json::json!({ "results": [], "unresponsive_engines": captcha })),
            Err(Why::Blocked)
        );
        assert_eq!(
            why(serde_json::json!({ "results": [], "unresponsive_engines": [["x", "timeout"]] })),
            Err(Why::Failed)
        );
        assert_eq!(
            why(serde_json::json!({ "results": [], "unresponsive_engines": [] })),
            Ok(Vec::new())
        );
        let found = serde_json::json!({
            "results": [{ "title": "A", "url": "https://a.com", "content": "" }],
            "unresponsive_engines": captcha,
        });
        assert_eq!(why(found).unwrap().len(), 1);
    }

    #[test]
    fn parses_duckduckgo_lite_results() {
        let html = r#"<table>
          <tr><td>1.</td><td><a rel="nofollow" href="https://docs.rs/html5ever/" class='result-link'>html5ever - <b>Rust</b></a></td></tr>
          <tr><td></td><td class='result-snippet'>API documentation for the <b>Rust</b> crate.</td></tr>
          <tr><td>2.</td><td><a href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Fa%3Fb%3D1&rut=x" class="result-link">Example</a></td></tr>
          <tr><td>3.</td><td><a href="https://duckduckgo.com/y.js?ad=1" class="result-link">Ad</a></td></tr>
          <tr><td></td><td class='result-snippet'>Ad text</td></tr>
        </table>"#;
        assert_eq!(
            parse_duckduckgo_lite(html),
            vec![
                SearchResult {
                    title: "html5ever - Rust".into(),
                    url: "https://docs.rs/html5ever/".into(),
                    snippet: "API documentation for the Rust crate.".into(),
                },
                SearchResult {
                    title: "Example".into(),
                    url: "https://example.com/a?b=1".into(),
                    snippet: String::new(),
                },
            ]
        );
    }
}

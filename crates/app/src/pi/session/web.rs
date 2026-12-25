//! Web search in a chat: its mode and the effort of deep search.

use super::*;
use i18n::tr;

impl PiSession {
    /// How this chat uses the web (as its pi extension reports).
    pub fn web_mode(&self) -> WebMode {
        self.extension_status
            .get(deepsearch::STATUS_KEY)
            .and_then(|text| WebMode::parse(text))
            .unwrap_or_default()
    }

    /// How much effort this chat's deep search makes.
    pub fn web_effort(&self) -> Effort {
        self.extension_status
            .get(deepsearch::EFFORT_KEY)
            .and_then(|text| Effort::parse(text))
            .unwrap_or_default()
    }

    /// What deep search is doing right now.
    pub fn web_progress(&self) -> Option<&str> {
        self.extension_status
            .get(deepsearch::PROGRESS_KEY)
            .map(String::as_str)
    }

    /// Whether this chat's pi loaded web search (it offers the `/websearch` command).
    pub fn web_search_available(&self) -> bool {
        self.mode == Mode::Chat
            && self
                .commands
                .iter()
                .any(|command| command.name == deepsearch::COMMAND)
    }

    /// Sets this chat's web mode through the extension's `/websearch` command; the extension
    /// remembers it in the session and confirms it with its status.
    pub fn set_web_mode(&mut self, mode: WebMode, cx: &mut Context<Self>) {
        if !self.web_search_available() {
            return;
        }
        let Some(client) = self.client.clone() else {
            return;
        };
        // Shown right away; the extension confirms it with its status, and a failed command
        // puts the previous mode back.
        let previous = self.web_mode();
        self.show_web_mode(mode, cx);
        if mode != WebMode::Off {
            crate::pi::search_server::start_if_used(cx);
        }
        let command = format!("/{} {}", deepsearch::COMMAND, mode.as_str());
        cx.spawn(async move |this, cx| {
            let result = client
                .prompt(command, Vec::new(), Some(StreamingBehavior::FollowUp))
                .await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(Disposition::Handled) => {}
                Ok(_) => {
                    // pi did not run the command (the extension is gone): it went to the model.
                    this.show_web_mode(previous, cx);
                    this.push_notice(
                        NoticeKind::Error,
                        tr!("Web search is not available in this chat."),
                        cx,
                    );
                }
                Err(error) => {
                    this.show_web_mode(previous, cx);
                    this.report(&error, cx);
                }
            });
        })
        .detach();
    }

    /// Sets the effort of this chat's deep search, from the next message on.
    pub fn set_web_effort(&mut self, effort: Effort, cx: &mut Context<Self>) {
        if !self.web_search_available() || self.web_effort() == effort {
            return;
        }
        let Some(client) = self.client.clone() else {
            return;
        };
        // Shown right away, like the mode.
        let previous = self.web_effort();
        self.show_web_effort(effort, cx);
        let command = format!("/{} effort {}", deepsearch::COMMAND, effort.as_str());
        cx.spawn(async move |this, cx| {
            let result = client
                .prompt(command, Vec::new(), Some(StreamingBehavior::FollowUp))
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = result {
                    this.show_web_effort(previous, cx);
                    this.report(&error, cx);
                }
            });
        })
        .detach();
    }

    fn show_web_effort(&mut self, effort: Effort, cx: &mut Context<Self>) {
        self.extension_status
            .insert(deepsearch::EFFORT_KEY.into(), effort.as_str().into());
        cx.emit(SessionEvent::MetaChanged);
        cx.notify();
    }

    /// As if pi had loaded web search and set this.
    #[cfg(test)]
    pub fn set_web_for_tests(&mut self, mode: WebMode, effort: Effort, cx: &mut Context<Self>) {
        self.commands = vec![
            serde_json::from_value(serde_json::json!({
                "name": deepsearch::COMMAND, "source": "extension",
            }))
            .unwrap(),
        ];
        self.show_web_mode(mode, cx);
        self.show_web_effort(effort, cx);
    }

    fn show_web_mode(&mut self, mode: WebMode, cx: &mut Context<Self>) {
        if mode == WebMode::Off {
            self.extension_status.remove(deepsearch::STATUS_KEY);
        } else {
            self.extension_status
                .insert(deepsearch::STATUS_KEY.into(), mode.as_str().into());
        }
        cx.emit(SessionEvent::MetaChanged);
        cx.notify();
    }
}

/// The web search statuses the extension sets for a chat with these entries of its own, as
/// it reads them when the chat is resumed, starting from `defaults` (a new chat's).
pub(super) fn web_status(
    entries: &[serde_json::Value],
    defaults: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let get = |key: &str| defaults.get(key).map(String::as_str);
    let mut mode = get(deepsearch::STATUS_KEY)
        .and_then(WebMode::parse)
        .unwrap_or(WebMode::Off);
    let mut effort = get(deepsearch::EFFORT_KEY)
        .and_then(Effort::parse)
        .unwrap_or_default();
    for data in entries {
        if let Some(chosen) = data["mode"].as_str().and_then(WebMode::parse) {
            mode = chosen;
        } else if let Some(enabled) = data["enabled"].as_bool() {
            // Chats from before the modes existed stored `enabled`.
            mode = if enabled { WebMode::Deep } else { WebMode::Off };
        }
        if let Some(chosen) = data["effort"].as_str().and_then(Effort::parse) {
            effort = chosen;
        }
    }
    let mut status = BTreeMap::new();
    if mode != WebMode::Off {
        status.insert(deepsearch::STATUS_KEY.to_owned(), mode.as_str().to_owned());
    }
    if mode == WebMode::Deep {
        status.insert(
            deepsearch::EFFORT_KEY.to_owned(),
            effort.as_str().to_owned(),
        );
    }
    status
}

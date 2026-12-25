//! The MCP servers of a conversation, through Pistachio's extension (see [`mcp_servers`]).

use super::*;

impl PiSession {
    /// Whether this conversation's pi connects MCP servers as Pistachio sets them.
    pub fn mcp_available(&self) -> bool {
        self.host.is_none()
            && self
                .commands
                .iter()
                .any(|command| command.name == mcp_servers::COMMAND)
    }

    /// The servers that are on in this chat (as its pi extension reports).
    pub fn mcp_servers(&self) -> Vec<String> {
        self.extension_status
            .get(mcp_servers::STATUS_KEY)
            .map_or_default(|status| mcp_servers::names(status))
    }

    /// Turns a server on or off in this chat; the extension remembers it in the chat and
    /// confirms it with its status.
    pub fn set_mcp_server(&mut self, name: &str, on: bool, cx: &mut Context<Self>) {
        if self.mode != Mode::Chat || !self.mcp_available() {
            return;
        }
        let previous = self.mcp_servers();
        let mut servers = previous.clone();
        servers.retain(|server| server != name);
        if on {
            servers.push(name.to_owned());
        }
        // Shown right away, like the web mode.
        self.show_mcp_servers(&servers, cx);
        let command = format!("/{} use {}", mcp_servers::COMMAND, servers.join(","));
        self.mcp_command(command, Some(previous), cx);
    }

    /// The servers or their settings changed: pi reads them again.
    pub fn refresh_mcp(&mut self, cx: &mut Context<Self>) {
        if self.mcp_available() {
            self.mcp_command(format!("/{}", mcp_servers::COMMAND), None, cx);
        }
    }

    /// Runs the extension's `command`; a failed one puts the `previous` servers back.
    fn mcp_command(
        &mut self,
        command: String,
        previous: Option<Vec<String>>,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = client
                .prompt(command, Vec::new(), Some(StreamingBehavior::FollowUp))
                .await;
            let _ = this.update(cx, |this, cx| {
                let Err(error) = result else {
                    return;
                };
                if let Some(previous) = previous {
                    this.show_mcp_servers(&previous, cx);
                    this.report(&error, cx);
                } else {
                    // pi reads them before the next message anyway.
                    log::info!("pi did not read the MCP servers again: {error}");
                }
            });
        })
        .detach();
    }

    fn show_mcp_servers(&mut self, servers: &[String], cx: &mut Context<Self>) {
        if servers.is_empty() {
            self.extension_status.remove(mcp_servers::STATUS_KEY);
        } else {
            self.extension_status
                .insert(mcp_servers::STATUS_KEY.into(), servers.join(","));
        }
        cx.emit(SessionEvent::MetaChanged);
        cx.notify();
    }

    /// As if pi had loaded the extension with these servers on.
    #[cfg(test)]
    pub fn set_mcp_for_tests(&mut self, servers: &[&str], cx: &mut Context<Self>) {
        self.commands.push(
            serde_json::from_value(serde_json::json!({
                "name": mcp_servers::COMMAND, "source": "extension",
            }))
            .unwrap(),
        );
        let servers: Vec<String> = servers.iter().map(|name| (*name).to_owned()).collect();
        self.show_mcp_servers(&servers, cx);
    }
}

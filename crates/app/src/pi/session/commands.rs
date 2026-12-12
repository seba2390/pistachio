//! pi's commands: model, thinking, compaction, names, bash, notices.

use super::*;

impl PiSession {
    pub fn set_model(&mut self, model: &Model, cx: &mut Context<Self>) {
        let (provider, id) = (model.provider.clone(), model.id.clone());
        let Some(client) = self.client.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = client.set_model(provider, id).await;
            let levels = client.get_available_thinking_levels().await;
            let state = client.get_state().await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(_) => {
                        if let Ok(levels) = levels {
                            this.thinking_levels = levels;
                        }
                        if let Ok(state) = state {
                            this.state = Some(state);
                        }
                        this.remember(false, cx);
                    }
                    Err(error) => this.report(&error, cx),
                }
                this.refresh_stats(cx);
                cx.emit(SessionEvent::MetaChanged);
                cx.notify();
            });
        })
        .detach();
    }

    /// Switches to `provider/model_id` as soon as pi has started and listed its models (right
    /// away if it already has).
    pub fn select_model_when_ready(
        &mut self,
        provider: String,
        model_id: String,
        cx: &mut Context<Self>,
    ) {
        self.pending_model = Some((provider, model_id));
        if self.lifecycle == Lifecycle::Ready {
            self.apply_pending_model(cx);
        }
    }

    pub(super) fn apply_pending_model(&mut self, cx: &mut Context<Self>) {
        let Some((provider, id)) = self.pending_model.take() else {
            return;
        };
        match self
            .models
            .iter()
            .find(|model| model.provider == provider && model.id == id)
            .cloned()
        {
            Some(model) => self.set_model(&model, cx),
            None => self.push_notice(
                NoticeKind::Error,
                format!(
                    "pi did not load {provider}/{id}. Check the provider's base URL and API key \
                     (pi lists only models it can authenticate)."
                ),
                cx,
            ),
        }
    }

    pub fn set_thinking_level(&mut self, level: ThinkingLevel, cx: &mut Context<Self>) {
        if let Some(state) = &mut self.state {
            state.thinking_level = level;
            self.remember(false, cx);
        } else if let Some((_, early)) = &mut self.early.shown {
            *early = Some(level);
        }
        cx.notify();
        self.run(cx, async move |client| {
            client.set_thinking_level(level).await
        });
    }

    /// Shift+Tab: next available thinking level.
    pub fn cycle_thinking_level(&mut self, cx: &mut Context<Self>) {
        let levels = self.thinking_levels();
        let (Some(current), false) = (self.thinking_level(), levels.is_empty()) else {
            return;
        };
        let index = levels
            .iter()
            .position(|level| *level == current)
            .unwrap_or(0);
        let next = levels[(index + 1) % levels.len()];
        self.set_thinking_level(next, cx);
    }

    /// Compacts the conversation (`/compact`), aborting a run like pi's terminal does.
    /// Prompts submitted meanwhile wait.
    pub fn compact(&mut self, instructions: Option<String>, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else {
            self.push_notice(NoticeKind::Error, "pi is not running.", cx);
            return;
        };
        if self.holds_prompts() {
            let text = "The conversation is already being compacted.";
            self.push_notice(NoticeKind::Info, text, cx);
            return;
        }
        self.compaction.sent = true;
        let ended = self.compaction.ended;
        cx.spawn(async move |this, cx| {
            let result = client.compact(instructions).await;
            let _ = this.update(cx, |this, cx| {
                this.compaction.sent = false;
                this.compaction.running = false;
                this.flush_outbox(cx);
                this.transcript_changed(cx);
            });
            match result {
                // A lost connection says so itself.
                Ok(()) | Err(RpcError::Disconnected) => return,
                Err(RpcError::Rejected { .. }) => {
                    // pi tells how a compaction ended with an event, which may still wait to
                    // be handled.
                    cx.background_executor().timer(EVENT_GRACE).await;
                }
                Err(_) => {}
            }
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = result
                    && this.compaction.ended == ended
                {
                    this.report(&error, cx);
                }
            });
        })
        .detach();
        self.transcript_changed(cx);
    }

    pub fn rename(&mut self, name: String, cx: &mut Context<Self>) {
        self.transcript.set_session_name(Some(name.clone()));
        cx.emit(SessionEvent::SessionFileChanged);
        self.run(cx, async move |client| client.set_session_name(name).await);
    }

    /// [`Self::rename`] for a pi that may still be starting; tells when pi has saved the name.
    pub fn rename_when_ready(
        &mut self,
        name: String,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let (changed, changes) = async_channel::bounded(1);
        let observed = cx.observe_self(move |_, _| {
            let _ = changed.try_send(());
        });
        cx.spawn(async move |this, cx| {
            let _observed = observed;
            let gone = |_| "pi was stopped.".to_owned();
            let client = loop {
                let client = this
                    .update(cx, |this, _| match &this.lifecycle {
                        Lifecycle::Ready => Ok(this.client.clone()),
                        Lifecycle::Exited { message } => Err(message.clone()),
                        Lifecycle::Idle | Lifecycle::Starting => Ok(None),
                    })
                    .map_err(gone)??;
                match client {
                    Some(client) => break client,
                    None => changes.recv().await.map_err(|error| error.to_string())?,
                }
            };
            client
                .set_session_name(name.clone())
                .await
                .map_err(|error| match error {
                    RpcError::Rejected { message, .. } => message,
                    other => other.to_string(),
                })?;
            this.update(cx, |this, cx| {
                this.transcript.set_session_name(Some(name));
                cx.emit(SessionEvent::SessionFileChanged);
                cx.notify();
            })
            .map_err(gone)
        })
    }

    /// `!cmd` / `!!cmd`: run a shell command through pi (added to context unless `!!`). Its
    /// row shows its output as it comes.
    pub fn run_bash(
        &mut self,
        command: String,
        exclude_from_context: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client.clone() else {
            self.push_notice(NoticeKind::Error, "pi is not running.", cx);
            return;
        };
        let id = client.next_id();
        self.transcript
            .start_bash(&id, command.clone(), Instant::now());
        cx.spawn(async move |this, cx| {
            let result = client.bash(id.clone(), command, exclude_from_context).await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(result) => this.transcript.finish_bash(&id, result),
                    // The disconnect says why.
                    Err(RpcError::Disconnected) => {
                        this.transcript.stop_bash(&id, BashStatus::Cancelled);
                    }
                    Err(error) => {
                        this.transcript.stop_bash(&id, BashStatus::Failed);
                        this.report(&error, cx);
                    }
                }
                this.transcript_changed(cx);
            });
        })
        .detach();
        self.transcript_changed(cx);
    }

    pub(super) fn transcript_changed(&mut self, cx: &mut Context<Self>) {
        self.report_busy(cx);
        cx.emit(SessionEvent::TranscriptChanged);
        cx.notify();
    }

    pub fn answer_dialog(&mut self, id: &str, answer: &ExtensionUiAnswer) {
        if let Some(client) = &self.client
            && let Err(error) = client.answer_extension_ui(id, answer)
        {
            log::warn!("could not answer extension dialog: {error}");
        }
    }

    pub fn push_notice(
        &mut self,
        kind: NoticeKind,
        text: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        self.transcript.push_notice(kind, text);
        cx.emit(SessionEvent::TranscriptChanged);
        cx.notify();
    }

    // ---- history ---------------------------------------------------------------
}

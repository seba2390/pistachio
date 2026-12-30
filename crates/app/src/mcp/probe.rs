//! Asks pi how servers are and which tools they have: a pi of its own with only the MCP
//! extension connects them and reports (see [`mcp_servers::known`]).

use i18n::tr;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui_kit::*;
use mcp_servers::known::{self, Report};
use mcp_servers::{Known, State};
use pi_rpc::protocol::ExtensionUiMethod;
use pi_rpc::{ClientEvent, SpawnOptions};

use super::Mcp;
use crate::app::config::AppConfig;

/// How long the servers may take. `npx` downloads its program the first time.
const TIMEOUT: Duration = Duration::from_secs(90);

impl Mcp {
    /// Connects `names` and shows how that went, each as soon as it is known.
    pub(super) fn ask(&mut self, names: Vec<String>, cx: &mut Context<Self>) {
        if names.is_empty() {
            return;
        }
        let config = cx.global::<AppConfig>().clone();
        self.questions += 1;
        let question = self.questions;
        let open: BTreeSet<String> = names.iter().cloned().collect();
        let task = cx.spawn(async move |this, cx| {
            config.child_env.wait().await;
            let end = probe(&config, &names, &this, question, cx).await;
            let _ = this.update(cx, |this, cx| {
                let left = this
                    .asking
                    .remove(&question)
                    .map_or_default(|(names, _)| names);
                if let Err(error) = end {
                    log::warn!("could not ask pi about MCP servers: {error}");
                    for name in left {
                        this.known.insert(
                            name,
                            Known {
                                state: State::Failed,
                                tools: Vec::new(),
                                error: Some(error.clone()),
                            },
                        );
                    }
                }
                this.save_known(cx);
                // One just added that wants a sign-in gets it: that is the next step.
                for name in &names {
                    let wants = this
                        .known
                        .get(name)
                        .is_some_and(|known| known.state == State::NeedsSignIn);
                    if this.added.remove(name) && wants {
                        this.sign_in(name, cx);
                    }
                }
                // Code sessions choose by the number of tools how the model gets them.
                cx.emit(super::Changed);
                cx.notify();
            });
        });
        // An older question about the same servers has nothing to say anymore.
        for (names, _) in self.asking.values_mut() {
            names.retain(|name| !open.contains(name));
        }
        self.asking.insert(question, (open, task));
        cx.notify();
    }

    fn answered(&mut self, question: usize, report: Report, cx: &mut Context<Self>) {
        let Some((open, _)) = self.asking.get_mut(&question) else {
            return;
        };
        for (name, known) in report.servers {
            if open.remove(&name) {
                self.known.insert(name, known);
            }
        }
        self.settle_permissions();
        cx.notify();
    }
}

async fn probe(
    config: &AppConfig,
    names: &[String],
    mcp: &WeakEntity<Mcp>,
    question: usize,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let dir = &config.mcp_dir;
    let extension = mcp_servers::install_extension(dir)
        .map_err(|error| tr!("Could not write to {}: {error}", dir.display()))?;
    // In no project's folder.
    let cwd = pi_sessions::agent_dir()
        .filter(|dir| dir.is_dir())
        .unwrap_or_else(std::env::temp_dir);
    let mut options = SpawnOptions::new(cwd);
    options.program.clone_from(&config.pi_program);
    config
        .child_env
        .ready()
        .unwrap_or_default()
        .clone_into(&mut options.env);
    for (name, value) in [
        (mcp_servers::DIR_ENV, dir.clone().into_os_string()),
        (mcp_servers::MODE_ENV, known::MODE.into()),
        (known::ONLY_ENV, names.join(",").into()),
    ] {
        options.env.push((name.into(), value));
    }
    options.extra_args.extend(
        [
            "--no-session",
            "--no-extensions",
            "--no-skills",
            "--no-prompt-templates",
            "--no-themes",
            "--no-context-files",
            "--no-approve",
            "--tools",
            "mcp__*",
            "--extension",
        ]
        .map(Into::into),
    );
    options.extra_args.push(extension.into());
    let (process, events) =
        pi_rpc::PiProcess::spawn(&options).map_err(|error| tr!("Could not start pi: {error}"))?;
    // Dropping the process stops pi, and the servers it started.
    let process = Arc::new(Mutex::new(Some(process)));
    let stop = {
        let process = process.clone();
        move || {
            drop(
                process
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .take(),
            );
        }
    };
    let timer = cx.background_executor().timer(TIMEOUT);
    let _watchdog = cx.background_spawn({
        let stop = stop.clone();
        async move {
            timer.await;
            stop();
        }
    });
    let end = loop {
        match events.recv().await {
            Ok(ClientEvent::ExtensionUi(request)) => {
                if let ExtensionUiMethod::SetStatus {
                    status_key,
                    status_text: Some(text),
                } = request.method
                    && status_key == known::STATUS_KEY
                    && let Some(report) = known::parse(&text)
                {
                    let done = report.done;
                    if mcp
                        .update(cx, |mcp, cx| mcp.answered(question, report, cx))
                        .is_err()
                        || done
                    {
                        break Ok(());
                    }
                }
            }
            Ok(ClientEvent::Disconnected) | Err(_) => {
                let process = process.lock().unwrap_or_else(PoisonError::into_inner);
                break Err(match process.as_ref() {
                    None => tr!("It did not answer in time.").to_owned(),
                    Some(process) => {
                        let detail = process
                            .stderr_tail()
                            .last()
                            .map_or_else(String::new, |line| format!(": {line}"));
                        tr!("pi stopped before it answered{detail}")
                    }
                });
            }
            Ok(_) => {}
        }
    };
    // Off the UI thread: ending the servers can take a moment.
    cx.background_spawn(async move { stop() }).detach();
    end
}

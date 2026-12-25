//! Signing in to a server and out of it, with `pi mcp login` and `pi mcp logout`: pi opens the
//! browser, waits for the answer and keeps the sign-in.

use i18n::tr;
use std::io::Read as _;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui_kit::*;

use super::{Login, Mcp};
use crate::app::config::AppConfig;

impl Mcp {
    /// Opens the sign-in of `id` in the browser. Closing that page leaves pi waiting, so
    /// [`Self::cancel_sign_in`] ends it.
    pub fn sign_in(&mut self, id: &str, cx: &mut Context<Self>) {
        self.login_errors.remove(id);
        if let Err(error) = self.use_account_address(id, true) {
            self.login_errors.insert(id.to_owned(), error.into());
            cx.notify();
            return;
        }
        self.update();
        let cancel = Arc::new(AtomicBool::new(false));
        let run = run(["mcp", "login", id], cancel.clone(), cx);
        let id = id.to_owned();
        let task = cx.spawn({
            let id = id.clone();
            async move |this, cx| {
                let result = run.await;
                let _ = this.update(cx, |this, cx| {
                    this.logins.remove(&id);
                    match result {
                        Ok(()) => this.ask(vec![id.clone()], cx),
                        Err(error) => {
                            log::warn!("signing in to {id} failed: {error}");
                            this.login_errors.insert(id.clone(), error.into());
                            this.without_account_again(&id);
                        }
                    }
                    this.changed(cx);
                });
            }
        });
        self.logins.insert(
            id,
            Login {
                cancel,
                _task: task,
            },
        );
        cx.notify();
    }

    /// Stops waiting for the browser.
    pub fn cancel_sign_in(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.logins.remove(id).is_some() {
            self.without_account_again(id);
            self.changed(cx);
        }
    }

    /// Signs out of `id`.
    pub fn sign_out(&mut self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        self.log_out(&id.clone(), cx, move |this, cx| {
            this.without_account_again(&id);
            this.changed(cx);
            if this.server(&id).is_some_and(|server| !server.off()) {
                this.ask(vec![id.clone()], cx);
            }
        });
    }

    /// Has pi forget the sign-in of `id`, then does `then`.
    pub(super) fn log_out(
        &mut self,
        id: &str,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        let run = run(["mcp", "logout", id], Arc::default(), cx);
        let id = id.to_owned();
        cx.spawn(async move |this, cx| {
            let result = run.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(()) => then(this, cx),
                Err(error) => {
                    log::warn!("signing out of {id} failed: {error}");
                    this.login_errors.insert(id, error.into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// A built-in server that works without an account has another address with one.
    fn use_account_address(&mut self, id: &str, account: bool) -> Result<(), String> {
        let Some((built_in, url)) = self.server(id).and_then(|server| {
            let url = server.config.as_ref()?["url"].as_str()?.to_owned();
            Some((server.built_in?, url))
        }) else {
            return Ok(());
        };
        let (from, to) = if account {
            (built_in.without_account(), built_in.with_account())
        } else {
            (built_in.with_account(), built_in.without_account())
        };
        let (Some(from), Some(to)) = (from, to) else {
            return Ok(());
        };
        if url != from {
            return Ok(());
        }
        self.edit_file(|file| {
            if let Some(mut config) = file.get(id).cloned() {
                config["url"] = to.into();
                file.set(id, config);
            }
            Ok(())
        })
    }

    fn without_account_again(&mut self, id: &str) {
        if let Err(error) = self.use_account_address(id, false) {
            log::warn!("could not change the address of {id} back: {error}");
        }
    }
}

/// Runs `pi` with `args` until it ends or `cancel` is set; its last line says what went wrong.
fn run(
    args: [&str; 3],
    cancel: Arc<AtomicBool>,
    cx: &App,
) -> impl Future<Output = Result<(), String>> + use<> {
    let config = cx.global::<AppConfig>().clone();
    let args = args.map(str::to_owned);
    let executor = cx.background_executor().clone();
    async move {
        config.child_env.wait().await;
        executor
            .spawn(async move { run_blocking(&config, &args, &cancel) })
            .await
    }
}

fn run_blocking(config: &AppConfig, args: &[String], cancel: &AtomicBool) -> Result<(), String> {
    let mut command = ::platform::command(&config.pi_program);
    command
        .args(args)
        .envs(config.child_env.vars().iter().cloned())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // In no project's folder.
    if let Some(dir) = pi_sessions::agent_dir().filter(|dir| dir.is_dir()) {
        command.current_dir(dir);
    }
    let mut child = command
        .spawn()
        .map_err(|error| tr!("Could not start pi: {error}"))?;
    // Read as it comes: a full pipe would keep pi from ending.
    let read = |pipe: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            String::from_utf8_lossy(&bytes).into_owned()
        })
    };
    let out = read(child.stdout.take().map(|pipe| Box::new(pipe) as _));
    let errors = read(child.stderr.take().map(|pipe| Box::new(pipe) as _));
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if cancel.load(Ordering::Relaxed) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(tr!("Cancelled.").into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(error) => return Err(error.to_string()),
        }
    };
    if status.success() {
        return Ok(());
    }
    let text = [errors, out]
        .into_iter()
        .filter_map(|text| text.join().ok())
        .collect::<Vec<_>>()
        .join("\n");
    Err(text
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .unwrap_or(tr!("pi could not do it."))
        .trim_start_matches("Error: ")
        .to_owned())
}

//! SSH hosts: opening conversations on them, connecting, their models, and managing them.

use super::*;

impl MainWindow {
    /// Opens a session on an SSH host: right away when the host is ready, else through the
    /// connect dialog (trust prompt, password, pi install), which opens it once connected.
    pub(super) fn open_remote(
        &mut self,
        target: RemoteTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ready = crate::hosts::hosts(cx)
            .read(cx)
            .status(&target.host)
            .is_ready();
        if ready {
            self.open_remote_now(target, window, cx);
            return;
        }
        let host = target.host.clone();
        self.pending_remote = Some((target, false));
        self.open_connect_dialog(host, true, window, cx);
    }

    pub(super) fn open_remote_now(
        &mut self,
        target: RemoteTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let RemoteTarget { host, folder, file } = target;
        match file {
            Some(file) => {
                let summary = crate::hosts::hosts(cx)
                    .read(cx)
                    .sessions(&host)
                    .iter()
                    .find(|session| session.path == file)
                    .cloned()
                    .unwrap_or_else(|| SessionSummary {
                        path: file,
                        id: String::new(),
                        cwd: folder,
                        name: None,
                        first_prompt: None,
                        side_chat_of: None,
                        inherited_prompts: None,
                        modified: std::time::SystemTime::UNIX_EPOCH,
                    });
                drop(self.open_session(Some(host), &summary, window, cx));
            }
            None => {
                let folder = folder.to_string_lossy().into_owned();
                self.new_remote_chat(host, folder, window, cx);
            }
        }
        let after = std::mem::take(&mut self.after_remote);
        if !after.is_empty() {
            self.open_panels(&after, window, cx);
        }
    }

    /// Opens the session restored at startup once its host connected quietly and listed its
    /// sessions, if the session still exists there (dropped if the host cannot be used without
    /// asking, or the session is gone).
    pub(super) fn check_pending_remote(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((target, true)) = self.pending_remote.clone() else {
            return;
        };
        let (status, loaded, exists) = {
            let hosts = crate::hosts::hosts(cx);
            let hosts = hosts.read(cx);
            let exists = hosts
                .sessions(&target.host)
                .iter()
                .any(|session| Some(&session.path) == target.file.as_ref());
            (
                hosts.status(&target.host),
                hosts.sessions_loaded(&target.host),
                exists,
            )
        };
        if status.is_ready() && loaded {
            self.pending_remote = None;
            // Only if the user has not started something else meanwhile.
            let chat = self.chat.read(cx);
            if exists
                && chat.session().read(cx).is_empty()
                && !chat.composer().read(cx).has_draft(cx)
            {
                self.open_remote_now(target, window, cx);
            }
        } else if !status.is_ready()
            && !status.is_busy()
            && status != crate::hosts::HostStatus::Idle
        {
            self.pending_remote = None;
        }
    }

    /// Connects to the visible session's host again and resumes the session.
    pub(super) fn reconnect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (host, folder, file) = {
            let session = self.chat.read(cx).session().read(cx);
            match session.host().cloned() {
                Some(host) => {
                    let file = session.session_file().filter(|_| !session.is_new());
                    (host, session.cwd().to_path_buf(), file)
                }
                None => {
                    // A local pi: start it again on the same session file.
                    self.reload_models(None, ReloadReason::Models, window, cx);
                    return;
                }
            }
        };
        self.pending_remote = Some((
            RemoteTarget {
                host: host.clone(),
                folder,
                file,
            },
            false,
        ));
        self.open_connect_dialog(host, true, window, cx);
    }

    /// "Add SSH connection": on success continues straight to connecting.
    pub(super) fn open_add_host(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.moving = None;
        let add = cx.new(AddHost::new);
        self.dialog_subscription =
            Some(
                cx.subscribe_in(&add, window, |this, _, event: &AddHostEvent, window, cx| {
                    let AddHostEvent::Added(host) = event;
                    window.close_dialog(cx);
                    let moving = this.moving;
                    this.open_connect_flow(host.clone(), window, cx);
                    this.moving = moving;
                }),
            );
        open_form_dialog(None, window, cx, move |dialog, _, _| {
            dialog
                .title("Add SSH connection")
                .w(px(480.))
                .child(add.clone())
        });
    }

    /// Connects to `host` (trust prompt, password, pi install) and lets the user pick a
    /// folder there.
    pub(super) fn open_connect_flow(
        &mut self,
        host: HostId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pending_remote = None;
        self.open_connect_dialog(host, false, window, cx);
    }

    /// The connect dialog; with `auto_open` it closes itself once the host is ready and
    /// opens [`Self::pending_remote`].
    pub(super) fn open_connect_dialog(
        &mut self,
        host: HostId,
        auto_open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.moving = None;
        let label = crate::hosts::hosts(cx).read(cx).label(&host);
        let title = if auto_open {
            format!("Connecting to {label}")
        } else {
            format!("Open a folder on {label}")
        };
        let flow = cx.new(|cx| ConnectFlow::new(host, auto_open, window, cx));
        self.dialog_subscription = Some(cx.subscribe_in(
            &flow,
            window,
            |this, _, event: &ConnectFlowEvent, window, cx| match event {
                ConnectFlowEvent::Open { host, folder } => {
                    window.close_dialog(cx);
                    let moving = this.moving.take();
                    let draft = this.take_moving_draft(moving, window, cx);
                    this.show_new_remote(host.clone(), folder.clone(), draft, window, cx);
                }
                ConnectFlowEvent::OpenTerminal { host } => {
                    window.close_dialog(cx);
                    this.open_remote_terminal(host.clone(), PathBuf::from("~"), window, cx);
                }
                ConnectFlowEvent::Ready { host } => {
                    window.close_dialog(cx);
                    if let Some((target, _)) = this.pending_remote.take()
                        && target.host == *host
                    {
                        this.open_remote_now(target, window, cx);
                    }
                }
            },
        ));
        open_form_dialog(None, window, cx, move |dialog, _, _| {
            dialog.title(title.clone()).w(px(520.)).child(flow.clone())
        });
    }

    /// The SSH host whose own models the visible session's pi uses; `None` when they are this
    /// computer's.
    pub(super) fn models_host(&self, cx: &App) -> Option<HostId> {
        self.host(cx)
            .filter(|host| !crate::hosts::hosts(cx).read(cx).uses_local_models(host))
    }

    /// The Models dialog, for this computer's models or those of `host`. After saving, pi restarts
    /// on the same session to load the file.
    pub(super) fn open_models_dialog(
        &mut self,
        open: ModelsOpen,
        host: Option<HostId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::chat::models_dialog::{ModelsDialog, ModelsDialogEvent};
        let title = match &host {
            Some(host) => format!("Models on {}", crate::hosts::hosts(cx).read(cx).label(host)),
            None => "Models".to_owned(),
        };
        // The visible session's pi reads this file.
        let visible = !self.welcome && self.models_host(cx) == host;
        let mut available = HashMap::new();
        if visible {
            for model in self.chat.read(cx).session().read(cx).models() {
                *available.entry(model.provider.clone()).or_insert(0) += 1;
            }
        }
        let can_sign_in = visible && self.folder_tools(cx);
        let dialog = cx.new(|cx| ModelsDialog::new(host, open, available, can_sign_in, window, cx));
        self.dialog_subscription = Some(cx.subscribe_in(
            &dialog,
            window,
            move |this, _, event: &ModelsDialogEvent, window, cx| {
                if !matches!(event, ModelsDialogEvent::Changed { .. }) {
                    window.close_dialog(cx);
                }
                match event {
                    ModelsDialogEvent::Changed { select } => {
                        if let Some((settings, _)) = &this.settings {
                            settings.update(cx, SettingsView::models_changed);
                        }
                        if visible {
                            this.reload_models(select.clone(), ReloadReason::Models, window, cx);
                        }
                    }
                    ModelsDialogEvent::Saved { select, note } => {
                        if let Some(note) = note {
                            window.push_notification(note.clone(), cx);
                        }
                        if let Some((settings, _)) = &this.settings {
                            settings.update(cx, SettingsView::models_changed);
                        }
                        if visible {
                            this.reload_models(select.clone(), ReloadReason::Models, window, cx);
                        }
                    }
                    ModelsDialogEvent::SignIn(provider) => {
                        this.close_settings(cx);
                        let login = OpenLogin {
                            logout: false,
                            provider: Some(provider.clone()),
                        };
                        this.open_login(&login, window, cx);
                    }
                }
            },
        ));
        open_form_dialog(None, window, cx, move |dialog_view, _, _| {
            dialog_view
                .title(title.clone())
                .w(px(600.))
                .child(dialog.clone())
        });
    }

    /// pi reads models.json only when it starts: restart the visible session's pi (resuming
    /// its session file) and select `select`. A working agent is not interrupted; the
    /// restart waits until it settles.
    pub(super) fn reload_models(
        &mut self,
        select: Option<(String, String)>,
        reason: ReloadReason,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Anything in flight (a run, a prompt being sent or waiting) must not be cut off.
        if self.chat.read(cx).session().read(cx).is_busy() {
            let chat = self.chat.entity_id();
            self.models_reload.retain(|pending| pending.chat != chat);
            self.models_reload.push(PendingReload { chat, select });
            let message = match reason {
                ReloadReason::Models => {
                    "Saved models.json. pi reloads it when the current turn finishes."
                }
                ReloadReason::Skills => {
                    "Saved. pi reloads its skills when the current turn finishes."
                }
                ReloadReason::Asked => "pi restarts when the current turn finishes.",
            };
            window.push_notification(message, cx);
            return;
        }
        let chat_id = self.chat.entity_id();
        self.models_reload.retain(|pending| pending.chat != chat_id);
        // Starting pi would connect again to a host that was turned off; Reconnect starts it
        // anew anyway.
        let off = self
            .host(cx)
            .is_some_and(|host| crate::hosts::hosts(cx).read(cx).is_turned_off(&host));
        if off {
            return;
        }
        let (cwd, file, host) = {
            let session = self.chat.read(cx).session().read(cx);
            (
                session.cwd().to_path_buf(),
                // pi has not written a new session's file: there is nothing to resume.
                session.session_file().filter(|_| !session.is_new()),
                session.host().cloned(),
            )
        };
        let chat = cx.new(|cx| ChatView::new(cwd, file, host, window, cx));
        let draft = take_draft(&self.chat, window, cx);
        set_draft(&chat, draft, window, cx);
        if let Some((provider, id)) = select {
            let session = chat.read(cx).session().clone();
            session.update(cx, |session, cx| {
                session.select_model_when_ready(provider, id, cx);
            });
        }
        // The old pi is idle; let it go rather than keep it in the background.
        let previous = self.chat.clone();
        self.keep_skills = self.skills_open;
        self.show_chat(chat, window, cx);
        self.keep_skills = false;
        self.background
            .retain(|(chat, _)| chat.entity_id() != previous.entity_id());
    }

    pub(super) fn on_saved_host_action(
        &mut self,
        action: &SavedHostAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::hosts::HostStatus;
        match action {
            SavedHostAction::Add => self.open_add_host(window, cx),
            SavedHostAction::Connect(host) => {
                let hosts = crate::hosts::hosts(cx);
                let asks = matches!(
                    hosts.read(cx).status(host),
                    HostStatus::NeedsTrust { .. } | HostStatus::KeyChanged
                );
                if asks {
                    // The dialog shows the host key to confirm, then closes itself.
                    self.pending_remote = None;
                    self.open_connect_dialog(host.clone(), true, window, cx);
                } else {
                    hosts.update(cx, |hosts, cx| hosts.connect(host, false, cx));
                }
            }
            SavedHostAction::Disconnect(host) => self.disconnect_host(host, window, cx),
            SavedHostAction::Rename(host) => {
                crate::remote_ui::open_rename_host(host, window, cx);
            }
            SavedHostAction::Change(host) => self.open_edit_host(host, window, cx),
            SavedHostAction::Remove(host) => {
                crate::remote_ui::confirm_remove_host(host, window, cx);
            }
        }
    }

    /// "Change…" of a saved connection: the form its settings are edited in.
    pub(super) fn open_edit_host(
        &mut self,
        host: &HostId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(edit) = EditHost::new(host, window, cx) else {
            return;
        };
        let label = crate::hosts::hosts(cx).read(cx).label(host);
        self.dialog_subscription = Some(cx.subscribe_in(
            &edit,
            window,
            |this, _, event: &EditHostEvent, window, cx| {
                window.close_dialog(cx);
                let EditHostEvent::Save(edit) = event;
                let edit = edit.clone();
                if edit.reconnects(cx) {
                    let host = edit.host.clone();
                    this.with_connection_closed(
                        &host,
                        "Reconnect",
                        move |cx| edit.apply(cx),
                        window,
                        cx,
                    );
                } else {
                    edit.apply(cx);
                }
            },
        ));
        open_form_dialog(None, window, cx, move |dialog, _, _| {
            dialog
                .title(format!("Change {label}"))
                .w(px(480.))
                .child(edit.clone())
        });
    }

    /// Turns `host`'s connection off, asking first when pi is working there.
    pub(super) fn disconnect_host(
        &mut self,
        host: &HostId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = host.clone();
        self.with_connection_closed(
            host,
            "Disconnect",
            move |cx| {
                crate::hosts::hosts(cx).update(cx, |hosts, cx| hosts.disconnect(&id, cx));
            },
            window,
            cx,
        );
    }

    /// Does `then`, which closes `host`'s connection, after asking ("Disconnect" or
    /// "Reconnect") when pi is working there.
    pub(super) fn with_connection_closed(
        &mut self,
        host: &HostId,
        verb: &'static str,
        then: impl Fn(&mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let working = std::iter::once(&self.chat)
            .chain(self.background.iter().map(|(chat, _)| chat))
            .filter(|chat| {
                chat.read(cx).session().read(cx).host() == Some(host) && keeps_working(chat, cx)
            })
            .count();
        if working == 0 {
            then(cx);
            return;
        }
        let label = crate::hosts::hosts(cx).read(cx).label(host);
        let title = if verb == "Disconnect" {
            format!("Disconnect from {label}?")
        } else {
            format!("Reconnect to {label}?")
        };
        let description = if working == 1 {
            "pi is working in a session there and stops. You can resume the session later."
                .to_owned()
        } else {
            format!(
                "pi is working in {working} sessions there and stops. You can resume them later."
            )
        };
        let then = std::rc::Rc::new(then);
        window.open_alert_dialog(cx, move |alert, _, _| {
            let then = then.clone();
            alert
                .title(title.clone())
                .description(description.clone())
                .confirm()
                .ok_text(verb)
                .ok_variant(component::button::ButtonVariant::Danger)
                .on_ok(move |_, _, cx| {
                    then(cx);
                    true
                })
        });
    }

    /// "Manage SSH connections".
    pub(super) fn open_manage_hosts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let manage = cx.new(|cx| ManageHosts::new(window, cx));
        self.dialog_subscription = Some(cx.subscribe_in(
            &manage,
            window,
            |this, _, event: &ManageHostsEvent, window, cx| match event {
                ManageHostsEvent::Add => {
                    window.close_dialog(cx);
                    this.open_add_host(window, cx);
                }
            },
        ));
        open_form_dialog(None, window, cx, move |dialog, _, _| {
            dialog
                .title("SSH connections")
                .w(px(560.))
                .child(manage.clone())
        });
    }

    pub(super) fn new_remote_chat(
        &mut self,
        host: HostId,
        folder: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_new_remote(host, folder, None, window, cx);
    }

    pub(super) fn show_new_remote(
        &mut self,
        host: HostId,
        folder: String,
        draft: Option<Draft>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::hosts::hosts(cx).update(cx, |hosts, cx| hosts.touch_folder(&host, &folder, cx));
        self.show_new(Some(host), PathBuf::from(folder), draft, window, cx);
    }
}

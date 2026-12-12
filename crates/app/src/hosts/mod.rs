//! Saved SSH hosts: their connections, installing pi there, their sessions and dialogs.
//!
//! That is their live connection status (the device button's dot), automatic pi installs, password
//! / passphrase prompts, and the pi sessions stored on each host.
//!
//! Connections use the system `ssh` with a shared master connection per host (see the
//! `remote` crate), so every later command, including the pi process itself, reuses it. All
//! ssh calls block, so they run on the background executor; the UI only reads [`HostStatus`]
//! and the cached session lists.
//!
//! The dialogs and Settings cards for SSH connections are in [`ui`]; [`devices`] says which saved
//! host a model server runs on.

mod connection;
pub mod devices;
mod model_link;
mod sessions;
pub mod ui;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::*;
use pi_sessions::SessionSummary;
use remote::{
    AskpassServer, HostId, HostStore, Probe, Prompt, RemoteError, SavedHost, SessionIndex, Ssh,
    Target,
};

use connection::ConnectMode;

/// How often live connections are re-checked (a dropped one turns its dot grey) and their
/// session lists refreshed.
const CHECK_EVERY: Duration = Duration::from_secs(30);

/// What the device button shows for a host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostStatus {
    /// Not connected yet (grey).
    Idle,
    /// Connecting and probing (amber).
    Connecting,
    /// Connected; installing pi there (amber). `step` says what is happening.
    Installing { step: SharedString },
    /// Connected and pi was found (green).
    Connected,
    /// The host key is unknown; the user must confirm this fingerprint first.
    NeedsTrust { fingerprint: SharedString },
    /// The host presented a different key than the recorded one.
    KeyChanged,
    /// Connected, but pi is not there: not installed yet (`error: None`, e.g. after a quiet
    /// connect at startup) or the install / custom pi command failed.
    MissingPi { error: Option<SharedString> },
    /// Connecting failed (red); the message is shown in the tooltip and dialog.
    Failed(SharedString),
}

/// Notes a host's new status in the log.
fn log_status(id: &HostId, status: &HostStatus) {
    let host = &id.0;
    match status {
        HostStatus::Idle => log::info!("host {host}: not connected"),
        HostStatus::Connecting => log::info!("host {host}: connecting"),
        HostStatus::Installing { step } => log::info!("host {host}: installing pi: {step}"),
        HostStatus::Connected => log::info!("host {host}: connected"),
        HostStatus::NeedsTrust { .. } => {
            log::info!("host {host}: its key is new, waiting for it to be trusted");
        }
        HostStatus::KeyChanged => log::warn!("host {host}: its key is not the one recorded"),
        HostStatus::MissingPi { error: None } => log::info!("host {host}: pi is not installed"),
        HostStatus::MissingPi { error: Some(error) } => {
            log::warn!("host {host}: pi is missing: {error}");
        }
        HostStatus::Failed(error) => log::warn!("host {host}: connecting failed: {error}"),
    }
}

impl HostStatus {
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Connected)
    }

    /// The shared connection is up (pi may still be missing).
    pub fn is_connected(&self) -> bool {
        matches!(
            self,
            Self::Connected | Self::MissingPi { .. } | Self::Installing { .. }
        )
    }

    /// Still working towards a result.
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Connecting | Self::Installing { .. })
    }
}

/// The command that installs pi by hand (shown when the automatic install failed).
pub const INSTALL_PI: &str = "curl -fsSL https://pi.dev/install.sh | sh";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostsEvent {
    /// A host's status changed (or the list of hosts did).
    Changed,
    /// The session list of this host changed.
    SessionsChanged(HostId),
    /// ssh asks the user something; take it with [`Hosts::take_prompt`].
    Prompt,
}

/// Sessions known on one host.
#[derive(Default)]
struct HostSessions {
    index: Arc<Mutex<SessionIndex>>,
    list: Vec<SessionSummary>,
    loaded: bool,
    error: Option<SharedString>,
}

pub struct Hosts {
    store: HostStore,
    /// Where `store` is saved (nowhere in tests).
    path: Option<PathBuf>,
    status: HashMap<HostId, HostStatus>,
    probes: HashMap<HostId, Probe>,
    /// One `Ssh` per host, shared so remote [`workspace::Location`]s compare equal.
    ssh: HashMap<HostId, Arc<Ssh>>,
    sessions: HashMap<HostId, HostSessions>,
    refreshing: HashSet<HostId>,
    askpass: Option<AskpassServer>,
    prompts: VecDeque<Prompt>,
    /// Whether pi on each host uses this computer's models (see [`relay`]).
    links: HashMap<HostId, LinkState>,
    /// Counts each host's connection attempts and disconnects, so one that was overtaken
    /// (turned off meanwhile) no longer changes the status.
    attempts: HashMap<HostId, u64>,
    _tasks: Vec<Task<()>>,
}

/// A host's model link.
#[derive(Debug, Clone)]
enum LinkState {
    Linked(relay::Link),
    /// pi there uses the host's own models; tried again when this computer's settings change
    /// or the host is connected again.
    Failed {
        error: SharedString,
        stamp: relay::Stamp,
    },
}

impl EventEmitter<HostsEvent> for Hosts {}

/// The app-wide [`Hosts`] entity.
pub struct HostsHandle(pub Entity<Hosts>);

impl Global for HostsHandle {}

pub fn init(cx: &mut App) {
    let hosts = cx.new(Hosts::new);
    cx.set_global(HostsHandle(hosts));
}

pub fn hosts(cx: &App) -> Entity<Hosts> {
    cx.global::<HostsHandle>().0.clone()
}

impl Hosts {
    /// With the given saved hosts and nothing running in the background.
    #[cfg(test)]
    pub fn for_tests(hosts: Vec<SavedHost>) -> Self {
        Self {
            store: HostStore { hosts },
            path: None,
            status: HashMap::new(),
            probes: HashMap::new(),
            ssh: HashMap::new(),
            sessions: HashMap::new(),
            refreshing: HashSet::new(),
            askpass: None,
            prompts: VecDeque::new(),
            links: HashMap::new(),
            attempts: HashMap::new(),
            _tasks: Vec::new(),
        }
    }

    #[cfg(test)]
    pub fn set_status_for_tests(
        &mut self,
        id: &HostId,
        status: HostStatus,
        cx: &mut Context<Self>,
    ) {
        self.set_status(id, status, cx);
    }

    fn new(cx: &mut Context<Self>) -> Self {
        let path = HostStore::path();
        let store = path.as_deref().map_or_default(HostStore::load);
        // Close shared connections when the app quits (they would linger for ControlPersist).
        cx.on_app_quit(|this, _| {
            let ssh: Vec<Arc<Ssh>> = this
                .store
                .hosts
                .iter()
                .filter_map(|host| {
                    let ssh = this.ssh.get(&host.id)?;
                    let up = this.status(&host.id).is_connected() || ssh.is_closed();
                    up.then(|| ssh.clone())
                })
                .collect();
            async move {
                relay::stop();
                for ssh in ssh {
                    ssh.disconnect();
                }
            }
        })
        .detach();

        let (prompt_sender, prompt_receiver) = async_channel::unbounded::<Prompt>();
        let askpass = AskpassServer::start(&Ssh::default_control_dir(), prompt_sender)
            .map_err(|error| log::warn!("password prompts are unavailable: {error}"))
            .ok();
        let prompts = cx.spawn(async move |this, cx| {
            while let Ok(prompt) = prompt_receiver.recv().await {
                let pushed = this.update(cx, |this, cx| {
                    this.prompts.push_back(prompt);
                    cx.emit(HostsEvent::Prompt);
                });
                if pushed.is_err() {
                    break;
                }
            }
        });
        let checker = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(CHECK_EVERY).await;
                let Ok(targets) = this.update(cx, |this, _| {
                    this.store
                        .hosts
                        .iter()
                        .filter(|host| this.status(&host.id).is_connected())
                        .filter_map(|host| Some((host.id.clone(), this.ssh.get(&host.id)?.clone())))
                        .collect::<Vec<_>>()
                }) else {
                    break;
                };
                for (id, ssh) in targets {
                    let master = cx
                        .background_executor()
                        .spawn(async move { ssh.master_pid() })
                        .await;
                    let alive = master.is_some();
                    let _ = this.update(cx, |this, cx| {
                        // A new connection lost the port forward: write the host's settings
                        // again before the next session there.
                        if let Some(LinkState::Linked(link)) = this.links.get_mut(&id)
                            && link.master_pid != master
                        {
                            link.master_pid = None;
                        }
                        if alive {
                            this.refresh_sessions(&id, cx);
                        } else if this.status(&id).is_connected() {
                            this.set_status(&id, HostStatus::Idle, cx);
                        }
                    });
                }
            }
        });

        let mut this = Self {
            store,
            path,
            status: HashMap::new(),
            probes: HashMap::new(),
            ssh: HashMap::new(),
            sessions: HashMap::new(),
            refreshing: HashSet::new(),
            askpass,
            prompts: VecDeque::new(),
            links: HashMap::new(),
            attempts: HashMap::new(),
            _tasks: vec![prompts, checker],
        };
        // With "Connect saved SSH connections at start" (Settings), connect them quietly in
        // the background so their dots and sessions are there when needed. Quiet: no prompts
        // and no installs; failures only colour the dot.
        let at_start = cx
            .try_global::<crate::app::settings::AppSettings>()
            .is_some_and(|settings| settings.connect_hosts_at_start);
        if at_start {
            let ids: Vec<HostId> = this
                .store
                .hosts
                .iter()
                .map(|host| host.id.clone())
                .collect();
            for id in ids {
                this.connect_with(&id, ConnectMode::Quiet, cx);
            }
        }
        this
    }

    /// Connects `id` in the background without prompts or installs (e.g. to reopen its last
    /// session at start); failures only colour its dot.
    pub fn connect_quietly(&mut self, id: &HostId, cx: &mut Context<Self>) {
        if !self.status(id).is_connected() {
            self.connect_with(id, ConnectMode::Quiet, cx);
        }
    }

    pub fn hosts(&self) -> &[SavedHost] {
        &self.store.hosts
    }

    pub fn get(&self, id: &HostId) -> Option<&SavedHost> {
        self.store.get(id)
    }

    pub fn label(&self, id: &HostId) -> String {
        self.get(id)
            .map_or_else(|| id.0.clone(), |host| host.label.clone())
    }

    pub fn status(&self, id: &HostId) -> HostStatus {
        self.status.get(id).cloned().unwrap_or(HostStatus::Idle)
    }

    pub fn probe(&self, id: &HostId) -> Option<&Probe> {
        self.probes.get(id)
    }

    /// The ssh handle of a saved host (shared; cheap to clone).
    pub fn ssh(&self, id: &HostId) -> Option<Arc<Ssh>> {
        if let Some(ssh) = self.ssh.get(id) {
            return Some(ssh.clone());
        }
        self.store
            .get(id)
            .map(|host| Arc::new(Ssh::new(host.target.clone())))
    }

    fn ssh_mut(&mut self, id: &HostId) -> Option<Arc<Ssh>> {
        let target = self.store.get(id)?.target.clone();
        Some(
            self.ssh
                .entry(id.clone())
                .or_insert_with(|| Arc::new(Ssh::new(target)))
                .clone(),
        )
    }

    /// Where a folder on this host lives, for the diff / files panels and the file picker.
    pub fn location(&mut self, id: &HostId) -> workspace::Location {
        match self.ssh_mut(id) {
            Some(ssh) => workspace::Location::Remote(ssh),
            None => workspace::Location::Local,
        }
    }

    /// The pi command to start on the host: the path the probe found, else the saved one.
    pub fn pi_command(&self, id: &HostId) -> Option<String> {
        let host = self.get(id)?;
        Some(
            self.probe(id)
                .and_then(|probe| probe.pi_path.clone())
                .unwrap_or_else(|| host.pi_command().to_owned()),
        )
    }

    /// Sessions stored on the host (newest first), as of the last refresh.
    pub fn sessions(&self, id: &HostId) -> &[SessionSummary] {
        self.sessions.get(id).map_or(&[], |sessions| &sessions.list)
    }

    /// Whether the host's sessions were listed at least once.
    pub fn sessions_loaded(&self, id: &HostId) -> bool {
        self.sessions
            .get(id)
            .is_some_and(|sessions| sessions.loaded)
    }

    pub fn sessions_error(&self, id: &HostId) -> Option<SharedString> {
        self.sessions
            .get(id)
            .and_then(|sessions| sessions.error.clone())
    }

    /// The next question from ssh, if any.
    pub fn take_prompt(&mut self) -> Option<Prompt> {
        self.prompts.pop_front()
    }

    // ---- managing hosts ------------------------------------------------------

    /// Saves a new host (or returns the existing one with the same target).
    pub fn add(&mut self, label: String, target: Target, cx: &mut Context<Self>) -> HostId {
        let id = self.store.add(label, target);
        self.save(cx);
        cx.emit(HostsEvent::Changed);
        cx.notify();
        id
    }

    pub fn remove(&mut self, id: &HostId, cx: &mut Context<Self>) {
        self.disconnect(id, cx);
        self.ssh.remove(id);
        self.store.remove(id);
        self.status.remove(id);
        self.probes.remove(id);
        self.sessions.remove(id);
        self.save(cx);
        cx.emit(HostsEvent::Changed);
        cx.emit(HostsEvent::SessionsChanged(id.clone()));
        cx.notify();
    }

    pub fn rename(&mut self, id: &HostId, label: String, cx: &mut Context<Self>) {
        let label = label.trim().to_owned();
        if label.is_empty() {
            return;
        }
        if let Some(host) = self.store.get_mut(id) {
            host.label = label;
            self.save(cx);
            cx.emit(HostsEvent::Changed);
            cx.notify();
        }
    }

    /// Sets the command that starts pi on the host (empty: `pi`) and checks it again.
    pub fn set_pi_command(&mut self, id: &HostId, command: String, cx: &mut Context<Self>) {
        let command = Some(command.trim().to_owned()).filter(|command| !command.is_empty());
        let Some(host) = self.store.get_mut(id) else {
            return;
        };
        if host.pi_command == command {
            return;
        }
        host.pi_command = command;
        self.probes.remove(id);
        self.save(cx);
        if self.status(id).is_connected() {
            self.status.remove(id);
            self.connect(id, false, cx);
        }
        cx.emit(HostsEvent::Changed);
        cx.notify();
    }

    /// Changes what a saved host connects to. What is known about the old one (its status and
    /// sessions) is dropped; a host that was on is connected again with the new settings.
    pub fn set_target(&mut self, id: &HostId, target: Target, cx: &mut Context<Self>) {
        let Some(host) = self.store.get(id) else {
            return;
        };
        if host.target == target {
            return;
        }
        let status = self.status(id);
        let was_on = status.is_connected() || status.is_busy();
        let was_turned_off = self.is_turned_off(id);
        self.disconnect(id, cx);
        let old = self.ssh.remove(id);
        if let Some(host) = self.store.get_mut(id) {
            host.target = target;
        }
        if was_turned_off && let Some(ssh) = self.ssh_mut(id) {
            ssh.close();
        }
        self.probes.remove(id);
        self.links.remove(id);
        self.sessions.remove(id);
        self.save(cx);
        cx.emit(HostsEvent::Changed);
        cx.emit(HostsEvent::SessionsChanged(id.clone()));
        cx.notify();
        let Some(old) = old.filter(|_| was_on) else {
            return;
        };
        // The new settings may use the same control socket: end the old connection first.
        let (id, attempt) = (id.clone(), self.attempt(id));
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .spawn(async move { old.disconnect_closed() })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.attempt(&id) == attempt {
                    this.connect(&id, false, cx);
                }
            });
        });
        self._tasks.retain(|task| !task.is_ready());
        self._tasks.push(task);
    }

    /// The saved host, other than `id`, that already connects to `target`.
    pub fn other_with_target(&self, id: &HostId, target: &Target) -> Option<&SavedHost> {
        self.hosts()
            .iter()
            .find(|host| host.id != *id && host.target == *target)
    }

    /// Remembers `folder` as the host's most recent folder.
    pub fn touch_folder(&mut self, id: &HostId, folder: &str, cx: &mut Context<Self>) {
        self.store.touch_folder(id, folder);
        self.save(cx);
    }

    fn save(&self, cx: &mut Context<Self>) {
        let (Some(path), store) = (self.path.clone(), self.store.clone()) else {
            return;
        };
        crate::app::persist::save_in_background(cx, path, move |path| store.save(path));
    }

    fn set_status(&mut self, id: &HostId, status: HostStatus, cx: &mut Context<Self>) {
        if self.status.get(id) != Some(&status) {
            log_status(id, &status);
            self.status.insert(id.clone(), status);
            cx.emit(HostsEvent::Changed);
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AppContext as _, TestAppContext};

    use super::{HostStatus, Hosts};

    /// Turning a host off takes effect at once, and what its connection attempt still reports
    /// no longer counts.
    #[gpui_kit::test]
    #[allow(clippy::unused_async)] // gpui tests take an async body
    async fn disconnecting_overtakes_a_connection_attempt(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let mut store = remote::HostStore::default();
        let alias = "pistachio-test.invalid".to_owned();
        let id = store.add(alias.clone(), remote::Target::Alias { alias });
        let hosts = cx.new(|_| Hosts::for_tests(store.hosts));
        hosts.update(cx, |hosts, cx| {
            assert!(!hosts.is_turned_off(&id));
            let attempt = hosts.next_attempt(&id);
            assert!(hosts.set_attempt_status(&id, attempt, HostStatus::Connecting, cx));
            hosts.disconnect(&id, cx);
            assert!(hosts.is_turned_off(&id));
            assert_eq!(hosts.status(&id), HostStatus::Idle);
            assert!(!hosts.set_attempt_status(&id, attempt, HostStatus::Connected, cx));
            assert_eq!(hosts.status(&id), HostStatus::Idle);
        });
    }

    /// Changing what a host connects to drops everything known about the old one.
    #[gpui_kit::test]
    #[allow(clippy::unused_async)] // gpui tests take an async body
    async fn a_changed_target_starts_over(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let alias = |alias: &str| remote::Target::Alias {
            alias: alias.to_owned(),
        };
        let mut store = remote::HostStore::default();
        let id = store.add("one".into(), alias("pistachio-one.invalid"));
        let other = store.add("two".into(), alias("pistachio-two.invalid"));
        let hosts = cx.new(|_| Hosts::for_tests(store.hosts));
        hosts.update(cx, |hosts, cx| {
            // Never connected: it stays off, and is not "turned off" for the new target.
            let old = hosts.ssh_mut(&id).unwrap();
            hosts.set_target(&id, alias("pistachio-three.invalid"), cx);
            assert!(old.is_closed());
            assert_eq!(hosts.status(&id), HostStatus::Idle);
            assert!(!hosts.is_turned_off(&id));
            let new = hosts.ssh_mut(&id).unwrap();
            assert_eq!(new.target(), &alias("pistachio-three.invalid"));
            assert_eq!(hosts.get(&id).unwrap().label, "one");
            // Turned off, it stays so.
            hosts.disconnect(&id, cx);
            hosts.set_target(&id, alias("pistachio-four.invalid"), cx);
            assert!(hosts.is_turned_off(&id));
            let taken = hosts.other_with_target(&id, &alias("pistachio-two.invalid"));
            assert_eq!(taken.map(|host| host.id.clone()), Some(other.clone()));
            let own = hosts.get(&id).unwrap().target.clone();
            assert!(hosts.other_with_target(&id, &own).is_none());
        });
    }

    /// Off and on again over a real host: the shared connection ends and nothing brings it
    /// back until it is turned on. Own control folder, so other connections are left alone.
    /// Run with `PISTACHIO_SSH_TEST_HOST=<alias> cargo test -p pistachio -- --ignored turning_off`.
    #[test]
    #[ignore = "needs PISTACHIO_SSH_TEST_HOST (an ssh alias with key auth)"]
    fn turning_off_ends_the_shared_connection() {
        let Ok(alias) = std::env::var("PISTACHIO_SSH_TEST_HOST") else {
            return;
        };
        let dir = tempfile::Builder::new()
            .prefix("ap")
            .tempdir_in("/tmp")
            .unwrap();
        let ssh =
            remote::Ssh::with_control_dir(remote::Target::Alias { alias }, dir.path().join("cm"));
        ssh.connect(false).unwrap();
        assert!(ssh.is_connected());
        ssh.close();
        ssh.disconnect_closed();
        assert!(!ssh.is_connected());
        assert!(ssh.exec("true").is_err());
        assert!(!ssh.is_connected());
        // Turned off while it connects: the new connection is ended too.
        ssh.reopen();
        let connecting = {
            let ssh = ssh.clone();
            std::thread::spawn(move || ssh.connect(false))
        };
        std::thread::sleep(std::time::Duration::from_millis(50));
        ssh.close();
        ssh.disconnect_closed();
        let _ = connecting.join().unwrap();
        assert!(!ssh.is_connected());
        // On again before the old connection was ended: it stays.
        ssh.reopen();
        ssh.connect(false).unwrap();
        ssh.close();
        ssh.reopen();
        ssh.disconnect_closed();
        assert!(ssh.is_connected());
        ssh.disconnect();
    }

    /// ssh asks for a password through the app's own askpass (this crate's binary started by
    /// ssh); the test cancels, so no password is sent. Needs a host that offers password
    /// login: `PISTACHIO_SSH_PASSWORD_HOST=<alias> cargo build && cargo test -p pistachio -- \
    /// --ignored askpass_prompt_reaches_the_app`.
    #[test]
    #[ignore = "needs PISTACHIO_SSH_PASSWORD_HOST and the built pistachio binary"]
    fn askpass_prompt_reaches_the_app() {
        let Ok(alias) = std::env::var("PISTACHIO_SSH_PASSWORD_HOST") else {
            return;
        };
        // The app binary next to this test's build folders (`target/debug/pistachio`).
        let test = std::env::current_exe().unwrap();
        let exe = test
            .ancestors()
            .map(|dir| dir.join("pistachio"))
            .find(|path| path.is_file())
            .unwrap_or_default();
        assert!(exe.exists(), "build the app first: {}", exe.display());
        let dir = tempfile::Builder::new()
            .prefix("ap")
            .tempdir_in("/tmp")
            .unwrap();
        let (sender, prompts) = async_channel::unbounded();
        let server = remote::AskpassServer::start(dir.path(), sender).unwrap();
        let ssh =
            remote::Ssh::with_control_dir(remote::Target::Alias { alias }, dir.path().join("cm"));
        let answerer = std::thread::spawn(move || {
            let prompt = prompts.recv_blocking().expect("ssh asked through the app");
            eprintln!("prompt: {:?} (secret: {})", prompt.text, prompt.is_secret());
            assert!(
                prompt.text.to_lowercase().contains("password"),
                "{}",
                prompt.text
            );
            assert!(prompt.is_secret());
            prompt.answer(None);
        });
        let result = ssh.connect_interactive(&server.env(&exe), false);
        eprintln!("connect after cancelling: {result:?}");
        answerer.join().unwrap();
        assert!(result.is_err());
    }

    /// End to end over a real SSH host, without installing anything there: pi-rpc's scripted
    /// fake pi is passed inline to the remote `python3`, started through the same
    /// `Ssh::command` + launcher path a remote session uses, and answers `get_state`.
    /// Run with `PISTACHIO_SSH_TEST_HOST=<alias> cargo test -p pistachio -- --ignored rpc_over_ssh`.
    #[test]
    #[ignore = "needs PISTACHIO_SSH_TEST_HOST (an ssh alias with key auth and python3)"]
    fn rpc_over_ssh() {
        let Ok(alias) = std::env::var("PISTACHIO_SSH_TEST_HOST") else {
            return;
        };
        let ssh = remote::Ssh::new(remote::Target::Alias { alias });
        ssh.connect(false).expect("connect");
        let script = include_str!("../../../pi-rpc/tests/fake_pi.py");
        let argv = ["python3", "-u", "-c", script, "--mode", "rpc"].map(str::to_owned);
        let (program, args) = ssh.command(Some("~"), &argv);
        let mut options = pi_rpc::SpawnOptions::new(std::env::temp_dir());
        options.launcher = Some(pi_rpc::Launcher { program, args });
        let (process, _events) = pi_rpc::PiProcess::spawn(&options).expect("spawn ssh");
        let state =
            futures::executor::block_on(process.client().get_state()).expect("get_state over ssh");
        assert_eq!(state.session_id, "s1");
        // The shared connection is left to expire (ControlPersist): other tests use it too.
        drop(process);
    }
}

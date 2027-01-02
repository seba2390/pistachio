//! MCP servers: services online and programs here that give the model more tools.
//!
//! This module keeps the list (see [`mcp_servers`]), changes `mcp.json` and the settings, asks pi
//! how each server is, and signs in; [`dialogs`] has the windows. Settings → MCP servers and the
//! message box's plug button show it. [`sculta`], [`zword`] and [`ownplayer`] download the built-in
//! servers of those names.

use i18n::tr;

pub mod dialogs;
mod login;
pub mod ownplayer;
mod probe;
pub mod sculta;
#[cfg(test)]
mod tests;
pub mod zword;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::component::Icon;
use gpui_kit::*;
use mcp_servers::catalog::Computer;
use mcp_servers::file::{Edited, SIGN_INS};
use mcp_servers::{Known, McpFile, Permission, Server, Settings, State, Symbol};
use widgets::AppIcon;

use crate::app::config::AppConfig;
use crate::pi::place::PiPlace;

/// How a server is, as its row and its window show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Its program isn't on this computer.
    NotInstalled,
    /// Used nowhere.
    Off,
    Connecting,
    /// Its page is open in the browser.
    SigningIn,
    Connected,
    NeedsSignIn,
    Failed(SharedString),
}

impl Status {
    pub fn label(&self) -> &'static str {
        match self {
            Self::NotInstalled => tr!("Not installed"),
            Self::Off => tr!("Off"),
            Self::Connecting => tr!("Connecting…"),
            Self::SigningIn => tr!("Signing in…"),
            Self::Connected => tr!("Connected"),
            Self::NeedsSignIn => tr!("Sign in needed"),
            Self::Failed(_) => tr!("Not connected"),
        }
    }

    pub fn color(&self, cx: &App) -> Hsla {
        use gpui_kit::component::ActiveTheme as _;
        let palette = widgets::theme::palette(cx);
        match self {
            Self::NotInstalled | Self::Off => cx.theme().muted_foreground,
            Self::Connecting | Self::SigningIn | Self::NeedsSignIn => palette.warning,
            Self::Connected => palette.success,
            Self::Failed(_) => palette.error,
        }
    }
}

/// The icon of a server.
pub fn icon(symbol: Symbol) -> Icon {
    match symbol {
        Symbol::HuggingFace => AppIcon::BrandHuggingFace,
        Symbol::Context7 => AppIcon::BrandContext7,
        Symbol::Sculta => AppIcon::Cone,
        Symbol::Zword => AppIcon::BrandZword,
        Symbol::OwnPlayer => AppIcon::BrandOwnPlayer,
        Symbol::SolidCraft => AppIcon::BrandSolidCraft,
        Symbol::Notion => AppIcon::BrandNotion,
        Symbol::Linear => AppIcon::BrandLinear,
        Symbol::Sentry => AppIcon::BrandSentry,
        Symbol::GitHub => AppIcon::Github,
        Symbol::GitLab => AppIcon::BrandGitlab,
        Symbol::Figma => AppIcon::BrandFigma,
        Symbol::Slack => AppIcon::BrandSlack,
        Symbol::Blender => AppIcon::BrandBlender,
        Symbol::Plug => AppIcon::Plug,
    }
    .into()
}

/// The servers or where they are used changed: open sessions read them again.
#[derive(Debug, Clone, Copy)]
pub struct Changed;

#[allow(clippy::struct_excessive_bools)] // independent: each download's check, and pi asked
pub struct Mcp {
    /// The settings' folder.
    dir: PathBuf,
    /// pi's agent folder, with `mcp.json`.
    agent_dir: PathBuf,
    file: McpFile,
    /// Why `mcp.json` can't be read.
    file_error: Option<SharedString>,
    settings: Settings,
    computer: Computer,
    known: BTreeMap<String, Known>,
    signed_in: BTreeSet<String>,
    servers: Vec<Server>,
    /// pi was asked since Settings opened.
    asked: bool,
    /// The servers pi is being asked about, by question.
    asking: HashMap<usize, (BTreeSet<String>, Task<()>)>,
    questions: usize,
    /// The sign-ins open in the browser, by server.
    logins: HashMap<String, Login>,
    /// The servers just added: one that wants a sign-in gets it right away.
    added: BTreeSet<String>,
    /// Why a sign-in failed, by server.
    login_errors: HashMap<String, SharedString>,
    /// Sculta being downloaded, and why that failed.
    sculta: Option<sculta::Running>,
    sculta_error: Option<SharedString>,
    sculta_checking: bool,
    zword: Option<zword::Running>,
    zword_error: Option<SharedString>,
    zword_checking: bool,
    ownplayer: Option<ownplayer::Running>,
    ownplayer_error: Option<SharedString>,
    ownplayer_checking: bool,
}

struct Login {
    cancel: Arc<AtomicBool>,
    _task: Task<()>,
}

impl Drop for Login {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl EventEmitter<Changed> for Mcp {}

struct McpHandle(Entity<Mcp>);

impl Global for McpHandle {}

/// The MCP servers of this computer.
pub fn mcp(cx: &mut App) -> Entity<Mcp> {
    if let Some(mcp) = try_mcp(cx) {
        return mcp;
    }
    let dir = cx.global::<AppConfig>().mcp_dir.clone();
    // Tests keep to their own folder.
    let agent_dir = if cfg!(test) {
        dir.join("agent")
    } else {
        pi_sessions::agent_dir().unwrap_or_else(|| dir.clone())
    };
    let mcp = cx.new(|cx| Mcp::new(dir, agent_dir, cx));
    cx.set_global(McpHandle(mcp.clone()));
    mcp
}

pub fn try_mcp(cx: &App) -> Option<Entity<Mcp>> {
    cx.try_global::<McpHandle>().map(|handle| handle.0.clone())
}

impl Mcp {
    fn new(dir: PathBuf, agent_dir: PathBuf, cx: &App) -> Self {
        let mut this = Self {
            known: mcp_servers::known::load(&dir),
            settings: Settings::load(&dir),
            dir,
            agent_dir,
            file: McpFile::default(),
            file_error: None,
            computer: Computer::default(),
            signed_in: BTreeSet::new(),
            servers: Vec::new(),
            asked: false,
            asking: HashMap::new(),
            questions: 0,
            logins: HashMap::new(),
            added: BTreeSet::new(),
            login_errors: HashMap::new(),
            sculta: None,
            sculta_error: None,
            sculta_checking: false,
            zword: None,
            zword_error: None,
            zword_checking: false,
            ownplayer: None,
            ownplayer_error: None,
            ownplayer_checking: false,
        };
        this.settle_permissions();
        this.read(cx);
        this
    }

    /// Reads what may have changed elsewhere: `mcp.json`, the sign-ins, the programs here.
    fn read(&mut self, cx: &App) {
        let config = cx.global::<AppConfig>();
        let path = config
            .child_env
            .ready()
            .unwrap_or_default()
            .iter()
            .find(|(name, _)| name == "PATH")
            .map(|(_, path)| path.clone())
            .or_else(|| std::env::var_os("PATH"));
        self.computer = sculta::computer(path.as_deref(), config.home.as_deref(), &self.dir);
        match self.read_file() {
            Ok(file) => {
                self.file = file;
                self.file_error = None;
            }
            Err(error) => {
                self.file = McpFile::default();
                self.file_error = Some(error.into());
            }
        }
        self.update();
    }

    /// Reads all of it again and shows it.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let before = self.servers.clone();
        self.read(cx);
        if self.servers != before {
            cx.emit(Changed);
        }
        cx.notify();
    }

    /// Settings opened: ask pi again when the page is shown (what is known stays shown).
    pub fn mark_stale(&mut self) {
        self.asked = false;
    }

    /// The page is shown: reads everything again and asks pi how the servers are, unless that
    /// was done since Settings opened.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.asked {
            return;
        }
        self.asked = true;
        self.reload(cx);
        let used: Vec<String> = self
            .servers
            .iter()
            .filter(|server| !server.off() && server.config.is_some())
            .map(|server| server.id.clone())
            .collect();
        self.ask(used, cx);
    }

    /// Works out the list from the file and the settings.
    fn update(&mut self) {
        self.servers = mcp_servers::servers(&self.file, &self.settings, &self.computer);
        let sign_ins = std::fs::read_to_string(self.agent_dir.join(SIGN_INS)).unwrap_or_default();
        self.signed_in = self
            .file
            .servers()
            .filter(|(name, config)| mcp_servers::file::signed_in(&sign_ins, name, config))
            .map(|(name, _)| name.to_owned())
            .collect();
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.update();
        cx.emit(Changed);
        cx.notify();
    }

    pub fn servers(&self) -> &[Server] {
        &self.servers
    }

    pub fn server(&self, id: &str) -> Option<&Server> {
        self.servers.iter().find(|server| server.id == id)
    }

    /// The server a tool's name has: `my_notes` for `my-notes`.
    pub fn by_namespace(&self, name: &str) -> Option<&Server> {
        self.servers
            .iter()
            .find(|server| server.id.replace('-', "_") == name)
    }

    pub fn file_error(&self) -> Option<&SharedString> {
        self.file_error.as_ref()
    }

    pub fn status(&self, server: &Server) -> Status {
        let id = &server.id;
        if self.logins.contains_key(id) {
            return Status::SigningIn;
        }
        if server.config.is_none() {
            return Status::NotInstalled;
        }
        if server.off() {
            return Status::Off;
        }
        if self.asking.values().any(|(names, _)| names.contains(id)) {
            return Status::Connecting;
        }
        match self.known.get(id) {
            None => Status::Connecting,
            Some(known) => match known.state {
                State::Connected => Status::Connected,
                State::NeedsSignIn => Status::NeedsSignIn,
                State::Failed => Status::Failed(
                    known
                        .error
                        .clone()
                        .unwrap_or_else(|| tr!("It could not be connected.").into())
                        .into(),
                ),
            },
        }
    }

    /// Why the last sign-in to `id` failed.
    pub fn login_error(&self, id: &str) -> Option<&SharedString> {
        self.login_errors.get(id)
    }

    /// The tools of `id`, as far as they are known.
    pub fn tools(&self, id: &str) -> &[mcp_servers::Tool] {
        self.known
            .get(id)
            .map_or(&[], |known| known.tools.as_slice())
    }

    /// The tools of `id` the model is offered: those that aren't off.
    pub fn offered_tools(&self, id: &str) -> Vec<&mcp_servers::Tool> {
        // What was answered with "Always" turns nothing off or on.
        let always = BTreeSet::new();
        self.tools(id)
            .iter()
            .filter(|tool| self.settings.permission(id, tool, &always) != Permission::Off)
            .collect()
    }

    /// As if pi had answered that `id` has `tools`.
    #[cfg(test)]
    pub(crate) fn answer_for_tests(&mut self, id: &str, tools: Vec<mcp_servers::Tool>) {
        let known = Known {
            state: State::Connected,
            tools,
            error: None,
        };
        self.known.insert(id.to_owned(), known);
    }

    /// The tools of `id` and what each may do.
    pub fn permissions(&self, id: &str) -> Vec<(mcp_servers::Tool, Permission)> {
        let always = mcp_servers::settings::always(&self.dir, id);
        self.tools(id)
            .iter()
            .map(|tool| (tool.clone(), self.settings.permission(id, tool, &always)))
            .collect()
    }

    /// pi has a sign-in for `id`.
    pub fn is_signed_in(&self, id: &str) -> bool {
        self.signed_in.contains(id)
    }

    /// Whether Code sessions in `folder` use `server`.
    pub fn on_in(&self, folder: &Path, server: &Server) -> bool {
        server.code && !self.settings.off_in(&folder.to_string_lossy(), &server.id)
    }

    // Changes.

    fn read_file(&self) -> Result<McpFile, String> {
        McpFile::parse(&self.read_text()?).map_err(|error| tr!("mcp.json has a problem. {error}"))
    }

    /// `mcp.json` as it is.
    pub fn read_text(&self) -> Result<String, String> {
        let place = self.place();
        place.read(&self.file_path()).map(Option::unwrap_or_default)
    }

    pub fn file_path(&self) -> String {
        self.place().agent_path(mcp_servers::file::NAME)
    }

    fn place(&self) -> PiPlace {
        PiPlace::Local {
            agent_dir: self.agent_dir.clone(),
        }
    }

    /// Changes `mcp.json` as it is now: pi in a terminal may have changed it since it was read.
    fn edit_file<T>(
        &mut self,
        change: impl FnOnce(&mut McpFile) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut file = self.read_file()?;
        let changed = change(&mut file)?;
        self.place()
            .write(&self.file_path(), &file.to_text(), true)?;
        self.file = file;
        self.file_error = None;
        Ok(changed)
    }

    fn save_settings(&self) -> Result<(), String> {
        self.settings
            .save(&self.dir)
            .map_err(|error| tr!("Could not save the settings of MCP servers: {error}"))
    }

    /// Turns "Use in Chat" of `id` on or off.
    pub fn set_chat(&mut self, id: &str, on: bool, cx: &mut Context<Self>) -> Result<(), String> {
        self.set_used(id, cx, |this, saved| {
            if on && !saved {
                // It is in the file for chats only.
                this.edit_file(|file| {
                    file.set_enabled(id, false);
                    Ok(())
                })?;
            }
            this.settings.set_chat(id, on);
            this.save_settings()
        })
    }

    /// Turns "Use in Code" of `id` on or off.
    pub fn set_code(&mut self, id: &str, on: bool, cx: &mut Context<Self>) -> Result<(), String> {
        self.set_used(id, cx, |this, _| {
            this.edit_file(|file| {
                file.set_enabled(id, on);
                Ok(())
            })
        })
    }

    /// Makes `change` to where `id` is used, with the server in `mcp.json` (it says whether it
    /// was before), and asks pi about one that is used now.
    fn set_used(
        &mut self,
        id: &str,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Self, bool) -> Result<(), String>,
    ) -> Result<(), String> {
        let Some(server) = self.server(id).cloned() else {
            return Ok(());
        };
        if !server.saved {
            let config = server.config.clone().ok_or(tr!("Install it first."))?;
            self.edit_file(|file| {
                file.set(id, config);
                Ok(())
            })?;
        }
        change(self, server.saved)?;
        self.changed(cx);
        if server.off() && self.server(id).is_some_and(|server| !server.off()) {
            self.ask(vec![id.to_owned()], cx);
        }
        Ok(())
    }

    /// Chooses what the tools `names` of `id` may do, also where the user said "Always" before.
    pub fn set_permission(
        &mut self,
        id: &str,
        names: &[String],
        permission: Permission,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let tools = self.tools(id).to_vec();
        self.settings.set_permission(id, &tools, names, permission);
        self.save_settings()?;
        mcp_servers::settings::forget_always_of(&self.dir, id, names)
            .map_err(|error| tr!("Could not save the settings of MCP servers: {error}"))?;
        self.changed(cx);
        Ok(())
    }

    fn forget_always(&self, id: &str) {
        if let Err(error) = mcp_servers::settings::forget_always(&self.dir, id) {
            log::warn!("could not forget what is always allowed of {id}: {error}");
        }
    }

    /// Turns `id` on or off for the Code sessions of `folder`.
    pub fn set_in_folder(
        &mut self,
        folder: &Path,
        id: &str,
        on: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.settings.set_off_in(&folder.to_string_lossy(), id, !on);
        self.save_settings()?;
        self.changed(cx);
        Ok(())
    }

    /// Adds the servers in `text` (see [`mcp_servers::add`]) and connects them. Online ones are
    /// used in Chat and Code, programs in Code.
    pub fn add(&mut self, text: &str, cx: &mut Context<Self>) -> Result<Vec<String>, String> {
        let (added, chats) = self.edit_file(|file| {
            let found = mcp_servers::add::parse(text, &|name| file.get(name).is_some())?;
            let mut chats = Vec::new();
            let mut added = Vec::new();
            for (name, config) in found {
                if config["url"].is_string() {
                    chats.push(name.clone());
                }
                file.set(&name, config);
                file.set_enabled(&name, true);
                added.push(name);
            }
            Ok((added, chats))
        })?;
        for name in &added {
            // Nothing is left of a server that had this name before.
            self.settings.forget(name);
            self.forget_always(name);
            self.known.remove(name);
            self.settings.set_hidden(name, false);
        }
        for name in &chats {
            self.settings.set_chat(name, true);
        }
        self.save_settings()?;
        self.added.extend(added.iter().cloned());
        self.changed(cx);
        self.ask(added.clone(), cx);
        Ok(added)
    }

    /// Changes the name, address and key of `id`.
    pub fn edit(
        &mut self,
        id: &str,
        edited: &Edited,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let server = self
            .server(id)
            .cloned()
            .ok_or(tr!("It isn't there anymore."))?;
        self.edit_file(|file| {
            if let (false, Some(config)) = (server.saved, server.config.clone()) {
                file.set(id, config);
                file.set_enabled(id, false);
            }
            file.edit(id, edited)
        })?;
        let to = edited.name.trim();
        if to != id {
            self.settings.rename(id, to);
            self.save_settings()?;
            self.forget_always(id);
            self.known.remove(id);
        }
        self.login_errors.remove(id);
        self.changed(cx);
        if self.server(to).is_some_and(|server| !server.off()) {
            self.ask(vec![to.to_owned()], cx);
        }
        Ok(())
    }

    /// Saves `text` as `mcp.json`.
    pub fn save_text(&mut self, text: &str, cx: &mut Context<Self>) -> Result<(), String> {
        McpFile::parse(text)?;
        let text = if text.ends_with('\n') {
            text.to_owned()
        } else {
            format!("{text}\n")
        };
        self.place().write(&self.file_path(), &text, true)?;
        self.asked = false;
        self.refresh(cx);
        cx.emit(Changed);
        Ok(())
    }

    /// Takes `id` out of the list and of `mcp.json`, signed out. Sculta, Zword or OwnPlayer that
    /// was downloaded is deleted and stays in the list, to download again.
    pub fn remove(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(server) = self.server(id).cloned() else {
            return Ok(());
        };
        self.logins.remove(id);
        if server.is_sculta() {
            self.cancel_sculta();
        }
        if server.is_zword() {
            self.cancel_zword();
        }
        if server.is_ownplayer() {
            self.cancel_ownplayer();
        }
        if self.is_signed_in(id) {
            // pi needs the entry for that, so the rest waits.
            let id = id.to_owned();
            self.log_out(&id.clone(), cx, move |this, cx| {
                if let Err(error) = this.remove_now(&id, &server, cx) {
                    log::warn!("could not remove {id}: {error}");
                }
            });
            return Ok(());
        }
        self.remove_now(id, &server, cx)
    }

    fn remove_now(
        &mut self,
        id: &str,
        server: &Server,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if server.saved {
            self.edit_file(|file| {
                file.remove(id);
                Ok(())
            })?;
        }
        let downloaded_sculta = server.is_sculta() && self.has_downloaded_sculta();
        let downloaded_zword = server.is_zword() && self.has_downloaded_zword();
        let downloaded_ownplayer = server.is_ownplayer() && self.has_downloaded_ownplayer();
        let downloaded = downloaded_sculta || downloaded_zword || downloaded_ownplayer;
        self.settings.forget(id);
        self.settings
            .set_hidden(id, server.built_in.is_some() && !downloaded);
        self.save_settings()?;
        self.forget_always(id);
        self.known.remove(id);
        self.save_known(cx);
        self.changed(cx);
        if downloaded_sculta {
            return self.delete_sculta(cx);
        }
        if downloaded_ownplayer {
            return self.delete_ownplayer(cx);
        }
        // Also where its program is not ours: what it stored is in Pistachio's folder.
        if downloaded_zword || server.is_zword() && self.has_zword_store() {
            return self.delete_zword(cx);
        }
        Ok(())
    }

    /// The program of `id` was downloaded, maybe in place of an older one: asks for its tools
    /// again, and open sessions start the new one.
    fn updated(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.server(id).is_some_and(|server| !server.off()) {
            self.ask(vec![id.to_owned()], cx);
            cx.emit(Changed);
        }
    }

    /// Whether Pistachio downloaded the program of `server`, and so can update it.
    pub fn can_update(&self, server: &Server) -> bool {
        server.is_sculta() && self.has_downloaded_sculta()
            || server.is_zword() && self.has_downloaded_zword()
            || server.is_ownplayer() && self.has_downloaded_ownplayer()
    }

    /// Looks for the latest version of the program of `server`, or downloads it.
    fn is_updating(&self, server: &Server) -> bool {
        server.is_sculta() && (self.sculta_checking || self.sculta.is_some())
            || server.is_zword() && (self.zword_checking || self.zword.is_some())
            || server.is_ownplayer() && (self.ownplayer_checking || self.ownplayer.is_some())
    }

    /// Servers that never asked, from before each tool had its own permission: the tools they
    /// have now stay allowed, and those an update brings ask.
    fn settle_permissions(&mut self) {
        let mut settled = false;
        for (id, known) in &self.known {
            settled |= self.settings.settle(id, &known.tools);
        }
        if settled && let Err(error) = self.save_settings() {
            log::warn!("{error}");
        }
    }

    fn save_known(&self, cx: &App) {
        let (dir, known) = (self.dir.clone(), self.known.clone());
        let path = dir.join(mcp_servers::known::FILE);
        crate::app::persist::save_in_background(cx, path, move |_| {
            mcp_servers::known::save(&dir, &known)
        });
    }
}

/// Asks whether to download `version` of `name` into `root`, or to update the one there; says so
/// when that is the latest already. `start` is called on a yes.
fn ask_to_download(
    name: &str,
    root: &Path,
    version: &str,
    details: crate::ui::download::Details,
    start: impl Fn(&mut App) + Clone + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    use crate::ui::download;
    use gpui_kit::component::WindowExt as _;
    use gpui_kit::component::notification::Notification;
    if mcp_servers::installed(root).is_some_and(|installed| installed == version) {
        window.push_notification(
            Notification::info(tr!("You have the latest version ({name} {version}).")),
            cx,
        );
    } else if root.join("app").exists() {
        download::ask_to_update(name, details, start, window, cx);
    } else {
        download::ask_to_download(name, details, start, window, cx);
    }
}

//! Locally hosted models: on this device or on another one. Nothing is assumed to run anywhere:
//! once a device is chosen, Ollama, LM Studio and the other known servers are looked for on their
//! usual ports there, and any server can also be connected by its address or port.

use gpui_kit::component::button::Button;
use gpui_kit::component::input::Input;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_config::server::{self, KNOWN_SERVERS, Kind, KnownServer, Lookup, THIS_DEVICE};

use super::start_screen::{Back, available, grid};
use super::{ModelsDialog, card, label, probe};
use crate::device_models::{DeviceModels, DeviceModelsEvent};
use crate::devices;
use crate::local_models::{LocalModels, Scan as Machine, Status};
use crate::pi_place::PiPlace;
use crate::remote_ui::{AddHost, AddHostEvent};
use crate::ui::download::download_and_run_button;
use crate::ui::spinner::FRAME;
use crate::ui::{AppIcon, FadingText, Notice, QuietButton as _, web_link};
use local_models::hardware::Accel;
use local_models::{Choice, Suggestion};
use remote::HostId;

/// How far deploying a new model on this device got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DeployStep {
    Start,
    /// The hardware scan was asked for, so what it found shows.
    Hardware,
    /// Models are suggested for the hardware found.
    Suggestions,
}

/// Where the server runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Device {
    This,
    Other,
}

/// Another device that is a saved SSH host: the servers on it, or deploying a model there.
pub(super) struct DeviceScreen {
    pub device: devices::Device,
    /// Deploying a new model, rather than its servers.
    pub deploying: bool,
    models: Entity<DeviceModels>,
    /// Whether it answers over SSH, once known.
    reach: Option<Result<(), SharedString>>,
    _subscriptions: Vec<Subscription>,
}

/// Where a new model is deployed: this computer, or another device over SSH.
#[derive(Clone)]
pub(super) enum Models {
    Here(Entity<LocalModels>),
    There(Entity<DeviceModels>),
}

impl Models {
    fn scan<'a>(&self, cx: &'a App) -> &'a Machine {
        match self {
            Self::Here(models) => models.read(cx).scan(),
            Self::There(models) => models.read(cx).scan(),
        }
    }

    fn status(&self, choice: &Choice, cx: &App) -> Status {
        match self {
            Self::Here(models) => models.read(cx).status(choice),
            Self::There(models) => models.read(cx).status(choice),
        }
    }

    fn is_busy(&self, cx: &App) -> bool {
        match self {
            Self::Here(models) => models.read(cx).is_busy(),
            Self::There(models) => models.read(cx).is_busy(),
        }
    }

    fn error(&self, cx: &App) -> Option<String> {
        match self {
            Self::Here(models) => models.read(cx).error().map(str::to_owned),
            Self::There(models) => models.read(cx).error().map(str::to_owned),
        }
    }

    /// The end of the engine's log that goes with [`Self::error`].
    fn error_log(&self, cx: &App) -> Option<String> {
        match self {
            Self::Here(_) => None,
            Self::There(models) => models.read(cx).error_log().map(str::to_owned),
        }
    }

    /// Why the scanned device's graphics aren't used.
    fn graphics_note(&self, cx: &App) -> Option<local_models::device::GraphicsNote> {
        match self {
            Self::Here(_) => None,
            Self::There(models) => models.read(cx).graphics_note().cloned(),
        }
    }

    fn url(&self, choice: &Choice, cx: &App) -> Option<String> {
        match self {
            Self::Here(models) => models.read(cx).url(choice),
            Self::There(models) => models.read(cx).url(choice),
        }
    }

    fn scan_now(&self, cx: &mut App) {
        match self {
            Self::Here(models) => models.update(cx, LocalModels::scan_now),
            Self::There(models) => models.update(cx, DeviceModels::scan_now),
        }
    }

    fn ask_and_set_up(&self, choice: &Choice, window: &mut Window, cx: &mut App) {
        match self {
            Self::Here(models) => LocalModels::ask_and_set_up(models, choice, window, cx),
            Self::There(models) => DeviceModels::ask_and_set_up(models, choice, window, cx),
        }
    }

    fn cancel(&self, cx: &mut App) {
        match self {
            Self::Here(models) => models.update(cx, LocalModels::cancel),
            Self::There(models) => models.update(cx, DeviceModels::cancel),
        }
    }

    fn run(&self, choice: &Choice, cx: &mut App) {
        match self {
            Self::Here(models) => models.update(cx, |models, cx| models.run(choice, cx)),
            Self::There(models) => models.update(cx, |models, cx| models.run(choice, cx)),
        }
    }

    /// "this device", or the device's name.
    fn place(&self, cx: &App) -> String {
        match self {
            Self::Here(_) => "this device".to_owned(),
            Self::There(models) => models.read(cx).label().to_owned(),
        }
    }
}

/// What to do on this device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way {
    /// Connect to a server that runs here already.
    Attach,
    /// Download a model suggested for this device's hardware, and run it.
    Deploy,
}

/// Whether a known server answers on its usual port.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Found {
    Checking,
    Missing,
    /// `models` is `None` when it wants a key first.
    Running {
        kind: Kind,
        models: Option<usize>,
    },
}

/// The known servers on a device, as far as they answer.
pub(super) struct Scan {
    pub host: String,
    pub servers: Vec<(KnownServer, Found)>,
    /// How to start the server last clicked that does not answer.
    pub hint: Option<SharedString>,
}

impl Scan {
    fn nothing(&self) -> bool {
        self.servers
            .iter()
            .all(|(_, found)| *found == Found::Missing)
    }
}

impl ModelsDialog {
    pub(super) fn choose_device(&mut self, device: Device, cx: &mut Context<Self>) {
        self.device = Some(device);
        self.address_error = None;
        if device == Device::Other {
            self.load_known(cx);
        }
        if device == Device::This {
            self.this_way = None;
            // Nothing to deploy where pi does not run on this computer.
            if !self.suggests_models() {
                self.choose_way(Way::Attach, cx);
            }
        }
        cx.notify();
    }

    fn choose_way(&mut self, way: Way, cx: &mut Context<Self>) {
        self.this_way = Some(way);
        self.address_error = None;
        if way == Way::Attach && self.this_device.is_none() {
            self.scan(Device::This, THIS_DEVICE.to_owned(), cx);
        }
        cx.notify();
    }

    /// Looks at the hardware (again); models are suggested once asked for.
    fn scan_hardware(&mut self, models: &Models, cx: &mut Context<Self>) {
        self.deploy = DeployStep::Hardware;
        self.scans += 1;
        models.scan_now(cx);
        cx.notify();
    }

    /// Where the page that shows deploys a new model.
    fn deploying_with(&self, cx: &App) -> Option<Models> {
        match &self.screen {
            super::Screen::Hosted
                if self.device == Some(Device::This) && self.this_way == Some(Way::Deploy) =>
            {
                crate::local_models::local_models(cx).map(Models::Here)
            }
            super::Screen::Device(screen) if screen.deploying => {
                Some(Models::There(screen.models.clone()))
            }
            _ => None,
        }
    }

    /// Whether something on the page moves: the hardware scan, or a suggestion downloading.
    fn moving(&self, cx: &App) -> bool {
        let Some(models) = self.deploying_with(cx) else {
            return false;
        };
        let scanning =
            self.deploy != DeployStep::Start && matches!(models.scan(cx), Machine::Scanning { .. });
        scanning || models.is_busy(cx)
    }

    /// Finds one's other devices: saved SSH hosts, and where servers in the file run.
    pub(super) fn load_known(&mut self, cx: &mut Context<Self>) {
        let hosts = crate::hosts::hosts(cx).read(cx).hosts().to_vec();
        let providers = self.providers.clone();
        let task = cx.spawn(async move |this, cx| {
            let known = cx
                .background_spawn(async move { devices::known(&hosts, &providers) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.known = Some(known);
                cx.notify();
            });
        });
        self._tasks.push(task);
    }

    /// Saves another device as an SSH host, then opens it.
    fn add_device(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let add = cx.new(AddHost::new);
        let added = cx.subscribe_in(&add, window, |this, _, event: &AddHostEvent, window, cx| {
            let AddHostEvent::Added(host) = event;
            this.device_added(host.clone(), window, cx);
        });
        self.screen = super::Screen::AddDevice(add, added);
        cx.notify();
    }

    /// Back on one's devices, with `host` among them, and opens it.
    fn device_added(&mut self, host: HostId, window: &mut Window, cx: &mut Context<Self>) {
        self.screen = super::Screen::Hosted;
        self.device = Some(Device::Other);
        self.known = None;
        cx.notify();
        let hosts = crate::hosts::hosts(cx).read(cx).hosts().to_vec();
        let providers = self.providers.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let known = cx
                .background_spawn(async move { devices::known(&hosts, &providers) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                let added = known
                    .iter()
                    .find(|device| device.host.as_ref() == Some(&host))
                    .cloned();
                this.known = Some(known);
                if let Some(device) = added
                    && matches!(this.screen, super::Screen::Hosted)
                {
                    this.open_device(device, false, window, cx);
                }
                cx.notify();
            });
        });
        self._tasks.push(task);
    }

    /// Opens another device: the servers of the provider that runs there, else the device's
    /// page; with `deploying`, deploying a new model there.
    pub(super) fn open_device(
        &mut self,
        device: devices::Device,
        deploying: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = device.host.clone() else {
            if let Some(provider) = &device.provider {
                self.back_to = Back::Hosted;
                self.open_provider(provider, window, cx);
            }
            return;
        };
        if !deploying && let Some(provider) = &device.provider {
            self.back_to = Back::Hosted;
            self.open_provider(provider, window, cx);
            return;
        }
        let models = crate::device_models::for_host(&host, &device.label, &device.address, cx);
        let subscriptions = vec![
            cx.observe(&models, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &models,
                window,
                |this, _, event: &DeviceModelsEvent, window, cx| {
                    let DeviceModelsEvent::Ready { url } = event;
                    if matches!(this.screen, super::Screen::Device(_)) {
                        this.connect_deployed(url.clone(), window, cx);
                    }
                },
            ),
        ];
        self.stop_asking();
        self.deploy = DeployStep::Start;
        self.expanded.clear();
        self.address_error = None;
        if !deploying {
            self.scan(Device::Other, device.address.clone(), cx);
        }
        // Whether it answers over SSH.
        let ssh = crate::hosts::hosts(cx).read(cx).ssh(&host);
        if let Some(ssh) = ssh {
            let task = cx.spawn(async move |this, cx| {
                let reach = cx
                    .background_spawn(async move { devices::reach(&ssh) })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if let super::Screen::Device(screen) = &mut this.screen
                        && screen.device.host.as_ref() == Some(&host)
                    {
                        screen.reach = Some(reach.map_err(SharedString::from));
                        cx.notify();
                    }
                });
            });
            self._tasks.push(task);
        }
        self.screen = super::Screen::Device(Box::new(DeviceScreen {
            device,
            deploying,
            models,
            reach: None,
            _subscriptions: subscriptions,
        }));
        cx.notify();
    }

    /// Connects pi to the model that runs at `url` on the device that shows: as one more
    /// model of the provider that runs there, else as a new server named after the device.
    fn connect_deployed(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        let super::Screen::Device(screen) = &self.screen else {
            return;
        };
        let (provider, label) = (screen.device.provider.clone(), screen.device.label.clone());
        match provider {
            Some(provider) => {
                self.open_provider(&provider, window, cx);
                self.add_models_at(url, window, cx);
            }
            None => {
                self.back_to = Back::Hosted;
                self.open_new_server(vec![url], window, cx);
                if let super::Screen::Server(server) = &mut self.screen {
                    // Added as soon as it answers.
                    server.save_when_connected = true;
                    let name = server.name.clone();
                    name.update(cx, |input, cx| input.set_value(label, window, cx));
                }
            }
        }
    }

    /// Repaints every [`FRAME`] while something on the page moves, and not otherwise. Driven by
    /// the clock rather than GPUI's animations, which stand still with reduced motion: these
    /// are waits the user follows.
    pub(super) fn keep_moving(&mut self, cx: &mut Context<Self>) {
        if self.ticking.is_some() || !self.moving(cx) {
            return;
        }
        self.ticking = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(FRAME).await;
                let moving = this.update(cx, |this, cx| {
                    let moving = this.moving(cx);
                    if moving {
                        cx.notify();
                    } else {
                        this.ticking = None;
                    }
                    moving
                });
                if !moving.unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    fn scan_of(&mut self, device: Device) -> &mut Option<Scan> {
        match device {
            Device::This => &mut self.this_device,
            Device::Other => &mut self.other_device,
        }
    }

    /// Looks for the known servers on `host`, each on its usual port.
    fn scan(&mut self, device: Device, host: String, cx: &mut Context<Self>) {
        let Some(place) = self.place.clone() else {
            return;
        };
        let slot = self.scan_of(device);
        let hint = slot
            .take()
            .filter(|scan| scan.host == host)
            .and_then(|scan| scan.hint);
        *slot = Some(Scan {
            host: host.clone(),
            servers: KNOWN_SERVERS
                .iter()
                .map(|server| (*server, Found::Checking))
                .collect(),
            hint,
        });
        // An SSH server allows only so many commands at once (usually 10).
        let at_once = match place.pi {
            PiPlace::Local { .. } => KNOWN_SERVERS.len(),
            PiPlace::Remote { .. } => 4,
        };
        for first in 0..at_once {
            let (pi, host) = (place.pi.clone(), host.clone());
            let task = cx.spawn(async move |this, cx| {
                for (ix, server) in KNOWN_SERVERS
                    .iter()
                    .enumerate()
                    .skip(first)
                    .step_by(at_once)
                {
                    let found = cx
                        .background_executor()
                        .spawn({
                            let (pi, host) = (pi.clone(), host.clone());
                            async move { probe::find(&pi, server, &host) }
                        })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        // Another device may have been asked for since.
                        if let Some(scan) = this.scan_of(device).as_mut()
                            && scan.host == host
                        {
                            scan.servers[ix].1 = match found {
                                Some((kind, models)) => Found::Running { kind, models },
                                None => Found::Missing,
                            };
                            cx.notify();
                        }
                    });
                }
            });
            self._tasks.push(task);
        }
    }

    /// Connects to what is typed for another device: looks around on a device, or asks a server.
    pub(super) fn connect_to_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let address = self.address.read(cx).value().trim().to_owned();
        match server::lookup(&address) {
            Ok(Lookup::Device(host)) => {
                self.scan(Device::Other, host, cx);
                cx.notify();
            }
            Ok(Lookup::Address(urls)) => {
                self.back_to = Back::Hosted;
                self.open_new_server(urls, window, cx);
            }
            Err(error) => {
                self.address_error = Some(error.to_string().into());
                cx.notify();
            }
        }
    }

    /// Connects to a server on another port of this device.
    pub(super) fn connect_to_port(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let port = self
            .port
            .read(cx)
            .value()
            .trim()
            .trim_start_matches(':')
            .to_owned();
        match port.parse::<u16>() {
            Ok(port) if port > 0 => {
                if let Ok(urls) = server::base_urls(&format!("{THIS_DEVICE}:{port}")) {
                    self.back_to = Back::Hosted;
                    self.open_new_server(urls, window, cx);
                }
            }
            _ => {
                self.address_error =
                    Some("Enter the port the server listens on, like 8000.".into());
                cx.notify();
            }
        }
    }

    fn open_found(
        &mut self,
        device: Device,
        server: KnownServer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(scan) = self.scan_of(device).as_mut() else {
            return;
        };
        let found = scan
            .servers
            .iter()
            .find(|(known, _)| *known == server)
            .map(|(_, found)| *found);
        match found {
            Some(Found::Running { .. }) => {
                scan.hint = None;
                let url = server.base_url(&scan.host);
                self.back_to = Back::Hosted;
                self.open_new_server(vec![url], window, cx);
            }
            Some(Found::Checking) | None => {}
            Some(Found::Missing) => {
                // It may run by now.
                scan.hint = server.help.map(|help| match device {
                    Device::This => help.start.into(),
                    Device::Other => format!("{} {}", help.start, help.share).into(),
                });
                let host = scan.host.clone();
                self.scan(device, host, cx);
                cx.notify();
            }
        }
    }

    pub(super) fn render_hosted(&self, cx: &mut Context<Self>) -> AnyElement {
        let this_detail: SharedString = match self.place.as_ref().map(|place| &place.pi) {
            Some(PiPlace::Remote { label, .. }) => format!("{label}, where pi runs").into(),
            _ => "Where Pistachio runs".into(),
        };
        let device_card = |device: Device, icon: AppIcon, title, detail: SharedString| {
            let selector = match device {
                Device::This => "device:this",
                Device::Other => "device:other",
            };
            div()
                .debug_selector(|| selector.into())
                .relative()
                .children(crate::demo::probe(selector))
                .w(relative(0.49))
                .child(
                    card(
                        selector.to_owned(),
                        icon,
                        title,
                        detail,
                        None,
                        self.device == Some(device),
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_device(device, cx))),
                )
        };
        let devices = h_flex()
            .justify_between()
            .child(device_card(
                Device::This,
                AppIcon::Server,
                "This device",
                this_detail,
            ))
            .child(device_card(
                Device::Other,
                AppIcon::Globe,
                "Another device",
                "Your devices, or by address".into(),
            ));
        // Each choice opens a page of its own; Back goes to the one before.
        let (title, body) = match (self.device, self.this_way) {
            (None, _) => (
                "Locally hosted model",
                v_flex()
                    .gap_3()
                    .child(devices)
                    .child(label(
                        "Ollama, LM Studio, llama.cpp, MLX, vLLM, Jan, Docker Model Runner, or \
                         any server that speaks OpenAI's, Anthropic's or Gemini's API.",
                        cx,
                    ))
                    .into_any_element(),
            ),
            (Some(Device::Other), _) => ("Another device", self.render_other_device(cx)),
            (Some(Device::This), None) => ("This device", self.render_ways(cx).into_any_element()),
            (Some(Device::This), Some(Way::Attach)) if !self.suggests_models() => {
                ("This device", self.render_attach(cx))
            }
            (Some(Device::This), Some(Way::Attach)) => {
                ("Attach to existing model", self.render_attach(cx))
            }
            (Some(Device::This), Some(Way::Deploy)) => (
                "Deploy new model",
                match crate::local_models::local_models(cx) {
                    Some(models) => self.render_deploy(&Models::Here(models), cx),
                    None => div().into_any_element(),
                },
            ),
        };
        v_flex()
            .gap_3()
            .child(Self::render_top(title, None, cx))
            .child(body)
            .into_any_element()
    }

    /// Attach to a server that runs here, or deploy a new model.
    fn render_ways(&self, cx: &mut Context<Self>) -> Div {
        let way_card = |way: Way, icon: AppIcon, title| {
            let selector = match way {
                Way::Attach => "way:attach",
                Way::Deploy => "way:deploy",
            };
            div()
                .debug_selector(|| selector.into())
                .relative()
                .children(crate::demo::probe(selector))
                .w(relative(0.49))
                .child(
                    card(
                        selector.to_owned(),
                        icon,
                        title,
                        SharedString::default(),
                        None,
                        false,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_way(way, cx))),
                )
        };
        v_flex()
            .gap_1p5()
            .child(
                h_flex()
                    .justify_between()
                    .child(way_card(
                        Way::Attach,
                        AppIcon::Plug,
                        "Attach to existing model",
                    ))
                    .child(way_card(Way::Deploy, AppIcon::Download, "Deploy new model")),
            )
            .child(label(
                "Attach connects to a server that already runs here, like Ollama or LM Studio. \
                 Deploy looks at this device's hardware, suggests models that run well on it, \
                 and downloads and runs the one you pick.",
                cx,
            ))
    }

    /// The known servers on this device, and a server on another port.
    fn render_attach(&self, cx: &mut Context<Self>) -> AnyElement {
        let port = v_flex()
            .gap_1p5()
            .child(label("Another server on this device", cx))
            .child(
                h_flex()
                    .gap_2()
                    .child(Input::new(&self.port).aria_label("Port"))
                    .child(connect_button(
                        "connect-port",
                        cx.listener(|this, _, window, cx| this.connect_to_port(window, cx)),
                    )),
            )
            .child(self.address_help(
                "Any server that speaks OpenAI's, Anthropic's or Gemini's API, by its port.",
                cx,
            ));
        v_flex()
            .gap_4()
            .children(
                self.this_device
                    .as_ref()
                    .map(|scan| self.render_scan(Device::This, scan, cx)),
            )
            .child(port)
            .into_any_element()
    }

    /// Models are suggested where pi runs on this computer: they run here.
    pub(super) fn suggests_models(&self) -> bool {
        matches!(
            self.place.as_ref().map(|place| &place.pi),
            Some(PiPlace::Local { .. })
        )
    }

    /// Scans the hardware when asked, shows what it found, and then suggests models for it.
    fn render_deploy(&self, models: &Models, cx: &mut Context<Self>) -> AnyElement {
        let place = models.place(cx);
        let here = matches!(models, Models::Here(_));
        // What the app scanned before shows only once asked for here.
        let asked = self.deploy != DeployStep::Start;
        let (scanning, facts) = match models.scan(cx) {
            Machine::Scanning { since, found } if asked => (Some((*since, *found)), None),
            Machine::Done { hardware, .. } if asked => (None, Some(hardware.facts())),
            Machine::NotYet | Machine::Scanning { .. } | Machine::Done { .. } => (None, None),
        };
        let accent = crate::theme::palette(cx).accent_icon;
        let scan_button = div()
            .flex_none()
            .debug_selector(|| "scan-hardware".into())
            .relative()
            .children(crate::demo::probe("scan-hardware"))
            .child(
                Button::new("scan-hardware")
                    .icon(Icon::new(IconName::Cpu).text_color(accent))
                    .label(match (facts.is_some(), here) {
                        (true, _) => "Scan again",
                        (false, true) => "Scan local hardware",
                        (false, false) => "Scan its hardware",
                    })
                    .when(facts.is_some(), |button| button.outline().xsmall())
                    .when(facts.is_none(), |button| button.form_other(cx))
                    .disabled(scanning.is_some())
                    .on_click(cx.listener({
                        let models = models.clone();
                        move |this, _, _, cx| this.scan_hardware(&models, cx)
                    })),
            );
        let error = models
            .error(cx)
            .map(|error| problem_notice(&error, models.error_log(cx)));
        let graphics = models.graphics_note(cx).map(|note| {
            if note.fixable {
                Notice::warning(note.title).icon(AppIcon::Gpu)
            } else {
                Notice::info(note.title).icon(AppIcon::Gpu)
            }
            .body(note.body)
        });
        let facts_found = facts.is_some();
        let hardware: AnyElement = match (scanning, facts) {
            (Some((since, found)), _) => crate::ui::hardware::render_scanning(since, found, cx),
            (None, None) => v_flex()
                .gap_3()
                .child(label(
                    if here {
                        "Pistachio looks at this device's processor, memory, graphics and free \
                         disk to suggest models that run well here. Nothing leaves this device."
                            .to_owned()
                    } else {
                        format!(
                            "Pistachio looks at {place}'s processor, memory, graphics and free \
                             disk over SSH to suggest models that run well there. The model you \
                             pick is downloaded and run on {place}, and pi reaches it over your \
                             network."
                        )
                    },
                    cx,
                ))
                .child(h_flex().w_full().justify_center().child(scan_button))
                .children(error)
                .into_any_element(),
            (None, Some(facts)) => v_flex()
                .gap_1p5()
                .child(
                    h_flex()
                        .justify_between()
                        .child(label(format!("Found on {place}"), cx))
                        .child(scan_button),
                )
                .child(crate::ui::hardware::render_facts(&facts, cx))
                .children(graphics.map(|notice| div().pt_1().child(notice)))
                .into_any_element(),
        };
        let suggest = facts_found.then(|| -> AnyElement {
            if self.deploy == DeployStep::Suggestions {
                self.render_suggestions(models, &place, cx)
            } else {
                h_flex()
                    .w_full()
                    .justify_center()
                    .child(
                        div()
                            .debug_selector(|| "suggest-models".into())
                            .relative()
                            .children(crate::demo::probe("suggest-models"))
                            .child(
                                Button::new("suggest-models")
                                    .form_other(cx)
                                    .icon(Icon::from(AppIcon::Sparkles).text_color(accent))
                                    .label("Suggest models")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.deploy = DeployStep::Suggestions;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .into_any_element()
            }
        });
        v_flex()
            .gap_4()
            .child(hardware)
            .children(suggest)
            .into_any_element()
    }

    /// Four models for this computer (tiny, fast, balanced, most capable), each with the engine
    /// that runs it best here and, where one is faster, a specialized engine.
    fn render_suggestions(
        &self,
        models: &Models,
        place: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fewer = match models.scan(cx) {
            Machine::Done {
                hardware,
                suggestions,
                ..
            } => local_models::recommend::fewer_note(hardware, suggestions),
            Machine::NotYet | Machine::Scanning { .. } => None,
        };
        let (picks, busy, error) = {
            let picks: Vec<_> = match models.scan(cx) {
                Machine::NotYet | Machine::Scanning { .. } => Vec::new(),
                Machine::Done { suggestions, .. } => suggestions
                    .iter()
                    .map(|suggestion| {
                        let status = |choice: &Option<Choice>| {
                            choice.as_ref().map(|choice| models.status(choice, cx))
                        };
                        (
                            suggestion.clone(),
                            status(&suggestion.default),
                            status(&suggestion.specialized),
                        )
                    })
                    .collect(),
            };
            (picks, models.is_busy(cx), models.error(cx))
        };
        crate::online::refresh(cx);
        let body = if picks.is_empty() {
            label(
                format!("No model Pistachio knows runs well enough on {place}."),
                cx,
            )
            .into_any_element()
        } else {
            v_flex()
                .gap_2()
                .children(picks.into_iter().map(|(suggestion, default, special)| {
                    self.render_suggestion(models, &suggestion, default, special, busy, cx)
                }))
                .into_any_element()
        };
        let log = models.error_log(cx);
        v_flex()
            .gap_1p5()
            .child(label(format!("Suggested for {place}"), cx))
            .children(fewer.map(|(title, text)| Notice::info(title).body(text)))
            .child(body)
            .children(error.map(|error| div().pt_1().child(problem_notice(&error, log))))
            .into_any_element()
    }

    fn render_suggestion(
        &self,
        models: &Models,
        suggestion: &Suggestion,
        default: Option<Status>,
        special: Option<Status>,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let (border, muted) = (theme.border, theme.muted_foreground);
        let accent = crate::theme::palette(cx).accent;
        let tier = suggestion.tier.label();
        let expanded = self.expanded.contains(&tier);
        let toggle = div()
            .w_full()
            .debug_selector(move || format!("expand:{tier}"))
            .relative()
            .children(crate::demo::probe(format!("expand:{tier}")))
            .child(
                Button::new(SharedString::from(format!("expand:{tier}")))
                    .quiet(cx)
                    .w_full()
                    .h(px(24.))
                    .rounded_none()
                    .rounded_b_lg()
                    .border_t_1()
                    .border_color(border)
                    .icon(
                        Icon::new(if expanded {
                            IconName::ChevronUp
                        } else {
                            IconName::ChevronDown
                        })
                        .text_color(muted),
                    )
                    .accessibility_label(if expanded {
                        format!("Hide how {} runs", suggestion.model.name)
                    } else {
                        format!("Show how {} runs", suggestion.model.name)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(ix) = this.expanded.iter().position(|open| *open == tier) {
                            this.expanded.remove(ix);
                        } else {
                            this.expanded.push(tier);
                        }
                        cx.notify();
                    })),
            );
        let rows = [
            (suggestion.default.as_ref(), default, false),
            (suggestion.specialized.as_ref(), special, true),
        ];
        // The way it runs by default (else the specialized one) is downloaded and run from the
        // top of the card, also while it is closed.
        let main = rows
            .iter()
            .position(|(choice, status, _)| choice.is_some() && status.is_some());
        let main_action = main.and_then(|ix| {
            let (choice, status, specialized) = &rows[ix];
            let role = if *specialized {
                "specialized"
            } else {
                "default"
            };
            let id = format!("local-{tier}-{role}");
            let installing = matches!(status, Some(Status::Installing(_)));
            let action = self.choice_action(models, &id, (*choice)?, status.clone()?, busy, cx);
            Some(
                h_flex().w_full().justify_center().child(
                    div()
                        .when(installing, |this| this.w_full())
                        .debug_selector(move || id)
                        .child(action),
                ),
            )
        });
        let details = v_flex()
            .gap_1p5()
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(suggestion.model.why.clone()),
            )
            .children(rows.into_iter().enumerate().filter_map(
                |(ix, (choice, status, specialized))| {
                    Some(self.render_choice(
                        models,
                        tier,
                        choice?,
                        status?,
                        specialized,
                        Some(ix) != main,
                        busy,
                        cx,
                    ))
                },
            ));
        v_flex()
            .debug_selector(move || format!("suggestion:{tier}"))
            .w_full()
            .rounded_lg()
            .border_1()
            .border_color(border)
            .child(
                v_flex()
                    .w_full()
                    .gap_2()
                    .px_3()
                    .pt_2()
                    .pb_2()
                    .child(
                        h_flex()
                            .w_full()
                            .justify_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_none()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(accent)
                                    .child(tier),
                            )
                            .child(div().text_sm().child(suggestion.model.name.clone()))
                            .child(
                                div()
                                    .min_w_0()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(suggestion.model.params.clone()),
                            ),
                    )
                    .children(main_action)
                    .when(expanded, |this| this.child(details)),
            )
            .child(toggle)
    }

    /// A way to run a suggested model: the engine, the checkpoint, the memory it takes and its
    /// speed here, and what to do with it.
    #[allow(clippy::too_many_arguments, clippy::cast_precision_loss)]
    fn render_choice(
        &self,
        models: &Models,
        tier: &'static str,
        choice: &Choice,
        status: Status,
        specialized: bool,
        with_action: bool,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let muted = cx.theme().muted_foreground;
        let role = if specialized {
            "specialized"
        } else {
            "default"
        };
        let id = format!("local-{tier}-{role}");
        let speed = if choice.measured.is_some() {
            "measured"
        } else {
            "estimated"
        };
        let mut notes = Vec::new();
        if choice.streams {
            notes.push("Reads the model from the disk as it goes".to_owned());
        }
        if choice.moe_cache.is_some() {
            notes.push(
                "Its experts stay in the system's memory; the card keeps the ones in use"
                    .to_owned(),
            );
        } else if choice.offloaded > 0 {
            notes.push("Part of it stays in the system's memory, which is slower".to_owned());
        }
        if choice.first_reply() >= 30. {
            notes.push(format!(
                "Takes about {} to read an agent's first message; later ones are quicker",
                duration(choice.first_reply())
            ));
        }
        if specialized {
            notes.push(if choice.missing_tools.is_empty() {
                "Faster engine, built on this computer".to_owned()
            } else {
                format!(
                    "Faster engine, built on this computer; needs {}",
                    choice.missing_tools.join(" and ")
                )
            });
        }
        let engine = match choice.engine.home_page() {
            Some(url) => web_link(format!("{id}-engine"), choice.engine.name.clone(), url, cx)
                .into_any_element(),
            None => FadingText::new(choice.engine.name.clone()).into_any_element(),
        };
        let checkpoint = web_link(
            format!("{id}-checkpoint"),
            choice.build.repo.clone(),
            choice.build.page(),
            cx,
        )
        .debug_selector({
            let id = id.clone();
            move || format!("{id}-checkpoint")
        })
        .into_any_element();
        let quant = format!("{} {}", choice.build.quant, choice.build.format_label());
        let gb = |bytes: u64| bytes as f64 / 1e9;
        let memory = match choice.accel {
            _ if choice.offloaded > 0 => format!(
                "~{:.1} GB on the graphics card, ~{:.1} GB of RAM",
                gb(choice.memory.saturating_sub(choice.offloaded)),
                gb(choice.offloaded)
            ),
            Accel::Cuda | Accel::Vulkan => {
                format!("~{:.1} GB of graphics memory", gb(choice.memory))
            }
            Accel::Metal | Accel::Cpu => format!("~{:.1} GB of RAM", gb(choice.memory)),
        };
        let tps = format!("~{:.0} tokens/s ({speed})", choice.tps);
        let tokens = |n: u64| format!("{}K", n / 1024);
        let context = if choice.context < choice.model.context {
            format!(
                "{} tokens (the model takes up to {})",
                tokens(choice.context),
                tokens(choice.model.context)
            )
        } else {
            format!("{} tokens", tokens(choice.context))
        };
        let images = if choice.model.vision {
            "Yes"
        } else {
            "No, text only"
        }
        .to_owned();
        let levels = local_models::thinking::levels(choice.model, choice.engine);
        let thinking = match choice.model.reasoning {
            Some(true) if levels.is_empty() => format!("Not with {}", choice.engine.name),
            Some(true) if levels == ["off", "high"] => "Yes · on or off".to_owned(),
            Some(true) => format!("Yes · {}", levels.join(", ")),
            Some(false) => "No".to_owned(),
            None => "Unknown".to_owned(),
        };
        let fact = |icon: Icon, name: &'static str, value: AnyElement| {
            h_flex()
                .flex_1()
                .min_w_0()
                .gap_2()
                .child(icon.small().text_color(muted))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_xs().text_color(muted).child(name))
                        .child(div().text_xs().min_w_0().truncate().child(value)),
                )
        };
        let text = |value: String| FadingText::new(value).into_any_element();
        h_flex()
            .w_full()
            .gap_3()
            .pt_1p5()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1p5()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(fact(AppIcon::Server.into(), "Inference engine", engine))
                            .child(fact(AppIcon::Package.into(), "Quantization", text(quant))),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(fact(AppIcon::MemoryStick.into(), "Memory", text(memory)))
                            .child(fact(AppIcon::Gauge.into(), "Speed here", text(tps))),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(fact(AppIcon::ScrollText.into(), "Context", text(context)))
                            .child(fact(AppIcon::Image.into(), "Image input", text(images))),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(fact(AppIcon::Brain.into(), "Thinking", text(thinking)))
                            .child(fact(AppIcon::Link.into(), "Checkpoint", checkpoint)),
                    )
                    .children((!notes.is_empty()).then(|| label(notes.join(" · "), cx))),
            )
            .when(with_action, |this| {
                let installing = matches!(status, Status::Installing(_));
                let action = self.choice_action(models, &id, choice, status, busy, cx);
                this.child(
                    div()
                        .flex_none()
                        .when(installing, |this| this.w(px(220.)))
                        .debug_selector(move || id)
                        .child(action),
                )
            })
    }

    /// What can be done with `choice` as it stands: download and run it, run it, connect to it.
    #[allow(clippy::too_many_arguments)]
    fn choice_action(
        &self,
        models: &Models,
        id: &str,
        choice: &Choice,
        status: Status,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = id.to_owned();
        match status {
            Status::Missing(size) => {
                let (models, choice) = (models.clone(), choice.clone());
                let name = choice.model.name.clone();
                let button = if size > 0 {
                    download_and_run_button(id.clone(), &name, size, cx)
                } else {
                    Button::new(SharedString::from(id.clone()))
                        .label("Set up")
                        .outline()
                        .xsmall()
                };
                button
                    .disabled(busy)
                    .on_click(move |_, window, cx| {
                        models.ask_and_set_up(&choice, window, cx);
                    })
                    .into_any_element()
            }
            Status::Installing(progress) => {
                let models = models.clone();
                let (stage, done, total) = match &progress {
                    None => ("Starting the download…".to_owned(), 0, 0),
                    Some(progress) => (progress.stage.label(), progress.done, progress.total),
                };
                crate::ui::download::transfer(
                    &format!("local-{id}"),
                    stage,
                    done,
                    total,
                    Some(std::rc::Rc::new(move |_, cx| {
                        models.cancel(cx);
                    })),
                    cx,
                )
                .into_any_element()
            }
            Status::Installed => {
                let (models, choice) = (models.clone(), choice.clone());
                Button::new(SharedString::from(id.clone()))
                    .label("Run")
                    .outline()
                    .xsmall()
                    .on_click(move |_, _, cx| models.run(&choice, cx))
                    .into_any_element()
            }
            Status::Starting => label("Starting…", cx).into_any_element(),
            Status::Running => {
                let url = models.url(choice, cx).unwrap_or_default();
                let here = matches!(models, Models::Here(_));
                Button::new(SharedString::from(id.clone()))
                    .label("Connect")
                    .outline()
                    .xsmall()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if here {
                            this.back_to = Back::Hosted;
                            this.open_new_server(vec![url.clone()], window, cx);
                        } else {
                            this.connect_deployed(url.clone(), window, cx);
                        }
                    }))
                    .into_any_element()
            }
        }
    }

    fn render_other_device(&self, cx: &mut Context<Self>) -> AnyElement {
        let address = v_flex()
            .gap_1p5()
            .child(or_by_address(cx))
            .child(
                h_flex()
                    .gap_2()
                    .child(Input::new(&self.address).aria_label("Address"))
                    .child(connect_button(
                        "connect",
                        cx.listener(|this, _, window, cx| this.connect_to_address(window, cx)),
                    )),
            )
            .child(self.address_help(
                "Without a port, Ollama, LM Studio, llama.cpp, MLX, vLLM and others are looked for \
                 on their usual ports. With one, any server that speaks OpenAI's, Anthropic's or \
                 Gemini's API.",
                cx,
            ));
        v_flex()
            .gap_4()
            .child(self.render_known(cx))
            .child(address)
            .children(
                self.other_device
                    .as_ref()
                    .map(|scan| self.render_scan(Device::Other, scan, cx)),
            )
            .into_any_element()
    }

    /// One's other devices, to open: saved SSH hosts and where servers in the file run, in one
    /// list that ends with adding another.
    fn render_known(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let (border, hover, muted) = (theme.border, theme.secondary_hover, theme.muted_foreground);
        let blue = crate::theme::palette(cx).info;
        let mut rows: Vec<AnyElement> = Vec::new();
        match &self.known {
            None => rows.push(
                h_flex()
                    .px_3()
                    .py_2()
                    .text_sm()
                    .text_color(muted)
                    .child("Looking for your devices…")
                    .into_any_element(),
            ),
            Some(known) => {
                for (ix, device) in known.iter().enumerate() {
                    let detail: SharedString = match (&device.host_label, &device.host) {
                        (Some(host), _) => format!("{host} · {}", device.address).into(),
                        (None, Some(_)) => format!("SSH · {}", device.address).into(),
                        (None, None) => device.address.clone().into(),
                    };
                    let selector = format!("known:{}", device.label);
                    let name = device.label.clone();
                    let device = device.clone();
                    rows.push(
                        h_flex()
                            .id(("known-device", ix))
                            .debug_selector(|| selector.clone())
                            .px_3()
                            .py_2()
                            .gap_2p5()
                            .cursor_pointer()
                            .hover(move |style| style.bg(hover))
                            .when(ix > 0, |this| this.border_t_1().border_color(border))
                            .child(Icon::from(AppIcon::Server).small().text_color(muted))
                            .child(div().flex_none().text_sm().child(name))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(FadingText::new(detail)),
                            )
                            .child(Icon::new(IconName::ChevronRight).small().text_color(muted))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_device(device.clone(), false, window, cx);
                            }))
                            .into_any_element(),
                    );
                }
            }
        }
        let first = rows.is_empty();
        rows.push(
            h_flex()
                .id("add-device")
                .debug_selector(|| "add-device".into())
                .px_3()
                .py_2()
                .gap_1p5()
                .justify_center()
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .when(!first, |this| this.border_t_1().border_color(border))
                .text_sm()
                .text_color(blue)
                .child(Icon::new(IconName::Plus).small().text_color(blue))
                .child("Add device")
                .on_click(cx.listener(|this, _, window, cx| this.add_device(window, cx)))
                .into_any_element(),
        );
        v_flex().gap_1p5().child(label("Your devices", cx)).child(
            v_flex()
                .border_1()
                .border_color(border)
                .rounded_md()
                .overflow_hidden()
                .children(rows),
        )
    }

    /// A saved SSH host with no provider of its own: the servers on it, and deploying a model
    /// there.
    pub(super) fn render_device(
        &self,
        screen: &DeviceScreen,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = crate::theme::palette(cx);
        let muted = cx.theme().muted_foreground;
        let (color, state): (Hsla, SharedString) = match &screen.reach {
            None => (muted, "Checking the device…".into()),
            Some(Ok(())) => (palette.success, "Device online".into()),
            Some(Err(_)) => (palette.error, "Device offline".into()),
        };
        let status = h_flex()
            .flex_none()
            .gap_1p5()
            .text_xs()
            .text_color(muted)
            .child(crate::ui::light(color))
            .child(state)
            .into_any_element();
        let title = if screen.deploying {
            format!("Deploy new model on {}", screen.device.label)
        } else {
            screen.device.label.clone()
        };
        let problem = match &screen.reach {
            Some(Err(error)) => Some(
                div()
                    .text_xs()
                    .text_color(palette.error)
                    .child(error.clone()),
            ),
            _ => None,
        };
        let body = if screen.deploying {
            self.render_deploy(&Models::There(screen.models.clone()), cx)
        } else {
            let device = screen.device.clone();
            let accent = palette.accent_icon;
            v_flex()
                .gap_4()
                .children(
                    self.other_device
                        .as_ref()
                        .filter(|scan| scan.host == screen.device.address)
                        .map(|scan| self.render_scan(Device::Other, scan, cx)),
                )
                .child(
                    h_flex().w_full().justify_center().child(
                        div().debug_selector(|| "deploy-on-device".into()).child(
                            Button::new("deploy-on-device")
                                .form_other(cx)
                                .icon(Icon::from(AppIcon::Download).text_color(accent))
                                .label("Deploy new model")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_device(device.clone(), true, window, cx);
                                })),
                        ),
                    ),
                )
                .into_any_element()
        };
        v_flex()
            .gap_3()
            .child(Self::render_top(title, Some(status), cx))
            .children(problem)
            .child(body)
            .into_any_element()
    }

    /// What went wrong with what was typed, else how it works.
    fn address_help(&self, help: &'static str, cx: &App) -> Div {
        match &self.address_error {
            Some(error) => div()
                .text_xs()
                .text_color(crate::theme::palette(cx).error)
                .child(error.clone()),
            None => label(help, cx),
        }
    }

    /// The known servers on a device: the common ones always, the others when they answer.
    fn render_scan(&self, device: Device, scan: &Scan, cx: &mut Context<Self>) -> Div {
        let prefix = match device {
            Device::This => "local",
            Device::Other => "other",
        };
        let cards: Vec<Div> = scan
            .servers
            .iter()
            .filter(|(server, found)| {
                server.help.is_some() || matches!(found, Found::Running { .. })
            })
            .map(|(server, found)| {
                let server = *server;
                let (name, end): (SharedString, _) = match *found {
                    Found::Running { kind, models } => (
                        kind.label().map_or_else(
                            || format!("Server on port {}", server.port).into(),
                            Into::into,
                        ),
                        available(models, cx),
                    ),
                    Found::Checking => (
                        server.label.into(),
                        label("Looking…", cx).flex_none().into_any_element(),
                    ),
                    Found::Missing => (
                        server.label.into(),
                        label("Not running", cx).flex_none().into_any_element(),
                    ),
                };
                let selector = format!("{prefix}:{}", server.label);
                div()
                    .debug_selector(|| selector.clone())
                    .w(relative(0.49))
                    .child(
                        card(
                            selector.clone(),
                            IconName::Cpu,
                            name,
                            SharedString::default(),
                            Some(end),
                            false,
                            cx,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.open_found(device, server, window, cx);
                            },
                        )),
                    )
            })
            .collect();
        let title = match device {
            Device::This => "On this device".to_owned(),
            Device::Other => format!("On {}", scan.host),
        };
        v_flex()
            .gap_1p5()
            .child(label(title, cx))
            .child(grid(cards))
            .children(scan.hint.clone().map(|hint| label(hint, cx)))
            .when(device == Device::Other && scan.nothing(), |this| {
                this.child(label(
                    format!(
                        "Nothing answers on the usual ports. If the server listens on another \
                         one, enter it too, like {}:8888.",
                        scan.host
                    ),
                    cx,
                ))
            })
    }
}

/// `72` → "about a minute", for how long something takes.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn duration(seconds: f64) -> String {
    if seconds < 50. {
        format!("{} seconds", (seconds / 10.).round() as u64 * 10)
    } else if seconds < 90. {
        "a minute".to_owned()
    } else {
        format!("{} minutes", (seconds / 60.).round() as u64)
    }
}

/// A Connect button next to a field.
fn connect_button(
    id: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    div()
        .flex_none()
        .debug_selector(|| id.into())
        .child(Button::new(id).label("Connect").on_click(on_click))
}

/// The line between one's devices and an address: "or by address", between two rules.
fn or_by_address(cx: &App) -> Div {
    let theme = cx.theme();
    let rule = || div().flex_1().h(px(1.)).bg(theme.border);
    h_flex()
        .gap_2()
        .text_xs()
        .text_color(theme.muted_foreground)
        .child(rule())
        .child("or by address")
        .child(rule())
}

/// `error` (`what failed: why`) as a notice: what failed as its title, why below it, and a
/// button that copies the engine's `log` when there is one.
fn problem_notice(error: &str, log: Option<String>) -> Notice {
    let (title, why) = match error.split_once(": ") {
        Some((title, why)) if !why.trim().is_empty() => (title, Some(why.trim())),
        _ => (error, None),
    };
    let notice = Notice::error(title.to_owned()).when_some(why, |notice, why| {
        let mut chars = why.chars();
        let why: String = chars
            .next()
            .map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect());
        notice.body(if why.ends_with('.') {
            why
        } else {
            format!("{why}.")
        })
    });
    match log {
        Some(log) => notice.action(
            Button::new("copy-engine-log")
                .small()
                .outline()
                .icon(IconName::Copy)
                .label("Copy engine log")
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(log.clone()));
                }),
        ),
        None => notice,
    }
}

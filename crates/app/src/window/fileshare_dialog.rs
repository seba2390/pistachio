//! "Host file sharing locally": where a shared project's files are kept. This device, or
//! another device, picked from one's saved SSH hosts (or added), as when hosting a model; the
//! file server is then installed and started there (see [`crate::hosted_projects`]).

use std::rc::Rc;

use gpui_kit::component::button::Button;
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::*;

use crate::devices::{self, Device};
use crate::hosted_projects::{self, Server};
use crate::remote_ui::{AddHost, AddHostEvent};
use crate::ui::devices::{choice_card, device_list, host_detail};
use crate::ui::{AppIcon, FadingText, QuietButton as _};

pub enum FileshareDialogEvent {
    /// File sharing runs on a device: make the project there.
    Ready(Server),
}

impl EventEmitter<FileshareDialogEvent> for FileshareDialog {}

enum Screen {
    /// This device or another one.
    Start,
    /// This device (not yet offered).
    ThisDevice,
    /// One's other devices.
    Other,
    AddDevice(Entity<AddHost>),
    /// Setting file sharing up on a device.
    Setup(Setup),
}

struct Setup {
    device: Device,
    /// What the installer is doing, while it runs.
    step: Option<SharedString>,
    error: Option<SharedString>,
}

pub struct FileshareDialog {
    screen: Screen,
    /// One's saved SSH hosts, once looked up.
    known: Option<Vec<Device>>,
    /// Repainting every frame while something is waited on (the turning loader).
    ticking: bool,
    /// Hears that a device was added.
    _added: Option<Subscription>,
    _tasks: Vec<Task<()>>,
}

impl FileshareDialog {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            screen: Screen::Start,
            known: None,
            ticking: false,
            _added: None,
            _tasks: Vec::new(),
        };
        this.load_known(cx);
        this
    }

    /// Finds one's saved SSH hosts (the servers of models aren't asked about).
    fn load_known(&mut self, cx: &mut Context<Self>) {
        let hosts = crate::hosts::hosts(cx).read(cx).hosts().to_vec();
        let task = cx.spawn(async move |this, cx| {
            let known = cx
                .background_spawn(async move { devices::known(&hosts, &[]) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.known = Some(
                    known
                        .into_iter()
                        .filter(|device| device.host.is_some())
                        .collect(),
                );
                cx.notify();
            });
        });
        self._tasks.push(task);
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        self.screen = match &self.screen {
            Screen::Start | Screen::ThisDevice | Screen::Other => Screen::Start,
            Screen::AddDevice(_) => Screen::Other,
            // An installer that runs is left to finish; its result is no longer waited for.
            Screen::Setup(_) => Screen::Other,
        };
        cx.notify();
    }

    fn add_device(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let add = cx.new(AddHost::new);
        let added = cx.subscribe_in(&add, window, |this, _, event: &AddHostEvent, _, cx| {
            let AddHostEvent::Added(host) = event;
            this.device_added(host.clone(), cx);
        });
        self.screen = Screen::AddDevice(add);
        self._added = Some(added);
        cx.notify();
    }

    /// Back on one's devices with `host` among them, and sets it up.
    fn device_added(&mut self, host: remote::HostId, cx: &mut Context<Self>) {
        self.screen = Screen::Other;
        self.known = None;
        cx.notify();
        let hosts = crate::hosts::hosts(cx).read(cx).hosts().to_vec();
        let task = cx.spawn(async move |this, cx| {
            let known = cx
                .background_spawn(async move { devices::known(&hosts, &[]) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let known: Vec<Device> = known
                    .into_iter()
                    .filter(|device| device.host.is_some())
                    .collect();
                let added = known
                    .iter()
                    .find(|device| device.host.as_ref() == Some(&host))
                    .cloned();
                this.known = Some(known);
                if let Some(device) = added
                    && matches!(this.screen, Screen::Other)
                {
                    this.open(device, cx);
                }
                cx.notify();
            });
        });
        self._tasks.push(task);
    }

    fn open(&mut self, device: Device, cx: &mut Context<Self>) {
        self.screen = Screen::Setup(Setup {
            device,
            step: None,
            error: None,
        });
        cx.notify();
    }

    /// Installs and starts the file server on the device that shows.
    fn set_up(&mut self, cx: &mut Context<Self>) {
        let Screen::Setup(setup) = &mut self.screen else {
            return;
        };
        let Some(host) = setup.device.host.clone() else {
            return;
        };
        setup.step = Some("Connecting".into());
        setup.error = None;
        let label = setup.device.label.clone();
        let this = cx.entity().downgrade();
        let on_step = {
            let (this, host) = (this.clone(), host.clone());
            move |step: String, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    if let Screen::Setup(setup) = &mut this.screen
                        && setup.device.host.as_ref() == Some(&host)
                        && setup.step.is_some()
                    {
                        setup.step = Some(step.into());
                        cx.notify();
                    }
                });
            }
        };
        let done = {
            let host = host.clone();
            move |result: Result<Server, String>, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    let Screen::Setup(setup) = &mut this.screen else {
                        return;
                    };
                    if setup.device.host.as_ref() != Some(&host) {
                        return;
                    }
                    setup.step = None;
                    match result {
                        Ok(server) => cx.emit(FileshareDialogEvent::Ready(server)),
                        Err(error) => setup.error = Some(error.into()),
                    }
                    cx.notify();
                });
            }
        };
        hosted_projects::install_on(cx, host, label, on_step, done);
        self.keep_turning(cx);
        cx.notify();
    }

    fn installing(&self) -> bool {
        matches!(&self.screen, Screen::Setup(setup) if setup.step.is_some())
    }

    /// Repaints every frame (for the turning loader) while the installer runs.
    fn keep_turning(&mut self, cx: &mut Context<Self>) {
        if self.ticking {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(crate::ui::spinner::FRAME)
                    .await;
                let waiting = this.update(cx, |this, cx| {
                    let waiting = this.installing();
                    if waiting {
                        cx.notify();
                    } else {
                        this.ticking = false;
                    }
                    waiting
                });
                if !matches!(waiting, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// The top of a screen that is not the first: back, and what it is about.
    fn render_top(title: impl Into<SharedString>, cx: &mut Context<Self>) -> Div {
        h_flex()
            .w_full()
            .gap_2()
            .child(
                Button::new("fileshare-back")
                    .quiet(cx)
                    .small()
                    .icon(IconName::ArrowLeft)
                    .accessibility_label("Back")
                    .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_weight(FontWeight::MEDIUM)
                    .child(FadingText::new(title.into())),
            )
    }

    fn render_start(&self, cx: &mut Context<Self>) -> AnyElement {
        let card = |id: &'static str, icon: AppIcon, title, detail: &'static str, next| {
            div().w(relative(0.49)).child(
                choice_card(id.to_owned(), icon, title, detail.into(), None, false, cx).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.screen = if next {
                            Screen::Other
                        } else {
                            Screen::ThisDevice
                        };
                        cx.notify();
                    }),
                ),
            )
        };
        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .child(card(
                        "fileshare-this",
                        AppIcon::Server,
                        "This device",
                        "Where Pistachio runs",
                        false,
                    ))
                    .child(card(
                        "fileshare-other",
                        AppIcon::Globe,
                        "Another device",
                        "One of your devices",
                        true,
                    )),
            )
            .child(note(
                "The project's files are kept on the device you choose, and reach the people \
                 you invite directly, encrypted. Pistachio sets up a small file server there \
                 that can only reach its own folder.",
                cx,
            ))
            .into_any_element()
    }

    fn render_other(&self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity().downgrade();
        let open: crate::ui::devices::OnDevice = Rc::new(move |device, _, cx| {
            let _ = this.update(cx, |this, cx| this.open(device, cx));
        });
        let this = cx.entity().downgrade();
        let add = Rc::new(move |window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.add_device(window, cx));
        });
        v_flex()
            .gap_3()
            .child(Self::render_top("Another device", cx))
            .child(device_list(
                self.known.as_deref(),
                host_detail,
                open,
                add,
                cx,
            ))
            .child(note(
                "A device you reach over SSH: a Linux or Mac computer, or Windows with Git Bash. \
                 It should stay on, so the people you invite can reach the files.",
                cx,
            ))
            .into_any_element()
    }

    fn render_setup(&self, setup: &Setup, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let error_color = crate::theme::palette(cx).error;
        let action = match &setup.step {
            Some(step) => h_flex()
                .gap_2()
                .h(px(32.))
                .text_sm()
                .text_color(muted)
                .child(crate::ui::spinner::turning_loader(muted).small())
                .child(format!("{step}…"))
                .into_any_element(),
            None => Button::new("fileshare-set-up")
                .quiet_outline(AppIcon::Server, cx)
                .label(if setup.error.is_some() {
                    "Try again"
                } else {
                    "Set up file sharing"
                })
                .on_click(cx.listener(|this, _, _, cx| this.set_up(cx)))
                .into_any_element(),
        };
        v_flex()
            .gap_3()
            .child(Self::render_top(setup.device.label.clone(), cx))
            .child(note(
                "Pistachio installs its file server in ~/.pistachio/fileshare on the device, \
                 without administrator rights, and starts it again when the device starts.",
                cx,
            ))
            .child(h_flex().justify_center().child(action))
            .children(
                setup
                    .error
                    .clone()
                    .map(|error| div().text_xs().text_color(error_color).child(error)),
            )
            .into_any_element()
    }
}

impl Render for FileshareDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _ = window;
        let body = match &self.screen {
            Screen::Start => self.render_start(cx),
            Screen::ThisDevice => v_flex()
                .gap_3()
                .child(Self::render_top("This device", cx))
                .child(note("Hosting on this device comes next.", cx))
                .into_any_element(),
            Screen::Other => self.render_other(cx),
            Screen::AddDevice(add) => v_flex()
                .gap_3()
                .child(Self::render_top("Add device", cx))
                .child(add.clone())
                .into_any_element(),
            Screen::Setup(setup) => self.render_setup(setup, cx),
        };
        v_flex()
            .w_full()
            // Text painted by itself ([`FadingText`]) has no color in a dialog otherwise.
            .text_color(cx.theme().foreground)
            .child(body)
    }
}

/// A line of quiet text that explains.
fn note(text: &'static str, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(text)
}

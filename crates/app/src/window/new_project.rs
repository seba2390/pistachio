//! The New project page, in the chat column like the welcome screen: Local or Shared, a name,
//! and Create. A shared project needs a Google account: signed out, the page shows Google's
//! "Sign in with Google" button, then waits for the browser (with Cancel).

use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::google::Google;
use crate::projects::Projects;
use crate::shared_projects;
use crate::ui::google_button::sign_in_with_google;
use crate::ui::{AppIcon, QuietButton as _};

/// The fields' width, as on the welcome screen's controls.
const FIELD_WIDTH: Pixels = px(280.);

pub enum NewProjectEvent {
    /// Made: its start screen shows. `project` is its id; `error` says why sharing failed (the
    /// project is then made, but only on this computer). `shared`: the shared project made
    /// (id, name).
    Done {
        project: String,
        error: Option<String>,
        shared: Option<(String, String)>,
    },
}

impl EventEmitter<NewProjectEvent> for NewProjectPage {}

pub struct NewProjectPage {
    name: Entity<InputState>,
    shared: bool,
    /// A shared project's folders are being made in Drive.
    creating: bool,
    /// Why the name can't be used, or the project couldn't be made.
    problem: Option<String>,
    /// Repainting every frame while something is waited on (the turning loader).
    ticking: bool,
    _subscription: Subscription,
}

/// What the page offers below the name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// A local project, or a shared one when signed in.
    Create,
    /// Shared, signed out: Google's button.
    SignIn,
    /// The browser's sign-in page is open.
    WaitingForBrowser,
    /// Drive is making the shared project's folders.
    Creating,
    /// Shared, in a build that can't sign in to Google (no OAuth client).
    Unavailable,
}

/// Where the Google account stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Account {
    /// This build has no Google OAuth client.
    Unavailable,
    SignedOut,
    SigningIn,
    SignedIn,
}

fn step(shared: bool, account: Account, creating: bool) -> Step {
    match (shared, account) {
        _ if creating => Step::Creating,
        (false, _) | (true, Account::SignedIn) => Step::Create,
        (true, Account::SigningIn) => Step::WaitingForBrowser,
        (true, Account::SignedOut) => Step::SignIn,
        (true, Account::Unavailable) => Step::Unavailable,
    }
}

impl NewProjectPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Project name"));
        let subscription =
            cx.subscribe_in(&name, window, |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                InputEvent::Change if this.problem.take().is_some() => cx.notify(),
                _ => {}
            });
        name.update(cx, |input, cx| input.focus(window, cx));
        Self {
            name,
            shared: false,
            creating: false,
            problem: None,
            ticking: false,
            _subscription: subscription,
        }
    }

    fn current_step(&self, cx: &App) -> Step {
        let google = cx.global::<Google>();
        let account = if !google.available() {
            Account::Unavailable
        } else if google.account().is_some() {
            Account::SignedIn
        } else if google.signing_in() {
            Account::SigningIn
        } else {
            Account::SignedOut
        };
        step(self.shared, account, self.creating)
    }

    /// Repaints every frame (for the turning loader) until nothing is waited on.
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
                    let waiting = matches!(
                        this.current_step(cx),
                        Step::WaitingForBrowser | Step::Creating
                    );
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

    /// Enter in the name, or the page's button: makes the project, or signs in first.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.current_step(cx) {
            Step::WaitingForBrowser | Step::Creating | Step::Unavailable => {}
            Step::SignIn => Google::sign_in(cx),
            Step::Create => self.create(window, cx),
        }
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.name.read(cx).value().to_string();
        let Some(name) = projects::clean_name(&text) else {
            self.problem = Some("Give the project a name.".into());
            self.name.update(cx, |input, cx| input.focus(window, cx));
            cx.notify();
            return;
        };
        if !self.shared {
            match Projects::create(cx, &name) {
                Ok(project) => cx.emit(NewProjectEvent::Done {
                    project: project.id,
                    error: None,
                    shared: None,
                }),
                Err(error) => {
                    self.problem = Some(format!("Couldn't make the project: {error}"));
                    cx.notify();
                }
            }
            return;
        }
        self.creating = true;
        self.problem = None;
        cx.notify();
        // Made here: the page gives way at once (the sharing card asks how it shares) while
        // its folder is made in Drive. Not made at all (signed out): the page says why.
        let made = std::cell::Cell::new(None);
        let early: std::rc::Rc<std::cell::RefCell<Option<String>>> = std::rc::Rc::default();
        let returned = std::rc::Rc::new(std::cell::Cell::new(false));
        shared_projects::create(cx, &name, |id, name, _| made.set(Some((id, name))), {
            let (early, returned) = (early.clone(), returned.clone());
            move |result, cx| {
                let Err(error) = result else {
                    return;
                };
                if returned.get() {
                    shared_projects::notify(
                        cx,
                        Notification::error(format!(
                            "Made the project on this computer, but couldn't share it: \
                                 {error}"
                        )),
                    );
                } else {
                    *early.borrow_mut() = Some(error);
                }
            }
        });
        returned.set(true);
        self.creating = false;
        if let Some((id, name)) = made.take() {
            cx.emit(NewProjectEvent::Done {
                project: id.clone(),
                error: None,
                shared: Some((id, name)),
            });
        } else if let Some(error) = early.borrow_mut().take() {
            self.problem = Some(error);
        }
        cx.notify();
    }

    fn set_shared(&mut self, shared: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.creating || self.shared == shared {
            return;
        }
        self.shared = shared;
        self.problem = None;
        // Back to Local: the browser's sign-in page is no longer waited for.
        if !shared && cx.global::<Google>().signing_in() {
            Google::cancel_sign_in(cx);
        }
        self.name.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    /// The button (or what stands in for it) below the name.
    fn render_action(&self, step: Step, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let waiting = |text: &'static str| {
            h_flex()
                .gap_2()
                .h(px(36.))
                .text_sm()
                .text_color(muted)
                .child(crate::ui::spinner::turning_loader(muted).small())
                .child(text)
        };
        match step {
            Step::Create => {
                let label = if self.shared {
                    "Create shared project"
                } else {
                    "Create project"
                };
                Button::new("new-project-create")
                    .quiet_outline(AppIcon::FolderPlus, cx)
                    .label(label)
                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
                    .into_any_element()
            }
            Step::SignIn => sign_in_with_google("new-project-sign-in", window, cx)
                .on_click(|_, _, cx| Google::sign_in(cx))
                .into_any_element(),
            Step::WaitingForBrowser => h_flex()
                .gap_3()
                .child(waiting("Finish signing in in your browser…"))
                .child(
                    Button::new("new-project-cancel-sign-in")
                        .quiet(cx)
                        .label("Cancel")
                        .on_click(|_, _, cx| Google::cancel_sign_in(cx)),
                )
                .into_any_element(),
            Step::Creating => {
                waiting("Making the project in your Google Drive…").into_any_element()
            }
            Step::Unavailable => div()
                .max_w(FIELD_WIDTH)
                .text_sm()
                .text_center()
                .text_color(muted)
                .child(
                    "This copy of Pistachio was built without Google sign-in, so it can't share \
                     projects.",
                )
                .into_any_element(),
        }
    }

    /// The account a shared project is made with.
    fn render_account(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let account = cx.global::<Google>().account()?;
        let theme = cx.theme();
        let initial = account
            .label()
            .chars()
            .next()
            .map_or_default(|c| c.to_uppercase().to_string());
        let accent = crate::theme::palette(cx).accent;
        Some(
            h_flex()
                .gap_2p5()
                .child(
                    div()
                        .flex_none()
                        .size(px(28.))
                        .rounded_full()
                        .bg(accent.opacity(0.15))
                        .text_color(accent)
                        .text_sm()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(initial),
                )
                .child(
                    v_flex()
                        .min_w_0()
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme.foreground)
                                .truncate()
                                .child(account.label().to_owned()),
                        )
                        .when(!account.name.trim().is_empty(), |this| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .truncate()
                                    .child(account.email.clone()),
                            )
                        }),
                ),
        )
    }
}

impl Render for NewProjectPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let step = self.current_step(cx);
        if matches!(step, Step::WaitingForBrowser | Step::Creating) {
            self.keep_turning(cx);
        }
        let google = cx.global::<Google>();
        let sign_in_error = (self.shared && step == Step::SignIn)
            .then(|| google.error().map(str::to_owned))
            .flatten();
        let theme = cx.theme();
        let (muted, foreground, danger) = (theme.muted_foreground, theme.foreground, theme.danger);
        let accent = crate::theme::palette(cx).accent;
        let detail = if self.shared {
            "Shared with the people you invite, through your Google Drive."
        } else {
            "Conversations and files about one thing, on this computer."
        };
        let switch = TabBar::new("new-project-kind")
            .segmented()
            .w(FIELD_WIDTH)
            .selected_index(usize::from(self.shared))
            .on_click(cx.listener(|this, index: &usize, window, cx| {
                this.set_shared(*index == 1, window, cx);
            }))
            .child(kind_tab(AppIcon::Laptop, "Local"))
            .child(kind_tab(AppIcon::Users, "Shared"));
        let account = (self.shared && matches!(step, Step::Create | Step::Creating))
            .then(|| self.render_account(cx))
            .flatten();
        let problem = self.problem.clone().or(sign_in_error);
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_3()
            .px_6()
            .child(Icon::from(AppIcon::PiSerif).size_12().text_color(accent))
            .child(div().text_xl().text_color(foreground).child("New project"))
            .child(
                div()
                    .max_w(px(460.))
                    .text_sm()
                    .text_center()
                    .text_color(muted)
                    .child(detail),
            )
            .child(
                v_flex().pt_2().gap_3().items_center().child(switch).child(
                    div()
                        .w(FIELD_WIDTH)
                        .child(Input::new(&self.name).disabled(self.creating)),
                ),
            )
            .child(
                v_flex()
                    .pt_2()
                    .gap_3()
                    .items_center()
                    .children(account)
                    .child(self.render_action(step, window, cx))
                    .when(self.shared && step == Step::Create, |this| {
                        this.child(
                            Button::new("new-project-other-account")
                                .quiet(cx)
                                .small()
                                .label("Use another account")
                                .on_click(|_, _, cx| Google::use_another_account(cx)),
                        )
                    })
                    .children(problem.map(|problem| {
                        div()
                            .max_w(FIELD_WIDTH)
                            .text_xs()
                            .text_center()
                            .text_color(danger)
                            .child(problem)
                    })),
            )
    }
}

/// A tab of the Local/Shared switch: its icon and name. (A tab's own `icon` shows the icon
/// alone.)
fn kind_tab(icon: AppIcon, label: &'static str) -> Tab {
    Tab::new().aria_label(label).flex_1().child(
        h_flex()
            .gap_1p5()
            .items_center()
            .child(Icon::from(icon).small())
            .child(label),
    )
}

impl Focusable for NewProjectPage {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.name.focus_handle(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{Account, Step, step};

    #[test]
    fn the_page_offers_what_the_project_needs_next() {
        // Local: always Create, signed in or not.
        assert_eq!(step(false, Account::SignedOut, false), Step::Create);
        assert_eq!(step(false, Account::SignedIn, false), Step::Create);
        // Shared: sign in first, wait for the browser, then Create.
        assert_eq!(step(true, Account::SignedOut, false), Step::SignIn);
        assert_eq!(
            step(true, Account::SigningIn, false),
            Step::WaitingForBrowser
        );
        assert_eq!(step(true, Account::SignedIn, false), Step::Create);
        // While Drive makes the folders, nothing else.
        assert_eq!(step(true, Account::SignedIn, true), Step::Creating);
        // A build without Google's client: Local works, Shared says why it can't.
        assert_eq!(step(false, Account::Unavailable, false), Step::Create);
        assert_eq!(step(true, Account::Unavailable, false), Step::Unavailable);
    }
}

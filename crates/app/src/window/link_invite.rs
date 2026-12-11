//! The invite dialog of a shared project on a device of one's own: a name and the access they
//! get make a link (copied at once) that works once, for one device, for 7 days; the people in
//! the project and the invitations waiting are below, where waiting ones can be copied again
//! or cancelled.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::*;
use projects::shared::Access;

use super::MainWindow;
use super::members::{access_menu, member_list};
use crate::projects::Projects;
use crate::ui::dialog::open_form_dialog;
use crate::ui::{AppIcon, CopyButton, FadingText};

/// What the dialog holds while it is open.
#[derive(Default)]
struct LinkInvite {
    access: Access,
    /// The link made last, and who it is for.
    made: Option<(String, String)>,
    /// A link is being made.
    making: bool,
    problem: Option<String>,
}

/// How long a link works, as the dialog says it.
const WORKS: &str = "Works once, on one device, for 7 days.";

impl MainWindow {
    /// The invite dialog of project `id`, on a device of one's own.
    pub(super) fn prompt_link_invite(
        &mut self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = cx
            .global::<Projects>()
            .get(&id)
            .map(|project| project.name.clone())
        else {
            return;
        };
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Their name"));
        let state: Rc<RefCell<LinkInvite>> = Rc::default();
        let make: crate::ui::dialog::Submit = {
            let (state, input, id) = (state.clone(), input.clone(), id.clone());
            Rc::new(move |window, cx| {
                if state.borrow().making {
                    return;
                }
                let who = input.read(cx).value().trim().to_owned();
                if who.is_empty() {
                    state.borrow_mut().problem = Some("Enter their name.".into());
                    window.refresh();
                    return;
                }
                let access = {
                    let mut state = state.borrow_mut();
                    state.making = true;
                    state.problem = None;
                    state.access
                };
                window.refresh();
                let handle = window.window_handle();
                let (state, input) = (state.clone(), input.clone());
                crate::hosted_projects::invite_link(
                    cx,
                    &id,
                    who.clone(),
                    access,
                    move |result, cx| {
                        {
                            let mut state = state.borrow_mut();
                            state.making = false;
                            match result {
                                Ok(link) => {
                                    cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                                    state.made = Some((who, link));
                                }
                                Err(error) => {
                                    state.problem =
                                        Some(format!("Couldn't make the link: {error}"));
                                }
                            }
                        }
                        let made = state.borrow().made.is_some();
                        let _ = handle.update(cx, |_, window, cx| {
                            if made {
                                input.update(cx, |input, cx| input.set_value("", window, cx));
                            }
                            window.refresh();
                        });
                    },
                );
            })
        };
        window
            .subscribe(&input, cx, {
                let (state, make) = (state.clone(), make.clone());
                move |_, event: &InputEvent, window, cx| match event {
                    InputEvent::Change if state.borrow().problem.is_some() => {
                        state.borrow_mut().problem = None;
                        window.refresh();
                    }
                    InputEvent::PressEnter { .. } => make(window, cx),
                    _ => {}
                }
            })
            .detach();
        let focus = input.focus_handle(cx);
        open_form_dialog(Some(focus), window, cx, move |dialog, window, cx| {
            let theme = cx.theme();
            let (muted, danger, border, well) = (
                theme.muted_foreground,
                theme.danger,
                theme.border,
                theme.secondary,
            );
            let (access, made, making, problem) = {
                let state = state.borrow();
                (
                    state.access,
                    state.made.clone(),
                    state.making,
                    state.problem.clone(),
                )
            };
            let picker = {
                let state = state.clone();
                access_menu(
                    "link-invite-access",
                    access,
                    move |access, window, _| {
                        state.borrow_mut().access = access;
                        window.refresh();
                    },
                    cx,
                )
            };
            let create = {
                let make = make.clone();
                Button::new("link-invite-create")
                    .outline()
                    .icon(Icon::from(AppIcon::Link))
                    .label(if making { "Making…" } else { "Create link" })
                    .disabled(making)
                    .on_click(move |_, window, cx| make(window, cx))
            };
            let link = made.map(|(who, link)| {
                v_flex()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .pl_2p5()
                            .pr_1()
                            .py_1()
                            .rounded_md()
                            .bg(well)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_xs()
                                    .text_color(muted)
                                    .child(FadingText::new(link.clone())),
                            )
                            .child(
                                CopyButton::new("link-invite-copy", link)
                                    .tooltip("Copy the invite link"),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(format!("Copied. For {who} only. {WORKS}")),
                    )
            });
            dialog
                .title(format!("Invite to “{name}”"))
                .w(px(480.))
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            h_flex()
                                .gap_2()
                                .child(div().flex_1().min_w_0().child(Input::new(&input)))
                                .child(div().flex_none().child(picker))
                                .child(div().flex_none().child(create)),
                        )
                        .child(div().text_xs().text_color(muted).child(format!(
                            "{}. Send them the link: it opens Pistachio. {WORKS}",
                            hint(access)
                        )))
                        .children(
                            problem
                                .map(|problem| div().text_xs().text_color(danger).child(problem)),
                        )
                        .children(link)
                        .child(
                            div()
                                .pt_2()
                                .mt_1()
                                .border_t_1()
                                .border_color(border)
                                .text_xs()
                                .text_color(muted)
                                .child("People with access"),
                        )
                        .child(member_list(&id, window, cx)),
                )
                .footer(
                    h_flex().w_full().justify_center().child(
                        Button::new("link-invite-done")
                            .primary()
                            .label("Done")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
                )
        });
    }
}

/// What `access` lets them do, as the dialog says it.
fn hint(access: Access) -> &'static str {
    match access {
        Access::Write => "They can add and change files",
        Access::Read => "They get the files and share nothing",
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn says_what_the_access_lets_them_do() {
        assert!(super::hint(projects::shared::Access::Write).contains("change"));
    }
}

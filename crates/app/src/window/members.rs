//! Who a shared project is shared with: the invite dialog (addresses as chips, the access they
//! get beside them, the members below) and the members list it shares with the project
//! settings.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use projects::shared::{Access, Member};

use super::MainWindow;
use crate::projects::Projects;
use crate::shared_projects;
use crate::ui::QuietButton as _;
use crate::ui::dialog::open_form_dialog;

/// What the invite dialog holds while it is open.
#[derive(Default)]
struct Invite {
    /// The addresses taken so far.
    chips: Vec<String>,
    access: Access,
    problem: Option<String>,
}

/// What access is called.
pub(super) fn access_label(access: Access) -> &'static str {
    match access {
        Access::Read => "Read",
        Access::Write => "Read and write",
    }
}

const ACCESS: [(Access, &str); 2] = [
    (Access::Write, "Adds and changes files too"),
    (Access::Read, "Gets the files; shares nothing"),
];

/// A button showing `access` that opens a menu of the others; `pick` hears the one chosen.
pub(super) fn access_menu(
    id: impl Into<ElementId>,
    access: Access,
    pick: impl Fn(Access, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let pick = Rc::new(pick);
    Button::new(id)
        .quiet(cx)
        .xsmall()
        .label(access_label(access))
        .dropdown_caret(true)
        .dropdown_menu(move |menu, _, _| {
            ACCESS.iter().fold(menu, |menu, (choice, _)| {
                let pick = pick.clone();
                let choice = *choice;
                menu.item(
                    PopupMenuItem::new(access_label(choice))
                        .checked(choice == access)
                        .on_click(move |_, window, cx| pick(choice, window, cx)),
                )
            })
        })
        .into_any_element()
}

/// Project `id`'s members, one row each: their initial, name and access. Its owner can change a
/// member's access and remove them.
pub(super) fn member_list(id: &str, window: &Window, cx: &App) -> AnyElement {
    let Some(project) = cx.global::<Projects>().get(id) else {
        return div().into_any_element();
    };
    let Some(shared) = &project.shared else {
        return div().into_any_element();
    };
    let me = cx
        .try_global::<crate::google::Google>()
        .and_then(|google| google.account())
        .map(|account| account.email.to_lowercase());
    let owner = me.as_deref() == Some(shared.owner.to_lowercase().as_str());
    let theme = cx.theme();
    let (foreground, muted, chip) = (theme.foreground, theme.muted_foreground, theme.secondary);
    let handle = window.window_handle();
    let mut list = v_flex().gap_1();
    for member in &shared.members {
        let you = me.as_deref() == Some(member.email.as_str());
        let name = if you {
            format!("{} (you)", member.label())
        } else {
            member.label().to_owned()
        };
        let role: AnyElement = if member.owner {
            div()
                .text_xs()
                .text_color(muted)
                .child("Owner")
                .into_any_element()
        } else if owner {
            let (id, email) = (id.to_owned(), member.email.clone());
            let access = if member.reader {
                Access::Read
            } else {
                Access::Write
            };
            let remove = {
                let (id, email) = (id.clone(), email.clone());
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    shared_projects::remove_member(cx, &id, email.clone(), move |result, cx| {
                        report(handle, result, "Removed from the project", cx);
                    });
                }
            };
            h_flex()
                .gap_1()
                .child(access_menu(
                    SharedString::from(format!("access:{email}")),
                    access,
                    move |access, _, cx| {
                        shared_projects::set_access(
                            cx,
                            &id,
                            email.clone(),
                            access,
                            move |r, cx| {
                                report(handle, r, "Access changed", cx);
                            },
                        );
                    },
                    cx,
                ))
                .child(
                    Button::new(SharedString::from(format!("remove:{}", member.email)))
                        .quiet(cx)
                        .xsmall()
                        .icon(IconName::Close)
                        .accessibility_label("Remove from the project")
                        .tooltip("Remove from the project")
                        .on_click(remove),
                )
                .into_any_element()
        } else {
            let text = if member.joined {
                access_label(if member.reader {
                    Access::Read
                } else {
                    Access::Write
                })
            } else {
                "Invited"
            };
            div()
                .text_xs()
                .text_color(muted)
                .child(text)
                .into_any_element()
        };
        list = list.child(
            h_flex()
                .gap_2()
                .min_h(px(28.))
                .child(initial(member, chip, foreground))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_sm()
                                .text_color(foreground)
                                .truncate()
                                .child(name),
                        )
                        .when(!member.name.trim().is_empty(), |this| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .truncate()
                                    .child(member.email.clone()),
                            )
                        }),
                )
                .child(role),
        );
    }
    list.into_any_element()
}

/// A member's initial in a circle.
fn initial(member: &Member, background: Hsla, foreground: Hsla) -> impl IntoElement {
    div()
        .flex_none()
        .size(px(22.))
        .rounded_full()
        .bg(background)
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(foreground)
        .child(member.initial())
}

/// A notification in the window `handle` saying how a change to a member went.
fn report(handle: AnyWindowHandle, result: Result<(), String>, done: &'static str, cx: &mut App) {
    let notification = match result {
        Ok(()) => Notification::success(done),
        Err(error) => Notification::error(format!("Couldn't change that: {error}")),
    };
    let _ = handle.update(cx, |_, window, cx| {
        window.push_notification(notification, cx);
    });
}

/// Takes the finished addresses typed in `text` (all of it when `all`, else those followed by a
/// comma or space) into `invite`; returns what is left to type.
fn take_addresses(invite: &mut Invite, text: &str, all: bool) -> String {
    let (done, rest) = if all {
        (text, "")
    } else {
        match text.rfind([',', ' ', ';', '\n']) {
            Some(at) => (&text[..at], &text[at + 1..]),
            None => return text.to_owned(),
        }
    };
    // Every word is an address here (no names around them).
    let mut invalid = Vec::new();
    for word in done.split(|c: char| matches!(c, ',' | ';') || c.is_whitespace()) {
        let word = word.trim_matches(|c: char| matches!(c, '<' | '>' | '"' | '\'' | '(' | ')'));
        if word.is_empty() {
            continue;
        }
        match projects::shared::email_key(word).filter(|email| email.contains('@')) {
            Some(email) if !invite.chips.contains(&email) => invite.chips.push(email),
            Some(_) => {}
            None => invalid.push(word.to_owned()),
        }
    }
    invite.problem = invalid
        .first()
        .map(|word| format!("“{word}” isn't an email address."));
    match invalid.first() {
        // The wrong one stays to be fixed.
        Some(word) if !all || rest.is_empty() => format!("{word}{rest}"),
        _ => rest.to_owned(),
    }
}

impl MainWindow {
    /// The invite dialog of shared project `id`: addresses become chips as they are typed,
    /// the access they get is beside them, and the members are below.
    pub(super) fn prompt_invite(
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
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Add people by email: ann@gmail.com")
        });
        let invite: Rc<RefCell<Invite>> = Rc::default();
        let send: crate::ui::dialog::Submit = {
            let (invite, input, id) = (invite.clone(), input.clone(), id.clone());
            Rc::new(move |window, cx| {
                let text = input.read(cx).value().to_string();
                let left = take_addresses(&mut invite.borrow_mut(), &text, true);
                input.update(cx, |input, cx| input.set_value(left, window, cx));
                let (emails, access) = {
                    let invite = invite.borrow();
                    if invite.problem.is_some() {
                        window.refresh();
                        return;
                    }
                    (invite.chips.clone(), invite.access)
                };
                if emails.is_empty() {
                    invite.borrow_mut().problem = Some("Enter an email address.".into());
                    window.refresh();
                    return;
                }
                window.close_dialog(cx);
                let handle = window.window_handle();
                shared_projects::invite(cx, &id, emails, access, move |result, cx| {
                    let notification = match result {
                        Ok(1) => Notification::success("Invitation sent"),
                        Ok(count) => Notification::success(format!("{count} invitations sent")),
                        Err(error) => Notification::error(format!("Couldn't invite: {error}")),
                    };
                    let _ = handle.update(cx, |_, window, cx| {
                        window.push_notification(notification, cx);
                    });
                });
            })
        };
        // Typing a comma or space after an address makes it a chip; Enter sends.
        window
            .subscribe(&input, cx, {
                let (invite, send) = (invite.clone(), send.clone());
                move |input, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        let text = input.read(cx).value().to_string();
                        let left = take_addresses(&mut invite.borrow_mut(), &text, false);
                        if left != text {
                            input.update(cx, |input, cx| input.set_value(left, window, cx));
                        }
                        window.refresh();
                    }
                    InputEvent::PressEnter { .. } => send(window, cx),
                    _ => {}
                }
            })
            .detach();
        let focus = input.focus_handle(cx);
        open_form_dialog(Some(focus), window, cx, move |dialog, window, cx| {
            let (theme, accent) = (cx.theme(), crate::theme::palette(cx).accent);
            let (muted, danger, border, chip_bg, foreground) = (
                theme.muted_foreground,
                theme.danger,
                theme.border,
                theme.secondary,
                theme.foreground,
            );
            let (chips, access, problem) = {
                let invite = invite.borrow();
                (invite.chips.clone(), invite.access, invite.problem.clone())
            };
            let count = chips.len();
            let mut field = h_flex().flex_wrap().flex_1().min_w_0().gap_1();
            for email in chips {
                let invite = invite.clone();
                field = field.child(
                    h_flex()
                        .gap_0p5()
                        .pl_2()
                        .pr_0p5()
                        .rounded_full()
                        .bg(chip_bg)
                        .text_xs()
                        .text_color(foreground)
                        .child(email.clone())
                        .child(
                            Button::new(SharedString::from(format!("chip:{email}")))
                                .quiet(cx)
                                .xsmall()
                                .icon(Icon::new(IconName::Close).xsmall())
                                .accessibility_label(format!("Don't invite {email}"))
                                .on_click(move |_, window, _| {
                                    invite.borrow_mut().chips.retain(|chip| chip != &email);
                                    window.refresh();
                                }),
                        ),
                );
            }
            field = field.child(
                div()
                    .flex_1()
                    .min_w(px(140.))
                    .child(Input::new(&input).appearance(false)),
            );
            let picker = {
                let invite = invite.clone();
                access_menu(
                    "invite-access",
                    access,
                    move |access, window, _| {
                        invite.borrow_mut().access = access;
                        window.refresh();
                    },
                    cx,
                )
            };
            let hint = ACCESS
                .iter()
                .find(|(choice, _)| *choice == access)
                .map_or("", |(_, hint)| *hint);
            let send = send.clone();
            dialog
                .title(format!("Invite to “{name}”"))
                .w(px(480.))
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_start()
                                .px_2()
                                .py_1()
                                .rounded_lg()
                                .border_1()
                                .border_color(if problem.is_some() { danger } else { accent })
                                .child(field)
                                .child(div().flex_none().pt_0p5().child(picker)),
                        )
                        .child(div().text_xs().text_color(muted).child(format!(
                            "{hint}. Google emails them a link that opens Pistachio."
                        )))
                        .children(
                            problem
                                .map(|problem| div().text_xs().text_color(danger).child(problem)),
                        )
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
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("invite-cancel")
                                .label("Cancel")
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("invite-ok")
                                .primary()
                                .label(if count > 1 {
                                    format!("Send {count} invites")
                                } else {
                                    "Send invite".to_owned()
                                })
                                .on_click(move |_, window, cx| send(window, cx)),
                        ),
                )
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Invite, take_addresses};

    #[test]
    fn typed_addresses_become_chips() {
        let mut invite = Invite::default();
        assert_eq!(take_addresses(&mut invite, "ann@x.dk", false), "ann@x.dk");
        assert_eq!(take_addresses(&mut invite, "ann@x.dk, bo", false), "bo");
        assert_eq!(invite.chips, ["ann@x.dk"]);
        assert_eq!(take_addresses(&mut invite, "nope,", false), "nope");
        assert!(invite.problem.is_some());
        assert_eq!(take_addresses(&mut invite, "Bo@x.dk", true), "");
        assert_eq!(invite.chips, ["ann@x.dk", "bo@x.dk"]);
        assert_eq!(invite.problem, None);
    }
}

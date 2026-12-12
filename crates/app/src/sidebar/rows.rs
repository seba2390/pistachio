//! Sidebar rows: one-line session rows, collapsible Code folder and project headers, and a
//! project's files.

use std::path::Path;
use std::time::SystemTime;

use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_sessions::side_chat::Nested;

use remote::HostId;

use super::sessions::FolderLabel;
use super::{Activity, RowTitle, Sidebar, SidebarEvent};
use crate::app::config::AppConfig;
use widgets::QuietButton as _;
use widgets::{AppIcon, relative_time};

/// How much further each level of side chats starts its text.
const SIDE_STEP: f32 = 22.;
/// Where a side chat's line comes down: this far into its conversation's text.
const LINE_X: f32 = 4.;
/// Where a side chat's row (its highlight) starts, from where its line comes down.
const ROW_X: f32 = 10.;
/// A side chat's text, from the start of its row.
const SIDE_PAD: f32 = 8.;
/// The rows' height; the line turns into a side chat at its middle.
const ROW_HEIGHT: f32 = 30.;

/// A session: title on the left, age on the right; rename / trash replace the age on hover.
/// `indent` is the nesting level (1 under a Code folder, 2 under a host's folder); `host` is
/// the SSH host the session lives on. Side chats (`row.depth` > 0) are indented further, row
/// and highlight alike, with a line coming down from their conversation's text and curving
/// into their left side.
pub fn session_row(
    sidebar: &Sidebar,
    row: &Nested<'_>,
    indent: u8,
    host: Option<&HostId>,
    now: SystemTime,
    cx: &mut Context<Sidebar>,
) -> impl IntoElement + use<> {
    let session = row.session;
    let active = sidebar.is_active(host, &session.path);
    let activity = sidebar.activity(host, &session.path);
    let colors = widgets::theme::palette(cx);
    let theme = cx.theme();
    let (hover_bg, active_bg) = (theme.secondary_hover, theme.accent);
    let host = host.cloned();
    let open = SidebarEvent::Open(host.clone(), session.clone());
    let delete = SidebarEvent::Delete(host.clone(), session.clone());
    let rename = SidebarEvent::Rename(host.clone(), session.clone());
    // Side chats go where their conversation goes; sessions on SSH hosts are in no project.
    let movable = host.is_none() && row.depth == 0;
    let share = movable
        .then(|| crate::projects::shared::session_share(&session.path, cx))
        .flatten();
    let id = SharedString::from(format!(
        "{}{}",
        host.as_ref()
            .map_or_else(String::new, |host| format!("ssh://{}", host.0)),
        session.path.to_string_lossy()
    ));
    let status = match activity {
        Some(Activity::Working) => ", working",
        Some(Activity::NeedsYou) => ", needs your input",
        Some(Activity::Done) => ", finished",
        None => "",
    };
    let title = sidebar.row_title(host.as_ref(), session);
    let base = match indent {
        0 => 8.,
        1 => 30.,
        _ => 44.,
    };
    let lines = side_chat_lines(row, base, theme.muted_foreground.opacity(0.6));
    let accessible_name = SharedString::from(format!(
        "{}{status}",
        match &title {
            // The name being typed, in full: a screen reader should not read it letter by letter.
            RowTitle::Typing { .. } => sidebar
                .typed_name(host.as_ref(), &session.path)
                .unwrap_or(session.title()),
            RowTitle::Plain(text) => text,
        }
    ));
    let shown = h_flex()
        .id(ElementId::Name(id.clone()))
        .role(Role::Button)
        .aria_label(accessible_name)
        .aria_selected(active)
        .group("session-row")
        .relative()
        .w_full()
        .h(px(ROW_HEIGHT))
        .gap_2()
        .pr_2()
        .pl(px(if row.depth == 0 { base } else { SIDE_PAD }))
        .rounded_md()
        .cursor_pointer()
        .when(active, |this| this.bg(active_bg))
        .hover(|style| style.bg(hover_bg))
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(open.clone())))
        .when(host.is_none(), |this| {
            this.children(widgets::marks::probe(format!(
                "session:{}",
                session.path.display()
            )))
        })
        // In the Projects tab, chats and coding sessions are mixed: an icon tells them apart.
        .when(
            sidebar.projects_tab() && row.depth == 0 && activity != Some(Activity::Working),
            |this| {
                let icon = match cx.global::<AppConfig>().mode_of(&session.cwd) {
                    pi_sessions::Mode::Chat => AppIcon::MessageSquare,
                    pi_sessions::Mode::Code => AppIcon::CodeXml,
                };
                this.child(
                    Icon::from(icon)
                        .xsmall()
                        .flex_none()
                        .text_color(theme.muted_foreground),
                )
            },
        )
        // A working agent: its indicator, before the name.
        .when(activity == Some(Activity::Working), |this| {
            this.child(widgets::spinner::working_indicator(
                cx.global::<crate::app::settings::AppSettings>()
                    .working_indicator,
                px(9.),
                colors.accent,
            ))
        })
        .child(match title {
            RowTitle::Plain(text) => div()
                .flex_1()
                .min_w_0()
                .text_sm()
                .truncate()
                .text_color(theme.foreground)
                .child(text)
                .into_any_element(),
            RowTitle::Typing { text, caret } => h_flex()
                .flex_1()
                .min_w_0()
                .gap(px(1.))
                .child(
                    div()
                        .min_w_0()
                        .text_sm()
                        .truncate()
                        .text_color(theme.foreground)
                        .child(text),
                )
                // The caret: a thin bar in the accent colour, kept in the layout while it
                // blinks so the text never shifts.
                .child(
                    div()
                        .flex_none()
                        .w(px(1.5))
                        .h(px(14.))
                        .rounded_full()
                        .bg(colors.accent)
                        .when(!caret, |this| this.invisible()),
                )
                .into_any_element(),
        })
        .child(match activity {
            // The age gives way while it works (the π says so on the left).
            Some(Activity::Working) => div().into_any_element(),
            other => h_flex()
                .flex_none()
                .gap_1p5()
                .when_some(other, |this, activity| {
                    let (color, tip) = match activity {
                        Activity::NeedsYou => (colors.warning, "Waiting for your answer"),
                        _ => (colors.accent, "Finished"),
                    };
                    this.child(
                        div()
                            .id(ElementId::Name(format!("dot:{id}").into()))
                            .size(px(7.))
                            .rounded_full()
                            .bg(color)
                            .tooltip(move |window, cx| {
                                component::tooltip::Tooltip::new(tip).build(window, cx)
                            }),
                    )
                })
                .when(share.as_ref().is_some_and(|share| share.shared), |this| {
                    this.child(
                        div()
                            .id(ElementId::Name(format!("shared:{id}").into()))
                            .child(
                                Icon::from(AppIcon::Users)
                                    .xsmall()
                                    .text_color(colors.accent),
                            )
                            .tooltip(|window, cx| {
                                component::tooltip::Tooltip::new("Shared with the project")
                                    .build(window, cx)
                            }),
                    )
                })
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(relative_time(session.modified, now)),
                )
                .into_any_element(),
        })
        .child(
            h_flex()
                .absolute()
                .top_0()
                .bottom_0()
                .right_1()
                .items_center()
                .pl_2()
                // Only shown while the row is hovered, and a hovered row is `hover_bg` even
                // when it is the open one. Transparent rather than hidden, so screen readers
                // and Voice Control can still press its buttons.
                .bg(hover_bg)
                .opacity(0.)
                .group_hover("session-row", |style| style.opacity(1.))
                .when_some(share.filter(|share| !share.everything), |this, share| {
                    this.child(share_button(&id, &session.path, share, cx))
                })
                .when(movable, |this| {
                    this.child(move_button(&id, &session.path, cx))
                })
                .child(
                    Button::new(ElementId::Name(format!("rename:{id}").into()))
                        .quiet(cx)
                        .xsmall()
                        .icon(Icon::from(AppIcon::SquarePen))
                        .accessibility_label("Rename")
                        .tooltip("Rename")
                        .on_click(cx.listener(move |_, _, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            cx.emit(rename.clone());
                        })),
                )
                .child(
                    Button::new(ElementId::Name(format!("delete:{id}").into()))
                        .quiet(cx)
                        .xsmall()
                        .icon(IconName::Delete)
                        .accessibility_label("Move to trash")
                        .tooltip("Move to trash")
                        .on_click(cx.listener(move |_, _, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            cx.emit(delete.clone());
                        })),
                ),
        );
    div()
        .relative()
        .w_full()
        .pl(px(row_start(row.depth, base)))
        .children(lines)
        .child(shown)
}

/// The session row's share button: shares the conversation with its project's members, or,
/// shared, stops sharing it.
fn share_button(
    id: &SharedString,
    session: &Path,
    share: crate::projects::shared::SessionShare,
    cx: &mut Context<Sidebar>,
) -> impl IntoElement + use<> {
    let accent = widgets::theme::palette(cx).accent;
    let (tip, icon) = if share.shared {
        ("Stop sharing".to_owned(), AppIcon::Users)
    } else {
        (format!("Share with {}", share.project_name), AppIcon::Share)
    };
    let session = session.to_path_buf();
    Button::new(ElementId::Name(format!("share:{id}").into()))
        .quiet(cx)
        .xsmall()
        .icon(Icon::from(icon).text_color(accent))
        .accessibility_label(tip.clone())
        .tooltip(tip)
        .on_click(cx.listener(move |_, _, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
            crate::projects::shared::share_session(cx, &share.project, &session, !share.shared);
        }))
}

/// The session row's "Move to project" button: a menu of the projects (the one it is in
/// checked), a new one, and taking it out of its project.
fn move_button(
    id: &SharedString,
    session: &Path,
    cx: &mut Context<Sidebar>,
) -> impl IntoElement + use<> {
    let projects: Vec<(String, String)> = cx
        .try_global::<crate::projects::Projects>()
        .map_or_default(|projects| {
            projects
                .list()
                .iter()
                .map(|project| (project.id.clone(), project.name.clone()))
                .collect()
        });
    let current = cx
        .try_global::<crate::projects::Projects>()
        .and_then(|projects| projects.of(session, None))
        .map(|project| project.id.clone());
    // A built menu is kept by its button's id, so the id says what is in it.
    let names: Vec<&str> = projects.iter().map(|(_, name)| name.as_str()).collect();
    let menu_id = format!("move:{id}:{current:?}:{}", names.join("\u{1f}"));
    let sidebar = cx.weak_entity();
    let session = session.to_path_buf();
    Button::new(ElementId::Name(menu_id.into()))
        .quiet(cx)
        .xsmall()
        .icon(Icon::from(AppIcon::Package))
        .accessibility_label("Move to project")
        .tooltip("Move to project")
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu: PopupMenu, _, _| {
            let emit = |event: SidebarEvent| {
                let sidebar = sidebar.clone();
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    let _ = sidebar.update(cx, |_, cx| cx.emit(event.clone()));
                }
            };
            let mut menu = menu;
            for (project, name) in &projects {
                let checked = current.as_deref() == Some(project.as_str());
                menu = menu.item(
                    PopupMenuItem::new(name.clone())
                        .checked(checked)
                        .on_click(emit(SidebarEvent::MoveToProject(
                            session.clone(),
                            Some(project.clone()),
                        ))),
                );
            }
            if !projects.is_empty() {
                menu = menu.separator();
            }
            menu = menu.item(
                PopupMenuItem::new("New project…")
                    .icon(IconName::Plus)
                    .on_click(emit(SidebarEvent::NewProject)),
            );
            if current.is_some() {
                menu = menu.item(
                    PopupMenuItem::new("Remove from project")
                        .on_click(emit(SidebarEvent::MoveToProject(session.clone(), None))),
                );
            }
            menu
        })
}

/// The "Projects" label above the projects, with "+" (new project).
/// A project's header: chevron, icon, name, how many conversations it has; on hover a new
/// chat or coding session in it, rename and trash. Clicking it collapses or expands it.
pub fn project_row(
    project: &projects::Project,
    count: usize,
    open: bool,
    cx: &mut Context<Sidebar>,
) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let (foreground, muted, hover_bg) = (
        theme.foreground,
        theme.muted_foreground,
        theme.secondary_hover,
    );
    let project_id = project.id.clone();
    let id = SharedString::from(format!("project:{project_id}"));
    let accessible_name = SharedString::from(format!(
        "Project {}, {count} conversation{}",
        project.name,
        if count == 1 { "" } else { "s" }
    ));
    let toggle = project_id.clone();
    let project_id_for_tip = project_id.clone();
    let problem = crate::projects::shared::problem(project, cx);
    let warning = widgets::theme::palette(cx).warning;
    let button = |name: &str,
                  icon: Icon,
                  label: &'static str,
                  event: SidebarEvent,
                  cx: &mut Context<Sidebar>| {
        Button::new(ElementId::Name(format!("{name}:{project_id}").into()))
            .quiet(cx)
            .xsmall()
            .icon(icon)
            .accessibility_label(label)
            .tooltip(label)
            .on_click(cx.listener(move |_, _, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                cx.emit(event.clone());
            }))
    };
    let buttons = h_flex()
        .absolute()
        .top_0()
        .bottom_0()
        .right_1()
        .items_center()
        .pl_2()
        .bg(hover_bg)
        .opacity(0.)
        .group_hover("project-row", |style| style.opacity(1.))
        .child(button(
            "new-chat-in-project",
            Icon::from(AppIcon::MessageSquare),
            "New chat in this project",
            SidebarEvent::NewInProject(project.id.clone(), pi_sessions::Mode::Chat),
            cx,
        ))
        .child(button(
            "new-session-in-project",
            Icon::from(AppIcon::CodeXml),
            "New coding session in this project",
            SidebarEvent::NewInProject(project.id.clone(), pi_sessions::Mode::Code),
            cx,
        ))
        .child(button(
            "rename-project",
            Icon::from(AppIcon::SquarePen),
            "Rename project",
            SidebarEvent::RenameProject(project.id.clone()),
            cx,
        ))
        .child(button(
            "project-settings",
            Icon::new(IconName::Settings),
            "Project settings",
            SidebarEvent::ProjectSettings(project.id.clone()),
            cx,
        ))
        .child(button(
            "delete-project",
            Icon::new(IconName::Delete),
            "Move project to trash",
            SidebarEvent::DeleteProject(project.id.clone()),
            cx,
        ));
    h_flex()
        .id(ElementId::Name(id))
        .role(Role::Button)
        .aria_label(accessible_name)
        .aria_expanded(open)
        .group("project-row")
        .relative()
        .w_full()
        .h(px(30.))
        .mt_1()
        .gap_1p5()
        .pl_2()
        .pr_2()
        .rounded_md()
        .cursor_pointer()
        .hover(|style| style.bg(hover_bg))
        .on_click(cx.listener(move |this, _, _, cx| this.toggle_project(&toggle, cx)))
        .child(
            Icon::new(if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .xsmall()
            .text_color(muted),
        )
        .child(Icon::from(AppIcon::Package).small().text_color(muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(foreground)
                .child(project.name.clone()),
        )
        .when(project.shared.is_some(), |this| {
            this.child(Icon::from(AppIcon::Users).xsmall().text_color(muted))
        })
        // Not syncing: a warning, with why under the pointer (and under the header).
        .when_some(problem, |this, problem| {
            this.child(
                div()
                    .id(ElementId::Name(
                        format!("sync-problem:{project_id_for_tip}").into(),
                    ))
                    .flex_none()
                    .child(
                        Icon::new(IconName::TriangleAlert)
                            .xsmall()
                            .text_color(warning),
                    )
                    .tooltip(move |window, cx| {
                        component::tooltip::Tooltip::new(problem.text.clone()).build(window, cx)
                    }),
            )
        })
        .child(
            div()
                .flex_none()
                .text_xs()
                .text_color(muted)
                .child(count.to_string()),
        )
        .child(buttons)
}

/// Why a shared project isn't syncing, under its header, with what fixes it: Sign in (opens
/// Google's sign-in page in the browser) or Try again.
pub fn sync_problem_row(
    project_id: &str,
    problem: crate::projects::shared::Problem,
    cx: &mut Context<Sidebar>,
) -> impl IntoElement + use<> {
    use crate::projects::shared::Fix;
    let warning = widgets::theme::palette(cx).warning;
    let label = match problem.fix {
        Fix::SignIn => "Sign in",
        Fix::TryAgain => "Try again",
    };
    let fix = problem.fix;
    h_flex()
        .w_full()
        .pl(px(30.))
        .pr_1()
        .py_0p5()
        .gap_1p5()
        .items_center()
        .child(
            Icon::new(IconName::TriangleAlert)
                .xsmall()
                .text_color(warning),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_xs()
                .text_color(warning)
                .child(problem.text),
        )
        .child(
            Button::new(ElementId::Name(format!("sync-fix:{project_id}").into()))
                .quiet(cx)
                .xsmall()
                .label(label)
                .on_click(cx.listener(move |_, _, _, cx| match fix {
                    Fix::SignIn => crate::projects::google::Google::sign_in(cx),
                    Fix::TryAgain => crate::projects::shared::sync_now(cx),
                })),
        )
}

/// A shared project's people, under its header: a face per member (their initial; outlined
/// while they are only invited), and + to invite more.
pub fn members_row(
    project: &projects::Project,
    cx: &mut Context<Sidebar>,
) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let (foreground, muted, border, dark) = (
        theme.foreground,
        theme.muted_foreground,
        theme.border,
        theme.mode.is_dark(),
    );
    let members = project
        .shared
        .as_ref()
        .map_or_default(|shared| shared.members.clone());
    let faces = members.into_iter().enumerate().map(move |(index, member)| {
        let hue = face_hue(&member.email);
        let tip = SharedString::from(match (member.owner, member.joined) {
            (true, _) => format!("{} · owner", member.label()),
            (false, true) => member.label().to_owned(),
            (false, false) => format!("{} · invited", member.label()),
        });
        div()
            .id(ElementId::Name(
                format!("member:{index}:{}", member.email).into(),
            ))
            .role(Role::Image)
            .aria_label(tip.clone())
            // The letter's line is exactly the circle's height (not the row's). Odd, so the
            // middle is a whole pixel, like the middle of the 10 px letters (7 px tall), which
            // then sit exactly in it.
            .flex_none()
            .size(px(21.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(10.))
            .line_height(px(21.))
            .font_weight(FontWeight::SEMIBOLD)
            .map(|this| {
                if member.joined {
                    this.bg(hsla(hue, 0.55, if dark { 0.35 } else { 0.85 }, 1.))
                        .text_color(hsla(hue, 0.6, if dark { 0.88 } else { 0.28 }, 1.))
                } else {
                    this.border_1()
                        .border_dashed()
                        .border_color(border)
                        .text_color(muted)
                }
            })
            .tooltip(move |window, cx| {
                component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
            })
            .child(member.initial())
    });
    let invite = SidebarEvent::InviteToProject(project.id.clone());
    h_flex()
        .id(ElementId::Name(
            format!("project-members:{}", project.id).into(),
        ))
        .w_full()
        .h(px(ROW_HEIGHT))
        .gap_1()
        .pl(px(30.))
        .pr_2()
        .children(faces)
        .child(
            div()
                .id(ElementId::Name(format!("invite:{}", project.id).into()))
                .role(Role::Button)
                .aria_label("Invite people")
                .flex_none()
                .size(px(21.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .border_1()
                .border_dashed()
                .border_color(border)
                .text_color(muted)
                .cursor_pointer()
                .hover(move |style| style.text_color(foreground).border_color(muted))
                .tooltip(|window, cx| {
                    component::tooltip::Tooltip::new("Invite people").build(window, cx)
                })
                .on_click(cx.listener(move |_, _, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    cx.emit(invite.clone());
                }))
                .child(Icon::new(IconName::Plus).xsmall()),
        )
}

/// A steady hue (0–1) for `email`, so that each member keeps their color.
/// Who one is in the shared project one is in, above Settings, drawn like the Google account
/// row: one's initial and name; under the pointer, a button that leaves the project (or, its
/// owner, stops sharing it). `tip` says which project it is.
pub fn project_profile_row(
    project: &str,
    name: &str,
    key: &str,
    leave: &'static str,
    tip: String,
    cx: &mut Context<Sidebar>,
) -> AnyElement {
    let theme = cx.theme();
    let (muted, hover_bg, dark) = (
        theme.muted_foreground,
        theme.secondary_hover,
        theme.mode.is_dark(),
    );
    let initial: String = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(|| "?".to_owned(), |c| c.to_uppercase().collect());
    let hue = face_hue(key);
    let tip = SharedString::from(tip);
    let id = project.to_owned();
    h_flex()
        .id("project-profile")
        .group("project-profile")
        .relative()
        .w_full()
        .h(px(30.))
        .px_8()
        .gap_2()
        .justify_center()
        .rounded_md()
        .hover(move |style| style.bg(hover_bg))
        .tooltip(move |window, cx| component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
        .child(
            div()
                .flex_none()
                .size(px(21.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.))
                .line_height(px(21.))
                .font_weight(FontWeight::SEMIBOLD)
                .bg(hsla(hue, 0.55, if dark { 0.35 } else { 0.85 }, 1.))
                .text_color(hsla(hue, 0.6, if dark { 0.88 } else { 0.28 }, 1.))
                .child(initial),
        )
        .child(
            div()
                .min_w_0()
                .text_sm()
                .text_color(muted)
                .truncate()
                .child(name.to_owned()),
        )
        .child(
            // Only shown while the row is hovered (transparent, so it can still be pressed by
            // screen readers and Voice Control).
            h_flex()
                .absolute()
                .top_0()
                .bottom_0()
                .right_1()
                .items_center()
                .opacity(0.)
                .group_hover("project-profile", |style| style.opacity(1.))
                .child(
                    Button::new("leave-project")
                        .quiet(cx)
                        .xsmall()
                        .icon(Icon::from(AppIcon::LogOut))
                        .accessibility_label(leave)
                        .tooltip(leave)
                        .on_click(cx.listener(move |_, _, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            cx.emit(SidebarEvent::LeaveSharedProject(id.clone()));
                        })),
                ),
        )
        .into_any_element()
}

fn face_hue(email: &str) -> f32 {
    let hash = email.bytes().fold(0u32, |hash, byte| {
        hash.wrapping_mul(31).wrapping_add(u32::from(byte))
    });
    f32::from(u16::try_from(hash % 360).unwrap_or_default()) / 360.
}

/// A project's Files row, under its header: chevron, folder icon, "Files", how many there are;
/// on hover a button that opens the folder in the file manager. Clicking it folds the newest
/// files in or out.
pub fn files_row(
    project: &str,
    total: usize,
    open: bool,
    cx: &mut Context<Sidebar>,
) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let (foreground, muted, hover_bg) = (
        theme.foreground,
        theme.muted_foreground,
        theme.secondary_hover,
    );
    let toggle = project.to_owned();
    let show = SidebarEvent::ShowArtifacts(project.to_owned());
    h_flex()
        .id(ElementId::Name(format!("project-files:{project}").into()))
        .role(Role::Button)
        .aria_label(SharedString::from(format!(
            "Files, {total} file{}",
            if total == 1 { "" } else { "s" }
        )))
        .aria_expanded(open)
        .group("files-row")
        .relative()
        .w_full()
        .h(px(ROW_HEIGHT))
        .gap_1p5()
        .pl(px(30.))
        .pr_2()
        .rounded_md()
        .cursor_pointer()
        .hover(|style| style.bg(hover_bg))
        .on_click(cx.listener(move |this, _, _, cx| this.toggle_files(&toggle, cx)))
        .child(
            Icon::new(if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .xsmall()
            .text_color(muted),
        )
        .child(Icon::new(IconName::Folder).xsmall().text_color(muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .text_color(foreground)
                .child("Files"),
        )
        .child(
            div()
                .flex_none()
                .text_xs()
                .text_color(muted)
                .child(total.to_string()),
        )
        .child(
            h_flex()
                .absolute()
                .top_0()
                .bottom_0()
                .right_1()
                .items_center()
                .pl_2()
                .bg(hover_bg)
                .opacity(0.)
                .group_hover("files-row", |style| style.opacity(1.))
                .child(
                    Button::new(ElementId::Name(format!("open-files:{project}").into()))
                        .quiet(cx)
                        .xsmall()
                        .icon(IconName::FolderOpen)
                        .accessibility_label(OPEN_FOLDER)
                        .tooltip(OPEN_FOLDER)
                        .on_click(cx.listener(move |_, _, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            cx.emit(show.clone());
                        })),
                ),
        )
}

/// What the button that opens a project's files folder says.
const OPEN_FOLDER: &str = if cfg!(target_os = "macos") {
    "Open in Finder"
} else {
    "Open folder"
};

/// A teammate's conversation in a shared project: its title, their initial and its age;
/// clicking shows it read only.
pub fn their_session_row(
    project: &str,
    session: &pi_sessions::SessionSummary,
    author: String,
    active: bool,
    now: SystemTime,
    cx: &mut Context<Sidebar>,
) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let (foreground, muted, hover_bg, active_bg) = (
        theme.foreground,
        theme.muted_foreground,
        theme.secondary_hover,
        theme.secondary_active,
    );
    let title = session.title().to_owned();
    let open = SidebarEvent::OpenTheirs(project.to_owned(), session.path.clone(), author.clone());
    let initial: String = author
        .chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(|| "?".to_owned(), |c| c.to_uppercase().collect());
    let id = session.path.to_string_lossy().into_owned();
    h_flex()
        .id(ElementId::Name(format!("theirs:{id}").into()))
        .role(Role::Button)
        .aria_label(SharedString::from(format!(
            "{title}, {author}'s, read only"
        )))
        .w_full()
        .h(px(ROW_HEIGHT))
        .gap_2()
        .pl(px(30.))
        .pr_2()
        .rounded_md()
        .cursor_pointer()
        .when(active, |this| this.bg(active_bg))
        .hover(|style| style.bg(hover_bg))
        .tooltip(move |window, cx| {
            component::tooltip::Tooltip::new(format!("{author}'s conversation · read only"))
                .build(window, cx)
        })
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(open.clone())))
        .child(
            div()
                .flex_none()
                .size(px(16.))
                .rounded_full()
                .bg(muted.opacity(0.25))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(9.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(foreground)
                .child(initial),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .text_color(foreground)
                .child(title),
        )
        .child(
            div()
                .flex_none()
                .text_xs()
                .text_color(muted)
                .child(relative_time(session.modified, now)),
        )
}

/// Where one of a project's files is, in a shared project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileStatus {
    /// A project that isn't shared: no light.
    Local,
    /// On its way to Drive: a spinner.
    Sharing,
    /// In Drive as it is here: a green light.
    Shared,
    /// Not in Drive as it is here, and syncing fails (why): a red light.
    Failed(String),
}

/// One of a project's newest files: an icon for its kind, its path in the folder, where it is
/// (shared projects), its age. Clicking it shows it in Pistachio's viewer; on hover buttons show
/// it in the file manager and (`removable`) take it out of the project.
pub fn artifact_row(
    project: &str,
    artifact: &projects::Artifact,
    status: FileStatus,
    removable: bool,
    now: SystemTime,
    cx: &mut Context<Sidebar>,
) -> impl IntoElement + use<> {
    let colors = widgets::theme::palette(cx);
    let (success, danger) = (colors.success, colors.error);
    let theme = cx.theme();
    let (foreground, muted, hover_bg) = (
        theme.foreground,
        theme.muted_foreground,
        theme.secondary_hover,
    );
    let icon = if crate::chat::conversation::files::picture_mime(&artifact.path).is_some() {
        Icon::from(AppIcon::Image)
    } else {
        Icon::new(IconName::FileText)
    };
    let id = artifact.path.to_string_lossy().into_owned();
    let open = SidebarEvent::OpenArtifact(project.to_owned(), artifact.path.clone());
    let remove = SidebarEvent::RemoveProjectFile(project.to_owned(), artifact.name.clone());
    let missing = artifact.state.missing;
    let status_tip: Option<SharedString> = match &status {
        FileStatus::Local => None,
        FileStatus::Sharing => Some("Sharing…".into()),
        FileStatus::Shared => Some("Shared".into()),
        FileStatus::Failed(why) => Some(format!("Not shared yet: {why}").into()),
    };
    let label = match (&status_tip, missing) {
        (Some(tip), true) => format!("{}, {tip}, deleted on this computer", artifact.name),
        (Some(tip), false) => format!("{}, {tip}", artifact.name),
        (None, true) => format!("{}, deleted on this computer", artifact.name),
        (None, false) => artifact.name.clone(),
    };
    let reveal = artifact.path.clone();
    let reveal_label: &'static str = if cfg!(target_os = "macos") {
        "Show in Finder"
    } else {
        "Show in folder"
    };
    h_flex()
        .id(ElementId::Name(format!("artifact:{id}").into()))
        .role(Role::Button)
        .aria_label(SharedString::from(label))
        .group("artifact-row")
        .relative()
        .w_full()
        .h(px(ROW_HEIGHT))
        .gap_2()
        .pl(px(52.))
        .pr_2()
        .rounded_md()
        .cursor_pointer()
        .hover(|style| style.bg(hover_bg))
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(open.clone())))
        .child(icon.xsmall().flex_none().text_color(muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                // Deleted on this computer: the project keeps it, quieter.
                .text_color(if missing { muted } else { foreground })
                .child(artifact.name.clone()),
        )
        .children(status_tip.map(|tip| {
            let mark = match &status {
                FileStatus::Sharing => widgets::spinner::turning_loader(muted)
                    .xsmall()
                    .into_any_element(),
                FileStatus::Failed(_) => widgets::light(danger).into_any_element(),
                _ => widgets::light(success).into_any_element(),
            };
            div()
                .id(ElementId::Name(format!("file-status:{id}").into()))
                .flex_none()
                .size(px(14.))
                .flex()
                .items_center()
                .justify_center()
                .child(mark)
                .tooltip(move |window, cx| {
                    component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                })
        }))
        .child(
            div()
                .flex_none()
                .text_xs()
                .text_color(muted)
                .child(if missing {
                    SharedString::from("deleted here")
                } else {
                    relative_time(artifact.modified, now).into()
                }),
        )
        .child(
            h_flex()
                .absolute()
                .top_0()
                .bottom_0()
                .right_1()
                .items_center()
                .pl_2()
                .bg(hover_bg)
                .opacity(0.)
                .group_hover("artifact-row", |style| style.opacity(1.))
                .child(
                    Button::new(ElementId::Name(format!("reveal:{id}").into()))
                        .quiet(cx)
                        .xsmall()
                        .icon(IconName::FolderOpen)
                        .accessibility_label(reveal_label)
                        .tooltip(reveal_label)
                        .on_click(cx.listener(move |_, _, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            cx.reveal_path(&reveal);
                        })),
                )
                .when(removable, |this| {
                    this.child(
                        Button::new(ElementId::Name(format!("remove-file:{id}").into()))
                            .quiet(cx)
                            .xsmall()
                            .icon(IconName::Delete)
                            .accessibility_label("Remove from the project")
                            .tooltip("Remove from the project")
                            .on_click(cx.listener(move |_, _, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                                cx.emit(remove.clone());
                            })),
                    )
                }),
        )
}

/// Under a project's newest files, when there are more: opens the folder.
pub fn all_files_row(
    project: &str,
    total: usize,
    cx: &mut Context<Sidebar>,
) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let (muted, hover_bg) = (theme.muted_foreground, theme.secondary_hover);
    let show = SidebarEvent::ShowArtifacts(project.to_owned());
    let label = SharedString::from(format!("All {total} files"));
    h_flex()
        .id(ElementId::Name(format!("all-files:{project}").into()))
        .role(Role::Button)
        .aria_label(label.clone())
        .w_full()
        .h(px(ROW_HEIGHT - 4.))
        .gap_2()
        .pl(px(52.))
        .pr_2()
        .rounded_md()
        .cursor_pointer()
        .text_xs()
        .text_color(muted)
        .hover(|style| style.bg(hover_bg))
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(show.clone())))
        .child(label)
        .child(Icon::new(IconName::ExternalLink).xsmall())
}

/// Where the text of a row at `depth` starts (`base` at depth 0).
#[allow(clippy::cast_precision_loss)] // a handful of levels
fn text_start(depth: usize, base: f32) -> f32 {
    base + SIDE_STEP * depth as f32
}

/// Where the row (and its highlight) of a side chat at `depth` starts; 0 for a conversation.
fn row_start(depth: usize, base: f32) -> f32 {
    if depth == 0 {
        0.
    } else {
        text_start(depth, base) - SIDE_PAD
    }
}

/// The lines of a side chat's row: one from its conversation's text down and, with a rounded
/// corner, into its left side; and those of side chats further up that go on past it (or of
/// later side chats of the same conversation). `base` is where a conversation's text starts.
fn side_chat_lines(row: &Nested<'_>, base: f32, color: Hsla) -> Vec<Div> {
    if row.depth == 0 {
        return Vec::new();
    }
    // Rows are 2 px apart: the lines reach across the gaps.
    let gap = px(2.);
    let x = |level: usize| px(text_start(level - 1, base) + LINE_X);
    let straight = |level: usize| {
        div()
            .absolute()
            .left(x(level))
            .top(-gap)
            .bottom(-gap)
            .w(px(1.))
            .bg(color)
    };
    let mut lines: Vec<Div> = row
        .through
        .iter()
        .enumerate()
        .filter(|(_, through)| **through)
        .map(|(i, _)| straight(i + 1))
        .collect();
    if !row.last {
        lines.push(straight(row.depth));
    }
    let corner = px(ROW_X - 2.);
    lines.push(
        div()
            .absolute()
            .left(x(row.depth))
            .top(-gap)
            .h(px(ROW_HEIGHT / 2.) + gap)
            .w(corner)
            .border_l_1()
            .border_b_1()
            .border_color(color)
            .rounded_bl(corner),
    );
    lines
}

/// A full-width action at the top of the sidebar ("Skills", "New chat"): icon and label
/// aligned with the session rows below.
/// The Google account at the bottom of the sidebar, centered: its face and name (its address
/// as the tooltip), and Log out while hovered, which hides its shared projects until it signs
/// in again. Signed out (`None`), a Sign in with Google button.
pub fn account_row(
    account: Option<&google::Account>,
    signing_in: bool,
    cx: &mut Context<Sidebar>,
) -> AnyElement {
    let theme = cx.theme();
    let (muted, hover_bg, dark) = (
        theme.muted_foreground,
        theme.secondary_hover,
        theme.mode.is_dark(),
    );
    let Some(account) = account else {
        // Signed out: a button to sign in (or to stop waiting for the browser).
        let (label, tip) = if signing_in {
            ("Signing in\u{2026}", "Cancel sign-in")
        } else {
            (
                "Sign in with Google",
                "Share projects with others through your Google Drive",
            )
        };
        return Button::new("account-sign-in")
            .quiet_outline(AppIcon::GoogleG, cx)
            .icon(Icon::from(AppIcon::GoogleG).text_color(muted))
            .w_full()
            .h(px(30.))
            .mb_1()
            .label(label)
            .tooltip(tip)
            .on_click(move |_, _, cx| {
                if signing_in {
                    crate::projects::google::Google::cancel_sign_in(cx);
                } else {
                    crate::projects::google::Google::sign_in(cx);
                }
            })
            .into_any_element();
    };
    let name = account.label().to_owned();
    let initial: String = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(|| "?".to_owned(), |c| c.to_uppercase().collect());
    // Colored like the account's face under a shared project.
    let hue = face_hue(&account.email.to_lowercase());
    let email = SharedString::from(account.email.clone());
    h_flex()
        .id("account")
        .group("account")
        .relative()
        .w_full()
        .h(px(30.))
        .px_8()
        .gap_2()
        .justify_center()
        .rounded_md()
        .hover(move |style| style.bg(hover_bg))
        .tooltip(move |window, cx| {
            component::tooltip::Tooltip::new(email.clone()).build(window, cx)
        })
        .child(
            div()
                .flex_none()
                .size(px(21.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.))
                .line_height(px(21.))
                .font_weight(FontWeight::SEMIBOLD)
                .bg(hsla(hue, 0.55, if dark { 0.35 } else { 0.85 }, 1.))
                .text_color(hsla(hue, 0.6, if dark { 0.88 } else { 0.28 }, 1.))
                .child(initial),
        )
        .child(
            div()
                .min_w_0()
                .text_sm()
                .text_color(muted)
                .truncate()
                .child(name),
        )
        .child(
            // Only shown while the row is hovered (transparent, so it can still be pressed by
            // screen readers and Voice Control).
            h_flex()
                .absolute()
                .top_0()
                .bottom_0()
                .right_1()
                .items_center()
                .opacity(0.)
                .group_hover("account", |style| style.opacity(1.))
                .child(
                    Button::new("log-out")
                        .quiet(cx)
                        .xsmall()
                        .icon(Icon::from(AppIcon::LogOut))
                        .accessibility_label("Log out")
                        .tooltip("Log out")
                        .on_click(|_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            crate::projects::google::Google::sign_out(cx);
                        }),
                ),
        )
        .into_any_element()
}

/// A row with an icon and a label that sends `event` (New chat, Skills, Settings). The top
/// rows center it with `.justify_center()`.
pub fn action_row(
    id: &'static str,
    icon: Icon,
    label: &'static str,
    selected: bool,
    event: SidebarEvent,
    cx: &mut Context<Sidebar>,
) -> Stateful<Div> {
    let theme = cx.theme();
    let (hover_bg, active_bg) = (theme.secondary_hover, theme.accent);
    h_flex()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .aria_selected(selected)
        .w_full()
        .h(px(30.))
        .gap_2()
        .pl_2()
        .pr_2()
        .rounded_md()
        .cursor_pointer()
        .text_sm()
        .text_color(theme.foreground)
        .when(selected, |this| this.bg(active_bg))
        .hover(|style| style.bg(hover_bg))
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(event.clone())))
        .child(icon.small().text_color(theme.muted_foreground))
        .child(label)
}

/// A Code folder header: chevron, folder name, session count, and "+" (new session here) on
/// hover. Clicking it collapses or expands the folder. `host` is the SSH host it is on
/// (indented under the host's header).
pub fn folder_row(
    folder: &Path,
    host: Option<&HostId>,
    label: FolderLabel,
    count: usize,
    open: bool,
    cx: &mut Context<Sidebar>,
) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let (foreground, muted, hover_bg) = (
        theme.foreground,
        theme.muted_foreground,
        theme.secondary_hover,
    );
    let home = cx.global::<AppConfig>().home.clone();
    let full_path: SharedString = match host {
        Some(_) => folder.display().to_string().into(),
        None => widgets::short_path(folder, home.as_deref()).into(),
    };
    let toggle = match host {
        Some(host) => crate::app::ui_state::remote_key(&host.0, Some(folder)),
        None => folder.to_path_buf(),
    };
    let new_in = SidebarEvent::NewInFolder(host.cloned(), folder.to_path_buf());
    let delete = SidebarEvent::DeleteFolder(host.cloned(), folder.to_path_buf());
    let indented = host.is_some();
    let id = SharedString::from(format!("folder:{}", toggle.display()));
    let accessible_name = SharedString::from(format!(
        "Folder {}, {count} session{}",
        label.name,
        if count == 1 { "" } else { "s" }
    ));
    h_flex()
        .id(ElementId::Name(id.clone()))
        .role(Role::Button)
        .aria_label(accessible_name)
        .aria_expanded(open)
        .group("folder-row")
        .relative()
        .w_full()
        .h(px(30.))
        .mt_1()
        .gap_1p5()
        .pr_2()
        .map(|this| {
            if indented {
                this.pl(px(22.))
            } else {
                this.pl_2()
            }
        })
        .rounded_md()
        .cursor_pointer()
        .hover(|style| style.bg(hover_bg))
        .tooltip(move |window, cx| {
            component::tooltip::Tooltip::new(full_path.clone()).build(window, cx)
        })
        .on_click(cx.listener(move |this, _, _, cx| this.toggle_folder(&toggle, cx)))
        .child(
            Icon::new(if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .xsmall()
            .text_color(muted),
        )
        .child(Icon::new(IconName::Folder).small().text_color(muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(foreground)
                .child(label.name),
        )
        .when_some(label.hint, |this, hint| {
            this.child(
                div()
                    .flex_none()
                    .max_w(px(120.))
                    .truncate()
                    .text_xs()
                    .text_color(muted)
                    .child(hint),
            )
        })
        .child(
            div()
                .flex_none()
                .text_xs()
                .text_color(muted)
                .child(count.to_string()),
        )
        .child(
            h_flex()
                .absolute()
                .top_0()
                .bottom_0()
                .right_1()
                .items_center()
                .pl_2()
                .bg(hover_bg)
                .opacity(0.)
                .group_hover("folder-row", |style| style.opacity(1.))
                .child(
                    Button::new(ElementId::Name(format!("new-in:{id}").into()))
                        .quiet(cx)
                        .xsmall()
                        .icon(IconName::Plus)
                        .accessibility_label("New session in this folder")
                        .tooltip("New session in this folder")
                        .on_click(cx.listener(move |_, _, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            cx.emit(new_in.clone());
                        })),
                )
                .child(
                    Button::new(ElementId::Name(format!("delete-folder:{id}").into()))
                        .quiet(cx)
                        .xsmall()
                        .icon(IconName::Delete)
                        .accessibility_label("Move this folder's sessions to the trash")
                        .tooltip("Move this folder's sessions to the trash")
                        .on_click(cx.listener(move |_, _, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            cx.emit(delete.clone());
                        })),
                ),
        )
}

/// An SSH host's header in Code mode: chevron, status dot, name, session count; on hover
/// "+" (new session on the host) and refresh, or "Connect" when it is not connected.
pub fn host_row(
    host: &HostId,
    label: String,
    status: &crate::hosts::HostStatus,
    count: usize,
    open: bool,
    cx: &mut Context<Sidebar>,
) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let (foreground, muted, hover_bg) = (
        theme.foreground,
        theme.muted_foreground,
        theme.secondary_hover,
    );
    let key = host.0.clone();
    let tooltip: SharedString =
        format!("{label}: {}", crate::hosts::ui::status_text(status)).into();
    let (toggle, new_on, refresh) = (host.clone(), host.clone(), host.clone());
    let connected = status.is_connected();
    h_flex()
        .id(ElementId::Name(format!("host:{key}").into()))
        .role(Role::Button)
        .aria_label(tooltip.clone())
        .aria_expanded(open)
        .group("host-row")
        .relative()
        .w_full()
        .h(px(30.))
        .mt_2()
        .gap_1p5()
        .px_2()
        .rounded_md()
        .cursor_pointer()
        .hover(|style| style.bg(hover_bg))
        .tooltip(move |window, cx| {
            component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
        })
        .on_click(cx.listener(move |this, _, _, cx| this.toggle_host(&toggle, cx)))
        .child(
            Icon::new(if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .xsmall()
            .text_color(muted),
        )
        .child(Icon::new(IconName::Globe).small().text_color(muted))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(foreground)
                .child(label),
        )
        .child(crate::hosts::ui::status_dot(Some(status), cx))
        .child(div().flex_1())
        .child(
            div()
                .flex_none()
                .text_xs()
                .text_color(muted)
                .child(count.to_string()),
        )
        .child(
            h_flex()
                .absolute()
                .top_0()
                .bottom_0()
                .right_1()
                .items_center()
                .pl_2()
                .bg(hover_bg)
                .opacity(0.)
                .group_hover("host-row", |style| style.opacity(1.))
                .when(connected, |this| {
                    this.child(
                        Button::new(ElementId::Name(format!("refresh-host:{key}").into()))
                            .quiet(cx)
                            .xsmall()
                            .icon(IconName::RefreshCw)
                            .accessibility_label("Refresh sessions")
                            .tooltip("Refresh sessions")
                            .on_click(cx.listener(move |_, _, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                                let host = refresh.clone();
                                crate::hosts::hosts(cx)
                                    .update(cx, |hosts, cx| hosts.refresh_sessions(&host, cx));
                            })),
                    )
                })
                .child(
                    Button::new(ElementId::Name(format!("new-on:{key}").into()))
                        .quiet(cx)
                        .xsmall()
                        .icon(if connected {
                            IconName::Plus
                        } else {
                            IconName::Globe
                        })
                        .accessibility_label(if connected {
                            "New session on this host"
                        } else {
                            "Connect"
                        })
                        .tooltip(if connected {
                            "New session on this host"
                        } else {
                            "Connect"
                        })
                        .on_click(cx.listener(move |_, _, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            cx.emit(SidebarEvent::ConnectHost(new_on.clone()));
                        })),
                ),
        )
}

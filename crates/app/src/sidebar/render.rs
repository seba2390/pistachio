//! The sidebar's parts above its list: the Chat | Code | Projects switch and the profile row.

use super::*;
use i18n::tr;

impl Sidebar {
    /// The row above Settings for the shared project one is in: who one is in it, with a button
    /// that leaves it (on a device of one's own), or the Google account it syncs as (in Drive).
    pub(super) fn render_profile(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let project = self.shared_project_shown(cx)?;
        let shared = project.shared.as_ref()?;
        if shared.hosted.is_none() {
            let google = cx
                .try_global::<crate::projects::google::Google>()
                .filter(|google| google.available())?;
            let (account, signing_in) = (google.account().cloned(), google.signing_in());
            return Some(rows::account_row(account.as_ref(), signing_in, cx));
        }
        let mine = shared.is_mine();
        let me = shared
            .members
            .iter()
            .find(|member| member.email == shared.account)
            .map(|member| member.label().to_owned())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| crate::projects::hosted::my_name(cx));
        let device = shared
            .hosted
            .as_ref()
            .map(|hosted| hosted.device.clone())
            .filter(|device| !device.is_empty());
        let tip = match (mine, device) {
            (true, Some(device)) => tr!("You share “{}” from {device}", project.name),
            (true, None) => tr!("You share “{}”", project.name),
            (false, _) => tr!("You're in “{}”", project.name),
        };
        let leave = if mine {
            tr!("Stop sharing")
        } else {
            tr!("Leave project")
        };
        let (id, key) = (project.id.clone(), shared.account.clone());
        Some(rows::project_profile_row(&id, &me, &key, leave, tip, cx))
    }

    /// Only the selected tab shows its name; the others are symbols, named by their tooltips.
    pub(super) fn render_mode_switch(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted_bg, active_bg) = (theme.muted, theme.secondary_hover);
        let (foreground, muted) = (theme.foreground, theme.muted_foreground);
        // `None` is the Projects tab.
        let tab = |target: Option<Mode>,
                   label: &'static str,
                   icon: AppIcon,
                   shortcut: &'static str,
                   cx: &mut Context<Self>| {
            let selected = match target {
                None => self.projects_tab,
                Some(mode) => !self.projects_tab && self.mode == mode,
            };
            div()
                .id(label)
                .role(Role::Tab)
                .aria_label(label)
                .aria_selected(selected)
                .aria_keyshortcuts(shortcut)
                .h(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .gap_1p5()
                .rounded_md()
                .row_text()
                .cursor_pointer()
                .map(|this| {
                    if selected {
                        this.flex_1()
                            .bg(active_bg)
                            .shadow_xs()
                            .text_color(foreground)
                            .font_weight(FontWeight::MEDIUM)
                    } else {
                        this.flex_none()
                            .w(px(52.))
                            .text_color(muted)
                            .hover(|style| style.text_color(foreground))
                    }
                })
                .tooltip(move |window, cx| {
                    component::tooltip::Tooltip::new(format!("{label} ({shortcut})"))
                        .build(window, cx)
                })
                .on_click(cx.listener(move |this, _, window, cx| match target {
                    Some(mode) => this.switch_mode(mode, window, cx),
                    None => {
                        this.set_projects_tab(true, window, cx);
                        cx.emit(SidebarEvent::NewProject);
                    }
                }))
                .child(Icon::from(icon).size(px(15.)))
                .when(selected, |this| this.child(label))
                .relative()
                .children(widgets::marks::probe(format!(
                    "mode:{}",
                    label.to_lowercase()
                )))
        };
        h_flex()
            .id("mode-switch")
            .role(Role::TabList)
            .aria_label(tr!("Mode"))
            .mx_2()
            .mb_2()
            .p_0p5()
            .gap_0p5()
            .rounded_lg()
            .bg(muted_bg)
            .child(tab(
                Some(Mode::Chat),
                tr!("Chat"),
                AppIcon::MessageSquare,
                crate::app::actions::CHAT_MODE_KEYS,
                cx,
            ))
            .child(tab(
                Some(Mode::Code),
                tr!("Code"),
                AppIcon::CodeXml,
                crate::app::actions::CODE_MODE_KEYS,
                cx,
            ))
            .child(tab(
                None,
                tr!("Projects"),
                AppIcon::Package,
                crate::app::actions::PROJECTS_KEYS,
                cx,
            ))
    }
}

pub(super) fn search_placeholder(mode: Mode, projects_tab: bool) -> &'static str {
    match (projects_tab, mode) {
        (true, _) => tr!("Search projects"),
        (false, Mode::Chat) => tr!("Search chats"),
        (false, Mode::Code) => tr!("Search sessions…"),
    }
}

impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _timer = crate::app::perf::render("sidebar");
        let colors = palette(cx);
        let list = if self.projects_tab {
            self.render_projects_tab(cx)
        } else {
            self.render_list(cx)
        };
        let new_button = if self.projects_tab {
            rows::new_button(
                "new-project",
                tr!("New project").into(),
                SidebarEvent::NewProject,
                cx,
            )
            .into_any_element()
        } else {
            let label = widgets::keys(match self.mode {
                Mode::Chat => tr!("New chat (⌘N)"),
                Mode::Code => tr!("New session (⌘N)"),
            });
            widgets::marks::mark(
                "new-chat",
                rows::new_button("new-chat", label, SidebarEvent::NewChat, cx),
            )
        };
        let skills = !self.projects_tab && self.mode == Mode::Code;
        let profile = self.render_profile(cx);

        let content = v_flex()
            .size_full()
            .bg(colors.sidebar)
            .font_weight(text::weight(cx))
            .child(
                self.drag.apply(
                    h_flex()
                        .id("sidebar-top-bar")
                        .h(TOP_BAR_HEIGHT)
                        .flex_none()
                        .pl(TRAFFIC_LIGHT_INSET)
                        .pr_2()
                        .justify_end()
                        .gap_1()
                        .child(
                            Button::new("collapse-sidebar")
                                .quiet(cx)
                                .compact()
                                .child(widgets::top_bar_icon(IconName::PanelLeftClose))
                                .accessibility_label(widgets::keys(tr!("Hide sidebar (⌘B)")))
                                .tooltip(widgets::keys(tr!("Hide sidebar (⌘B)")))
                                .on_click(
                                    cx.listener(|_, _, _, cx| cx.emit(SidebarEvent::Collapse)),
                                ),
                        ),
                ),
            )
            .child(self.render_mode_switch(cx))
            // The search, with the tab's "new" button beside it.
            .child(
                h_flex()
                    .px_2()
                    .pb_2()
                    .gap_1p5()
                    // The same field as the Settings page's search: default size, search icon.
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.filter)
                                .row_text()
                                .prefix(Icon::new(IconName::Search))
                                .cleanable(true),
                        ),
                    )
                    .child(new_button),
            )
            .child(
                div()
                    .id("session-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(list),
            )
            .child(
                div()
                    .px_2()
                    .py_2()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .children(profile)
                    .when(skills, |this| {
                        this.child(
                            rows::action_row(
                                "show-skills",
                                Icon::from(AppIcon::Sparkles),
                                tr!("Skills"),
                                self.skills_active,
                                SidebarEvent::ShowSkills,
                                cx,
                            )
                            .justify_center(),
                        )
                    })
                    .child(widgets::marks::mark(
                        "show-settings",
                        rows::action_row(
                            "show-settings",
                            Icon::new(IconName::Settings),
                            tr!("Settings"),
                            self.settings_active,
                            SidebarEvent::ShowSettings,
                            cx,
                        )
                        // Centered, under the account.
                        .justify_center(),
                    )),
            );
        text::plain_strokes(content)
    }
}

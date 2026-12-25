//! How the main window is laid out: sidebar, chat (with the terminal below and its drag edge),
//! side chat and right panel, and the dialogs above them.

use super::*;

/// What is dragged while resizing the terminal (no visible drag image).
#[derive(Clone)]
pub(super) struct TerminalEdge;

impl Render for TerminalEdge {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// The terminal's top edge: a line that highlights on hover and drags to resize.
fn render_terminal_edge(cx: &mut Context<MainWindow>) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let (line, hover) = (theme.border, widgets::theme::palette(cx).accent);
    div()
        .id("terminal-edge")
        .flex_none()
        .w_full()
        .h(px(7.))
        .flex()
        .items_center()
        .cursor(CursorStyle::ResizeUpDown)
        .group("terminal-edge")
        .on_drag(TerminalEdge, |edge, _, _, cx| {
            cx.stop_propagation();
            cx.new(|_| edge.clone())
        })
        .child(
            div()
                .w_full()
                .h(px(1.))
                .bg(line)
                .group_hover("terminal-edge", move |style| style.h(px(3.)).bg(hover)),
        )
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _timer = crate::app::perf::render("window");
        // The window's own buttons (Windows, Linux without server decorations) sit over the
        // right end of the rightmost column's top bar, which keeps room for them.
        let controls = widgets::window_controls::inset(window);
        let side_open = self.side_chat().is_some();
        let (chat_inset, side_inset) = match (self.right_open, side_open) {
            (true, _) => (px(0.), px(0.)),
            (false, true) => (px(0.), controls),
            (false, false) => (controls, px(0.)),
        };
        let (background, foreground, font_family) = (
            cx.theme().background,
            cx.theme().foreground,
            cx.theme().font_family.clone(),
        );
        // What the share buttons in this window's answers add files to.
        let share_target = {
            let session = self.chat.read(cx).session().read(cx);
            session
                .project()
                .filter(|_| session.host().is_none() && !self.welcome)
                .map(str::to_owned)
        };
        crate::projects::files::set_share_target(
            window.window_handle().window_id(),
            share_target.as_deref(),
            cx,
        );
        let settings = self.settings.as_ref().map(|(settings, _)| settings.clone());
        let skills = self
            .skills
            .as_ref()
            .filter(|_| self.skills_open && settings.is_none())
            .map(|(skills, _)| skills.clone());
        let new_project = self
            .new_project
            .as_ref()
            .filter(|_| settings.is_none() && skills.is_none())
            .map(|(page, _)| page.clone());
        let page_open = self.page_open();
        let chat_column = v_flex()
            .size_full()
            .min_w_0()
            // Whatever does not fit a narrow column is clipped here, never drawn over the
            // right panel.
            .overflow_hidden()
            .child(self.render_chat_header(chat_inset, cx))
            .when_some(settings, |this, settings| {
                let pi_field = settings.read(cx).pi_field();
                this.child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full()
                                .child(pi_field.cached(full())),
                        )
                        .child(settings.cached(full())),
                )
            })
            .when_some(skills, |this, skills| {
                this.child(div().flex_1().min_h_0().child(skills.cached(full())))
            })
            .when_some(new_project, |this, page| {
                this.child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full()
                                .child(self.pi_field.clone().cached(full())),
                        )
                        .child(page),
                )
            })
            .when(self.welcome && !page_open, |this| {
                this.child(self.render_welcome(cx))
            })
            .when(!page_open && !self.welcome, |this| {
                let terminal = self.terminal.clone().filter(|_| self.terminal_open);
                this.child(
                    v_flex()
                        .id("chat-and-terminal")
                        .flex_1()
                        .min_h_0()
                        .on_drag_move(cx.listener(Self::drag_terminal_edge))
                        .on_drop(cx.listener(|this, _: &TerminalEdge, _, cx| {
                            this.save_terminal_height(cx);
                        }))
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .min_h_0()
                                .child(self.chat.clone().cached(full()))
                                .children(self.render_side_tab(cx)),
                        )
                        .when_some(terminal, |this, terminal| {
                            this.child(
                                v_flex()
                                    .flex_none()
                                    .h(self.terminal_height)
                                    // A height remembered on a bigger screen must not
                                    // squeeze out the chat and its message box.
                                    .max_h(relative(0.75))
                                    .child(render_terminal_edge(cx))
                                    .child(div().flex_1().min_h_0().child(terminal.cached(full()))),
                            )
                        }),
                )
            });

        let side_column = self.render_side_column(side_inset, cx);
        div()
            .key_context(WINDOW_CONTEXT)
            .on_key_down(cx.listener(Self::update_prompt_key))
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::new_chat))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(Self::toggle_right_panel))
            .on_action(cx.listener(Self::open_side_chat))
            .on_action(cx.listener(Self::toggle_terminal))
            .on_action(cx.listener(Self::show_diff))
            .on_action(cx.listener(Self::show_files))
            .on_action(cx.listener(Self::open_file_link))
            .on_action(cx.listener(Self::share_file))
            .on_action(cx.listener(Self::share_all_files))
            .on_action(cx.listener(Self::copy_to_continue))
            .on_action(cx.listener(Self::focus_composer))
            .on_action(cx.listener(Self::interrupt_agent))
            .on_action(cx.listener(Self::find_in_chat))
            .on_action(cx.listener(Self::show_chat_mode))
            .on_action(cx.listener(Self::show_code_mode))
            .on_action(cx.listener(Self::show_projects))
            .on_action(cx.listener(Self::resume_session))
            .on_action(cx.listener(Self::reload_session))
            .on_action(cx.listener(Self::open_login))
            .on_action(cx.listener(Self::open_settings))
            .on_action(cx.listener(Self::open_security_settings))
            .on_action(cx.listener(Self::open_mcp_settings))
            .on_action(cx.listener(Self::open_model_limits))
            .on_action(cx.listener(|this, _: &CheckForUpdates, window, cx| {
                this.check_for_updates(true, window, cx);
            }))
            .on_action(|_: &crate::app::actions::CloseWindow, window, cx| {
                if cfg!(target_os = "macos") {
                    cx.hide();
                } else {
                    window.remove_window();
                }
            })
            .on_action(|_: &crate::app::actions::Minimize, window, _| window.minimize_window())
            .on_action(|_: &crate::app::actions::Zoom, window, _| window.zoom_window())
            .size_full()
            .bg(background)
            .text_color(foreground)
            .font_family(font_family)
            .child(
                h_resizable("main-columns")
                    .child(
                        resizable_panel()
                            .visible(self.sidebar_open)
                            .size(px(272.))
                            .size_range(px(200.)..px(440.))
                            .child(self.sidebar.clone().cached(full())),
                    )
                    .child(
                        resizable_panel()
                            // Dragging the right panel wide stops here, so the chat keeps room
                            // for its header buttons and the message box's controls.
                            .size_range(MIN_CHAT_WIDTH..Pixels::MAX)
                            .child(chat_column),
                    )
                    .child(
                        resizable_panel()
                            .visible(side_column.is_some())
                            .size(px(520.))
                            .size_range(MIN_CHAT_WIDTH..Pixels::MAX)
                            .children(side_column),
                    )
                    .child(
                        resizable_panel()
                            .visible(self.right_open)
                            .size(px(460.))
                            .size_range(px(300.)..px(1200.))
                            .child(self.right_panel.clone().cached(full())),
                    ),
            )
            .children(widgets::window_controls::render(window, cx))
            .children(self.render_update_scrim(cx))
            .children(self.render_update_card(cx))
            // Above menus and popovers (deferred at low priorities).
            .when_some(self.demo.as_ref(), |this, (cursor, _)| {
                this.child(deferred(cursor.clone()).with_priority(1000))
            })
    }
}

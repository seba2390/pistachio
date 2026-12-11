//! A notice box: what happened, why, and what to do, in a tinted box that wraps its text.
//! Errors are red, things to fix amber, explanations neutral. It can show a path through
//! settings as chips (`System Settings › Privacy & Security › Local Network`) and buttons.

use gpui_kit::component::{ActiveTheme as _, Icon, IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::palette;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Error,
    Warning,
    Info,
}

#[derive(IntoElement)]
pub struct Notice {
    kind: NoticeKind,
    icon: Option<Icon>,
    title: SharedString,
    body: Option<SharedString>,
    path: Vec<SharedString>,
    actions: Vec<AnyElement>,
}

impl Notice {
    fn new(kind: NoticeKind, title: impl Into<SharedString>) -> Self {
        Self {
            kind,
            icon: None,
            title: title.into(),
            body: None,
            path: Vec::new(),
            actions: Vec::new(),
        }
    }

    pub fn error(title: impl Into<SharedString>) -> Self {
        Self::new(NoticeKind::Error, title)
    }

    pub fn warning(title: impl Into<SharedString>) -> Self {
        Self::new(NoticeKind::Warning, title)
    }

    pub fn info(title: impl Into<SharedString>) -> Self {
        Self::new(NoticeKind::Info, title)
    }

    /// In place of the kind's own icon.
    #[must_use]
    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    #[must_use]
    pub fn body(mut self, body: impl Into<SharedString>) -> Self {
        self.body = Some(body.into());
        self
    }

    /// Where to go, step by step (shown as chips with `›` between them).
    #[must_use]
    pub fn path(mut self, steps: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        self.path = steps.into_iter().map(Into::into).collect();
        self
    }

    #[must_use]
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl RenderOnce for Notice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = palette(cx);
        let theme = cx.theme();
        let (tone, icon) = match self.kind {
            NoticeKind::Error => (Some(colors.error), IconName::CircleX),
            NoticeKind::Warning => (Some(colors.warning), IconName::TriangleAlert),
            NoticeKind::Info => (None, IconName::Info),
        };
        let (background, border, icon_color) = match tone {
            Some(tone) => (tone.opacity(0.10), tone.opacity(0.35), tone),
            None => (theme.secondary, theme.border, theme.muted_foreground),
        };
        let (foreground, muted, chip) = (theme.foreground, theme.muted_foreground, theme.secondary);
        let steps = self.path.len();
        h_flex()
            .w_full()
            .items_start()
            .gap_2p5()
            .px_3()
            .py_2p5()
            .rounded_md()
            .border_1()
            .border_color(border)
            .bg(background)
            .child(
                div().flex_none().pt(px(1.)).child(
                    self.icon
                        .unwrap_or_else(|| Icon::new(icon))
                        .size_4()
                        .text_color(icon_color),
                ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1p5()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(foreground)
                            .child(self.title),
                    )
                    .when_some(self.body, |this, body| {
                        this.child(div().text_xs().text_color(muted).child(body))
                    })
                    .when(steps > 0, |this| {
                        this.child(h_flex().flex_wrap().items_center().gap_1().children(
                            self.path.into_iter().enumerate().flat_map(|(i, step)| {
                                let chip = div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded_sm()
                                    .bg(chip)
                                    .text_xs()
                                    .text_color(foreground)
                                    .child(step)
                                    .into_any_element();
                                let arrow = (i + 1 < steps).then(|| {
                                    Icon::new(IconName::ChevronRight)
                                        .size_3()
                                        .text_color(muted)
                                        .into_any_element()
                                });
                                std::iter::once(chip).chain(arrow)
                            }),
                        ))
                    })
                    .when(!self.actions.is_empty(), |this| {
                        this.child(h_flex().flex_wrap().gap_2().pt_0p5().children(self.actions))
                    }),
            )
    }
}

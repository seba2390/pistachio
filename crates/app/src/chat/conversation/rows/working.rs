//! What the agent is doing while it works: thinking, the working line and its remarks, and
//! the activity rows of a run of steps.

use super::tools::tool_marker;
use super::*;
use i18n::tr;

pub(super) fn render_thinking(
    key: BlockKey,
    thinking: &ThinkingBlock,
    cx: &RowContext<'_>,
) -> AnyElement {
    let expanded = cx.chat.is_expanded(key, true);
    let label = if !thinking.done {
        let elapsed = thinking.started_at.map(|start| start.elapsed());
        match elapsed {
            Some(elapsed) if elapsed.as_secs() > 0 => {
                tr!("Thinking… {}", format_duration(elapsed))
            }
            _ => tr!("Thinking…").to_owned(),
        }
    } else if thinking.redacted {
        tr!("Thinking (redacted)").to_owned()
    } else if let Some(duration) = thinking.duration {
        tr!("Thought for {}", format_duration(duration))
    } else {
        tr!("Thought").to_owned()
    };
    let color = if thinking.done {
        cx.muted
    } else {
        cx.palette.accent
    };
    v_flex()
        .gap_1p5()
        .child(
            h_flex()
                .id(element_id("thinking", key))
                .role(Role::Button)
                .aria_label(SharedString::from(label.clone()))
                .aria_expanded(expanded)
                .gap_1p5()
                .text_size(ACTIVITY_TEXT)
                .text_color(color)
                .cursor_pointer()
                .hover(|style| style.text_color(cx.foreground))
                .on_click(toggle_handler(cx, key))
                .child(Icon::from(AppIcon::Brain).small())
                .child(label)
                .child(chevron(expanded)),
        )
        .when(expanded && !thinking.text.trim().is_empty(), |this| {
            this.child(
                div()
                    .ms(px(7.))
                    .ps_3()
                    .border_s(px(1.))
                    .border_color(cx.border)
                    .text_sm()
                    .text_color(cx.muted)
                    .child(
                        StyledText::new(thinking.text.trim().to_owned())
                            .with_highlights(cx.chat.find_highlights(key, Field::Thinking, cx.app)),
                    ),
            )
        })
        .into_any_element()
}

/// Remarks up to this long are shown as they are; longer ones open on a click, like drafts.
const REMARK_CHARS: usize = 600;

/// Text of deep search that is not its answer: a remark between its steps, or a draft of its
/// report, as a row that opens.
pub(super) fn render_working_text(
    key: BlockKey,
    text: &TextBlock,
    assistant: &AssistantItem,
    cx: &RowContext<'_>,
) -> AnyElement {
    let body = || match cx.chat.markdown(key) {
        Some(state) => markdown_view(state).into_any_element(),
        None => div().child(text.text.clone()).into_any_element(),
    };
    let muted = || {
        div()
            .w_full()
            .text_size(ACTIVITY_TEXT)
            .text_color(cx.muted)
            .child(body())
    };
    let remark = assistant.standing == Standing::Remark;
    if remark && text.text.trim().chars().count() <= REMARK_CHARS {
        return muted().into_any_element();
    }
    let words = match text.text.split_whitespace().count() {
        1 => tr!("1 word").to_owned(),
        count => tr!("{count} words"),
    };
    let status = if text.done {
        ToolStatus::Done
    } else {
        ToolStatus::Running
    };
    let title = match (remark, text.done) {
        (true, true) => tr!("Noted"),
        (false, true) => tr!("Wrote a draft"),
        (_, false) => tr!("Writing…"),
    };
    let expanded = cx.chat.is_expanded(key, false);
    activity_row(key, ToolKind::Write, status, title.into(), words, cx)
        .when(expanded, |this| {
            this.child(
                div()
                    .ms(px(15.))
                    .p_3()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.border)
                    .child(muted()),
            )
        })
        .into_any_element()
}

/// What an extension did for the answer, with the lines behind it once opened.
pub(super) fn render_step(id: ItemId, step: &StepItem, cx: &RowContext<'_>) -> AnyElement {
    let key = BlockKey { item: id, block: 0 };
    let expanded = cx.chat.is_expanded(key, false);
    activity_row(
        key,
        step.kind(),
        ToolStatus::Done,
        step.title.clone().into(),
        step.detail.clone(),
        cx,
    )
    .when(expanded, |this| {
        this.child(
            v_flex()
                .ms(px(15.))
                .gap_1()
                .text_size(ACTIVITY_TEXT)
                .text_color(cx.muted)
                .children(step.lines.iter().map(|line| {
                    h_flex()
                        .items_start()
                        .gap_2()
                        .child(div().flex_none().child("•"))
                        .child(div().flex_1().min_w_0().child(line.clone()))
                })),
        )
    })
    .into_any_element()
}

/// A row of activity that opens: icon, title and detail, like a tool call's.
fn activity_row(
    key: BlockKey,
    kind: ToolKind,
    status: ToolStatus,
    title: SharedString,
    detail: String,
    cx: &RowContext<'_>,
) -> Div {
    let expanded = cx.chat.is_expanded(key, false);
    v_flex().w_full().gap_1().child(
        h_flex()
            .id(element_id("activity", key))
            .role(Role::Button)
            .aria_label(SharedString::from(format!("{title} {detail}")))
            .aria_expanded(expanded)
            .items_start()
            .gap_2()
            .cursor_pointer()
            .on_click(toggle_handler(cx, key))
            .child(tool_marker(kind, status, px(13.), cx).mt(px(2.)))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1p5()
                    .text_size(ACTIVITY_TEXT)
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.muted)
                            .child(title),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(cx.palette.subtle)
                            .child(detail),
                    )
                    .child(chevron(expanded).text_color(cx.palette.subtle)),
            ),
    )
}

pub(super) fn working_style(cx: &RowContext<'_>) -> widgets::spinner::IndicatorStyle {
    cx.app
        .global::<crate::app::settings::AppSettings>()
        .working_indicator
}

/// `doing`: what deep search is doing right now.
pub(super) fn render_working(
    status: &RunStatus,
    doing: Option<&str>,
    cx: &RowContext<'_>,
) -> AnyElement {
    let (label, since): (String, Option<Instant>) = match status {
        RunStatus::Working { since } => (
            format!("{}…", doing.unwrap_or(tr!("Working"))),
            Some(*since),
        ),
        RunStatus::Compacting => (tr!("Compacting conversation…").to_owned(), None),
        RunStatus::Retrying {
            attempt,
            max_attempts,
            ..
        } => (tr!("Retrying (attempt {attempt}/{max_attempts})…"), None),
        RunStatus::Idle => (tr!("Working…").to_owned(), None),
    };
    let hint = match status {
        RunStatus::Compacting => Some(tr!("esc to cancel").to_owned()),
        _ => since.map(|since| tr!("{} · esc to interrupt", format_duration(since.elapsed()))),
    };
    let style = working_style(cx);
    h_flex()
        .w_full()
        .justify_center()
        .items_center()
        .gap_1p5()
        .text_sm()
        .child(widgets::spinner::working_indicator(
            style,
            px(13.),
            cx.palette.accent,
        ))
        .child(widgets::spinner::working_label(
            style,
            label.into(),
            cx.palette.accent,
        ))
        .when_some(hint, |this, hint| {
            this.child(div().text_color(cx.muted).child(hint))
        })
        .into_any_element()
}

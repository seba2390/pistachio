//! What a hardware scan shows while it runs and what it found: in Add models → This device →
//! Deploy a new model, and in Settings → Image generation.

use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use local_models::hardware::Fact;

use crate::ui::download::progress_bar;
use crate::ui::spinner::turning_loader;
use crate::ui::{AppIcon, FadingText};

/// A bar that fills while the hardware is scanned (scanning `since`; `found` once it ended),
/// saying what is looked at, beside a turning loader.
pub fn render_scanning(since: std::time::Instant, found: bool, cx: &App) -> AnyElement {
    const STEPS: [&str; 5] = [
        "Reading the processor…",
        "Measuring the memory…",
        "Looking for graphics…",
        "Checking the free disk…",
        "Looking for build tools…",
    ];
    let theme = cx.theme();
    let (border, muted) = (theme.border, theme.muted_foreground);
    let fill = crate::theme::palette(cx).accent;
    let progress = crate::models::local::scan_progress(since.elapsed(), found);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let step = ((progress * STEPS.len() as f32) as usize).min(STEPS.len() - 1);
    v_flex()
        .debug_selector(|| "scanning-hardware".into())
        .w_full()
        .gap_2()
        .px_3()
        .py_3()
        .rounded_lg()
        .border_1()
        .border_color(border)
        .child(
            h_flex()
                .w_full()
                .gap_2()
                .text_xs()
                .child(turning_loader(fill).small())
                .child(div().flex_1().child(STEPS[step]))
                .child(
                    div()
                        .text_color(muted)
                        .child(format!("{:.0}%", progress * 100.)),
                ),
        )
        .child(progress_bar(progress, cx))
        .into_any_element()
}

/// What the hardware scan found, a line each.
pub fn render_facts(facts: &[(Fact, String)], cx: &App) -> Div {
    let theme = cx.theme();
    let (border, muted) = (theme.border, theme.muted_foreground);
    v_flex()
        .w_full()
        .gap_1p5()
        .px_3()
        .py_2()
        .rounded_lg()
        .border_1()
        .border_color(border)
        .children(facts.iter().map(|(fact, value)| {
            let icon: Icon = match fact {
                Fact::Chip => IconName::Cpu.into(),
                Fact::Memory => AppIcon::MemoryStick.into(),
                Fact::Graphics => AppIcon::Gpu.into(),
                Fact::ForModels => AppIcon::Brain.into(),
                Fact::Disk => AppIcon::HardDrive.into(),
                Fact::System => AppIcon::Laptop.into(),
                Fact::Tools => AppIcon::Wrench.into(),
            };
            let name = fact.label();
            h_flex()
                .debug_selector(move || format!("hardware:{name}"))
                .w_full()
                .gap_2()
                .text_xs()
                .child(icon.small().text_color(muted))
                .child(div().w(px(84.)).flex_none().text_color(muted).child(name))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(FadingText::new(value.clone())),
                )
        }))
}

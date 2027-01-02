//! How many tokens the tools take with every message: a card per mode at the top of the page, and a
//! slim row that stays in view once the cards are scrolled away.

use std::time::Instant;

use super::rows::{COLUMN, REM};
use super::*;
use i18n::tr;

/// How long the difference a switch made shows, and then fades.
const SHOWN: Duration = Duration::from_millis(1800);
const FADE: Duration = Duration::from_millis(500);
/// How long a switch may take to make one: pi is asked about a server it turns on.
const SETTLES: Duration = Duration::from_secs(15);
/// How long a bar takes to its new length.
const GROWS: Duration = Duration::from_millis(350);

/// The characters that go along with every message in a mode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Take {
    pub(super) tools: usize,
    pub(super) servers: usize,
    /// What web search adds in a chat while it is on.
    pub(super) web: usize,
    /// With everything on that the mode can have.
    pub(super) most: usize,
}

impl Take {
    fn total(self) -> usize {
        self.tools + self.servers
    }
}

/// The parts of a bar, of its whole length: tools, MCP servers, web search.
type Parts = [f32; 3];

/// What a card draws: the number, the bar, and the difference a switch just made with how much of it
/// is left to see.
type Drawn = (Option<Take>, Parts, Option<(isize, f32)>);

/// A mode's number and bar.
#[derive(Default)]
struct Gauge {
    /// `None` until pi has listed the mode's tools.
    take: Option<Take>,
    parts: Parts,
    /// What the bar grows or shrinks from, and since when.
    before: Option<(Parts, Instant)>,
    /// The total when a switch was pressed.
    pressed: Option<(usize, Instant)>,
    /// What the switch changed it by.
    change: Option<(isize, Instant)>,
}

impl Gauge {
    fn measured(&mut self, take: Option<Take>, scale: usize, now: Instant) -> bool {
        #[allow(clippy::cast_precision_loss)] // shares of a bar
        let parts = take.map_or([0.; 3], |take| {
            [take.tools, take.servers, take.web].map(|chars| chars as f32 / scale.max(1) as f32)
        });
        #[allow(clippy::float_cmp)] // the same numbers give the same shares
        if self.parts != parts {
            // The first time it is simply there.
            self.before = self.take.map(|_| (self.parts_at(now), now));
            self.parts = parts;
        }
        let was = std::mem::replace(&mut self.take, take);
        let (Some(take), Some((from, at))) = (take, self.pressed) else {
            return false;
        };
        if now.duration_since(at) > SETTLES {
            self.pressed = None;
            return false;
        }
        if was.is_some_and(|was| was.total() == take.total()) {
            return false;
        }
        let change = take.total().cast_signed() - from.cast_signed();
        self.change = (change != 0).then_some((change, now));
        self.change.is_some()
    }

    fn parts_at(&self, now: Instant) -> Parts {
        let Some((from, at)) = self.before else {
            return self.parts;
        };
        let along = (now.duration_since(at).as_secs_f32() / GROWS.as_secs_f32()).min(1.);
        let along = 1. - (1. - along).powi(3);
        std::array::from_fn(|ix| from[ix] + (self.parts[ix] - from[ix]) * along)
    }

    /// The difference a switch just made, and how much of it is left to see.
    fn change_at(&self, now: Instant) -> Option<(isize, f32)> {
        let (change, at) = self.change?;
        let fading = now.duration_since(at).saturating_sub(SHOWN);
        (fading < FADE).then(|| (change, 1. - fading.as_secs_f32() / FADE.as_secs_f32()))
    }

    fn moving(&self, now: Instant) -> bool {
        self.before
            .is_some_and(|(_, at)| now.duration_since(at) < GROWS)
            || self.change_at(now).is_some_and(|(_, left)| left < 1.)
    }
}

/// What the cards and the slim row show.
#[derive(Default)]
pub(super) struct Meter {
    /// Chat's and Code's.
    gauges: [Gauge; 2],
    /// The cards are scrolled out of view.
    passed: bool,
    _fade: Option<Task<()>>,
}

impl ToolCatalog {
    /// A switch of `mode` is pressed: what it changes is shown.
    pub(super) fn switching(&mut self, mode: Mode) {
        let gauge = &mut self.meter.gauges[usize::from(mode == Mode::Code)];
        gauge.pressed = gauge.take.map(|take| (take.total(), Instant::now()));
    }

    /// What Chat's and Code's tools take now.
    pub(super) fn measured(&mut self, takes: [Option<Take>; 2], cx: &mut Context<Self>) {
        // One scale, so the bars can be compared.
        let scale = takes.iter().flatten().map(|take| take.most).max();
        let now = Instant::now();
        let mut changed = false;
        for (gauge, take) in self.meter.gauges.iter_mut().zip(takes) {
            changed |= gauge.measured(take, scale.unwrap_or(0), now);
        }
        if changed {
            let timer = cx.background_executor().timer(SHOWN);
            self.meter._fade = Some(cx.spawn(async move |this, cx| {
                timer.await;
                let _ = this.update(cx, |_, cx| cx.notify());
            }));
        }
    }

    #[cfg(test)]
    pub(super) fn change(&self, mode: Mode) -> Option<isize> {
        let gauge = &self.meter.gauges[usize::from(mode == Mode::Code)];
        gauge.change.map(|(change, _)| change)
    }
}

/// A number of tokens, or a dash while it isn't known.
fn number(take: Option<Take>) -> String {
    take.map_or_else(
        || "–".to_owned(),
        |take| format!("≈ {}", tokens(take.total())),
    )
}

/// The colors of a bar's parts, and the outline of the last one in the legend.
fn colors(cx: &App) -> ([Hsla; 3], Hsla) {
    let accent = palette(cx).accent;
    let (servers, web, edge) = if cx.theme().mode.is_dark() {
        (0.48, 0.14, 0.55)
    } else {
        (0.45, 0.1, 0.5)
    };
    (
        [accent, accent.opacity(servers), accent.opacity(web)],
        accent.opacity(edge),
    )
}

fn bar(parts: Parts, height: Pixels, cx: &App) -> Div {
    h_flex()
        .h(height)
        .gap(px(1.))
        .rounded_full()
        .overflow_hidden()
        .bg(cx.theme().border)
        .children(
            parts
                .into_iter()
                .zip(colors(cx).0)
                .filter(|(part, _)| *part > 0.)
                .enumerate()
                .map(|(ix, (part, color))| {
                    div()
                        .flex_none()
                        .h_full()
                        .w(relative(part))
                        .bg(color)
                        // The bar's own round end doesn't clip what is inside it.
                        .when(ix == 0, Styled::rounded_l_full)
                }),
        )
}

/// What a bar's colors stand for.
fn legend(web: bool, cx: &App) -> Div {
    let ([tools, servers, search], edge) = colors(cx);
    let dot = |color: Hsla| div().flex_none().size(px(9.)).rounded_full().bg(color);
    let name = |dot: Div, name: &'static str| h_flex().gap(px(6.)).child(dot).child(name);
    h_flex()
        .w_full()
        .flex_wrap()
        .gap_x(px(14.))
        .gap_y_1()
        .text_detail()
        .text_color(cx.theme().muted_foreground)
        .child(name(dot(tools), tr!("Tools")))
        .child(name(dot(servers), tr!("MCP servers")))
        .when(web, |this| {
            this.child(name(
                dot(search).border_1().border_color(edge),
                tr!("Web search, while it is on"),
            ))
        })
}

/// A card for Chat and one for Code, side by side.
pub(super) fn cards(window: &mut Window, cx: &mut App) -> AnyElement {
    let catalog = tool_catalog(cx);
    let now = Instant::now();
    let still = cx.reduce_motion();
    let (gauges, moving) = {
        let meter = &catalog.read(cx).meter;
        let gauges = [0, 1].map(|ix| {
            let gauge = &meter.gauges[ix];
            let parts = if still {
                gauge.parts
            } else {
                gauge.parts_at(now)
            };
            (gauge.take, parts, gauge.change_at(now))
        });
        (gauges, meter.gauges.iter().any(|gauge| gauge.moving(now)))
    };
    if moving {
        window.request_animation_frame();
    }
    let [chat, code] = gauges;
    let theme = cx.theme();
    let card = |mode: Mode, name: &'static str, (take, parts, change): Drawn| {
        v_flex()
            .debug_selector(move || format!("tools-card-{}", mode_id(mode)))
            .flex_1()
            .min_w_0()
            .px_4()
            .py(px(14.))
            .border_1()
            .border_color(theme.border)
            .rounded(px(10.))
            .bg(theme.muted)
            .text_color(theme.foreground)
            .child(
                h_flex()
                    .items_baseline()
                    .gap_2()
                    .mb(px(2.))
                    .child(
                        div()
                            .text_size(rems(15.4 / REM))
                            .weight_semibold()
                            .child(name),
                    )
                    .children(change.map(|(change, left)| {
                        let sign = if change < 0 { "−" } else { "+" };
                        div()
                            // On the line of the larger name beside it.
                            .relative()
                            .top(px(-1.5))
                            .text_detail()
                            .weight_semibold()
                            .text_color(palette(cx).accent_icon.opacity(left))
                            .child(format!("{sign}{}", tokens(change.unsigned_abs())))
                    })),
            )
            .child(
                h_flex()
                    .items_baseline()
                    .gap_2()
                    .mb(px(10.))
                    .child(
                        div()
                            .flex_none()
                            .text_size(rems(26. / REM))
                            .line_height(relative(1.1))
                            .weight_semibold()
                            .child(number(take)),
                    )
                    .child(
                        small(div())
                            .min_w_0()
                            .text_color(theme.muted_foreground)
                            .child(tr!("tokens with every message")),
                    ),
            )
            .child(bar(parts, px(10.), cx).w_full())
            .child(legend(mode == Mode::Chat, cx).mt(px(10.)))
    };
    h_flex()
        .relative()
        .w_full()
        .items_stretch()
        .gap_3()
        .pb_1()
        .child(card(Mode::Chat, tr!("Chat"), chat))
        .child(card(Mode::Code, tr!("Code"), code))
        .child(watch(catalog.clone()))
        .into_any_element()
}

/// Notes when the cards it fills leave the top of the page, or come back.
fn watch(catalog: Entity<ToolCatalog>) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            let passed = bounds.bottom() < window.content_mask().bounds.top();
            if catalog.read(cx).meter.passed != passed {
                // Not while the page is laid out.
                cx.defer(move |cx| {
                    catalog.update(cx, |catalog, cx| {
                        catalog.meter.passed = passed;
                        cx.notify();
                    });
                });
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Both numbers and bars above their columns, once the cards are scrolled away.
pub(super) fn slim(_: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let catalog = tool_catalog(cx);
    let meter = &catalog.read(cx).meter;
    if !meter.passed {
        return None;
    }
    let now = Instant::now();
    let still = cx.reduce_motion();
    let theme = cx.theme();
    let columns = [tr!("Chat"), tr!("Code")]
        .into_iter()
        .zip(&meter.gauges)
        .map(|(name, gauge)| {
            let parts = if still {
                gauge.parts
            } else {
                gauge.parts_at(now)
            };
            v_flex()
                .flex_none()
                .w(COLUMN)
                .items_center()
                .gap(px(3.))
                .child(
                    small(h_flex())
                        .gap(px(5.))
                        .text_color(theme.muted_foreground)
                        .child(
                            div()
                                .weight_semibold()
                                .text_color(theme.foreground)
                                .child(name),
                        )
                        .child(number(gauge.take)),
                )
                .child(bar(parts, px(4.), cx).w(px(88.)))
        });
    Some(
        h_flex()
            .debug_selector(|| "tools-slim".into())
            // The rows pass below it.
            .block_mouse_except_scroll()
            .w_full()
            .px_4()
            .py_2()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(
                small(div())
                    .flex_1()
                    .min_w_0()
                    .text_color(theme.muted_foreground)
                    .child(tr!("Tokens with every message")),
            )
            .children(columns)
            .into_any_element(),
    )
}

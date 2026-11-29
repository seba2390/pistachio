//! The `generate_image` call in the chat: a picture card instead of a tool row. While the model
//! draws, it shows each step's preview sharpening, with a progress bar and Stop; then the
//! finished picture, which opens in the viewer.

use std::path::PathBuf;
use std::sync::Arc;

use base64::Engine as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::Value;
use transcript::{Image, ToolBlock, ToolStatus, format_duration};

use super::images;
use super::session::PiSession;
use crate::theme::Palette;
use crate::ui::AppIcon;

/// The widest the picture is shown.
const MAX_WIDTH: f32 = 384.;

/// What the card needs from the chat's row.
pub struct CardContext<'a> {
    pub id: ElementId,
    pub session: Entity<PiSession>,
    pub palette: Palette,
    pub muted: Hsla,
    pub border: Hsla,
    pub app: &'a App,
}

/// What the tool reported so far (see the extension's `Details`).
struct Progress {
    stage: String,
    step: u64,
    total: u64,
    width: u64,
    height: u64,
    elapsed_ms: u64,
    path: Option<String>,
    seed: Option<u64>,
    model: String,
}

impl Progress {
    fn of(tool: &ToolBlock) -> Self {
        let details = tool.details.as_ref().unwrap_or(&Value::Null);
        let number = |key: &str| details.get(key).and_then(Value::as_u64).unwrap_or(0);
        Self {
            stage: details
                .get("stage")
                .and_then(Value::as_str)
                .unwrap_or("starting")
                .to_owned(),
            step: number("step"),
            total: number("total"),
            width: number("width"),
            height: number("height"),
            elapsed_ms: number("elapsedMs"),
            path: details
                .get("path")
                .and_then(Value::as_str)
                .map(str::to_owned),
            seed: details.get("seed").and_then(Value::as_u64),
            model: details
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        }
    }

    /// How far the picture is: the sampling steps, then a little for the decoding.
    #[allow(clippy::cast_precision_loss)] // display only
    fn fraction(&self) -> f32 {
        match self.stage.as_str() {
            "sampling" if self.total > 0 => (self.step as f32 / self.total as f32) * 0.9,
            "vae_decode" | "encoding" | "done" => 0.95,
            _ => 0.,
        }
    }
}

pub fn render(tool: &ToolBlock, cx: &CardContext<'_>) -> AnyElement {
    let progress = Progress::of(tool);
    let running = matches!(
        tool.status,
        ToolStatus::Running | ToolStatus::Pending | ToolStatus::Streaming
    );
    let prompt = tool
        .args
        .get("prompt")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let title = match tool.status {
        ToolStatus::Done => "Made a picture",
        ToolStatus::Failed => "Could not make the picture",
        ToolStatus::Cancelled => "Picture stopped",
        _ => "Making a picture",
    };
    #[allow(clippy::cast_precision_loss)]
    let aspect = if progress.width > 0 && progress.height > 0 {
        progress.height as f32 / progress.width as f32
    } else {
        1.
    };
    let (width, height) = (MAX_WIDTH, MAX_WIDTH * aspect);
    let header = h_flex()
        .gap_2()
        .items_start()
        .text_sm()
        .child(
            Icon::from(AppIcon::Image)
                .small()
                .mt(px(2.))
                .text_color(if running {
                    cx.palette
                        .accent
                        .opacity(crate::ui::spinner::running_opacity())
                } else if tool.status == ToolStatus::Failed {
                    cx.palette.error
                } else {
                    cx.muted
                }),
        )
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
                .flex_1()
                .truncate()
                .text_color(cx.palette.subtle)
                .child(prompt),
        );

    let picture = picture(tool, &progress, running, width, height, cx);
    let footer: AnyElement = if running {
        let fraction = progress.fraction();
        let elapsed = format_duration(std::time::Duration::from_millis(progress.elapsed_ms));
        let status = if tool.output.trim().is_empty() {
            "Starting…".to_owned()
        } else {
            tool.output.trim().to_owned()
        };
        let session = cx.session.clone();
        v_flex()
            .w(px(width))
            .gap_1()
            .child(crate::ui::download::progress_bar(fraction, cx.app))
            .child(
                h_flex()
                    .gap_2()
                    .text_xs()
                    .text_color(cx.muted)
                    .child(div().flex_1().child(status))
                    .child(elapsed)
                    .child(
                        Button::new("image-card-stop")
                            .label("Stop")
                            .ghost()
                            .xsmall()
                            .on_click(move |_, _, cx| {
                                session.update(cx, |session, cx| session.interrupt(cx));
                            }),
                    ),
            )
            .into_any_element()
    } else if tool.status == ToolStatus::Done {
        let mut facts = Vec::new();
        if progress.width > 0 {
            facts.push(format!("{} × {}", progress.width, progress.height));
        }
        if !progress.model.is_empty() {
            facts.push(progress.model.clone());
        }
        if let Some(seed) = progress.seed {
            facts.push(format!("seed {seed}"));
        }
        if let Some(ms) = tool.duration_ms {
            facts.push(format_duration(std::time::Duration::from_millis(ms)));
        }
        v_flex()
            .w(px(width))
            .text_xs()
            .text_color(cx.muted)
            .child(facts.join(" · "))
            .when_some(progress.path.clone(), |this, path| {
                this.child(div().truncate().text_color(cx.palette.subtle).child(path))
            })
            .into_any_element()
    } else {
        div()
            .w(px(width))
            .text_xs()
            .text_color(if tool.status == ToolStatus::Failed {
                cx.palette.error
            } else {
                cx.muted
            })
            .child(tool.output.trim().to_owned())
            .into_any_element()
    };
    v_flex()
        .w_full()
        .gap_2()
        .child(header)
        // The picture and what is under it, in the middle of the conversation.
        .child(
            v_flex()
                .w_full()
                .items_center()
                .gap_2()
                .children(picture)
                .child(footer),
        )
        .into_any_element()
}

/// The picture: the finished one, or the latest preview, or an empty frame while it starts.
fn picture(
    tool: &ToolBlock,
    progress: &Progress,
    running: bool,
    width: f32,
    height: f32,
    cx: &CardContext<'_>,
) -> Option<AnyElement> {
    let frame = div()
        .id(cx.id.clone())
        .w(px(width))
        .h(px(height))
        .rounded_lg()
        .overflow_hidden()
        .border_1()
        .border_color(cx.border)
        .bg(cx.palette.code_bg);
    let done = tool.status == ToolStatus::Done;
    if done && let Some(path) = progress.path.clone() {
        let file = PathBuf::from(&path);
        return Some(
            frame
                .cursor_pointer()
                .on_click(move |_, window, cx| open(&file, window, cx))
                .child(
                    img(PathBuf::from(path))
                        .w(px(width))
                        .h(px(height))
                        .object_fit(ObjectFit::Contain),
                )
                .into_any_element(),
        );
    }
    if !running && !done {
        return None;
    }
    let preview = tool.images.last().and_then(images::decoded);
    // While it draws, the frame glows and the picture breathes, in step with the other
    // running indicators.
    let breath = crate::ui::spinner::running_opacity();
    let frame = if running {
        frame
            .border_2()
            .border_color(cx.palette.accent.opacity(0.25 + 0.6 * breath))
            .shadow(vec![BoxShadow {
                color: cx.palette.accent.opacity(0.35 * breath),
                offset: point(px(0.), px(0.)),
                blur_radius: px(18.),
                spread_radius: px(1.),
                inset: false,
            }])
    } else {
        frame
    };
    Some(match preview {
        Some(preview) => frame
            .child(
                img(preview)
                    .w(px(width))
                    .h(px(height))
                    .object_fit(ObjectFit::Cover)
                    .opacity(0.7 + 0.3 * breath),
            )
            .into_any_element(),
        None => frame
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::from(AppIcon::Image)
                    .large()
                    .text_color(cx.muted.opacity(0.3 + 0.4 * breath)),
            )
            .into_any_element(),
    })
}

/// Opens the saved picture in the viewer.
fn open(path: &std::path::Path, window: &mut Window, cx: &mut App) {
    let Ok(bytes) = std::fs::read(path) else {
        return;
    };
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    let picture: Arc<[Image]> = Arc::from(vec![Image::new(&data, "image/png")]);
    images::open_viewer(picture, 0, window, cx);
}

//! The texts the model reads about a tool, and the editor for Pistachio's own.

use super::catalog::tool_catalog;
use super::*;
use i18n::tr;
use widgets::QuietButton as _;

/// A button beside the fields of what the model is told: transparent, with a hover tint of the
/// text color, which shows on the fill there (the theme's own hover nearly matches it).
trait OnQuote {
    fn on_quote(self, cx: &App) -> Self;
}

impl OnQuote for Button {
    fn on_quote(self, cx: &App) -> Self {
        let theme = cx.theme();
        self.custom(
            ButtonCustomVariant::new(cx)
                .color(transparent_black())
                .foreground(theme.foreground)
                .hover(theme.foreground.opacity(0.1))
                .active(theme.foreground.opacity(0.16)),
        )
    }
}

fn quote_label(text: &'static str, cx: &App) -> Div {
    div()
        .pt_2()
        .pb_0p5()
        .text_detail()
        .weight_medium()
        .text_color(cx.theme().muted_foreground)
        .child(text)
}

/// A line of what the model is told: monospace, small, word for word.
fn quoted(content: String, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .w_full()
        .font_family(theme.mono_font_family.clone())
        .text_detail()
        .line_height(relative(1.55))
        .text_color(theme.foreground.opacity(0.88))
        .whitespace_normal()
        .child(content)
}

/// A parameter as the model reads it: name, type, whether required, and its description.
fn parameter_line(parameter: &pi_config::tools::Parameter) -> String {
    let mut head = parameter.name.clone();
    if !parameter.kind.is_empty() {
        head = format!("{head}: {}", parameter.kind);
    }
    if parameter.required {
        head.push_str(tr!(" (required)"));
    }
    if parameter.description.is_empty() {
        head
    } else {
        format!("{head} — {}", parameter.description)
    }
}

/// Exactly what the model is told about `tool`, word for word: its description, the guidelines
/// added to the system prompt, and its parameters. With `edit` (for Pistachio's tools) a button
/// opens it in fields.
pub(super) fn model_text(tool: &Tool, edit: bool, cx: &App) -> AnyElement {
    let edit = edit.then(|| {
        let name = tool.name.clone();
        Button::new(SharedString::from(format!("tool-edit-{name}")))
            .form_other(cx)
            .label(tr!("Edit text"))
            .accessibility_label(tr!("Edit what the model reads about {}", tool.name))
            .on_click(move |_, window, cx| {
                tool_catalog(cx).update(cx, |catalog, cx| {
                    let tool = [&catalog.code, &catalog.chat]
                        .into_iter()
                        .find_map(|listing| listing.tools().iter().find(|tool| tool.name == name))
                        .cloned();
                    if let Some(tool) = tool {
                        catalog.start_editing(&tool, window, cx);
                    }
                });
            })
    });
    v_flex()
        .w_full()
        .items_start()
        .child(
            div()
                .w_full()
                .text_ui()
                .whitespace_normal()
                .child(tool.description.clone()),
        )
        .when(!tool.guidelines.is_empty(), |this| {
            this.child(quote_label(tr!("Guidelines in the system prompt"), cx))
                .children(
                    tool.guidelines
                        .iter()
                        .map(|line| quoted(format!("- {line}"), cx)),
                )
        })
        .children(parameters(tool, cx))
        .children(edit.map(|edit| div().pt(px(10.)).child(edit)))
        .into_any_element()
}

/// What the model is told of the parameters, under a label; nothing where there are none.
fn parameters(tool: &Tool, cx: &App) -> Option<Div> {
    (!tool.parameters.is_empty()).then(|| {
        v_flex()
            .w_full()
            .child(quote_label(tr!("Parameters"), cx))
            .children(
                tool.parameters
                    .iter()
                    .map(|parameter| quoted(parameter_line(parameter), cx)),
            )
    })
}

/// [`model_text`] for one of Pistachio's tools: the description and guidelines in fields to
/// edit (saved as typed), the parameters as they are, and a way back to the tool's own text.
pub(super) fn editable_text(tool: &Tool, edit: Edit, changed: bool, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let field = |state: &Entity<TextareaState>| {
        div()
            .w_full()
            .font_family(theme.mono_font_family.clone())
            .text_detail()
            .child(Textarea::new(state).small().text_detail())
    };
    let name = tool.name.clone();
    let reset = Button::new(SharedString::from(format!("tool-reset-{}", tool.name)))
        .label(tr!("Use the original text"))
        .xsmall()
        .on_quote(cx)
        .disabled(!changed)
        .on_click(move |_, _, cx| {
            let name = name.clone();
            tool_catalog(cx).update(cx, |catalog, cx| catalog.reset(&name, cx));
        });
    let done = {
        let name = tool.name.clone();
        Button::new(SharedString::from(format!("tool-done-{}", tool.name)))
            .label(tr!("Done"))
            .xsmall()
            .on_quote(cx)
            .border_1()
            .border_color(cx.theme().border)
            .on_click(move |_, _, cx| {
                let name = name.clone();
                tool_catalog(cx).update(cx, |catalog, cx| catalog.stop_editing(&name, cx));
            })
    };
    v_flex()
        .w_full()
        .gap_0p5()
        .child(quote_label(tr!("Description"), cx))
        .child(field(&edit.description))
        .child(quote_label(
            tr!("Guidelines in the system prompt, one per line"),
            cx,
        ))
        .child(field(&edit.guidelines))
        .children(parameters(tool, cx))
        .child(
            h_flex()
                .w_full()
                .pt_2()
                .justify_between()
                .child(
                    div()
                        .text_detail()
                        .text_color(theme.muted_foreground)
                        .child(tr!(
                            "Saved as you type; used by conversations started afterwards."
                        )),
                )
                .child(h_flex().gap_1().child(reset).child(done)),
        )
        .into_any_element()
}

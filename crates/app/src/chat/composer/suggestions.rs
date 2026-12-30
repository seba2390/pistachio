//! Completions: slash commands, @mentions of files, and the history of what was sent.

use super::*;
use gpui_kit::component::UiText as _;
use i18n::tr;

impl Composer {
    /// The commands that complete what is typed, best first; none after Esc, or while the
    /// text is an earlier prompt or is being dictated.
    pub(super) fn suggested(&self, cx: &App) -> Vec<Suggestion> {
        if self.dictation.is_some() || self.history.is_browsing() {
            return Vec::new();
        }
        let text = self.input.read(cx).value();
        self.suggestions
            .rows(&text, self.session.read(cx).commands())
    }

    /// The `/` list's rows. A fully typed command with no other match needs no list.
    pub(super) fn suggestion_rows(&self, cx: &App) -> Vec<Suggestion> {
        let rows = self.suggested(cx);
        match rows.as_slice() {
            [only] if only.text() == *self.input.read(cx).value() => Vec::new(),
            _ => rows,
        }
    }

    pub(super) fn move_suggestion(
        &mut self,
        rows: &[Suggestion],
        down: bool,
        cx: &mut Context<Self>,
    ) {
        let index = self.suggestions.move_selection(rows, down);
        self.suggestions_scroll.scroll_to_item(index);
        cx.notify();
    }

    /// Replaces the text with `suggestion`, ready for its arguments.
    pub(super) fn accept_suggestion(
        &mut self,
        suggestion: &Suggestion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let completion = format!("{} ", suggestion.text());
        self.input.update(cx, |input, cx| {
            let end = input.value().len();
            input.set_selected_range(0..end, cx);
            input.replace(completion, window, cx);
        });
        let focus = self.focus_handle(cx);
        focus.focus(window, cx);
        cx.notify();
    }

    /// Enter with the `/` list open: completes the highlighted row, and runs it right away when
    /// it takes no arguments. Returns `false` when the text is to be sent as it is (no list, or
    /// the row is what is typed).
    pub(super) fn enter_suggestion(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let rows = self.suggestion_rows(cx);
        let Some(row) = rows.get(self.suggestions.selected(&rows)) else {
            return false;
        };
        let typed = self.input.read(cx).value().to_string();
        if row.text() == typed {
            return false;
        }
        self.accept_suggestion(row, window, cx);
        // With attachments the text is a message, not a command.
        if self.attachments.is_empty() && row.runs_at_once(&typed) {
            self.submit(false, window, cx);
        }
        true
    }

    /// Esc: closes the `/` list. Returns whether it was open.
    pub(super) fn close_suggestions(&mut self, cx: &mut Context<Self>) -> bool {
        if self.suggestion_rows(cx).is_empty() {
            return false;
        }
        let text = self.input.read(cx).value().to_string();
        self.suggestions.close(&text);
        cx.notify();
        true
    }

    pub(super) fn render_suggestions(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let found = self.suggestion_rows(cx);
        if found.is_empty() {
            return None;
        }
        let selected = self.suggestions.selected(&found);
        let theme = cx.theme();
        let (muted, hover, selected_bg) = (
            theme.muted_foreground,
            theme.secondary_hover,
            theme.secondary_active,
        );
        let rows = found.into_iter().enumerate().map(|(index, suggestion)| {
            let (name, description) = (suggestion.text(), suggestion.description.clone());
            h_flex()
                .id(("suggestion", index))
                .flex_none()
                .gap_3()
                .px_3()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .role(Role::ListBoxOption)
                .aria_label(SharedString::from(name.clone()))
                .aria_selected(index == selected)
                .when(index == selected, |this| this.bg(selected_bg))
                .hover(move |style| style.bg(hover))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.accept_suggestion(&suggestion, window, cx);
                }))
                .child(div().flex_none().text_ui().child(name))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_detail()
                        .text_color(muted)
                        .child(description),
                )
        });
        Some(
            v_flex()
                .id("suggestion-list")
                .role(Role::ListBox)
                .aria_label(tr!("Commands"))
                .max_h(SUGGESTIONS_HEIGHT)
                .overflow_y_scroll()
                .track_scroll(&self.suggestions_scroll)
                .px_1()
                .pt_1()
                .gap_0p5()
                .children(rows),
        )
    }

    /// Tab: the highlighted file or command.
    pub(super) fn complete(&mut self, _: &Complete, window: &mut Window, cx: &mut Context<Self>) {
        if !self.complete_selected(window, cx) {
            cx.propagate();
        }
    }

    /// Accepts the highlighted row of the `@` or `/` list. Returns whether there was one.
    pub(super) fn complete_selected(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.mention.is_some() {
            self.accept_mention(window, cx);
            return true;
        }
        let rows = self.suggested(cx);
        let Some(row) = rows.get(self.suggestions.selected(&rows)) else {
            return false;
        };
        self.accept_suggestion(row, window, cx);
        true
    }

    /// The input changed: follow the `@` mention at the cursor and the `/` list, and stop
    /// browsing history once the shown entry is edited.
    pub(super) fn on_input_changed(&mut self, cx: &mut Context<Self>) {
        let (text, cursor) = {
            let input = self.input.read(cx);
            (input.value().to_string(), input.cursor())
        };
        if self.history.is_browsing() && !self.history_entries(cx).contains(&text) {
            self.history.reset();
        }
        let rows = commands::suggestions(&text, self.session.read(cx).commands());
        self.suggestions.text_changed(&text, &rows);
        self.suggestions_scroll
            .scroll_to_item(self.suggestions.selected(&rows));
        let query = self
            .session
            .read(cx)
            .has_folder_tools()
            .then(|| mention::mention_at(&text, cursor))
            .flatten();
        self.mention = query.and_then(|query| {
            let files = self.picker.read(cx).delegate().files();
            let matches: Vec<String> = file_picker::rank(&files, query.query, MENTION_RESULTS)
                .into_iter()
                .filter_map(|index| files.get(index).cloned())
                .collect();
            // Keep the selection on the same file while the list refines.
            let selected = self
                .mention
                .as_ref()
                .and_then(|old| old.matches.get(old.selected))
                .and_then(|file| matches.iter().position(|m| m == file))
                .unwrap_or(0);
            (!matches.is_empty()).then_some(Mention {
                start: query.start,
                matches,
                selected,
            })
        });
        cx.notify();
    }

    /// Replaces the mention being typed with the chosen file, as pi writes it.
    pub(super) fn accept_mention(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mention) = self.mention.take() else {
            return;
        };
        let Some(file) = mention.matches.get(mention.selected) else {
            return;
        };
        let reference = format!("{} ", mention::file_reference(file));
        self.input.update(cx, |input, cx| {
            let cursor = input.cursor();
            input.set_selected_range(mention.start..cursor, cx);
            input.replace(reference, window, cx);
        });
        self.mention = None;
        cx.notify();
    }

    pub(super) fn move_mention(&mut self, down: bool, cx: &mut Context<Self>) {
        if let Some(mention) = &mut self.mention {
            let last = mention.matches.len().saturating_sub(1);
            mention.selected = if down {
                (mention.selected + 1).min(last)
            } else {
                mention.selected.saturating_sub(1)
            };
            cx.notify();
        }
    }

    /// This session's earlier prompts, oldest first.
    pub(super) fn history_entries(&self, cx: &App) -> Vec<String> {
        let session = self.session.read(cx);
        mention::history_entries(session.transcript().items().iter().filter_map(|item| {
            match &item.kind {
                transcript::ItemKind::User(user) => Some(user.typed()),
                _ => None,
            }
        }))
    }

    /// ↑ in the input: the `@` or `/` list, or an earlier prompt when the composer is empty (or
    /// shows one) and the cursor is on the first line. Otherwise the cursor moves as usual.
    pub(super) fn on_move_up(&mut self, _: &MoveUp, window: &mut Window, cx: &mut Context<Self>) {
        if self.mention.is_some() {
            self.move_mention(false, cx);
            cx.stop_propagation();
            return;
        }
        let rows = self.suggestion_rows(cx);
        if !rows.is_empty() {
            self.move_suggestion(&rows, false, cx);
            cx.stop_propagation();
            return;
        }
        let (text, cursor) = {
            let input = self.input.read(cx);
            (input.value().to_string(), input.cursor())
        };
        let on_first_line = !text[..cursor.min(text.len())].contains('\n');
        if !(text.trim().is_empty() || self.history.is_browsing()) || !on_first_line {
            return;
        }
        let entries = self.history_entries(cx);
        if let Some(entry) = self.history.previous(&entries, &text) {
            let entry = entry.to_owned();
            self.input
                .update(cx, |input, cx| input.set_value(entry, window, cx));
            cx.stop_propagation();
        }
    }

    /// ↓ in the input: the `@` or `/` list, or the next prompt while browsing history (the
    /// cursor on the last line).
    pub(super) fn on_move_down(
        &mut self,
        _: &MoveDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mention.is_some() {
            self.move_mention(true, cx);
            cx.stop_propagation();
            return;
        }
        let rows = self.suggestion_rows(cx);
        if !rows.is_empty() {
            self.move_suggestion(&rows, true, cx);
            cx.stop_propagation();
            return;
        }
        if !self.history.is_browsing() {
            return;
        }
        let (text, cursor) = {
            let input = self.input.read(cx);
            (input.value().to_string(), input.cursor())
        };
        if text.get(cursor..).is_some_and(|rest| rest.contains('\n')) {
            return;
        }
        let entries = self.history_entries(cx);
        if let Some(entry) = self.history.next(&entries) {
            self.input
                .update(cx, |input, cx| input.set_value(entry, window, cx));
            cx.stop_propagation();
        }
    }

    pub(super) fn render_mention(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let mention = self.mention.as_ref()?;
        let theme = cx.theme();
        let (muted, hover, selected_bg) = (
            theme.muted_foreground,
            theme.secondary_hover,
            theme.secondary_active,
        );
        let rows = mention.matches.iter().enumerate().map(|(index, file)| {
            let (dir, name) = match file.rsplit_once('/') {
                Some((dir, name)) => (format!("{dir}/"), name.to_owned()),
                None => (String::new(), file.clone()),
            };
            h_flex()
                .id(("mention", index))
                .gap_1()
                .px_3()
                .py_1()
                .rounded_md()
                .cursor_pointer()
                .role(Role::ListBoxOption)
                .aria_label(SharedString::from(file.clone()))
                .aria_selected(index == mention.selected)
                .when(index == mention.selected, |this| this.bg(selected_bg))
                .hover(move |style| style.bg(hover))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(mention) = &mut this.mention {
                        mention.selected = index;
                    }
                    this.accept_mention(window, cx);
                }))
                .child(div().flex_none().text_ui().child(name))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_detail()
                        .text_color(muted)
                        .child(dir),
                )
        });
        Some(
            v_flex()
                .id("mention-list")
                .role(Role::ListBox)
                .aria_label(tr!("Files"))
                .px_1()
                .pt_1()
                .gap_0p5()
                .children(rows),
        )
    }
}

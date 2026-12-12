//! A conversation's name in its row: activity marks, and the typing animation when an automatic
//! name arrives.

use super::*;

impl Sidebar {
    /// Updates the working / needs-you / done marks; the spinner ticks only while a session
    /// works.
    pub fn set_activity(
        &mut self,
        activity: HashMap<(Option<HostId>, PathBuf), Activity>,
        cx: &mut Context<Self>,
    ) {
        if self.activity == activity {
            return;
        }
        let working = activity.values().any(|state| *state == Activity::Working);
        self.activity = activity;
        if !working {
            self.spinner = None;
        } else if self.spinner.is_none() {
            self.spinner = Some(cx.spawn(async move |this, cx| {
                loop {
                    // The working π pulses; the sidebar is cheap to repaint, and only while something
                    // works.
                    cx.background_executor()
                        .timer(widgets::spinner::FRAME)
                        .await;
                    let alive = this.update(cx, |_, cx| {
                        cx.notify();
                    });
                    if alive.is_err() {
                        break;
                    }
                }
            }));
        }
        cx.notify();
    }

    /// A conversation got an automatic name: type it out in its row, now if the row is
    /// listed, else as soon as it is (a new session's file appears after its first answer).
    pub(super) fn type_name(&mut self, named: &crate::naming::Named, cx: &mut Context<Self>) {
        self.typed.insert(
            (named.host.clone(), named.path.clone()),
            TypedName {
                title: named.title.clone(),
                from: String::new(),
                started: None,
                listed_as: String::new(),
                arrived: Instant::now(),
            },
        );
        self.start_typing(cx);
    }

    /// The name a listed session's row shows now, or `None` when it is not listed.
    fn listed_title(&self, host: Option<&HostId>, path: &Path, cx: &App) -> Option<String> {
        match host {
            None => self
                .sessions
                .iter()
                .find(|session| session.path == path)
                .map(|session| session.title().to_owned()),
            Some(host) => crate::hosts::hosts(cx)
                .read(cx)
                .sessions(host)
                .iter()
                .find(|session| session.path == path)
                .map(|session| session.title().to_owned()),
        }
    }

    /// Starts the animations whose rows are now listed, forgets finished and stale ones,
    /// and runs the repaint loop while any name is being typed.
    pub(super) fn start_typing(&mut self, cx: &mut Context<Self>) {
        if self.typed.is_empty() {
            return;
        }
        let now = Instant::now();
        let mut listed = HashMap::new();
        for (host, path) in self.typed.keys() {
            if let Some(title) = self.listed_title(host.as_ref(), path, cx) {
                listed.insert((host.clone(), path.clone()), title);
            }
        }
        self.typed.retain(|key, typed| {
            if typed.started.is_none() {
                let Some(shown) = listed.get(key) else {
                    // The row never appeared (the conversation was left before pi wrote it).
                    return now.duration_since(typed.arrived) < Duration::from_secs(120);
                };
                typed.from = if *shown == typed.title {
                    String::new()
                } else {
                    shown.clone()
                };
                typed.listed_as.clone_from(shown);
                typed.started = Some(now);
            }
            if !typed.finished(now) {
                return true;
            }
            // Played: kept only while the listing is stale (still what it was at the start,
            // not the new name nor a name the user gave since), and not for long.
            let stale = listed
                .get(key)
                .is_some_and(|shown| *shown == typed.listed_as)
                && typed.listed_as != typed.title;
            stale && now.duration_since(typed.arrived) < Duration::from_secs(30)
        });
        let typing = self
            .typed
            .values()
            .any(|typed| typed.started.is_some() && !typed.finished(now));
        if typing && !self.typing_ticking {
            self.typing_ticking = true;
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(widgets::spinner::FRAME)
                        .await;
                    let more = this.update(cx, |this, cx| {
                        let now = Instant::now();
                        let more = this
                            .typed
                            .values()
                            .any(|typed| typed.started.is_some() && !typed.finished(now));
                        this.typing_ticking = more;
                        if !more {
                            this.start_typing(cx);
                        }
                        cx.notify();
                        more
                    });
                    if !matches!(more, Ok(true)) {
                        break;
                    }
                }
            })
            .detach();
        }
    }

    /// The automatic name being typed out for the session at `path` (on `host`), if any.
    pub(super) fn typed_name(&self, host: Option<&HostId>, path: &Path) -> Option<&str> {
        self.typed
            .get(&(host.cloned(), path.to_path_buf()))
            .map(|typed| typed.title.as_str())
    }

    /// What the row of `session` (on `host`) shows as its name.
    pub(super) fn row_title(&self, host: Option<&HostId>, session: &SessionSummary) -> RowTitle {
        let key = (host.cloned(), session.path.clone());
        let now = Instant::now();
        match self.typed.get(&key) {
            Some(typed) => match typed.started {
                Some(started) if !typed.finished(now) => {
                    let frame = typing::frame(&typed.from, &typed.title, now - started);
                    RowTitle::Typing {
                        text: frame.text.to_owned(),
                        caret: frame.caret,
                    }
                }
                // Played to the end (but not forgotten yet): the name, even if the file
                // listing has not caught up.
                Some(_) => RowTitle::Plain(typed.title.clone()),
                None => RowTitle::Plain(session.title().to_owned()),
            },
            None => RowTitle::Plain(session.title().to_owned()),
        }
    }

    pub(super) fn activity(&self, host: Option<&HostId>, path: &Path) -> Option<Activity> {
        self.activity
            .get(&(host.cloned(), path.to_path_buf()))
            .copied()
    }
}

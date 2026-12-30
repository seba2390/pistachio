//! Settings → General: theme, text size, Code colors, notifications, updates and the log file.

use super::*;
use gpui_kit::component::UiText as _;
use i18n::tr;

impl SettingsView {
    pub(super) fn general_page(&self, weak: &WeakEntity<Self>) -> SettingPage {
        let weak = weak.clone();
        SettingPage::new(tr!("General"))
            .icon(IconName::Settings)
            .topics(["preferences", "options"])
            .default_open(true)
            .group(
                SettingGroup::new()
                    .title(tr!("Appearance"))
                    .topics(["look", "design", "style", "display", "screen"])
                    .item(
                        SettingItem::new(tr!("Language"), crate::settings::language::field())
                            .topics([
                                "translation",
                                "locale",
                                "Español",
                                "Português",
                                "Français",
                                "Deutsch",
                                "日本語",
                                "中文",
                                "हिन्दी",
                                "Bahasa Indonesia",
                                "বাংলা",
                                "العربية",
                            ]),
                    )
                    .item(
                        SettingItem::new(
                            tr!("Theme"),
                            if widgets::marks::enabled() {
                                demo_theme_field()
                            } else {
                                SettingField::dropdown(
                                    options(&[
                                        ("system", tr!("Follow system")),
                                        ("light", tr!("Light")),
                                        ("dark", tr!("Dark")),
                                    ]),
                                    |cx| {
                                        match cx.global::<AppSettings>().theme {
                                            ThemeChoice::System => "system",
                                            ThemeChoice::Light => "light",
                                            ThemeChoice::Dark => "dark",
                                        }
                                        .into()
                                    },
                                    |value, cx| {
                                        let theme = match value.as_ref() {
                                            "light" => ThemeChoice::Light,
                                            "dark" => ThemeChoice::Dark,
                                            _ => ThemeChoice::System,
                                        };
                                        AppSettings::update(cx, |s| s.theme = theme);
                                    },
                                )
                            },
                        )
                        .keywords(["dark mode", "light mode", "follow system"])
                        .topics([
                            "night",
                            "black",
                            "white",
                            "brightness",
                            "contrast",
                            "color scheme",
                            "eyes",
                            "night mode",
                            "bright",
                            "background",
                            "colors",
                            "appearance",
                            "system theme",
                            "glare",
                        ]),
                    )
                    .item(
                        SettingItem::new(tr!("Code colors"), code_colors_field(weak.clone()))
                            .description(tr!(
                                "Syntax colors for code in chat, skills and models.json. \
                             Each has a light and a dark variant."
                            ))
                            .topics([
                                "syntax highlighting",
                                "palette",
                                "programming",
                                "theme",
                                "syntax",
                                "colour scheme",
                                "Monokai",
                                "Solarized",
                                "Dracula",
                                "editor theme",
                            ]),
                    )
                    .item(SettingItem::render({
                        let weak = weak.clone();
                        move |_, _, cx| {
                            let hovered = weak
                                .upgrade()
                                .and_then(|view| view.read(cx).code_colors_hover);
                            let chosen = cx.global::<AppSettings>().code_colors;
                            code_colors_preview(hovered.unwrap_or(chosen), cx)
                        }
                    }))
                    .item(
                        SettingItem::new(tr!("Working indicator"), indicator_field(weak.clone()))
                            .description(tr!(
                                "How a working agent is shown in the chat and the sidebar."
                            ))
                            .topics([
                                "spinner",
                                "loading",
                                "animation",
                                "busy",
                                "progress",
                                "thinking",
                                "dots",
                                "throbber",
                                "moving",
                                "waiting",
                                "effect",
                            ]),
                    )
                    .item(SettingItem::render({
                        let weak = weak.clone();
                        move |_, _, cx| indicator_preview(&weak, cx)
                    }))
                    .item(
                        SettingItem::new(
                            tr!("Text size"),
                            SettingField::dropdown(
                                options(&TextSize::ALL.map(|size| (size.id(), size.label()))),
                                |cx| cx.global::<AppSettings>().text_size.id().into(),
                                |value, cx| {
                                    let size = TextSize::ALL
                                        .into_iter()
                                        .find(|size| size.id() == value.as_ref())
                                        .unwrap_or_default();
                                    AppSettings::update(cx, |s| s.text_size = size);
                                },
                            ),
                        )
                        .description(tr!("Scales the whole interface."))
                        .topics([
                            "font size",
                            "zoom",
                            "bigger",
                            "larger",
                            "smaller",
                            "readability",
                            "eyesight",
                            "accessibility",
                            "magnify",
                            "scale",
                            "scaling",
                            "letters",
                            "tiny",
                            "enlarge",
                            "shrink",
                            "glasses",
                            "typeface",
                            "size of text",
                        ]),
                    ),
            )
            .group(
                SettingGroup::new().title(tr!("Start")).item(
                    SettingItem::new(
                        tr!("Reopen the last session"),
                        hover_switch(
                            "settings-switch-1",
                            tr!("Reopen the last session"),
                            |cx| cx.global::<AppSettings>().reopen_last_session,
                            |on, cx| AppSettings::update(cx, |s| s.reopen_last_session = on),
                        ),
                    )
                    .description(tr!(
                        "Instead of the welcome screen, also for sessions on SSH hosts."
                    ))
                    .topics([
                        "startup",
                        "launch",
                        "boot",
                        "resume",
                        "restore",
                        "continue",
                        "previous",
                        "left off",
                        "yesterday",
                        "remember",
                        "restore tabs",
                        "welcome",
                        "last chat",
                        "recent",
                    ]),
                ),
            )
            .group(
                SettingGroup::new().title(tr!("Chat mode")).item(
                    SettingItem::new(
                        tr!("Compute with Python"),
                        hover_switch(
                            "settings-switch-python",
                            tr!("Compute with Python"),
                            |cx| python_tool::enabled(&cx.global::<AppConfig>().python_dir),
                            |on, cx| {
                                let dir = cx.global::<AppConfig>().python_dir.clone();
                                if let Err(error) = python_tool::set_enabled(&dir, on) {
                                    log::warn!(
                                        "could not save the Python setting in {}: {error}",
                                        dir.display()
                                    );
                                }
                            },
                        ),
                    )
                    .description(tr!(
                        "The model works numbers out in Python instead of estimating them, and \
                             uses it for other small jobs like counting or reformatting text. The \
                             code runs in Monty, a sealed interpreter: no files, network or \
                             programs. Applies from the next message, also in open chats."
                    ))
                    .topics([
                        "calculator",
                        "arithmetic",
                        "statistics",
                        "equations",
                        "programming",
                        "script",
                        "maths",
                        "sums",
                        "algebra",
                        "percentages",
                        "counting",
                        "formula",
                        "numbers",
                        "square root",
                        "plot",
                    ])
                    .keywords(["python", "monty", "calculate", "math", "code"]),
                ),
            )
            .group(
                SettingGroup::new()
                    .title(tr!("Background chats"))
                    .item(
                        SettingItem::new(
                            tr!("Notifications"),
                            hover_switch(
                                "settings-switch-2",
                                tr!("Notifications"),
                                |cx| cx.global::<AppSettings>().background_notifications,
                                |on, cx| {
                                    AppSettings::update(cx, |s| s.background_notifications = on);
                                },
                            ),
                        )
                        .description(tr!(
                            "When a chat working in the background finishes or asks something."
                        ))
                        .topics([
                            "alert",
                            "sound",
                            "popup",
                            "banner",
                            "reminder",
                            "message",
                            "done",
                            "ping",
                            "ring",
                            "disturb",
                            "beep",
                            "ding",
                            "toast",
                            "mute",
                            "silence",
                            "silent",
                            "quiet",
                            "finished",
                            "inform",
                            "interrupt",
                            "notify",
                        ]),
                    )
                    .item(
                        SettingItem::new(
                            if cfg!(target_os = "macos") {
                                tr!("Bounce the Dock icon")
                            } else {
                                tr!("Flash the window")
                            },
                            hover_switch(
                                "settings-switch-3",
                                if cfg!(target_os = "macos") {
                                    tr!("Bounce the Dock icon")
                                } else {
                                    tr!("Flash the window")
                                },
                                |cx| cx.global::<AppSettings>().request_attention,
                                |on, cx| AppSettings::update(cx, |s| s.request_attention = on),
                            ),
                        )
                        .description(tr!("When that happens while Pistachio is not in front."))
                        .topics([
                            "alert",
                            "attention",
                            "notification",
                            "flash",
                            "icon",
                            "bounce",
                            "jump",
                            "taskbar",
                            "notify",
                        ]),
                    ),
            )
            .group(
                SettingGroup::new()
                    .title(tr!("Updates"))
                    .item(
                        SettingItem::new(
                            tr!("Check for updates when Pistachio opens"),
                            hover_switch(
                                "settings-switch-4",
                                tr!("Check for updates when Pistachio opens"),
                                |cx| cx.global::<AppSettings>().check_for_updates,
                                |on, cx| AppSettings::update(cx, |s| s.check_for_updates = on),
                            ),
                        )
                        .description(tr!(
                            "Asks GitHub for the latest release (no personal data is sent). \
                             You are asked before anything is downloaded."
                        ))
                        .topics([
                            "upgrade",
                            "new version",
                            "install",
                            "patch",
                            "privacy",
                            "latest",
                            "release",
                            "outdated",
                            "update",
                            "updater",
                            "changelog",
                            "newest",
                            "old version",
                            "GitHub release",
                        ]),
                    )
                    .item(SettingItem::render(move |_, _, cx| {
                        let weak = weak.clone();
                        h_flex()
                            .w_full()
                            .justify_between()
                            .child(
                                div()
                                    .text_ui()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("Pistachio {}", updates::CURRENT_VERSION)),
                            )
                            .child(
                                Button::new("check-updates-now")
                                    .small()
                                    .label(tr!("Check now"))
                                    .on_click(move |_, _, cx| {
                                        let _ = weak.update(cx, |_, cx| {
                                            cx.emit(SettingsEvent::CheckForUpdates);
                                        });
                                    }),
                            )
                    })),
            )
            .group(
                SettingGroup::new()
                    .title(tr!("Log file"))
                    .item(
                        SettingItem::new(
                            tr!("Keep a log file"),
                            hover_switch(
                                "settings-switch-log",
                                tr!("Keep a log file"),
                                |cx| cx.global::<AppSettings>().keep_log,
                                |on, cx| {
                                    AppSettings::update(cx, |s| s.keep_log = on);
                                    crate::app::logfile::set_enabled(on);
                                },
                            ),
                        )
                        .description(tr!(
                            "Notes errors and events, like pi stopping or an SSH connection \
                             dropping, to help find out what went wrong. Never your messages, \
                             files or passwords. It stays on this computer: Pistachio sends it \
                             nowhere. Turning it off deletes it."
                        ))
                        .topics([
                            "debug",
                            "crash",
                            "bug",
                            "problem",
                            "failure",
                            "diagnostics",
                            "troubleshoot",
                            "support",
                            "privacy",
                            "freeze",
                            "broken",
                            "hang",
                            "logs",
                            "logging",
                            "telemetry",
                            "errors",
                            "error report",
                            "feedback",
                            "report a problem",
                            "diagnose",
                            "stack trace",
                            "trace",
                            "not working",
                        ]),
                    )
                    .item(SettingItem::render(|_, _, cx| {
                        let shown = crate::app::logfile::path().map_or_else(String::new, |path| {
                            crate::app::logfile::shown_path(&path)
                        });
                        h_flex()
                            .w_full()
                            .gap_2()
                            .justify_between()
                            .child(
                                div()
                                    .min_w_0()
                                    .text_ui()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(shown),
                            )
                            .child(
                                Button::new("show-log-file")
                                    .small()
                                    .label(i18n::of(crate::app::logfile::SHOW_LABEL))
                                    .disabled(!cx.global::<AppSettings>().keep_log)
                                    .on_click(|_, _, cx| crate::app::logfile::reveal(cx)),
                            )
                    })),
            )
    }
}

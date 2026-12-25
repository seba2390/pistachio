//! Files: the folders tools keep their things in, and those the user allowed.

use super::lists::{add_button, list_card, remove_button};
use super::*;
use i18n::tr;

/// What a folder may be used for: an icon and its word, greyed out while off. A click turns it
/// on or off.
fn access(id: SharedString, icon: Icon, label: &'static str, on: bool, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let (foreground, muted, hover) = (
        theme.foreground,
        theme.muted_foreground,
        theme.secondary_hover,
    );
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap_1()
        .px_1p5()
        .py_0p5()
        .rounded_md()
        .cursor_pointer()
        .text_sm()
        .hover(move |style| style.bg(hover))
        .map(|this| {
            if on {
                this.text_color(foreground)
            } else {
                this.text_color(muted).opacity(0.45)
            }
        })
        .child(icon.small())
        .child(label)
        .tooltip(move |window, cx| {
            let tip = if on {
                tr!("{label}: on (click to turn off)")
            } else {
                tr!("{label}: off (click to turn on)")
            };
            component::tooltip::Tooltip::new(tip).build(window, cx)
        })
}

/// Which list of folders a row belongs to.
#[derive(Clone, Copy)]
enum Folders {
    /// The tool folders (until changed, what this computer has).
    Tools,
    Allowed,
}

impl Folders {
    fn key(self) -> &'static str {
        match self {
            Self::Tools => "tools",
            Self::Allowed => "allowed",
        }
    }

    /// The list as shown.
    fn entries(self, cx: &App) -> Vec<sandbox::Allowed> {
        read(cx, |s| match self {
            Self::Tools => s.settings.tool_list(&sandbox::Context::current(), true),
            Self::Allowed => s.settings.allowed.clone(),
        })
    }

    /// Changes the list (the tool folders become the user's own from the first change).
    fn change(self, cx: &mut App, f: impl FnOnce(&mut Vec<sandbox::Allowed>)) {
        change(cx, |settings| match self {
            Self::Tools => {
                let mut list = settings.tool_list(&sandbox::Context::current(), true);
                f(&mut list);
                settings.tools = Some(list);
            }
            Self::Allowed => f(&mut settings.allowed),
        });
    }
}

/// The rows of a list of folders: the path, Read and Write to turn on and off (no reading means no
/// writing; writing needs reading) and the trash can.
fn folder_rows(list: Folders, cx: &App) -> Vec<AnyElement> {
    let theme = cx.theme();
    let (muted, mono) = (theme.muted_foreground, theme.mono_font_family.clone());
    list.entries(cx)
        .into_iter()
        .enumerate()
        .map(|(index, entry)| {
            let id = |what: &str| SharedString::from(format!("{}-{index}-{what}", list.key()));
            let read_on = entry.read;
            let write_on = entry.write && entry.read;
            let read = access(
                id("read"),
                Icon::new(IconName::Eye),
                tr!("Read" in "permission"),
                read_on,
                cx,
            )
            .on_click(move |_, _, cx| {
                list.change(cx, |entries| {
                    if let Some(entry) = entries.get_mut(index) {
                        entry.read = !read_on;
                        // No reading, no writing.
                        if read_on {
                            entry.write = false;
                        }
                    }
                });
            });
            let write = access(
                id("write"),
                Icon::from(AppIcon::Pencil),
                tr!("Write" in "permission"),
                write_on,
                cx,
            )
            .on_click(move |_, _, cx| {
                list.change(cx, |entries| {
                    if let Some(entry) = entries.get_mut(index) {
                        entry.write = !write_on;
                        // Writing needs reading.
                        if !write_on {
                            entry.read = true;
                        }
                    }
                });
            });
            let remove =
                remove_button(id("remove"), entry.path.clone(), cx).on_click(move |_, _, cx| {
                    list.change(cx, |entries| {
                        if index < entries.len() {
                            entries.remove(index);
                        }
                    });
                });
            h_flex()
                .w_full()
                .gap_2()
                .child(Icon::new(IconName::Folder).small().text_color(muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .font_family(mono.clone())
                        .when(!read_on, |this| this.text_color(muted))
                        .child(entry.path.clone()),
                )
                .child(h_flex().flex_none().gap_1().child(read).child(write))
                .child(remove)
                .into_any_element()
        })
        .collect()
}

/// The centred "+" that asks for folders to add to `list` (readable; Write is a click away).
fn add_folders(list: Folders, id: &'static str) -> AnyElement {
    let add = add_button(id, tr!("Add a folder")).on_click(move |_, _, cx| {
        pick(false, tr!("Add"), cx, move |paths, cx| {
            list.change(cx, |entries| {
                for path in paths {
                    crate::pi::security::add_to(entries, sandbox::Allowed::new(path, false));
                }
            });
        });
    });
    h_flex()
        .w_full()
        .justify_center()
        .child(add)
        .into_any_element()
}

/// The folders where tools keep their programs, settings and caches, while that is on.
pub(super) fn tool_folders(cx: &mut App) -> AnyElement {
    if !read(cx, |s| s.settings.tool_folders) {
        return div().into_any_element();
    }
    let rows = folder_rows(Folders::Tools, cx);
    list_card(
        "sandbox-tools",
        tr!("Tool folders"),
        tr!(
            "Found on this computer. Caches can be written, so builds and installs work; programs and \
         settings only read. git's settings (~/.gitconfig, ~/.config/git) are always readable."
        ),
        rows,
        tr!("No tool folders"),
        add_folders(Folders::Tools, "tools-add"),
        cx,
    )
}

/// The folders outside the project the agent may use.
pub(super) fn allowed_folders(cx: &mut App) -> AnyElement {
    let rows = folder_rows(Folders::Allowed, cx);
    list_card(
        "sandbox-allowed",
        tr!("Allowed folders"),
        tr!(
            "Folders outside the session's folder the agent may read, or also write. Keys and logins \
         (~/.ssh, ~/.aws, ~/.gnupg, pi's own and others) stay hidden even inside an allowed \
         folder."
        ),
        rows,
        tr!("No folders yet"),
        add_folders(Folders::Allowed, "allowed-add"),
        cx,
    )
}

/// Asks for folders (or files) and passes them on.
fn pick(
    files: bool,
    prompt: &'static str,
    cx: &mut App,
    chosen: impl FnOnce(Vec<String>, &mut App) + 'static,
) {
    let paths = cx.prompt_for_paths(PathPromptOptions {
        files,
        directories: true,
        multiple: true,
        prompt: Some(prompt.into()),
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = paths.await {
            let paths = paths.iter().map(|path| tilde(path)).collect();
            cx.update(|cx| chosen(paths, cx));
        }
    })
    .detach();
}

//! SSH UI: the device status dot, the add-host dialog, the connect / folder-browser dialog,
//! the host manager, the saved connections in Settings and ssh's password / passphrase prompts. The connection logic itself lives
//! in [`crate::hosts`] and the `remote` crate.

mod add_host;
mod connect;
mod edit_host;
mod host_form;
mod host_view;
mod manage;
mod prompt;
mod saved_hosts;

pub use add_host::{AddHost, AddHostEvent};
pub use connect::{ConnectFlow, ConnectFlowEvent};
pub use edit_host::{EditHost, EditHostEvent};
pub use host_view::{HostView, HostViewEvent};
pub use manage::{ManageHosts, ManageHostsEvent};
pub use prompt::open_prompt;
pub use saved_hosts::{SavedHostAction, confirm_remove_host, open_rename_host, saved_hosts};

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

use crate::hosts::HostStatus;
use crate::theme::palette;

/// The small status light: green connected, amber connecting / needs attention, red failed,
/// grey not connected.
pub fn status_dot(status: Option<&HostStatus>, cx: &App) -> Div {
    let colors = palette(cx);
    let color = match status {
        // `None` is "This computer": always available.
        None | Some(HostStatus::Connected) => colors.success,
        Some(
            HostStatus::Connecting
            | HostStatus::Installing { .. }
            | HostStatus::NeedsTrust { .. }
            | HostStatus::KeyChanged
            | HostStatus::MissingPi { .. },
        ) => colors.warning,
        Some(HostStatus::Failed(_)) => colors.error,
        Some(HostStatus::Idle) => cx.theme().muted_foreground.opacity(0.5),
    };
    crate::ui::light(color)
}

/// macOS' Local Network settings, where Pistachio is allowed to reach devices nearby.
const LOCAL_NETWORK_SETTINGS: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_LocalNetwork";

/// Why connecting to `label` failed (`message`), laid out: what happened, what to do, and a
/// "Connect again" button that runs `retry`. When macOS blocks the local network, the way to
/// allow Pistachio, with a button to its settings.
pub fn failure_notice(
    id: impl Into<SharedString>,
    label: &str,
    message: &str,
    retry: impl Fn(&mut Window, &mut App) + 'static,
) -> crate::ui::Notice {
    use gpui_kit::component::Sizable as _;
    use gpui_kit::component::button::Button;
    let id: SharedString = id.into();
    let again = Button::new(SharedString::from(format!("{id}-again")))
        .small()
        .outline()
        .label("Connect again")
        .on_click(move |_, window, cx| retry(window, cx));
    match remote::local_network_detail(message) {
        Some(detail) => crate::ui::Notice::warning("macOS may be blocking the local network")
            .icon(crate::ui::AppIcon::WifiOff)
            .body(format!(
                "Pistachio couldn't reach {label} ({detail}). If it is on, allow Pistachio to \
                 find devices on your local network, then connect again."
            ))
            .path([
                "System Settings",
                "Privacy & Security",
                "Local Network",
                "Pistachio on",
            ])
            .action(
                Button::new(SharedString::from(format!("{id}-settings")))
                    .small()
                    .outline()
                    .icon(crate::ui::AppIcon::ExternalLink)
                    .label("Open Local Network settings")
                    .on_click(|_, _, cx| cx.open_url(LOCAL_NETWORK_SETTINGS)),
            )
            .action(again),
        None => crate::ui::Notice::error(format!("Couldn't connect to {label}"))
            .body(message.to_owned())
            .action(again),
    }
}

/// A one-line explanation of a status, for tooltips.
pub fn status_text(status: &HostStatus) -> SharedString {
    match status {
        HostStatus::Idle => "Not connected".into(),
        HostStatus::Connecting => "Connecting…".into(),
        HostStatus::Connected => "Connected".into(),
        HostStatus::NeedsTrust { .. } => "Unknown host key: confirm it to connect".into(),
        HostStatus::Installing { step } => format!("Setting up pi: {step}…").into(),
        HostStatus::KeyChanged => "The host key has changed: check it to connect".into(),
        HostStatus::MissingPi { error: None } => {
            "Connected; pi will be installed when you use it".into()
        }
        HostStatus::MissingPi { error: Some(error) } => error.clone(),
        HostStatus::Failed(message) => message.clone(),
    }
}

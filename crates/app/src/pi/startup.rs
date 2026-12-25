//! The startup model and thinking level in pi's `settings.json` on this computer, for the
//! pi & models page.

use i18n::tr;
use std::path::{Path, PathBuf};

use gpui_kit::*;
use pi_config::settings::StartupDefaults;

/// The startup model and thinking level in pi's `settings.json` on this computer.
pub(crate) struct PiStartupState {
    pub(crate) path: Option<PathBuf>,
    pub(crate) defaults: StartupDefaults,
    pub(crate) error: Option<String>,
}

impl Global for PiStartupState {}

pub(crate) fn startup_model(cx: &App) -> String {
    let defaults = &cx.global::<PiStartupState>().defaults;
    match (&defaults.provider, &defaults.model) {
        (Some(provider), Some(model)) => format!("{provider}/{model}"),
        _ => String::new(),
    }
}

fn pi_settings_path() -> Option<PathBuf> {
    pi_sessions::agent_dir().map(|agent| agent.join("settings.json"))
}

pub(crate) fn load_pi_startup(cx: &mut App) {
    let path = pi_settings_path();
    let text = path
        .as_deref()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default();
    let state = match pi_config::settings::startup_defaults(&text) {
        Ok(defaults) => PiStartupState {
            path,
            defaults,
            error: None,
        },
        Err(error) => PiStartupState {
            path: None,
            defaults: StartupDefaults::default(),
            error: Some(tr!("pi's {error}; fix the file to change these here.")),
        },
    };
    cx.set_global(state);
}

/// Changes the startup defaults and writes them into pi's `settings.json`, keeping everything
/// else in the file (read again right before writing, in case pi changed it meanwhile).
pub(crate) fn update_pi_startup(cx: &mut App, f: impl FnOnce(&mut StartupDefaults)) {
    let state = cx.global_mut::<PiStartupState>();
    let before = state.defaults.clone();
    f(&mut state.defaults);
    if state.defaults == before {
        return;
    }
    let Some(path) = state.path.clone() else {
        return;
    };
    let defaults = state.defaults.clone();
    crate::app::persist::save_in_background(cx, path, move |path| {
        write_pi_settings(path, &defaults)
    });
}

fn write_pi_settings(path: &Path, defaults: &StartupDefaults) -> std::io::Result<()> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    let updated = pi_config::settings::with_startup_defaults(&text, defaults)
        .map_err(std::io::Error::other)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.pistachio-tmp");
    std::fs::write(&tmp, updated)?;
    #[cfg(unix)]
    if let Ok(meta) = std::fs::metadata(path) {
        std::fs::set_permissions(&tmp, meta.permissions())?;
    }
    std::fs::rename(tmp, path)
}

//! Web search's settings (`config.json`) and choosing its service, SearXNG included: what
//! the Web search page and its sections change.

use i18n::tr;
use std::path::PathBuf;

use deepsearch::config::{BackendKind, Config as WebConfig};
use gpui_kit::*;
use searxng::{Installed, Probe};

use super::local_search;
use crate::app::config::AppConfig;
use crate::pi::search_server::{Running, search_server};

/// Web search's `config.json`, loaded when the page opens.
pub(super) struct WebSearchState {
    pub(super) dir: Option<PathBuf>,
    pub(super) config: WebConfig,
    pub(super) error: Option<String>,
    /// SearXNG was just chosen and may have to be set up first.
    pub(super) choosing: Option<Choosing>,
}

impl Global for WebSearchState {}

/// Choosing SearXNG instead of `before`, which comes back when it is not set up after all.
pub(super) struct Choosing {
    pub(super) before: BackendKind,
    /// The user was asked whether to download it.
    pub(super) asked: bool,
}

pub(super) fn backend_value(backend: BackendKind) -> &'static str {
    match backend {
        BackendKind::Duckduckgo => "duckduckgo",
        BackendKind::Searxng => "searxng",
        BackendKind::Brave => "brave",
        BackendKind::Tavily => "tavily",
    }
}

pub(super) fn web_config(cx: &App) -> &WebConfig {
    &cx.global::<WebSearchState>().config
}

/// Makes chats search with `backend`. SearXNG may have to be set up for that: [`offer_searxng`].
pub(super) fn choose_service(backend: BackendKind, cx: &mut App) {
    let before = web_config(cx).backend;
    // Also when it was chosen before: it may not be set up.
    let choosing = (backend == BackendKind::Searxng).then_some(Choosing {
        before,
        asked: false,
    });
    cx.global_mut::<WebSearchState>().choosing = choosing;
    if backend == BackendKind::Searxng {
        // What answered the last time it was chosen may have changed.
        search_server(cx).update(cx, |server, _| server.forget_probe());
    }
    update_web(cx, |config| config.backend = backend);
}

/// Once it is known that the SearXNG just chosen cannot be used: uses the one that is installed
/// on this computer, or asks whether to download it.
pub(super) fn offer_searxng(window: &mut Window, cx: &mut App) {
    let state = cx.global::<WebSearchState>();
    let Some(choosing) = &state.choosing else {
        return;
    };
    if choosing.asked || state.config.backend != BackendKind::Searxng {
        return;
    }
    let installed = search_server(cx).read(cx).installed() != Installed::No;
    if !local_search::is_local(cx) {
        match local_search::probed(cx) {
            None => return,
            Some(Probe::Ready) => return keep_service(cx),
            Some(_) => {}
        }
    }
    if searxng::catalog::platform().is_some() && installed {
        keep_service(cx);
        return local_search::use_local(cx);
    }
    if let Some(choosing) = &mut cx.global_mut::<WebSearchState>().choosing {
        choosing.asked = true;
    }
    if searxng::catalog::platform().is_some() {
        local_search::open_setup(window, cx);
    } else {
        local_search::open_address_dialog(window, cx);
    }
}

/// The SearXNG just chosen is set up.
pub(super) fn keep_service(cx: &mut App) {
    cx.global_mut::<WebSearchState>().choosing = None;
}

/// The user did not set up the SearXNG they just chose: the service from before searches again.
pub(super) fn go_back_to_previous_service(cx: &mut App) {
    let state = cx.global_mut::<WebSearchState>();
    if let Some(choosing) = state.choosing.take() {
        let missing = is_missing(cx);
        update_web(cx, |config| {
            config.backend = match choosing.before {
                // It was chosen already, and is not wanted after all.
                BackendKind::Searxng if missing => BackendKind::Duckduckgo,
                before => before,
            };
            config.searxng.local &= !missing;
        });
    }
}

/// [`go_back_to_previous_service`], also when the page it was chosen on is gone.
pub(super) fn download_cancelled(cx: &mut App) {
    go_back_to_previous_service(cx);
    if is_missing(cx) {
        update_web(cx, |config| {
            config.backend = BackendKind::Duckduckgo;
            config.searxng.local = false;
        });
    }
}

/// Chats are to search with the SearXNG on this computer, and there is none.
fn is_missing(cx: &App) -> bool {
    local_search::is_local(cx) && search_server(cx).read(cx).installed() == Installed::No
}

/// Checks the SearXNG that is used, now or after a change of the settings: whether the address
/// answers, or what state the one on this computer is in. That one stops when it is not used.
pub(super) fn check_searxng(opened: bool, cx: &mut App) {
    let config = web_config(cx);
    let used = config.backend == BackendKind::Searxng;
    let (local, url) = (config.searxng.local, config.searxng.url.clone());
    search_server(cx).update(cx, |server, cx| {
        if opened {
            server.refresh(cx);
        }
        if used && !local {
            server.probe(&url, opened, cx);
        }
        if !(used && local) && matches!(server.running(), Running::Here(_)) {
            server.stop(cx);
        }
    });
}

pub(super) fn load_web_search(cx: &mut App) {
    let dir = cx.global::<AppConfig>().deepsearch_dir.clone();
    let (config, error) = match deepsearch::config::load(&dir) {
        Ok((config, _)) => (config, None),
        Err(error) => (
            WebConfig::default(),
            Some(tr!("{error}; changes are not saved.")),
        ),
    };
    let dir = error.is_none().then_some(dir);
    cx.set_global(WebSearchState {
        dir,
        config,
        error,
        choosing: None,
    });
}

/// Changes web search's settings and saves them (unless the file could not be read: then
/// saving would replace what the user wrote).
pub(super) fn update_web(cx: &mut App, f: impl FnOnce(&mut WebConfig)) {
    let state = cx.global_mut::<WebSearchState>();
    let before = state.config.clone();
    f(&mut state.config);
    if state.config == before {
        return;
    }
    let Some(dir) = state.dir.clone() else { return };
    let config = state.config.clone();
    let path = dir.join(deepsearch::config::CONFIG_FILE);
    crate::app::persist::save_in_background(cx, path, move |_| {
        deepsearch::config::save(&dir, &config).map_err(std::io::Error::other)
    });
}

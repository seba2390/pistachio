//! Whether the model servers one runs oneself answer, for the lights in the model picker: a
//! model in pi's `models.json` whose address is on this computer or another device of one's
//! own (not an online service) gets a light, yellow while it is being checked, then green
//! when its server answers or red when it doesn't.
//!
//! Opening the picker checks again ([`check`]), unless a check is recent. Addresses are as pi
//! sees them: for a session on an SSH host, its `models.json` and its network.

use i18n::tr;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use gpui_kit::{App, Global, Hsla};
use pi_config::server::{self, Location};
use remote::HostId;

use crate::models::dialog::probe;
use crate::pi::place::PiPlace;

/// A result this recent stands; an older one is checked again when the picker opens.
const FRESH: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Light {
    Checking,
    Answers,
    Silent,
}

impl Light {
    pub fn color(self, cx: &App) -> Hsla {
        let colors = widgets::theme::palette(cx);
        match self {
            Self::Checking => colors.warning,
            Self::Answers => colors.success,
            Self::Silent => colors.error,
        }
    }

    pub fn describe(self) -> &'static str {
        match self {
            Self::Checking => tr!("checking the connection"),
            Self::Answers => tr!("connected"),
            Self::Silent => tr!("not connected"),
        }
    }
}

/// Where pi runs (`None`: this computer), and a model's qualified id (`provider/model`).
type Key = (Option<HostId>, String);

#[derive(Default)]
pub struct ModelLights {
    /// Each self-hosted model's address.
    urls: HashMap<Key, String>,
    /// Each address's light, and when it was last set.
    lights: HashMap<(Option<HostId>, String), (Light, Instant)>,
    /// Places with a check under way.
    checking: HashSet<Option<HostId>>,
}

impl Global for ModelLights {}

/// The light of model `qualified_id` for pi on `host`; `None` for a model not hosted by
/// oneself (or not checked yet).
pub fn light(host: Option<&HostId>, qualified_id: &str, cx: &App) -> Option<Light> {
    let this = cx.try_global::<ModelLights>()?;
    let url = this.urls.get(&(host.cloned(), qualified_id.to_owned()))?;
    this.lights
        .get(&(host.cloned(), url.clone()))
        .map(|(light, _)| *light)
}

/// Checks the self-hosted models of pi on `host` (or this computer), in the background.
pub fn check(host: Option<HostId>, cx: &mut App) {
    let Some(place) = PiPlace::for_host(host.as_ref(), cx) else {
        return;
    };
    let this = cx.default_global::<ModelLights>();
    if !this.checking.insert(host.clone()) {
        return;
    }
    cx.spawn(async move |cx| {
        let path = place.agent_path("models.json");
        let urls = cx
            .background_executor()
            .spawn({
                let place = place.clone();
                async move { self_hosted(&place, &path) }
            })
            .await;
        // The addresses not checked lately turn yellow while they are.
        let stale: Vec<String> = cx.update(|cx| {
            let this = cx.default_global::<ModelLights>();
            this.urls.retain(|(place, _), _| *place != host);
            for (model, url) in &urls {
                this.urls.insert((host.clone(), model.clone()), url.clone());
            }
            let mut stale: Vec<String> = urls
                .values()
                .filter(|url| {
                    this.lights
                        .get(&(host.clone(), (*url).clone()))
                        .is_none_or(|(light, at)| *light == Light::Checking || at.elapsed() > FRESH)
                })
                .cloned()
                .collect();
            stale.sort();
            stale.dedup();
            for url in &stale {
                this.lights.insert(
                    (host.clone(), url.clone()),
                    (Light::Checking, Instant::now()),
                );
            }
            cx.refresh_windows();
            stale
        });
        let checks = stale.into_iter().map(|url| {
            let place = place.clone();
            let host = host.clone();
            cx.spawn(async move |cx| {
                let answers = cx
                    .background_executor()
                    .spawn({
                        let url = url.clone();
                        async move { probe::answers(&place, &url) }
                    })
                    .await;
                let light = if answers {
                    Light::Answers
                } else {
                    Light::Silent
                };
                cx.update(|cx| {
                    cx.default_global::<ModelLights>()
                        .lights
                        .insert((host, url), (light, Instant::now()));
                    cx.refresh_windows();
                });
            })
        });
        // Spawned at once, so they run together.
        for check in checks.collect::<Vec<_>>() {
            check.await;
        }
        cx.update(|cx| {
            cx.default_global::<ModelLights>().checking.remove(&host);
        });
    })
    .detach();
}

/// The self-hosted models in the `models.json` at `path` there: qualified id → address.
fn self_hosted(place: &PiPlace, path: &str) -> HashMap<String, String> {
    let Ok(Some(text)) = place.read(path) else {
        return HashMap::new();
    };
    let Ok(file) = pi_config::ModelsFile::parse(&text) else {
        return HashMap::new();
    };
    addresses(&file.providers())
}

fn addresses(providers: &[pi_config::ProviderInfo]) -> HashMap<String, String> {
    let mut urls = HashMap::new();
    for provider in providers.iter().filter(|p| p.built_in().is_none()) {
        for model in &provider.models {
            let Some(url) = model.base_url.as_ref().or(provider.base_url.as_ref()) else {
                continue;
            };
            if server::location(url) != Location::Online {
                urls.insert(format!("{}/{}", provider.id, model.spec.id), url.clone());
            }
        }
    }
    urls
}

#[cfg(test)]
mod tests {
    use super::addresses;

    #[test]
    fn lights_only_self_hosted_models() {
        let file = pi_config::ModelsFile::parse(
            r#"{"providers": {
                "spark": {"baseUrl": "http://192.168.1.89:8000/v1", "api": "openai-completions",
                          "models": [{"id": "qwen"},
                                     {"id": "inkling", "baseUrl": "http://192.168.1.89:8001/v1"}]},
                "here": {"baseUrl": "http://localhost:8080/v1", "api": "openai-completions",
                         "models": [{"id": "small"}]},
                "router": {"baseUrl": "https://openrouter.ai/api/v1", "api": "openai-completions",
                           "models": [{"id": "big"}]}
            }}"#,
        )
        .unwrap();
        let urls = addresses(&file.providers());
        assert_eq!(urls["spark/qwen"], "http://192.168.1.89:8000/v1");
        assert_eq!(urls["spark/inkling"], "http://192.168.1.89:8001/v1");
        assert_eq!(urls["here/small"], "http://localhost:8080/v1");
        assert!(!urls.contains_key("router/big"));
    }
}

//! What Pistachio knows of the models an online service offers but doesn't describe.
//!
//! `TokenRouter` lists only model IDs: no context, longest answer, pictures or thinking, and it
//! doesn't document how its chat completions take thinking. Asking the models would spend the
//! user's money, so `tokenrouter.json` is written ahead of time from free, public sources by
//! `script/update-tokenrouter.py`, which says where each fact comes from.

use std::sync::OnceLock;

use serde_json::Value;

use crate::server::Offer;

/// What is known of one model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub context_window: Option<u64>,
    pub max_tokens: Option<u64>,
    pub reasoning: bool,
    pub images: bool,
    /// pi's `compat` for its thinking, when the default (`reasoning_effort` as `OpenAI` takes it) is wrong.
    pub compat: Option<Value>,
    /// pi's `thinkingLevelMap`: the levels it takes, by the names it takes them.
    pub level_map: Option<Value>,
}

fn tokenrouter() -> &'static [(String, Known)] {
    static MODELS: OnceLock<Vec<(String, Known)>> = OnceLock::new();
    MODELS.get_or_init(|| read(include_str!("../tokenrouter.json")))
}

fn read(text: &str) -> Vec<(String, Known)> {
    let value: Value = serde_json::from_str(text).unwrap_or_default();
    let models = value.get("models").and_then(Value::as_array);
    models
        .into_iter()
        .flatten()
        .filter_map(|model| {
            let model = model.as_object()?;
            let id = model.get("id")?.as_str()?.to_owned();
            let number = |key: &str| model.get(key).and_then(Value::as_u64);
            let flag = |key: &str| model.get(key).and_then(Value::as_bool).unwrap_or(false);
            let object = |key: &str| model.get(key).filter(|value| value.is_object()).cloned();
            Some((
                id,
                Known {
                    context_window: number("contextWindow"),
                    max_tokens: number("maxTokens"),
                    reasoning: flag("reasoning"),
                    images: flag("images"),
                    compat: object("compat"),
                    level_map: object("thinkingLevelMap"),
                },
            ))
        })
        .collect()
}

/// What is known of `model` at the service `service` (a [`crate::providers::Service`] id).
pub fn known(service: &str, model: &str) -> Option<&'static Known> {
    let models = match service {
        "tokenrouter" => tokenrouter(),
        _ => return None,
    };
    models
        .iter()
        .find(|(id, _)| id == model)
        .map(|(_, known)| known)
}

/// Fills in what `service`'s list leaves out of `offer`.
pub fn fill(service: &str, offer: &mut Offer) {
    for model in &mut offer.models {
        let Some(known) = known(service, &model.id) else {
            continue;
        };
        model.context_window = model.context_window.or(known.context_window);
        model.max_tokens = model.max_tokens.or(known.max_tokens);
        model.reasoning = model.reasoning.or(Some(known.reasoning));
        model.images = model.images.or(Some(known.images));
    }
}

/// The `compat` and `thinkingLevelMap` to save for `model` at `service`: `None` when nothing is
/// known of it, and both `None` when it doesn't think.
pub fn thinking(
    service: &str,
    model: &str,
    reasoning: bool,
) -> Option<(Option<Value>, Option<Value>)> {
    let known = known(service, model)?;
    if !reasoning {
        return Some((None, None));
    }
    Some((known.compat.clone(), known.level_map.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::{Kind, OfferedModel};

    #[test]
    fn tokenrouter_s_models_are_known() {
        let models = tokenrouter();
        assert!(models.len() > 50, "only {} models", models.len());
        for (id, known) in models {
            // Thinking off is never sent as "none": TokenRouter refuses it for DeepSeek.
            if let Some(map) = &known.level_map {
                assert!(!map.to_string().contains("\"none\""), "{id}: {map}");
            }
            if known.reasoning {
                assert!(known.level_map.is_some(), "{id} thinks with no levels");
            } else {
                assert_eq!((&known.compat, &known.level_map), (&None, &None), "{id}");
            }
            if let (Some(context), Some(longest)) = (known.context_window, known.max_tokens) {
                assert!(longest < context, "{id}");
            }
        }
    }

    #[test]
    fn deepseek_thinks_its_own_way_on_tokenrouter() {
        let known = known("tokenrouter", "deepseek/deepseek-v4.1-flash-1017-free").unwrap();
        assert!(known.reasoning);
        let compat = known.compat.as_ref().unwrap();
        assert_eq!(compat["thinkingFormat"], "deepseek");
        assert_eq!(compat["requiresReasoningContentOnAssistantMessages"], true);
        // Off is DeepSeek's switch, not hidden.
        let map = known.level_map.as_ref().unwrap();
        assert!(map.get("off").is_none());
        assert_eq!(map["max"], "max");
    }

    #[test]
    fn other_thinking_models_have_no_off_on_tokenrouter() {
        // Nothing known turns their thinking off there: pi doesn't offer it.
        let known = known("tokenrouter", "openai/gpt-5.2").unwrap();
        assert_eq!(known.compat, None);
        assert_eq!(known.level_map.as_ref().unwrap()["off"], Value::Null);
        assert!(known.context_window.is_some());
    }

    #[test]
    fn an_offer_gets_what_is_known() {
        let mut offer = Offer {
            kind: Kind::Other,
            api: "openai-completions",
            models: vec![
                OfferedModel {
                    id: "openai/gpt-5.2".into(),
                    ..OfferedModel::default()
                },
                OfferedModel {
                    id: "nobody/knows".into(),
                    ..OfferedModel::default()
                },
            ],
        };
        fill("tokenrouter", &mut offer);
        assert_eq!(offer.models[0].reasoning, Some(true));
        assert_eq!(offer.models[0].images, Some(true));
        assert!(offer.models[0].context_window.is_some());
        assert_eq!(
            offer.models[1],
            OfferedModel {
                id: "nobody/knows".into(),
                ..OfferedModel::default()
            }
        );
        assert_eq!(thinking("tokenrouter", "nobody/knows", true), None);
        assert_eq!(thinking("elsewhere", "openai/gpt-5.2", true), None);
        assert_eq!(
            thinking("tokenrouter", "openai/gpt-5.2", false),
            Some((None, None))
        );
    }
}

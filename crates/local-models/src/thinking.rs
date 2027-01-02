//! Thinking with a local model: which of pi's thinking levels it has here, and what pi's
//! `models.json` needs so that they reach its chat template.
//!
//! pi sends thinking to an OpenAI-compatible server as `chat_template_kwargs`
//! (`compat.thinkingFormat: "chat-template"`): `enable_thinking`, and for a template that takes
//! one, a `reasoning_effort` from the model's own values ([`Model::thinking_levels`]); levels
//! without a value are marked unsupported in `thinkingLevelMap`, since a template raises on a value
//! it does not know.
//!
//! An engine with [`Engine::thinking_budget`] gets the tokens pi allows for thinking and the
//! effort as fields of the request instead; without a budget the model does not think.

use serde_json::{Map, Value, json};

use crate::catalog::{Engine, Model};

/// pi's thinking levels, lowest first.
pub const LEVELS: [&str; 6] = ["off", "minimal", "low", "medium", "high", "xhigh"];

/// What to write on the model in pi's `models.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct PiThinking {
    /// `compat`: how thinking is sent.
    pub compat: Value,
    /// `thinkingLevelMap`: the value sent for each level, `null` where there is none.
    pub level_map: Value,
    /// Whether the model still thinks with thinking off ([`off_thinks`]).
    pub off_thinks: bool,
}

/// Whether `model` thinks when `engine` runs it: it must, and the engine must pass pi's switch on.
pub fn thinks(model: &Model, engine: &Engine) -> bool {
    model.reasoning == Some(true) && (engine.template_kwargs || engine.thinking_budget)
}

/// Whether `model` has no way to stop thinking: its "off" asks for an effort.
pub fn off_thinks(model: &Model) -> bool {
    model
        .thinking_levels
        .get("off")
        .is_some_and(|value| !matches!(value.as_str(), "off" | "none"))
}

/// The levels pi offers for `model` run by `engine`, lowest first; empty when it does not think.
pub fn levels(model: &Model, engine: &Engine) -> Vec<&'static str> {
    if !thinks(model, engine) {
        return Vec::new();
    }
    if model.thinking_levels.is_empty() {
        return vec!["off", "high"];
    }
    LEVELS
        .into_iter()
        .filter(|level| *level == "off" || model.thinking_levels.contains_key(*level))
        .collect()
}

/// What pi's `models.json` needs on the model; `None` when it does not think here.
pub fn pi_thinking(model: &Model, engine: &Engine) -> Option<PiThinking> {
    if !thinks(model, engine) {
        return None;
    }
    if !engine.template_kwargs {
        return Some(PiThinking {
            compat: json!({
                "thinkingFormat": "openai",
                "supportsReasoningEffort": !model.thinking_levels.is_empty(),
                "thinkingTokenBudgetField": "thinking_budget",
            }),
            level_map: level_map(model),
            off_thinks: off_thinks(model),
        });
    }
    let mut kwargs = Map::new();
    kwargs.insert(
        "enable_thinking".into(),
        json!({"$var": "thinking.enabled"}),
    );
    if !model.thinking_levels.is_empty() {
        let mut effort = json!({"$var": "thinking.effort"});
        if !model.thinking_levels.contains_key("off") {
            // Off is `enable_thinking: false`; an effort would turn it back on.
            effort["omitWhenOff"] = true.into();
        }
        kwargs.insert("reasoning_effort".into(), effort);
    }
    Some(PiThinking {
        compat: json!({"thinkingFormat": "chat-template", "chatTemplateKwargs": kwargs}),
        level_map: level_map(model),
        off_thinks: off_thinks(model),
    })
}

/// pi's `thinkingLevelMap` for `model`: the effort of each level, `null` where it has none.
fn level_map(model: &Model) -> Value {
    let levels = &model.thinking_levels;
    let mut map = Map::new();
    if levels.is_empty() {
        // On or off: pi's highest level turns it on.
        for level in ["minimal", "low", "medium"] {
            map.insert(level.into(), Value::Null);
        }
    }
    for level in LEVELS.into_iter().filter(|_| !levels.is_empty()) {
        match levels.get(level) {
            Some(value) => {
                map.insert(level.into(), value.clone().into());
            }
            // pi leaves xhigh out unless it is mapped; off is always there.
            None if level != "off" && level != "xhigh" => {
                map.insert(level.into(), Value::Null);
            }
            None => {}
        }
    }
    Value::Object(map)
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::catalog;

    fn model(id: &str) -> &'static Model {
        catalog().model(id).unwrap()
    }

    fn engine(id: &str) -> &'static Engine {
        catalog().engine(id).unwrap()
    }

    #[test]
    fn a_switch_is_off_or_on() {
        let (qwen, llama) = (model("qwen3.5-9b"), engine("llama-cpp"));
        assert_eq!(levels(qwen, llama), ["off", "high"]);
        let pi = pi_thinking(qwen, llama).unwrap();
        assert_eq!(
            pi.compat,
            json!({"thinkingFormat": "chat-template",
                   "chatTemplateKwargs": {"enable_thinking": {"$var": "thinking.enabled"}}})
        );
        assert_eq!(
            pi.level_map,
            json!({"minimal": null, "low": null, "medium": null})
        );
    }

    #[test]
    fn efforts_are_the_templates_own() {
        let llama = engine("llama-cpp");
        let bonsai = model("ternary-bonsai-2-27b");
        assert_eq!(levels(bonsai, llama), ["off", "low", "medium", "high"]);
        let pi = pi_thinking(bonsai, llama).unwrap();
        assert_eq!(
            pi.compat["chatTemplateKwargs"]["reasoning_effort"],
            json!({"$var": "thinking.effort", "omitWhenOff": true})
        );
        assert_eq!(
            pi.level_map,
            json!({"minimal": null, "low": "low", "medium": "medium", "high": "xhigh"})
        );
        // Off is an effort of its own.
        let inkling = pi_thinking(model("inkling-2-mini"), llama).unwrap();
        assert_eq!(
            inkling.compat["chatTemplateKwargs"]["reasoning_effort"],
            json!({"$var": "thinking.effort"})
        );
        assert_eq!(inkling.level_map["off"], "none");
        assert!(!pi.off_thinks && !inkling.off_thinks);
        assert!(!off_thinks(model("qwen4-35b-a3b")));
        assert_eq!(inkling.level_map["xhigh"], "xhigh");
    }

    /// Muse Glimmer and `NemoChonk` always think, at their highest or default effort unless told
    /// otherwise: off asks for the least.
    #[test]
    fn off_is_the_least_effort_of_a_model_that_always_thinks() {
        let llama = engine("llama-cpp");
        for id in ["muse-glimmer-1.5-30b", "nemochonk-nano-95b-a7b"] {
            let pi = pi_thinking(model(id), llama).unwrap();
            assert_eq!(
                pi.compat["chatTemplateKwargs"]["reasoning_effort"],
                json!({"$var": "thinking.effort"})
            );
            assert_eq!(pi.level_map["off"], "low", "{id}");
            assert!(pi.off_thinks, "{id}");
        }
        let nemo = model("nemochonk-nano-95b-a7b");
        assert_eq!(levels(nemo, llama), ["off", "low", "high", "xhigh"]);
    }

    /// Millie Runtime takes a budget of tokens and an effort in the request, no template values.
    #[test]
    fn a_budget_turns_thinking_on() {
        let (model, millie) = (model("millie-qwen4-35b-a3b"), engine("millie-runtime"));
        assert!(!millie.template_kwargs && millie.thinking_budget);
        assert_eq!(levels(model, millie), ["off", "low", "high", "xhigh"]);
        let pi = pi_thinking(model, millie).unwrap();
        assert_eq!(
            pi.compat,
            json!({"thinkingFormat": "openai", "supportsReasoningEffort": true,
                   "thinkingTokenBudgetField": "thinking_budget"})
        );
        assert_eq!(
            pi.level_map,
            json!({"off": "off", "minimal": null, "low": "low", "medium": null, "high": "high", "xhigh": "xhigh"})
        );
        assert!(!pi.off_thinks);
    }

    #[test]
    fn no_thinking_where_the_engine_cannot_pass_it_on() {
        let gemma = model("gemma-4-26b-a4b");
        let turbo = engine("turbo-fieldfare");
        assert!(!thinks(gemma, turbo));
        assert_eq!(levels(gemma, turbo), Vec::<&str>::new());
        assert_eq!(pi_thinking(gemma, turbo), None);
    }
}

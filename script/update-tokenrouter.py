#!/usr/bin/env python3
"""Writes what Pistachio knows about TokenRouter's chat models (crates/pi-config/tokenrouter.json).

TokenRouter publishes no context sizes, answer lengths or thinking settings, and asking a model
spends the user's money. So the facts come from free, public sources only:

- TokenRouter's model list (https://api.tokenrouter.com/api/pricing, no key): which models there
  are, and which take the OpenAI chat completions API.
- pi's own catalog (installed with pi): the context, longest answer, pictures, thinking and the
  thinking levels each model supports, mostly from OpenRouter, whose model IDs TokenRouter uses.
- OpenRouter's public model list (https://openrouter.ai/api/v1/models, no key) for models pi's
  catalog doesn't have yet.

A TokenRouter ID that names the same model differently is mapped in ALIASES, each with its
reason. A model found in none of these is left out: Pistachio keeps its defaults for it rather
than guess.

Thinking: TokenRouter doesn't document how chat completions take it. Only DeepSeek's switch is
known to work there (thinking: {"type": "disabled"} stops it; reasoning_effort "none" is
refused), so DeepSeek models get pi's "deepseek" format. Every other thinking model gets the
levels its maker supports and no "off": nothing known to TokenRouter turns its thinking off, and
"none" could be refused.

Usage: script/update-tokenrouter.py [pi's pi-ai/dist/providers/data directory]
Review the diff like code, then run `cargo test -p pi-config services`.
"""

import json
import pathlib
import subprocess
import sys
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "crates/pi-config/tokenrouter.json"

# TokenRouter ID -> the ID it is known by, and why they are the same model.
ALIASES = {
    # TokenRouter's free tier of the same model.
    "deepseek/deepseek-v4.1-flash-1017-free": "deepseek/deepseek-v4.1-flash-1017",
    # MiniMax's faster serving of M2.1 and M2.7: the same models.
    "minimax/minimax-m2.1-highspeed": "minimax/minimax-m2.1",
    # The beta of Grok 4.20, now released under this ID.
    "x-ai/grok-4.20-beta": "x-ai/grok-4.20",
    # Qwen3.5 Flash, whose OpenRouter ID carries its date.
    "qwen/qwen3.5-flash": "qwen/qwen3.5-flash-02-23",
    # A misspelling in TokenRouter's list ("clould").
    "anthropic/claude-sonnet-5.5-clould": "anthropic/claude-sonnet-5.5",
    # ByteDance Seed 2.0 Lite and Mini, dated.
    "seed-2-0-lite-260428": "bytedance-seed/seed-2.0-lite",
    "seed-2-0-mini-260428": "bytedance-seed/seed-2.0-mini",
}


def fetch(url):
    request = urllib.request.Request(url, headers={"User-Agent": "pistachio-update"})
    with urllib.request.urlopen(request, timeout=60) as reply:
        return json.load(reply)


def pi_catalog_dir():
    if len(sys.argv) > 1:
        return pathlib.Path(sys.argv[1])
    root = subprocess.run(["npm", "root", "-g"], capture_output=True, text=True, check=True)
    return (
        pathlib.Path(root.stdout.strip())
        / "@earendil-works/pi-coding-agent/node_modules/@earendil-works/pi-ai/dist/providers/data"
    )


def pi_models(directory):
    """pi's chat models by lowercase ID: OpenRouter's entry first, then the makers' own."""
    found = {}
    files = sorted((path for path in directory.glob("*.json") if not path.name.startswith(".")), key=lambda path: path.stem != "openrouter")
    for path in files:
        for models in json.loads(path.read_text()).values():
            for model in models.values() if isinstance(models, dict) else ():
                if model.get("type", "chat") == "chat":
                    found.setdefault(model["id"].lower(), model)
    return found


def from_pi(model):
    return {
        "contextWindow": model.get("contextWindow"),
        "maxTokens": model.get("maxTokens"),
        "reasoning": bool(model.get("reasoning")),
        "images": "image" in (model.get("input") or []),
        "levels": model.get("thinkingLevelMap"),
    }


def from_openrouter(model):
    return {
        "contextWindow": model.get("context_length"),
        "maxTokens": (model.get("top_provider") or {}).get("max_completion_tokens"),
        "reasoning": "reasoning" in (model.get("supported_parameters") or []),
        "images": "image" in (model.get("architecture") or {}).get("input_modalities", []),
        "levels": None,
    }


def entry(model_id, facts):
    out = {"id": model_id}
    context, longest = facts["contextWindow"], facts["maxTokens"]
    if isinstance(context, int) and context > 0:
        out["contextWindow"] = context
        # A longest answer of most of the context is a catalog's estimate, not the model's
        # limit, and pi asks for that much in every request: leave it to pi's default.
        if isinstance(longest, int) and 0 < longest < context * 0.75:
            out["maxTokens"] = longest
    out["reasoning"] = facts["reasoning"]
    out["images"] = facts["images"]
    if not facts["reasoning"]:
        return out
    # The levels the model supports, by the name it takes them; never "none" for off.
    levels = {
        level: value
        for level, value in (facts["levels"] or {}).items()
        if level != "off"
    }
    if model_id.startswith("deepseek/"):
        out["compat"] = {
            "thinkingFormat": "deepseek",
            "requiresReasoningContentOnAssistantMessages": True,
        }
        if not levels:
            # No known effort levels: thinking is on (high) or off, and no effort is sent.
            out["compat"]["supportsReasoningEffort"] = False
            levels = {"minimal": None, "low": None, "medium": None}
    else:
        levels["off"] = None
    out["thinkingLevelMap"] = levels
    return out


def main():
    pricing = fetch("https://api.tokenrouter.com/api/pricing")["data"]
    chat = sorted(
        model["model_name"]
        for model in pricing
        if "openai" in (model.get("supported_endpoint_types") or [])
        and any(tag.strip().lower() == "text" for tag in (model.get("tags") or "").split(","))
    )
    pi = pi_models(pi_catalog_dir())
    openrouter = {
        model["id"].lower(): model for model in fetch("https://openrouter.ai/api/v1/models")["data"]
    }
    models, missing = [], []
    for model_id in chat:
        known = ALIASES.get(model_id, model_id).lower()
        if known in pi:
            models.append(entry(model_id, from_pi(pi[known])))
        elif known in openrouter:
            models.append(entry(model_id, from_openrouter(openrouter[known])))
        else:
            missing.append(model_id)
    OUT.write_text(json.dumps({"models": models}, indent=1) + "\n")
    print(f"{len(models)} models written to {OUT.relative_to(ROOT)}")
    if missing:
        print("not known anywhere, so left out:", ", ".join(missing))


if __name__ == "__main__":
    main()

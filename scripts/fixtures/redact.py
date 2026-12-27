#!/usr/bin/env python3
"""Turn a raw recording into a fixture that is safe to commit.

usage: redact.py {claude|acp|codex} RAW.ndjson FIXTURE.ndjson --work DIR [--home DIR]
                 [--keep-models]

A recording is NDJSON with one {"dir": "in"|"out"|"err", "line": "..."} per line that
crossed the agent's stdio (see record-claude.py and record-jsonrpc.py).

Redaction keeps the traffic a bridge reads and removes what identifies the machine
it was recorded on: absolute paths become /work and /home/user, stderr is dropped,
and bulky or personal fields the bridges never look at (tool catalogues, account and
billing details, thinking signatures) are cut; of the usage limits only the windows
are kept. It never invents traffic.
"""
import argparse, json, re, sys

parser = argparse.ArgumentParser()
parser.add_argument("dialect", choices=["claude", "acp", "codex"])
parser.add_argument("raw")
parser.add_argument("fixture")
parser.add_argument("--work", required=True, help="working directory used while recording")
parser.add_argument("--home", default=None)
parser.add_argument("--keep-models", action="store_true",
                    help="keep the catalogue of models: the recording was made with a temporary HOME "
                         "and no account, so it names only the agent's own")
args = parser.parse_args()

import os
home = args.home or os.path.expanduser("~")
user = os.path.basename(home)


def scrub_text(text):
    # Where Claude Code writes what background tasks print: under the user's id and
    # the working directory spelled with dashes; inside a nix shell, under its TMPDIR.
    text = re.sub(r"/tmp/(?:nix-shell\.[^/\s\"]+/)?claude-\d+/[^/\s\"]+/", "/tmp/claude/-work/", text)
    text = text.replace(args.work, "/work")
    # Tools print the path without its leading slash in titles.
    text = text.replace(args.work.lstrip("/"), "work")
    text = text.replace(home, "/home/user")
    return text


def scrub(value):
    if isinstance(value, str):
        return scrub_text(value)
    if isinstance(value, list):
        return [scrub(v) for v in value]
    if isinstance(value, dict):
        return {k: scrub(v) for k, v in value.items()}
    return value


def keep(obj, keys):
    return {k: obj[k] for k in keys if k in obj}


def claude(msg):
    kind = msg.get("type")
    if kind == "system" and msg.get("subtype") == "init":
        return keep(msg, ["type", "subtype", "session_id", "cwd", "model", "permissionMode",
                          "claude_code_version", "uuid"])
    if kind == "rate_limit_event":
        info = msg["rate_limit_info"]
        kept = keep(info, ["status", "resetsAt", "rateLimitType", "utilization"])
        if isinstance(info.get("unifiedWindows"), dict):
            kept["unifiedWindows"] = {name: keep(window, ["utilization", "resetsAt", "status"])
                                      for name, window in info["unifiedWindows"].items()}
        return {"type": "rate_limit_event", "rate_limit_info": kept}
    if kind == "control_response" and isinstance(msg.get("response", {}).get("response"), dict) \
            and "rate_limits_available" in msg["response"]["response"]:
        # The answer to get_usage: the plan's windows only, not spending or billing.
        usage = msg["response"]["response"]
        limits = usage.get("rate_limits") or {}
        kept = {name: keep(limits[name], ["utilization", "resets_at"])
                for name in ("five_hour", "seven_day", "seven_day_opus", "seven_day_sonnet")
                if isinstance(limits.get(name), dict)}
        if isinstance(limits.get("model_scoped"), list):
            kept["model_scoped"] = [keep(row, ["display_name", "utilization", "resets_at"])
                                    for row in limits["model_scoped"]]
        if isinstance(limits.get("limits"), list):
            kept["limits"] = [dict(keep(row, ["kind", "percent", "resets_at"]),
                                   scope={"model": keep((row.get("scope") or {}).get("model") or {},
                                                        ["display_name"])})
                              for row in limits["limits"]]
        msg["response"]["response"] = {
            "subscription_type": usage.get("subscription_type"),
            "rate_limits_available": usage.get("rate_limits_available"),
            "rate_limits": kept if usage.get("rate_limits") is not None else None,
        }
        return msg
    if kind == "result":
        out = keep(msg, ["type", "subtype", "is_error", "result", "errors", "stop_reason",
                         "terminal_reason", "num_turns", "session_id", "duration_ms"])
        out["usage"] = keep(msg.get("usage", {}), ["input_tokens", "output_tokens",
                            "cache_creation_input_tokens", "cache_read_input_tokens"])
        out["modelUsage"] = {model: keep(usage, ["contextWindow"])
                             for model, usage in msg.get("modelUsage", {}).items()}
        return out
    if kind == "assistant":
        for block in msg["message"].get("content", []):
            if "signature" in block:
                block["signature"] = "redacted"
    if kind == "stream_event":
        delta = msg["event"].get("delta", {})
        if delta.get("type") == "signature_delta":
            delta["signature"] = "redacted"
        # Tool input streams in fragments that can split a path anywhere; the complete
        # input arrives again in the `assistant` message, which is what bridges read.
        if delta.get("type") == "input_json_delta":
            delta["partial_json"] = ""
        block = msg["event"].get("content_block", {})
        if "signature" in block:
            block["signature"] = "redacted" if block["signature"] else ""
    return msg


def slim_options(options):
    """Config options without the catalogue of models, which names every model of every provider
    the user signed in to: of it only the current choice is kept."""
    if args.keep_models:
        return options
    slim = []
    for option in options if isinstance(options, list) else []:
        option = dict(option)
        if option.get("category") == "model" and isinstance(option.get("options"), list):
            option["options"] = [choice for choice in option["options"]
                                 if isinstance(choice, dict)
                                 and choice.get("value") == option.get("currentValue")]
        option.pop("description", None)
        slim.append(option)
    return slim


def acp(msg):
    result = msg.get("result")
    if isinstance(result, dict):
        for bulky in ("models", "modes"):
            result.pop(bulky, None)
        if "configOptions" in result:
            result["configOptions"] = slim_options(result["configOptions"])
        # The other sessions of the working directory are not this recording's.
        if isinstance(result.get("sessions"), list):
            result.pop("nextCursor", None)
    update = msg.get("params", {}).get("update") if isinstance(msg.get("params"), dict) else None
    # The commands are kept: record with a temporary HOME, or the user's own skills and
    # commands are listed too.
    if isinstance(update, dict) and update.get("sessionUpdate") == "config_option_update":
        update["configOptions"] = slim_options(update.get("configOptions"))
    return msg


CODEX_DROP = {"account/updated", "remoteControl/status/changed",
              "mcpServer/startupStatus/updated", "hook/started", "hook/completed"}


CODEX_LIMITS = ["limitId", "limitName", "primary", "secondary", "planType", "rateLimitReachedType"]


def codex(msg):
    if msg.get("method") in CODEX_DROP:
        return None
    # Usage limits: the windows and the plan, not the account, credits or offers.
    if msg.get("method") == "account/rateLimits/updated":
        msg["params"] = {"rateLimits": keep(msg["params"]["rateLimits"], CODEX_LIMITS)}
    result = msg.get("result")
    if isinstance(result, dict) and "rateLimits" in result:
        msg["result"] = {"rateLimits": keep(result["rateLimits"], CODEX_LIMITS)}
        if isinstance(result.get("rateLimitsByLimitId"), dict):
            msg["result"]["rateLimitsByLimitId"] = {
                bucket: keep(snapshot, CODEX_LIMITS)
                for bucket, snapshot in result["rateLimitsByLimitId"].items()}
    if isinstance(msg.get("result"), dict) and "userAgent" in msg["result"]:
        msg["result"] = {"userAgent": "qcc/0.166.0", "codexHome": "/home/user/.codex",
                         "platformFamily": "unix", "platformOs": "linux"}
    return msg


dialect = {"claude": claude, "acp": acp, "codex": codex}[args.dialect]
kept = 0
with open(args.fixture, "w") as out:
    for raw in open(args.raw):
        entry = json.loads(raw)
        if entry["dir"] == "err":
            continue
        try:
            message = json.loads(entry["line"])
        except ValueError:
            continue
        if entry["dir"] == "out":
            message = dialect(message)
            if message is None:
                continue
        line = json.dumps(scrub(message), ensure_ascii=False, separators=(",", ":"))
        out.write(json.dumps({"dir": entry["dir"], "line": line}, ensure_ascii=False) + "\n")
        kept += 1

leaks = [word for word in (user, home, "claude-1000")
         if word and word in open(args.fixture).read()]
if leaks:
    sys.exit(f"{args.fixture}: still contains {leaks}")
print(f"{args.fixture}: {kept} lines")

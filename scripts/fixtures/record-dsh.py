#!/usr/bin/env python3
"""Record the fixtures of `plugins/provider-dsh` from a real `dsh` and no real model.

usage: record-dsh.py [DSH]

Runs `dsh --profile acp` with a temporary HOME and working directory, the overlay of the plugin
and `dsh-stub.py` for the DeepSeek API, drives it as qcc's bridge does (record-jsonrpc.py) and
writes the redacted fixtures.
"""
import json
import os
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent
PLUGIN = SCRIPTS.parent.parent / "plugins" / "provider-dsh"
DSH = sys.argv[1] if len(sys.argv) > 1 else "dsh"

with socket.socket() as probe:
    probe.bind(("127.0.0.1", 0))
    PORT = probe.getsockname()[1]

ROOT = Path(tempfile.mkdtemp(prefix="qcc-dsh-"))
HOME, WORK = ROOT / "home", ROOT / "work"
HOME.mkdir()
WORK.mkdir()
REQUESTS = ROOT / "requests.ndjson"
# Both files exist; only the first is the session's.
SKILLS = []
for skill in ("qcc-demo", "qcc-off"):
    path = ROOT / "skills" / skill / "SKILL.md"
    path.parent.mkdir(parents=True)
    path.write_text(f'---\nname: {skill}\ndescription: "The {skill} skill."\n---\n\nSay {skill}.\n')
    SKILLS.append({"name": skill, "description": f"The {skill} skill.", "path": str(path)})

PATCH = ROOT / "session.patch.yml"
PATCH.write_text(f"""- insert:
    - id: qcc
      name: '{(PLUGIN / "src" / "overlay.mjs").as_uri()}'
- id: acp
  inject: [acpAppStartup, qccPermissions]
""")
LISTING_PATCH = ROOT / "listing.patch.yml"
LISTING_PATCH.write_text(PATCH.read_text() + """- id: session-persistence-jsonl
  config:
    root: !!js process.env.QCC_DSH_SCRATCH + '/sessions'
- id: session-projection-cache
  disabled: true
""")


def environment(mode, key=True):
    env = {
        "PATH": os.environ["PATH"],
        "HOME": str(HOME),
        "DSH_HOME": str(HOME / ".dsh"),
        "DEEPSEEK_BASE_URL": f"http://127.0.0.1:{PORT}",
        "QCC_DSH_MODE": mode,
        "QCC_DSH_LOOKING": json.dumps(["git status", "ls"]),
        "QCC_DSH_ROOTS": "[]",
    }
    if key:
        env["DEEPSEEK_API_KEY"] = "sk-stub"
    return env


def request(method, params, name):
    return [{"request": {"method": method, "params": params}, "as": name}, {"wait_response": name}]


INITIALIZE = request("initialize", {
    "protocolVersion": 1,
    "clientCapabilities": {"fs": {"readTextFile": False, "writeTextFile": False}, "terminal": False},
    "clientInfo": {"name": "qcc", "version": "0"},
}, "init")
NEW = request("session/new", {"cwd": str(WORK), "mcpServers": []}, "new")
SESSION = "$new.sessionId"


def select(config, value, name, session=SESSION):
    return request("session/set_config_option",
                   {"sessionId": session, "configId": config, "value": value}, name)


def prompt(text, name, session=SESSION, asked=()):
    """A turn; `asked` answers its permission requests in order."""
    steps = [{"request": {"method": "session/prompt", "params": {
        "sessionId": session, "prompt": [{"type": "text", "text": text}]}}, "as": name}]
    for option in asked:
        steps += [{"wait_method": "session/request_permission"},
                  {"respond": "session/request_permission",
                   "result": {"outcome": {"outcome": "selected", "optionId": option}}}]
    steps.append({"wait_response": name})
    return steps + request("session/list", {"cwd": str(WORK)}, name + "-list")


def models(raw):
    """The values of the `model` option the session of a recording offered."""
    option = next(o for o in answered(raw, 2)["configOptions"] if o["category"] == "model")
    return [entry["value"] for group in option["options"] for entry in group.get("options", [group])]


def told(requests):
    """What the model was told of skills: the latest request's catalog and tool results."""
    last = json.loads(requests.read_text().splitlines()[-1])
    texts, results = [], []
    for message in last["messages"]:
        content = message["content"]
        for block in [{"type": "text", "text": content}] if isinstance(content, str) else content:
            if block["type"] == "text":
                texts.append(block["text"])
            elif block["type"] == "tool_result":
                results.append(json.dumps(block["content"]))
    return "".join(t for t in texts if "<available_skills>" in t), results


def record(name, steps, env, patch=PATCH, keep_models=False):
    raw = ROOT / f"{name or 'discard'}.raw.ndjson"
    subprocess.run(
        [sys.executable, str(SCRIPTS / "record-jsonrpc.py"), str(raw), json.dumps(steps),
         "--", DSH, "--profile", "acp", "--patch", str(patch)],
        env=env, cwd=WORK, check=True)
    if name is None:
        return raw
    subprocess.run(
        [sys.executable, str(SCRIPTS / "redact.py"), "acp", str(raw),
         str(PLUGIN / "fixtures" / f"{name}.ndjson"), "--work", str(WORK), "--home", str(HOME)]
        + (["--keep-models"] if keep_models else []),
        check=True)
    return raw


def answered(raw, request_id):
    for entry in raw.read_text().splitlines():
        entry = json.loads(entry)
        if entry["dir"] != "out":
            continue
        message = json.loads(entry["line"])
        if message.get("id") == request_id and "method" not in message:
            return message["result"]
    raise SystemExit(f"{raw}: no response {request_id}")


FLASH = json.dumps(["deepseek-official", "deepseek-v4-flash"], separators=(",", ":"))

stub = subprocess.Popen(
    [sys.executable, "-I", str(SCRIPTS / "dsh-stub.py"), str(PORT), str(REQUESTS)])
try:
    time.sleep(0.5)
    # The model and the effort set as the bridge sets them, then a plain turn.
    record("basic", INITIALIZE + NEW
           + select("model", FLASH, "model") + select("reasoning_effort", "low", "effort")
           + prompt("[[pong]] Reply with exactly: pong", "turn"),
           environment(""), keep_models=True)
    # A command that fails and a write asked about and allowed, a read that is not asked about,
    # and a command refused.
    record("tool-permission", INITIALIZE + NEW
           + prompt("[[tools]] Run the tools.", "turn",
                    asked=("allow-once", "allow-once", "reject-once")),
           environment("ask"))
    first = record("started",
                   INITIALIZE + NEW + prompt("[[pong]] Reply with exactly: pong", "turn"),
                   environment("full"))
    session = answered(first, 2)["sessionId"]
    record("resume", INITIALIZE
           + request("session/resume", {"sessionId": session, "cwd": str(WORK), "mcpServers": []},
                     "resume")
           + prompt("[[recall]] What did you reply?", "turn", session=session),
           environment("default"))
    # qcc's skills through dsh's own tool, in the mode that lets the least happen.
    record("skills", INITIALIZE + NEW + prompt("[[skills]] Use the skills.", "turn"),
           dict(environment("read-only"), QCC_DSH_SKILLS=json.dumps(SKILLS[:1])))
    catalog, results = told(REQUESTS)
    if "`qcc-demo`" not in catalog or "qcc-off" in catalog:
        raise SystemExit(f"wrong catalog of skills: {catalog}")
    if "Say qcc-demo." not in results[-2] or "unknown or no longer available" not in results[-1]:
        raise SystemExit(f"wrong answers of the skill tool: {results}")
    record("no-key", INITIALIZE + NEW + prompt("Hello", "turn"), environment("", key=False))
    listing = dict(environment(""), QCC_DSH_SCRATCH=str(ROOT / "listing"))
    history = set((HOME / ".dsh" / "sessions").glob("*/*"))
    record("models", INITIALIZE + NEW
           + [step for index, value in enumerate(models(first))
              for step in select("model", value, f"model{index}")],
           listing, patch=LISTING_PATCH, keep_models=True)
    if (ROOT / "listing").exists() or set((HOME / ".dsh" / "sessions").glob("*/*")) != history:
        raise SystemExit("the listing left its session behind")
finally:
    stub.kill()
    stub.wait()
print(f"recorded in {PLUGIN / 'fixtures'}; raw traffic in {ROOT}")

#!/usr/bin/env python3
"""A scripted stand-in for the DeepSeek API, for recording and probing `dsh` without a key.

usage: dsh-stub.py PORT [REQUESTS.ndjson]

`dsh` speaks the Anthropic Messages dialect (`POST /v1/messages`, streamed). A prompt picks
its script with a `[[name]]` marker; the step of the script is the number of assistant
messages the conversation has had since that prompt. Without a marker the answer is "ok".

A script is a list of steps, a step a list of blocks: ("text", text), ("think", text) or
("tool", name, input). `SCRIPTS_JSON` in the environment adds or replaces scripts, in the
same shape. Every request body is appended to REQUESTS.ndjson.
"""
import json
import os
import re
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

SCRIPTS = {
    "pong": [[("think", "The user wants pong."), ("text", "pong")]],
    "recall": [[("text", "pong")]],
    "tools": [
        [("think", "Look first."),
         ("tool", "bash", {"command": "ls missing", "description": "look for it"})],
        [("tool", "write", {"file_path": "made.txt", "content": "ok\n"})],
        [("tool", "read", {"file_path": "made.txt"})],
        [("tool", "bash", {"command": "echo hi", "description": "say hi"})],
        [("text", "done")],
    ],
    # A command the sandbox refuses, asked for again with more access.
    "escalate": [
        [("tool", "bash", {"command": "echo out > ../outside.txt", "description": "write outside",
                           "sandbox_permissions": "danger-full-access",
                           "justification": "The file is outside the workspace."})],
        [("text", "done")],
    ],
    # A skill the session was given, then one it was not.
    "skills": [
        [("tool", "skill", {"name": "qcc-demo"})],
        [("tool", "skill", {"name": "qcc-off"})],
        [("text", "done")],
    ],
    "slow": [[("sleep", 30), ("text", "too late")]],
}
SCRIPTS.update(json.loads(os.environ.get("SCRIPTS_JSON", "{}")))


def texts(message):
    content = message.get("content")
    if isinstance(content, str):
        return [content]
    return [block.get("text", "") for block in content if block.get("type") == "text"]


def pick(messages):
    """The step to answer with: of the latest prompt that names a script."""
    for at in range(len(messages) - 1, -1, -1):
        if messages[at]["role"] != "user":
            continue
        marker = next((m for text in texts(messages[at])
                       for m in re.findall(r"\[\[([\w-]+)\]\]", text)), None)
        if marker in SCRIPTS:
            done = sum(1 for m in messages[at:] if m["role"] == "assistant")
            steps = SCRIPTS[marker]
            return steps[min(done, len(steps) - 1)]
    return [("text", "ok")]


class Handler(BaseHTTPRequestHandler):
    calls = 0

    def log_message(self, *args):
        pass

    def do_GET(self):
        self.send_response(404)
        self.end_headers()

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("content-length", 0)))
        if len(sys.argv) > 2:
            with open(sys.argv[2], "a") as log:
                log.write(body.decode() + "\n")
        if not self.path.startswith("/v1/messages"):
            self.send_response(404)
            self.end_headers()
            return
        request = json.loads(body)
        blocks = pick(request["messages"])
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.end_headers()
        try:
            self.stream(request["model"], blocks)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def event(self, kind, data):
        data = {"type": kind, **data}
        self.wfile.write(f"event: {kind}\ndata: {json.dumps(data)}\n\n".encode())
        self.wfile.flush()

    def stream(self, model, blocks):
        Handler.calls += 1
        number = Handler.calls
        self.event("message_start", {"message": {
            "id": f"msg_{number}", "type": "message", "role": "assistant", "model": model,
            "content": [], "stop_reason": None,
            "usage": {"input_tokens": 1000, "output_tokens": 1,
                      "cache_read_input_tokens": 200, "cache_creation_input_tokens": 0}}})
        used_tool = False
        index = 0
        for block in blocks:
            if block[0] == "sleep":
                for _ in range(block[1]):
                    time.sleep(1)
                    self.event("ping", {})
                continue
            if block[0] == "text":
                start, delta = {"type": "text", "text": ""}, {"type": "text_delta", "text": block[1]}
            elif block[0] == "think":
                start = {"type": "thinking", "thinking": "", "signature": ""}
                delta = {"type": "thinking_delta", "thinking": block[1]}
            else:
                used_tool = True
                start = {"type": "tool_use", "id": f"toolu_{number}_{index}", "name": block[1], "input": {}}
                delta = {"type": "input_json_delta", "partial_json": json.dumps(block[2])}
            self.event("content_block_start", {"index": index, "content_block": start})
            self.event("content_block_delta", {"index": index, "delta": delta})
            self.event("content_block_stop", {"index": index})
            index += 1
        self.event("message_delta", {
            "delta": {"stop_reason": "tool_use" if used_tool else "end_turn", "stop_sequence": None},
            "usage": {"output_tokens": 20}})
        self.event("message_stop", {})


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()

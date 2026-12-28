# Models and effort

How qcc learns which models an agent has, how to pick a model and effort level, and how to move a
thread to another model or agent.

## Models

qcc asks the agent itself for the list of models instead of keeping its own, so you see what your
account and version offer. The request sends no message to the model and costs nothing. The daemon
remembers the answer until `--refresh`.

```sh
qcc provider models claude-code [--refresh]   # ids for `thread spawn --model` and effort levels
```

- **Antigravity** lists models with an effort suffix; qcc groups them by base model.
- **DeepSeek Harness** names its models only inside a session, so listing them takes longer (up to a
  minute).
- **Cursor** is not listed: its `agent models` prints ids the session rejects. Type the id the
  session uses, such as `composer-2.5[fast=true]`.

In the app the model field is a searchable list; a model that is not in it can be typed in as is.

### The model a session runs

A thread without a model of its own runs the agent's default. The agent says which one once its
session starts, and qcc keeps it in the thread (`session_model`, `session_effort`):
`qcc thread show` prints `model <name> (the agent's default)`, and the app's chip and metrics name
it instead of "default model". Claude Code gives the full name, also when the thread chose an alias
such as `haiku`. The name follows when Codex moves a turn to another model or an ACP agent changes
its own. An ACP agent's `default` effort names no level, so none is shown. Choosing another agent,
model or effort forgets what the old session said.

## Effort

Effort is how deeply the model thinks. Each model has its own levels, and the agent names them
itself. Without an effort the agent works at its default level. A level the agent does not offer for
the model is reported as a warning in the thread, and the turn goes on at the agent's own level.
opencode does not say which level is its default.

```sh
qcc thread spawn --provider codex --effort high --prompt "…"
qcc thread agent <thread-id> codex --effort low   # a different level between turns
qcc settings provider codex --effort medium       # the level for new threads of this agent
```

A child thread of the same agent inherits its parent's effort. In the app, effort is chosen next to
the model: in the new thread dialog, in the [effort chip](timeline.md#agent-model-and-effort-chips)
and in the agent's settings. A level the new model does not know is reset to "default".

## Switching agent and model

Between turns a thread can be moved to another model, another effort or another agent:

```sh
qcc thread agent <thread-id> claude-code --model sonnet   # another model of the same agent
qcc thread agent <thread-id> codex                        # another agent, with its default model
```

The current session is released. With the next message:

- the **same agent** resumes it with the new model and effort;
- a **different agent** cannot continue someone else's session, so it starts its own in the same
  directory. Its first message has the thread's conversation (the latest messages, if it is long)
  and your new message.

A [permission mode](permissions.md) the new agent does not support is reset to "default". In the app
the [agent and model chip](timeline.md#agent-model-and-effort-chips) does the same, and asks before
it switches to another agent.

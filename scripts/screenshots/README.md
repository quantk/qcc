# Screenshots

Takes the pictures of [`docs/images/`](../../docs/images): the screenshots and `demo.gif` shown in
the README, on the website and in the documentation. It needs Linux and Nix with flakes; every tool
comes from the revision of nixpkgs in `flake.lock`.

```sh
scripts/screenshots/shoot.sh                    # everything: builds qcc, then takes every picture
scripts/screenshots/shoot.sh changes            # one picture (several names are fine)
scripts/screenshots/shoot.sh gif                # demo.gif only
```

The names are `agents`, `orchestration`, `timeline`, `changes`, `browser`, `terminal`, `mcp`,
`skills`, `remote` and `gif`. The screenshots tell one story, so taking one plays the scenes before
it too. Look at every picture you are about to commit.

| Variable | What it does |
| --- | --- |
| `QCC_SHOTS_OUT` | writes the pictures there instead of `docs/images/` |
| `QCC_SHOTS_NO_BUILD=1` | takes them with what is already built |
| `QCC_SHOTS_ROOT` | the sandbox, `/tmp/qcc-demo` by default; its path shows in the pictures |
| `QCC_SHOTS_KEEP=1` | keeps the sandbox, with the logs, after the shoot |

## How it works

No real agent runs and nothing costs money. `agent/claude` stands in for Claude Code: it speaks the
same stream-json and plays the scripts of `agent/scenarios.py`. What those scripts do is real: they
run commands, edit and commit a demo project (`demo/make-project.sh`), start child threads in
worktrees, and use `qcc terminal` and `qcc browser`.

The daemon and the app are the ones built from this checkout. They get a `HOME`, data directory,
socket, profile, D-Bus address and X display of their own, so neither your qcc nor your screen is
touched. The app is driven through its DevTools port and `xdotool`; the phone screens of
`remote.png` come from a headless Chromium paired over remote access.

| File | What is in it |
| --- | --- |
| `shoot.sh`, `shoot.mjs` | the entry point and the order of the shoot |
| `lib/frames.mjs` | what is on each screenshot and how the app gets there |
| `lib/gif.mjs`, `lib/phone.mjs` | the recording and the phone screens |
| `lib/stage.mjs`, `lib/app.mjs`, `lib/page.mjs` | the sandbox, the app window and the DevTools client |
| `agent/`, `demo/` | the stand-in agent, its scenes, the demo project and its user's skills |

## After a change to the app

The scenes find buttons and tabs by their visible names, so a renamed one stops the shoot with what
it waited for; `lib/frames.mjs` is the place to fix it. When a picture changes what it shows, change
its caption and alt text too: in `README.md`, `README.ru.md`, `site/src/pages/index.astro` and the
pages of `docs/` that show it (`grep -rn images/ docs/*.md`): introduction, timeline, side-panel,
browser, terminal, orchestration, mcp, skills and remote-access.

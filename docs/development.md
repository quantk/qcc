# Development

Working on qcc itself: dev commands, the desktop app, the architecture and the website. Instructions
for coding agents are in [AGENTS.md](../AGENTS.md).

## Dev commands

One command, from any shell (it enters `nix develop` by itself):

```sh
./dev demo      # start the daemon, run a few echo threads, stop it
./dev           # qccd in the foreground, data in ./.dev
./dev qcc thread spawn --provider echo --prompt 'hello' --follow   # the CLI against this daemon
./dev qcc thread spawn --provider claude-code --permission-mode ask --prompt 'what is in this directory?' --follow
./dev qcc thread send <thread-id> 'and one more thing' --steer
./dev desktop   # the desktop app (nix develop .#desktop)
./dev check     # fmt, clippy -D warnings, all tests
./dev clean     # delete ./.dev
```

Every `./dev` command that builds the project also restarts the dev daemon if it was left over
from a previous build: otherwise the app and the CLI would be talking to old code. If agents are
working in it, the script lists them and asks (without a terminal it only warns and leaves the
daemon alone).

Inside `nix develop` the same is available as `make run|demo|check|test|clean`.

Every `qcc` command has `--json`. Outside `./dev` the data lives in `~/.local/share/qcc`
(`QCC_DATA_DIR`), and the socket is `$XDG_RUNTIME_DIR/qcc/qccd.sock` (`QCC_SOCKET`).

## Running the desktop app

```sh
./dev desktop   # build and open the app; the daemon starts by itself
./dev app       # the same for daily use: a release build, updated when the command is run again
```

`./dev desktop` is for development: Vite with hot reload, a debug build, data in `./.dev`.

`./dev app` is for using the app. It builds a release with the frontend inside (no dev server, so
editing the sources reloads nothing) and installs `qccd`, `qcc`, `qcc-speech` and the window
(`window/`) into `~/.local/lib/qcc` (another location: `QCC_APP_DIR`).

- The data lives where an installed qcc keeps it: `~/.local/share/qcc`, with the socket
  `$XDG_RUNTIME_DIR/qcc/qccd.sock`, apart from `.dev`. So builds in the repository, and the agents
  that run them, do not restart the working daemon.
- Running `./dev app` again rebuilds, replaces only the files that changed, restarts the daemon of
  the old build (if agents are working in it, it asks first) and reopens the window. If everything is
  up to date and the window is open, it touches nothing.
- To open the app without building, run `~/.local/lib/qcc/qcc-app` (a wrapper with what the app needs
  around it on Nix, suitable for a launcher). The CLI of the working daemon is
  `~/.local/lib/qcc/qcc`.

Released builds (`.deb`, AppImage, `.dmg` with the programs inside) are described in
[Installation](installation.md#installing-a-release).

## Backend and protocol types

Electron's main process (`apps/desktop/electron`) is a thin proxy: it keeps one connection to `qccd`,
passes requests and notifications through as they are, and starts the daemon itself if it is not
running. What it does on its own is what a page cannot: show system notifications, open files, links
and editors, show the file dialog, ask for the latest release. The daemon outlives the window.

TypeScript types are generated from `qcc-protocol` (`apps/desktop/src/api/protocol.gen.ts`); a test
fails if the file is out of date:

```sh
QCC_UPDATE_TS=1 cargo test -p qcc-protocol --test typescript   # regenerate
nix develop .#desktop -c ./scripts/check-desktop.sh            # tsc, vitest, build
```

The interface is modular: everything except the window frame is a contribution to a registry of
extension points. How to add a screen, a thread tab, a timeline item renderer or a command is
described in [apps/desktop/README.md](../apps/desktop/README.md).

## Architecture

```
wit/plugin.wit            plugin contract (qcc:plugin@0.34.0)
crates/qcc-domain         types without IO: the delta grammar and the canonical timeline
crates/qcc-runtime        delta assembler, thread state machine, recovery after restart
crates/qcc-store          SQLite: event journal, projections and hourly usage totals
crates/qcc-plugin-host    wasmtime, permissions, plugin actor
crates/qcc-plugin-sdk     guest side of the contract
crates/qcc-plugin-testkit runs a plugin without the daemon: conformance of bridges
                          against recordings, and a bench for other plugins
crates/qcc-plugins-bundle builds plugins/ into wasm components when the daemon is built
crates/qcc-protocol       daemon API (JSON-RPC over a unix socket, and over the remote gateway's WebSocket)
crates/qcc-client         Rust client of the API
crates/qcc-scope          systemd scopes for the daemon, the app and agents' sessions
crates/qcc-daemon         qccd
crates/qcc-cli            qcc
crates/qcc-forge          what the forge plugins (GitHub, GitLab) share: remotes, instances, the panel
crates/qcc-acp            what ACP provider plugins (opencode, Antigravity, Cursor, dsh) share: bridge, probes, catalog
apps/desktop              control panel: electron (proxy to qccd) + React
plugins/provider-echo     example provider
plugins/provider-claude-code, provider-acp, provider-agy, provider-codex,
                          provider-cursor, provider-dsh   bridges to real agents
plugins/env-git-worktree  environment: a git worktree per thread
plugins/orchestration     skill for agents, handoff and review commands
plugins/notify            notifications when an agent finishes, fails or asks
plugins/github            pull requests of a thread's branch, beside the thread
plugins/gitlab            merge requests of a thread's branch, beside the thread
```

The main rule: **the bridge knows the dialect, the core knows the timeline.** A provider plugin
translates the agent's output into a narrow set of deltas; the ids, order and lifecycle of turns
and items belong to the assembler in `qcc-runtime`. The core never branches on a provider id, and
built-in plugins take the same path as third-party ones.

No host import blocks, so work that waits for a process answers later: `handle` returns
`deferred(token)`, and the result arrives through `completions.complete`. This is how
`env-git-worktree` is built: each operation is a state machine over finished git commands
(`src/jobs.rs`, tested without wasm).

## Scopes

systemd-oomd kills by cgroup, and neither `setsid` nor a process group leaves the parent's cgroup.
`crates/qcc-scope` therefore asks the user's systemd for transient scopes
(`StartTransientUnit`, called through `busctl`, a few milliseconds):

```
app.slice
├─ app-qcc\x2ddesktop-<pid>.scope         the app and Chromium
├─ qccd-<pid>.scope                       the daemon and its quick helpers (git, version checks)
└─ app-qcc.slice
   ├─ qcc-claude-<thread>-<pid>.scope     a session and everything it runs
   └─ qcc-codex-<thread>-<pid>.scope
```

- `qccd` and the app move themselves first thing in `main`, so no launcher has to know about it. The
  app is not a Rust program and has child processes by then, so it runs `qccd --isolate-app <name>
  <pid>…`, which moves them all. The name is the one Chromium gives a scope of its own.
- What the app starts and does not wait for (the daemon, editors) it starts through `qccd
  --exec-stdio-only <program> …`: Chromium leaves its files and sockets open to child processes, and
  the daemon would hold them and pass them on to the agents.
- A plugin marks a process as a `workload` in the contract; the host makes no guesses. A move
  leaves behind the children a process already has, so the host starts `qccd --exec-when-told
  <program> …` instead, moves that, and then lets it `exec` the program. The pid, stdio,
  environment, signals and exit code are those of a plain child.
- The scopes have `OOMPolicy=continue`: with systemd's default the whole session would be stopped
  when the kernel kills one compiler. The price is that such a unit does not record why it ended, so
  the reason is read from the journal by systemd's message ids.
- `app-qcc.slice` has `ManagedOOMMemoryPressure=kill`: systemd-oomd, if it runs, picks the one
  session that thrashes most. It goes away with the last session.
- A refusal at any step is logged (`info`) and the process runs where it is.

`cargo test -p qcc-daemon --test isolation -- --include-ignored` checks this against the real
systemd, including a kill under a 50 MB limit set on one test scope.

## Bridges and recorded traffic

Agent protocol formats are not written from memory: `plugins/provider-*/fixtures/*.ndjson` holds
traffic recorded from the installed CLIs, and next to it is `*.timeline.jsonl`, the timeline it must
assemble into. The tests `plugins/provider-*/tests/conformance.rs` replay the recording in place of
the agent process, through the real wasm host and assembler.

When an agent has been updated and its behavior changed:

```sh
# record the scenario again (the scripts run the real CLI)
python3 scripts/fixtures/record-claude.py RAW.ndjson allow '[{"send": …}, {"wait": "result"}]'
python3 scripts/fixtures/record-jsonrpc.py RAW.ndjson '[…]' -- opencode acp
# remove paths, credentials and anything extra; the script checks that nothing personal is left
python3 scripts/fixtures/redact.py claude RAW.ndjson plugins/provider-claude-code/fixtures/NAME.ndjson --work "$PWD"
# rewrite the golden timelines and look at the diff
QCC_UPDATE_GOLDEN=1 cargo test -p provider-claude-code --test conformance
```

## The website

[qcc.quantick.dev](https://qcc.quantick.dev) is built from this repository: `site/` is an
[Astro Starlight](https://starlight.astro.build) project, and its pages are the files of `docs/`.
They are not copied: `site/src/content/docs` is a link to `docs/`, and `site/src/lib/docs.mjs`
takes each page's title from its `# heading`, its description from the first paragraph, and turns
links between the files (`permissions.md#permission-mode`) into links between pages. A link to a file
outside `docs/` goes to the file on GitHub. So write `docs/` for GitHub as before, without
frontmatter; a new page also needs its place in the sidebar, in `site/astro.config.mjs`.
`docs/README.md` is GitHub's index of the folder and is not a page; the landing page is
`site/src/pages/index.astro`. `docs/cli.md` is generated from the CLI's definitions (see the top
of the file); a test fails while it is out of date.

```sh
./dev site            # dev server with hot reload at http://localhost:4321 (nix develop .#site)
./dev site build      # the site in site/dist, as CI builds it
./dev site preview    # serve site/dist
```

The build fails on a link to a page or a heading that does not exist (starlight-links-validator).

When a section moves to another page, old links from outside must still arrive. A fragment never
reaches the server, so `site/src/lib/moved.mjs` maps each old anchor of a page to its new address,
and a small script on that page follows it. The build fails if a target does not exist, or if the old
page still has the anchor.
Search is Pagefind's index, made by the build, so it works in `build` + `preview`, not in `dev`.

`.github/workflows/site.yml` builds the site on pull requests and pushes to `main` that touch
`docs/`, `site/` or the workflow, and publishes `main` to GitHub Pages. `site/public/CNAME` holds
the domain.

## Nix packages

`flake.nix` has packages besides the dev shells, for installing qcc with Nix (see
[Installation](installation.md#nix-and-nixos)): `qcc` (the CLI, the daemon and the speech engine, `nix/qcc.nix`),
`desktop` (the app, `nix/desktop.nix`, with those linked next to it) and `default`
(the same as `desktop`). Their version is the workspace version from `Cargo.toml`, and their
sources are the Rust workspace and `apps/desktop`, so editing `docs/` or `site/` rebuilds nothing.

The Rust dependencies are read from `Cargo.lock` and need no hash. The pnpm dependencies of the
app have one: `pnpmDeps.hash` in `nix/desktop.nix`. It changes whenever
`apps/desktop/pnpm-lock.yaml` does (and when nixpkgs brings another pnpm or fetcher); then
`nix build .#desktop` fails with a hash mismatch. Update it:

```sh
nix build .#desktop.pnpmDeps   # fails and prints "got: sha256-..."
# put that hash into nix/desktop.nix, then
nix build .#desktop
```

`.github/workflows/nix.yml` builds both packages on pull requests and on `main`, so a stale hash
shows up there. The app runs on nixpkgs' Electron, whose version the `electron` package in
`apps/desktop/package.json` follows; `nix/desktop-env.nix` is what it needs around it, for the
package and for `./dev app`. The packages skip the test suite (`doCheck = false`): it runs in
`./dev check`, and much of it starts daemons and git repositories that a build sandbox is not meant
for.

## Screenshots

The pictures in the README, on the website and on the pages of this documentation are taken by a
script against a stand-in agent, not by hand:

```sh
scripts/screenshots/shoot.sh   # every screenshot and demo.gif, into docs/images/
```

Retake them when a change to the app shows in them. Taking a single picture and how it works are in
[scripts/screenshots/README.md](../scripts/screenshots/README.md).

## A GitLab to try reviews on

`scripts/gitlab-lab/lab` runs a real GitLab CE in Docker with three small repositories and twelve merge
requests, each a case of its own, so that reviews, clones and comments are tried on nobody's work.

```sh
scripts/gitlab-lab/lab seed      # start it and fill it: 4 to 6 minutes once the image is there
scripts/gitlab-lab/lab status    # does it run, what it takes, the merge requests
scripts/gitlab-lab/lab connect   # print how to connect a `./dev` daemon to it, git access included
scripts/gitlab-lab/lab reset     # put everything back; people, tokens and commits stay the same
scripts/gitlab-lab/lab stop      # `up` starts it again with the same data
scripts/gitlab-lab/lab remove    # delete the container and all of its data
```

It takes 2.3 to 3.3 GB of memory (4 at most), 0.9 GB on disk and 3.7 GB for the image; `reset` takes
half a minute and `up` one. It never starts by itself, listens only on `127.0.0.1` (18929, and 18922
for ssh; `up --port --ssh-port` choose others), and the container reaches neither the internet nor
the local network. The version is pinned in `server.py`; for another one, `remove` and `seed` again.

One lab serves all worktrees of the repository. Its passwords, tokens and ssh key are made while it is
filled and kept in `.gitlab-lab/` of the main checkout, ignored by git and closed to other users.
`lab password` and `lab token` print those of the reviewer, or of whoever is named.

### The merge requests

You are `reviewer`. A merge request is named by its branch or as `tidebook!2`.

| Merge request | What it is for |
| --- | --- |
| `long-stays-and-refunds` tidebook!3 | small, with defects put in: what a review should find |
| `name-the-dates` tidebook!4 | small and clean: what a review should not invent |
| `waiting-list` tidebook!2 | you reviewed it, then the author answered and pushed; in Russian |
| `csv-export` tidebook!5 | from a fork |
| `occupancy-total` tidebook!1 | merged |
| `feature-folders` quartermaster!4 | 52 files: renames, deletions, a binary and a generated one; checks running |
| `safety-stock` quartermaster!2 | conflicts with `main` |
| `whole-packs` quartermaster!3 | yours |
| `shelf-labels` quartermaster!5 | a draft without checks that asks nobody for a review |
| `uuid-ids` quartermaster!1 | closed |
| `backoff` gangway!1 | open and resolved discussions, failed checks |
| `constant-time` gangway!2 | you approved it; in Russian |

`gangway` is private: git needs access to clone it. The defects put into `long-stays-and-refunds` are
listed in `scripts/gitlab-lab/planted-defects.md`; keep that from the agent that reviews.

### Acting for the author

```sh
lab() { scripts/gitlab-lab/lab "$@"; }
lab push waiting-list                 # one more commit; --edit rewrites a line the branch added
lab push waiting-list --shift         # adds lines above, so that the others move down
lab push waiting-list --cut --file tests/test_service.py --line 65   # takes lines away
lab force-push waiting-list           # all commits made one; --rebase puts them on `main` instead
lab discussions backoff               # with the ids for --to
lab reply backoff "Fixed." --to 1a2b3c4d
lab resolve backoff                   # --reopen for the other way round
lab checks backoff success            # running, success, failed or canceled
lab merge backoff                     # also close and reopen
```

### In the qcc you work with

`lab connect` is for a daemon of its own. To have the lab beside your own servers for a while:

1. `scripts/gitlab-lab/lab token | qcc secret set GITLAB_LAB_TOKEN --global`
2. Settings → Plugins → **GitLab** → **GitLab instances**: add a row with `http://127.0.0.1:18929` and
   the token `GITLAB_LAB_TOKEN`, and leave the others as they are.

qcc clones the public repositories by itself. For `gangway`, clone it with the command that `lab
connect` prints and add the folder to a project.

To take it out again, delete the row and run `qcc secret remove GITLAB_LAB_TOKEN --global`.

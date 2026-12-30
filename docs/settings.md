# Settings and layout

The Settings screen of the desktop app, moving blocks around the window, and the same from the
command line.

## The Settings screen

Open it with `Ctrl+,` or its button at the foot of the sidebar. Tabs are on the left:

| Tab | What is there |
| --- | --- |
| General | Appearance and behaviour |
| Notifications | [Notifications on this device](remote-access.md#notifications-on-a-phone); only in a remote browser |
| Agents | Which agents are offered and what their new threads start with |
| Reviews | The [agent, model and effort](reviews.md#the-reviewer) reviews start with, the [permission mode of reviews](reviews.md#what-it-may-do-unasked), the [prompt of the pre-review](reviews.md#what-the-agent-is-asked), which an agent can [write with you](reviews.md#have-an-agent-write-the-prompt), and the [repositories cloned for reviews](reviews.md#repositories-and-clones): where they go and when they are deleted |
| Plugins | Each plugin, its permissions and settings |
| Layout | [Block layout](#block-layout) |
| Keyboard | [Vim mode](keyboard.md#vim-mode) and the list of keys |
| Voice | [What turns your speech into text](#voice), and the microphone |
| Browser | [Profiles](browser.md#browser-profiles), links and agents' access (desktop app only; `qcc desktop` neither shows nor changes these) |
| Secrets | [Global secrets](secrets.md#in-the-app) |
| Remote access | [Phones and tablets](remote-access.md#turning-it-on); in a remote browser it is called This device |
| Setup | [Setup again, or import projects](quick-start.md#bring-your-projects) |
| About | Version and updates |

Plugins and modules add their own tabs. A red mark on a tab tells of a problem inside: an agent
you turned on or made the default whose program is not found, or a plugin that cannot start. The
screen opens on the tab it was left on while the window is open.

Changes to the daemon's settings (default agent, agents, reviews, plugin settings) are kept as a draft
across tabs until **Save** or **Discard** in the header. A change made meanwhile elsewhere, such as
with `qcc settings`, shows at once, and saving the draft keeps it unless the draft changed the same
value.

### General

| Setting | What it does |
| --- | --- |
| Interface scale | The whole window, like a browser's zoom (`Ctrl+Plus` / `Ctrl+Minus`, reset here or from the palette) |
| Timeline text size (85% to 150%) | Only the conversation and the text in the message box, on top of the interface scale |
| Unfold steps while the agent works | Off, what the agent does is [folded into one line](timeline.md#while-the-agent-works) from the start. On, each step shows as it happens and folds once the agent replies (`qcc desktop set expand-steps true`) |
| Show example plugins | Shows plugins such as `echo` |
| Default agent | What a [new thread](desktop.md#new-thread) starts with, here and in the CLI |
| Resume after a usage limit | A thread a limit cut off [goes on by itself](context-and-limits.md#resuming-after-a-limit) |
| Tell agents when their subthreads finish | qcc sends the parent a [message](orchestration.md#when-a-child-finishes) |
| Editor | What [Open in editor](side-panel.md#open-in-editor) runs |

The timeline text size is also in the palette ("Larger timeline text", "Smaller timeline text",
"Reset timeline text size"), and both scales have commands (`qcc desktop set zoom 125`,
`qcc desktop set timeline-text 110`). In a phone's browser, the interface scale is the browser's own zoom.

### Agents

One folded card per agent. The header shows the name, a summary of what its new threads start with
(model, effort, permission mode, number of environment variables), "not installed" when its program
is not found, and the **Offer in pickers** switch. Unless you flip it, it is on exactly when the
agent is installed (see [Which agents are offered](agents.md#which-agents-are-offered)).

Unfolded, the card says whether you chose or installedness decides (**Offer it when it is
installed** goes back to the latter). It has how to install a missing agent, the program path, and
the model, effort, permission mode and environment variables of new threads. **Check again** looks
for programs once more.

### Plugins

One folded card per plugin: name, id, version, description, "bundled", "example" and "off" marks,
a red mark when it cannot start, and a switch that turns it on or off at once. Turning off a plugin
whose agents are working asks first and cuts their turns short. See
[Using plugins](using-plugins.md#turning-plugins-on-and-off).

Unfolded, the card has what the plugin adds, what it may do, why it cannot start, and its own
[settings](using-plugins.md#plugin-settings). A plugin's view can open its card: **Open GitLab
settings** in the GitLab panel goes there, and so does the GitHub panel's.

### Voice

For [voice input](timeline.md#voice-input). Everything here applies at once.

- **Microphone**: which one records, and **Check** to see its level without recording anything. The
  choice is this device's own: a phone and a computer have different microphones. While the chosen
  one is not connected, the system's default is used.
- **On this computer**: the speech models, with their languages, authors, licenses and sizes.
  **Download** gets one and then uses it; an unfinished download goes on with **Resume**. **Delete**
  frees the disk. A deleted model stays chosen until you choose another, so that recordings do not
  start going to the cloud by themselves.
- **Cloud**: Codex, which sends recordings to OpenAI. **Check again** looks at its sign-in once more.

The round button beside a name chooses it; one that cannot be used now cannot be chosen. The choice
of a model is the daemon's, shared by all devices.

### About and updates

About has the version of the app and whether a newer one is released. The app asks GitHub at start
and every hour (**Check now**, or "Check for updates" in the palette); pre-releases are not
offered. When a newer release is out, an **Update to vX.Y.Z** button appears at the foot of the
sidebar. It opens the release's page; nothing is installed by itself.

## Block layout

Screens, sections of the side panel and plugins' views are blocks, and you decide where each goes.

| Slot | What it is |
| --- | --- |
| Sidebar top and foot | screen buttons |
| Sidebar bottom | collapsible sections |
| Over the conversation | tabs |
| Side panel | pinned beside ⓘ, or opened from "+" |
| Over the input field | panels (the task list stands there) |
| Under the input field | chips; a block there opens in a popover |

A block that needs a thread (the timeline, Changes, Context…) goes only in thread slots; the rest
(Metrics, plugin screens…) anywhere, for example Metrics as a sidebar section.

To change the layout:

- Settings → Layout: drag by the handle, arrows, choose a slot, "Hidden", "Reset layout";
- right-click a screen button, a tab or a sidebar section ("Pin in the side panel", "Move to…",
  "Hide", "Arrange blocks…");
- the palette's "Arrange blocks" and "Reset the layout of blocks";
- [`qcc desktop layout`](#the-command-line).

Only your changes are remembered, so a new block (from a plugin connected later) takes its default
place.

## Settings kept by the daemon

The daemon keeps what you choose for the app in `<data>/desktop.json`, not in the window: the block
layout, the widths of the sidebar and side panel, the interface scale and timeline text size, the
editor, whether to show example plugins and ignored files, whether steps stand unfolded while the
agent works, what `Enter` does while an agent works,
and how the Agents list is viewed. So [`qcc desktop`](cli.md#qcc-desktop), and agents through it
(the bundled `qcc-desktop` skill), can see and change them, and open windows follow at once.

### Per device

The interface scale, timeline text size, the widths and the [Vim mode](keyboard.md#vim-mode) suit a
screen or keyboard, so each device keeps its own: this computer's app is one device, and each phone
or tablet paired for [remote access](remote-access.md) another. A device that never set them has the
defaults. Revoking a device forgets them. Everything else is shared by all devices.

### The command line

```sh
qcc desktop layout list                      # slots with their blocks, then the hidden ones
qcc desktop layout move Metrics sidebar      # by id or title; --position 1 puts it first
qcc desktop layout pin Changes               # beside ⓘ; move … thread.panel unpins it
qcc desktop layout hide files.tree           # layout show / layout reset [block] bring it back
qcc desktop set zoom 125%                    # show, set, unset, reset for the rest
qcc desktop set zoom 90% --device phone      # a paired device's own setting
qcc desktop show --device phone              # [this device] marks its own settings
```

`qcc desktop` changes this computer's app; `--device` names a paired device by id or name. On
connecting, the app tells the daemon which blocks it has, so the CLI knows the ids and refuses an
unknown block (`--force` places one anyway, say a plugin's that is off now) and a thread's block in
an app slot. Until the app has connected once, any id is taken as given.

### What stays in the window

These are not settings and stay in the window: each thread's side panel tabs, what was read, folded
groups and families, which groups show archived threads, whether the side panel is open, whether the
task list is unfolded and what the new thread dialog remembers. The window keeps them in its
profile, `~/.config/dev.qcc.desktop` (macOS: `~/Library/Application Support/dev.qcc.desktop`);
`QCC_PROFILE_DIR` names another.

The app keeps a copy of the daemon's settings, so it draws the window before the daemon answers and
while it is away; a change made then is sent when the daemon is back.

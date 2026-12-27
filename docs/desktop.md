# Desktop app

## Running it

```sh
./dev desktop   # build and open the app; the daemon starts by itself
./dev app       # the same for daily use: a release build, updated when the command is run again
```

`./dev desktop` is for development: Vite with hot reload, a debug build, data in `./.dev`.
`./dev app` is for using the app: it builds a release with the frontend inside (no dev server,
editing the sources reloads nothing) and installs `qccd`, `qcc` and the window (`window/`) into
`~/.local/lib/qcc` (another location: `QCC_APP_DIR`). The data lives where an installed qcc keeps
it: `~/.local/share/qcc`, and the socket is `$XDG_RUNTIME_DIR/qcc/qccd.sock`, separate from
`.dev`. So builds in the repository (and the agents that run them) do not restart the working
daemon. Running `./dev app` again rebuilds, replaces only the files that changed, restarts the
daemon of the old build (if agents are working in it, it asks first) and reopens the window. If
everything is up to date and the window is open, it touches nothing. To open the app without
building, run `~/.local/lib/qcc/qcc-app` (a wrapper with what the app needs around it on Nix,
suitable for a launcher). The CLI of the working daemon is `~/.local/lib/qcc/qcc`.

Released builds (`.deb`, AppImage, `.dmg` with `qccd` and `qcc` inside) are described in
[Installation](installation.md#installing-a-release).

The app is Electron: it brings its own Chromium, which draws on the GPU at the rate of your screen.
Chromium's switches work on its command line; if the window comes up blank, `--disable-gpu` makes it
draw on the CPU. On Wayland the window is a native one when `XDG_SESSION_TYPE` is `wayland`, as a
login manager sets it; `--ozone-platform=wayland` or `--ozone-platform=x11` chooses by hand.

Only one window runs at a time: starting the app again brings up the one that is open. On macOS
closing the window leaves the app in the Dock, still notifying; Cmd+Q quits it. Either way the
daemon and the agents go on.

## What it shows

The app is a control panel: you see all agents at once and can answer each of them.

### Screens

Screens open with icon buttons in the sidebar (the name and the shortcut are in the tooltip).
Above the threads are the places where you watch agents (Metrics, plugin screens such as
[Memory](memory.md#the-memory-screen)); at the bottom is
configuration (Automations, MCP servers, Skills, Settings) and the archived threads switch.
`Alt+1` … `Alt+9` open screens in the order of the buttons, `Ctrl+,` opens the settings. With no
thread open the app shows the first screen in the list, Metrics unless you rearranged them.

On a clean install the app opens the [setup](quick-start.md#bring-your-projects) instead: agents,
projects from the folders they were used in, and a first thread. Later it is reached from
**Settings → Setup** ("Set up again", "Import projects…") or the same commands in the palette.

### Collapsing the sidebar

The button left of "qcc" in the sidebar's header (`Ctrl+Shift+B`, "Show or hide the thread list" in
the palette) collapses the sidebar into a narrow rail of icons; the same button, in the same spot,
expands it again to the width it had. From the top the rail has: that button, a new thread, the
search (expands the sidebar with the cursor in the field, as `Ctrl+Shift+F` does), the agents at
work (opens their list; a number counts those waiting for you, a dot says some are only working,
and it is greyed out when there are neither), and the buttons of the screens, with configuration at
the bottom under the "Update to vX.Y.Z" icon while a release is out. The screens' buttons keep
their counts, shortcuts and right-click menus. Sections such as "Usage limits" and the archived
threads switch show only in the expanded sidebar. The window remembers whether it is collapsed. A
phone has no rail.

### Thread list

The sidebar lists every thread. Its dot is the thread's state in the same colors as everywhere
in the app (the sidebar, the list of agents at work, the Agents tab): working (amber, pulsing),
waiting for your answer (blue), failed (red), a finished turn you have not opened yet (green), and
grey for the rest — done and seen, idle, archived. The background of a row only says which thread
is selected (or under the pointer); the dot alone says what its agent is doing. Each thread takes
one line: the dot, the title (cut where it does not fit), and at the end the agent as a short mark,
its logo or else the initials of its name (the full name on hover), and when the thread was last
active. Hover the title for the whole of it, what the agent is doing now (`Needs your answer`,
`Run cargo test`), the agent and how long ago it was active. A chip with the repository the thread
works on comes before the agent's mark: the last folder of its directory, or of the checkout a
worktree is made from, with a branch icon for a worktree; hover it for the full path. Every
repository's chip looks the same. A root thread leaves the chip out where it would only repeat the
group's heading (a thread of `home-repo` under `home-repo`, or under a project made of that one
folder); a thread started by another agent always shows it. A thread with an unread answer has a
bold title; it becomes read when you open it. Threads started by other agents never count as
unread: their answers are collected by the parent agent.
A thread whose agent keeps a [task list](agents.md#task-list) shows how far it got (a checklist
icon and `3/7`) at the end of its row; hover it for what the agent works on. A list the agent has
finished is no longer shown once its turn is over.
A thread whose agent [waits on something in the background](agents.md#background-waits) — a
command it left running, a monitor, a sub-agent, a timer — shows an hourglass on its row, with how
soon the next one fires (`⌛ 4m`) or, when none has a time, how many there are; hover it for the
list. An idle thread with an hourglass is not done: its agent comes back on its own.
Archived threads are hidden. The switch at the bottom of the sidebar shows them in every group
until the app restarts; the archive button in a group's heading (on hover, while the group has
archived threads) shows them in that project or folder only and is remembered.

The field at the top of the list ("Find a thread", `Ctrl+Shift+F` or the palette's "Find a
thread…"; on a phone the magnifier in the header) searches every thread, the archived ones too, by
title, folder and worktree base; words may come in any order. The results are one flat list, titles
that match first, each naming its project; Esc clears the field.

"Pin to the top" in a thread's menu puts it first among its siblings, with a pin by its time; the
pin button of a group's heading (on hover, or a right click on the heading) puts the project or
folder first in the list. Pins are kept in this window.

At the foot of the sidebar `● 2 waiting ● 3 running` counts the agents waiting for you and those
working, in every project (in the collapsed sidebar, the speech bubble icon); a click lists them (waiting first, with the project and what each is
doing) and opens the one you pick. On a phone the same line stands above every screen.

### Metrics

Spending and turns of all agents over time (the daemon method `usage.history`, by hour). For the
selected range (7d, 30d, 90d or All, days in local time) four cards show tokens (input + output,
with the cached input beside them), turns, the share of failed turns (green while none failed) and
the agents' working time with the average turn. Below: a chart of tokens by day on a value axis,
split by project, agent or model; "Where tokens went", the groups of the tab picked (Projects,
Agents, Models) from the largest, each with its share of the tokens as a bar and its input, cached,
output, turns, failure share, average turn and working time (a table on a wide window; on a phone a
list whose rows open to these numbers); how tokens split into fresh input, cached input and output,
and among the agents; and the threads that spent the most. Input is the input read fresh, cached
input is counted apart from it for every agent and left out of the token totals (some agents count
cached input inside input, so its share there is a lower bound). Cost in money is
not computed yet. Below them is "What agents used": which tools, MCP tools (with totals per server),
skills and programs (by the first word of the command) the agents called in the range — how many
times, in how many threads, the failure share, the user's refusals, average and longest time (the
`usage.tools` method, by hour from the journal). Everything is for all threads or for one group (a
project, agent, model). MCP calls and skill use are marked by the provider's bridge (the
`mcp_server` and `skill` fields of a tool item): Claude Code by the `mcp__<server>__<tool>` name and
the `Skill` tool, Codex by `mcpToolCall`; opencode does not distinguish them yet.

### Usage limits

A section at the bottom of the sidebar, "Usage limits", keeps the subscription limits of the agents
in view. Folded (as it starts) it is one line, each agent's 5-hour window (its week, or the first it has,
when there is none):
`Claude ▬ 36% · Codex ▬ 9%`; a click on it unfolds a line per agent that reports them (Claude
Code, Codex; opencode does not say) with its main windows as small bars,
`Claude 5h 42% · week 18%`, and whether it is unfolded is remembered. A window turns amber past 80% and red at
95% or once the agent says the limit is reached. A click opens the details: the plan, every window
(per-model weekly ones too) with when it resets ("resets in 2h 10m"), how old the numbers are
("as of 25 min ago", with a clock mark once they are older than 15 minutes) and a Refresh button.
A window whose reset time has passed shows 0%: what was spent in it no longer counts.

The numbers are the daemon's, kept per agent across restarts (see
[Agents: subscription usage limits](agents.md#subscription-usage-limits)). Running sessions keep
them current by themselves. The app asks the agents again (each starts for a moment, without a
prompt) when it connects or the details are opened and the numbers are older than 5 minutes, and
on Refresh or the palette command "Refresh usage limits". When an agent cannot be asked, its last
numbers stay, marked old, with the reason in the details. "Usage limits in full" is a block with
all of it, offered but not placed: open it from the palette ("Usage limits") or put it where you
like (Block layout below), for example among the screens.

A thread cut off by a limit can go on by itself once it resets (setting "Resume after a usage
limit", and "Resume after a usage limit" in the thread's menu for one thread; see
[Agents: resuming after a limit](agents.md#resuming-after-a-limit)). While it waits, the thread list
shows an hourglass with the time, and a bar over the composer says "Waiting for the 5-hour limit to
reset; continues at 14:05" with a Cancel button.

### Thread

A timeline with streaming output, commands, diffs of edits and permission requests; a composer
with the queue, steer and attachments (files and images: the paperclip, `Ctrl+V`, drag and drop),
and a ring with how full the context is (hover it for the tokens against the limit and the last
request's input, cache and output; when the limit is unknown it shows only the tokens). The ring
shows the same numbers as the "Context" tab;
switching agent, model, effort and permission mode from chips beside the composer; archiving with a confirmation if the worktree
has uncommitted work. Archiving a thread with threads under it asks first: the dialog lists every
descendant that will be archived with it, marks the working ones (they are stopped) and the ones
whose worktree has uncommitted work (it is discarded). It asks as well when a program runs in a
[terminal](#terminal) of one of them, and names it (it is ended). An archive that takes longer than 300 ms
shows its progress in the dialog: a bar, every thread of the tree with its step (stopping the
agent, removing its worktree, archived, not archived, kept) and how many are done; hiding the
dialog lets the archive go on. A quick archive shows nothing extra. If a thread still refuses, the
app says which ones stayed and offers to archive them anyway.

When the agent asks questions ([Claude Code's `AskUserQuestion`, Codex's
`request_user_input`](agents.md#permission-mode)), they come in one card. Several questions get a
tab each, named by the question's header and checked once answered, and a last **Submit** tab with
every answer; you can go back and forth between them without losing any. A question's options are a
list with their descriptions: a radio button where one may be chosen (choosing it moves on to the
next question), check boxes where several may. The last row, "Other", takes your own words. When an
option has a preview, it is shown in a monospace block beside the list (below it in a narrow
timeline) for the option under the mouse or the keyboard. **Submit** sends once every question has
an answer; **Cancel** refuses the call, as a question nobody answers does. A single question has
neither tabs nor the last step. Click the card to answer from the keyboard: `↑`/`↓` move through the
options, `1`–`9` pick one, `Space` picks the highlighted one, `←`/`→` or `Tab` go between questions,
`Enter` goes on (and on the last step sends), `Esc` leaves the "Other" field. Once answered, the
timeline keeps one line with each question's header and its answer.

A [sub-agent](agents.md#sub-agents) the agent started is one line in the timeline: its kind and
task, how many steps it took, how many tokens it spent (the hint has its tool calls and time by
its agent's count too), how long, and whether it still runs — in the background too, after
its turn ended, for as long as the thread waits on it. Its steps are not in the timeline itself.
Unfolding the line shows its log: the prompt it was given, each step drawn the way the timeline
draws the thread's own (thinking, commands with their output, reads, edits with their diffs), and
what it reported back. The log grows as the sub-agent works, unfolded or not.

Threads the agent starts through qcc (`qcc thread spawn`, see
[Orchestration](orchestration.md)) are a **Subthreads** card in the timeline instead of the
commands that started them; several started one after another share one card. Folded, it says how
many there are and how they are doing ("2 running · 1 completed", "1 needs approval · 2 running",
"All agents finished", "2 completed · 1 failed"), how long the group has taken, and has a segment
per thread colored by its state: amber while it works, blue while it waits for you, green once it
completed, red if it failed, grey if it was stopped or never ran. While the spawn still runs it
says "Creating 3 subthreads". Unfolded, each thread has a row with its title, agent and model, its
repository chip, its state, its time and the last thing it did; a click opens it. **View all
subthreads** leads to the Agents tab. The card follows the threads live. The agent's `qcc thread
wait` is a line of its own, "Waiting for subthreads to finish" with an hourglass and the time, that
unfolds into the command and what it printed; a wait the agent sent to the background stays
"waiting" until the agent's background task ends.

When subthreads finish while their agent is not waiting on them, qcc tells the agent with a
message of its own (see [Orchestration: when a child finishes](orchestration.md#when-a-child-finishes)).
The timeline shows it as a card, not as your message: "2 subthreads finished", "Sent to the agent
by qcc, not by you", a row per thread with its state and time that opens it, and "What the agent
was told" folded under them. The setting **Tell agents when their subthreads finish** (General)
turns these messages off.

The chip beside the composer ("Agent and model", a block you can move like the others) shows the
thread's agent and model (for a thread that left the model to the agent, the one its session said
it took, see [the model a session runs](agents.md#models)) and opens a searchable list of models grouped by agent, the current one
checked. Only the thread's own agent is asked for its models when the list opens (asking may start
an agent); another agent's group is asked once it scrolls into view or you search, and says
"asking the agent…" meanwhile. The search wants every word you type somewhere in a model's name,
id or agent. Picking a model of the same agent applies at once and goes on in the same session
from the next message, keeping the effort if the new model takes it. Picking one of another agent
asks first: the new agent starts its own session in the same directory and is given the
conversation so far, at the picked model and its default effort; the current model and effort
are not carried over. Text that matches no model can be used as a model id of the thread's agent,
once every agent has answered. Next to it, when the model takes levels, a second chip chooses the
effort, and after it a third the [permission mode](agents.md#permission-mode) ("Permission mode",
also a block of its own), for agents that have modes. A thread started by another may not run
looser than the thread that started it, so the stricter modes alone are offered there, and
"Default permissions" (the agent's own configuration) only if the parent has no mode either. All
of them are locked while a turn runs. Both selects show how strong the setting is, on the chip and
in its list, where each level also has a line on what it means: effort as rising bars (how far up
the model's own list of levels it is, so the names do not matter) on a cool-to-vivid ramp, the
permission mode as an icon of its own (an eye for read only, a hand for ask every time, a pencil
for accept edits, a checked shield for auto review, a crossed-out shield for full access) on a
ramp from green to red, the riskier end tinted. "Default" stays grey; for effort it shows the
level the session said it runs or, before it says, the level the model defaults to, when the model
says. The bar under the message box stays one line;
as it narrows, the effort and permission chips keep only their marks, then the model's name is
shortened and, once only a few letters of it would show, the model chip keeps only the agent's
mark; then the started-agents chip keeps only its count, the status a dot and the context its
ring; where it is narrowest the send button keeps only its arrow and the context goes (the Context
panel still shows it). A chip that still does not fit is left out whole rather than cut. Their
tooltips still name everything, and the send button and its
delivery toggle are always there. An archived thread has no composer, so its header shows the
agent, model, effort and permission mode (if one was set) it ran with instead.

Typing `/` at the start of a message or after a space opens a list of skills over the composer:
the qcc skills this thread's sessions get, marked `qcc`, and the ones its agent finds by itself,
asked in the thread's working directory so the project's own (`.claude/skills`, `.agents/skills`)
are there too, marked by where the agent has them from. Under them, in a group of their own, are
the agent's slash commands (built-in ones that work in qcc, the user's and the project's; see
[Slash commands](agents.md)). Whatever is picked is written `/name`, for every agent; the agent's
provider sends it the way that agent runs it. The list shows what is known at once and looks again
in the background each time it opens (at most every few seconds per thread), so a skill or command
added on disk shows up a moment later without restarting anything. Typing `@` the same way lists the files
and folders of the thread's working directory (its worktree, for a thread in one): what git
ignores, `.git`, `node_modules`, `target` and the like are left out. Both lists narrow as you type,
fuzzily (`cmpsr` finds `src/Composer.tsx`; a letter in a file's name, at the start of a word or
right after the previous one counts more), at most 50 entries. ↑ and ↓ move, Enter or a click
puts the entry in (`/name ` or `@path `) instead of sending, Tab does the same except that on a
folder it puts in `@folder/` and goes on listing what is inside, and Escape closes the list until
the next word. A path with spaces is written in quotes.

The middle of a thread is always the conversation. What you open from it — a file, a diff, the
changes, a page — opens in a tab of the [side panel](#side-panel) beside it. Only a block you have
placed over the conversation yourself (see [Block layout](#block-layout)) gives the middle a row of
tabs, with the timeline as the first of them.

A command is one line, folded, while it runs and after. While it runs, the last line it printed is
under it ([which agents say what a command prints](agents.md#output-while-a-command-runs)).
Unfolded, it shows the output in a low box that scrolls inside and stays at its end; scroll up in it
and what you read stays still, with "↓ 23 new lines" to get back to the end. The box says how many
lines there are, `Live` while more may come, and copies the output. Of a very long output it shows
the end and says how many lines came before. The wheel scrolls the box once you move the pointer
into it; while you scroll the timeline past it, the timeline keeps going. A command the agent left
running when it went on stays in the timeline as running, "in the background", until it ends.

### Stopping what an agent runs

A command, monitor or sub-agent that runs has a square after its line; under the pointer it turns
into a red **Stop**. It stops that one task, without asking again, and the agent's turn goes on. The
line says "stopping…" until the agent confirms, then "stopped by you" and how long it ran; what it
printed stays. If it could not be stopped, a message says why. A sub-agent is stopped on its own
line, not on its steps. The square is there only where the agent can do it
([which tasks of which agents](agents.md#stopping-one-task)).

A tool's output unfolds to its first 12 lines with "Show all N lines" under them. What you open or
close stays where it is on the screen: the timeline stops following the end until you scroll.

Actions say how long they took after their title, faintly: "Ran cargo test · 47s", "Thought for
12s". One that took under 2 seconds says nothing, which also leaves out the zero durations of
history imported or forked from elsewhere and of items an agent reports only once they are done.
An action still running counts up once it has gone on for 5 seconds. Under the last reply of a
finished turn, beside its copy button, is how long the whole turn took. Hovering a duration shows
when the action started and ended.

Under that reply, a line says how the turn came out, for example
`5 files edited +120 −34 · tests passed · commit abc1234`. It is read from the turn's own
timeline, and says nothing it cannot tell from it:

- **Files** are those the agent reported editing, each counted once; a file changed by a shell
  command is included only when the agent says which. Lines are summed over every edit, so they
  can differ from the net diff, and there is no total when an edit came without a diff. Clicking
  the count opens **Changes**; the arrow beside it lists up to 12 files, each opening its diff.
  Both show what **Changes** shows, so work already committed in a thread without a worktree is
  not there.
- **Tests** are the turn's last recognised test run (`cargo test`, `pytest`, `go test`, the
  `test` script of npm, pnpm, yarn or bun, vitest, jest, Gradle, Maven, `make test` and a few
  more), with "before the last edit" when files were edited after it. Nothing is shown when its
  result is uncertain: piped into another command (`cargo test | tail`) without a failure in
  the output, followed by commands that hide its exit code, sent to the background or cut short.
- **Commits** are those `git commit` printed in a command that succeeded; hovering a hash shows
  the subject. A later rebase or reset in the turn is not followed.

A turn with none of these, one still running and one that ended without a reply have no line.

Three or more finished actions in a row (commands, reads, searches, tool calls, thoughts) fold
into one line that counts them: "6 steps · 2 commands · 2 reads · 2 thoughts 52s", the time from
the start of the first to the end of the last. While the agent is still at them the line is open;
once it writes a reply it folds, and clicking it unfolds the steps again. Thinking with nothing
written is left out. What should not be missed stays a line of its own, where it happened: an
action still running, one that failed or was declined, an edit, a sub-agent, anything that names a
thread, and an action with a note on it.

A block of code that names its language is highlighted and carries the name on its border; a
block without one, in a language the app does not know, or a very large one (over 3000 lines,
100,000 characters or with a line over 2000) stays plain text. The button at its top right, shown
while the pointer or the keyboard is on the block (always on a touch screen), copies the source
exactly as written. The same goes for markdown drawn elsewhere, such as a `.md` file or a skill.

Under each of the agent's replies, a copy button (shown while the pointer is over the reply)
puts the reply on the clipboard as the markdown the agent wrote. Selecting text anywhere in the
timeline brings up a **Reply** button over the selection: it makes a card quoting the selection
in the composer and puts the cursor in it, so you can write your answer at once (see
[Replies and notes](#replies-and-notes)). The button goes away with the selection, on scrolling,
on Escape or on a click elsewhere.

**Voice input.** The microphone button beside the paperclip dictates into the composer: click it,
talk, and click it again (the button shows how long it has been recording), or hold
**Ctrl+Shift+Space** (Cmd+Shift+Space on macOS) while you talk and let go; a short tap of the
shortcut starts a recording and a second tap ends it. Escape drops the recording. While the
recording is turned into text the button spins; the text then goes in at the cursor, replacing
any selection, and nothing is sent by itself. A recording stops by itself after three minutes.
What went wrong (no microphone, access refused, no speech heard, the sign-in rejected) is said in
a few words beside the button. The recording is turned into text by a plugin with the
`transcription` permission: the bundled **Codex voice input** sends it to OpenAI through your Codex
sign-in (`~/.codex/auth.json`: a ChatGPT sign-in or an API key), the way Codex's own voice input
does, so it shows only while you are signed in to Codex (`codex login`) and the session has not
expired. OpenAI may keep the recording for a while on its side. Turning the plugin off in the
settings takes voice input away. The button is not shown where the page cannot record: in the
browser app over plain HTTP (browsers give the microphone only to HTTPS and `localhost`; see
[Remote access](remote-access.md)). On macOS the system asks once whether qcc may use the
microphone. Like the other chips, the
button is a block (**Voice input**) the layout can move or hide.

### Replies and notes

**Reply** and **Note** collect remarks and questions while you read a long reply, to be sent
together. **Reply** over a selection is for answering at once: the cursor moves to the new card in
the composer. **Note**, beside it, lets you write where you are and read on: a popover opens under
the passage, which is highlighted while you write (Enter saves it, Shift+Enter breaks the line,
Escape cancels; a click elsewhere keeps the popover open once you have typed something). The note
button under a reply (beside copy) leaves a note on the whole reply.

Both make the same card inside the message box, above your text: a number, the quote on one line,
and your text under it, which you can edit there; the cross removes the card. A click on the quote
scrolls to the passage it was taken from. The same number stands at the end of the passage in the
reply (by the first line for a note on the whole reply); a click on it or on the highlighted text
opens the text in a popover, where the bin deletes the card (so does saving a note empty). The
passage is looked for in the reply as it is drawn, ignoring whitespace, so a selection across
bold, code, links or list items is found; when the same text occurs twice, the occurrence where
you selected wins. A card whose passage cannot be found (a selection that ran past the reply, or
not in an agent's reply) has no number in the timeline and is otherwise the same.

With two cards or more, a menu over them picks their order:

- **As in the reply** (the default): by where the quoted passages are in the thread. Offered with
  two or more notes on the thread's replies; notes on a web page have no place there.
- **As added**: the order you made them in.
- **Custom**: your own. Drag a card by its handle, or press Alt+↑ or Alt+↓ on it, and the order
  becomes custom; a card made after that goes to the end.

The numbers and the message that is sent follow the order of the cards. With only one order to pick,
there is no menu.

Cards are not sent by themselves: they go out with your next message, and you can send with
nothing else typed (the button says how many there are, as in **Send · 3 notes**). Each card
becomes a short markdown quote of what it is on (at most four lines and 280 characters, cut at a
word and ending with `…`; for a whole reply, its beginning), followed by its text. After the cards
come a `---` rule and whatever you typed:

```markdown
> use a mutex around the cache

Why not a channel here?

> retries three times

Is three enough for the flaky CI?

---

Otherwise looks good, go ahead.
```

The timeline draws such a message as pairs of quote and answer, with your other text under a line;
a click on a quote scrolls to the passage in the reply, if it can still be found. A message you
wrote yourself is drawn this way only if it begins with a quote with a blank line under it.

Once the message is sent the cards leave the composer, and the passages stay in the reply's text
read-only: underlined with dots, with a muted marker that shows what you wrote on hover or click.
Each thread keeps its own cards, like the text typed in its composer: they stay when you switch
threads, but they are lost when the app closes (the marks of sent ones too: what reached the agent
is in your message).

Beside the copy button of each turn's last reply, a **…** menu holds what can be done from that
reply; for now, **Fork the thread from here…** (see [Forking a
thread](agents.md#forking-a-thread)). An entry that cannot be used is greyed out, and its tooltip
says why (opencode forks only from its latest reply; a reply from before qcc could fork has no
point to fork from). The dialog offers to restore the files as they were after the reply, when a
checkpoint holds them (the fork then gets a new worktree; see [Going back to the files of a
turn](agents.md#going-back-to-the-files-of-a-turn)), and asks where the fork works — the same directory, or a new worktree,
the default for a thread that has one, with a word on what does not go along — and for an optional
first message, then opens the fork. A fork has a button back to its thread in the header, and its
timeline starts with a "Forked from …" line; **Show the conversation before** unfolds that
thread's conversation up to the fork above the fork's own, dimmed.

**Rewind here**, beside the same buttons, takes the thread itself back to that reply (see
[Rewinding a thread](agents.md#rewinding-a-thread)); it is also in the **…** menu, greyed out
with the reason when it cannot be done (a turn is running, the agent cannot go back, the reply is
from an earlier conversation). The dialog says how many later turns the agent forgets and, when a
checkpoint holds the files as they were after the reply, lists each file that would be
overwritten, deleted or brought back, with **Put the files back too** (ticked when it can be); it
reminds you that the files as they are now, your own edits included, are saved first, and that
files git ignores are left alone. In the timeline a **Rewound to turn N** mark folds the turns the
agent forgot (**Show the rewound turns** unfolds them, dimmed) and, until the next turn starts,
offers **Undo rewind**, which confirms the same way.

Over the composer stands the agent's **task list**, when it keeps one (see [Task
list](agents.md#task-list)): a line with how many entries are done (`Tasks 3/7` and a bar) that
unfolds into the whole list, the entry in progress highlighted and the ones done struck through.
Folded, the line says what the agent works on, in the agent's own words when it gives them
("Running the tests"). It stays folded or unfolded as you leave it, for every thread, except that a
list the agent has finished starts folded; once the turn that finished it is over, the panel goes
away until the agent starts a list again. Each change of the list is
also a "Updated the task list 3/7" line in the timeline that unfolds into the list as it was then.
Like any block it can be moved (right-click it): to the chips under the input field, say, where it
shows only `3/7`.

Right over the composer stands the **background activity** line, while there is something to show:

- threads the agent is starting ("Spawning 3 subthreads");
- threads it waits on with `qcc thread wait` ("Waiting on 2 subthreads", a small segment per
  thread, how many finished, `1/3`, and for how long). Threads that only work on their own, with
  the agent not waiting on them, are not shown. When all of them completed it says so for a few
  seconds and goes away; when one failed or was stopped it stays until you dismiss it (×) or send
  the next message;
- a thread started from here that waits for your answer ("1 subthread needs attention"), waited
  on or not;
- the thread's worktree being made ("Preparing worktree"), or a failure to make it;
- the agent asking you something in the timeline ("Waiting for approval");
- what the agent itself [waits on in the background](agents.md#background-waits): a command it left
  running ("Running cargo build", with its time when the command is in the timeline), a monitor, a
  sub-agent, a timer or a scheduled prompt, or "3 background tasks" for several;
- background tasks [you stopped](#stopping-what-an-agent-runs), while the agent is at rest:
  "Stopped cargo test · the agent will know with your next message". **Tell agent now** sends the
  agent a message about it at once, which starts a turn; × only puts the line away.

A background task has a square that stops it, on the line itself when it is the only one and on its
row in the details; **Stop all** stops every one that can be. On "Waiting on 2 subthreads" the
square stops the waiting, not the threads.

The most pressing one leads the line (a failure, then what waits for you, then work under way),
and `+2` counts the others. A click unfolds the details of each: a row per thread (a click opens
it), and per background task its kind, label and when it fires ("fires in 4m", "gives up in 5m" for
a monitor, "every minute, next in 30s") or how long it has run. Moved to the chips, it shows the leading line.

### What agents are told

Every session of every agent starts with a short list, added by the bundled `desktop` plugin, of
what the timeline draws from a reply and when it is worth it: Markdown tables, [Mermaid](#mermaid)
diagrams, [charts](#charts), [HTML mockups](#html-mockups), [pictures](#pictures) named by their
path and file paths in backticks, which become links. It asks the agent to use them only when they
are clearer than prose. The format of charts is in the `qcc-charts` skill; with that skill off, the
list tells the agent to use a table instead. The list is sent wherever the thread is read from, so
it also says that outside the app a reply reads as its source. Two lines at the end tell the agent of
[`qcc browser`](#agents-in-the-browser) and [`qcc terminal`](#agents-in-the-terminal). To stop it, turn the plugin off
(`qcc plugin disable desktop`, which also takes away its skills); sessions started after that do
not get it.

### Mermaid

A ` ```mermaid ` block in an agent's answer is drawn as a diagram, fitted to the width of the
answer, in the light or dark theme (it is redrawn when the theme changes), with a switch to the
source. A block with an error is shown as source plus the error text. The library loads only when
a diagram appears; HTML in labels and scripts are forbidden.

A click on the diagram, or the button in its bar, opens it over almost the whole window, fitted
and centered. The wheel, or a pinch on a touchpad or a touch screen, zooms at the pointer; dragging
moves the diagram. The bar has zoom out, the current scale (100% is the diagram's own size), zoom
in, fit to window and close; the keys are `+`, `-`, `0` (fit) and `Esc`. With `Ctrl`, `+` and `-`
still scale the whole app.

### Pictures

When the agent reads a picture file (`png`, `jpeg`, `gif`, `webp`, `svg`), a thumbnail appears
under the "Read" line. Pictures read by steps folded into one line (see above) are a single row of
small tiles under it, one per file, the last five with a button for the earlier ones. Pictures in
an agent's markdown that name a file, by a relative or absolute path or a `file://` URL, are drawn
too (a path with spaces is written `<my shot.png>` or `my%20shot.png`); in a Markdown file opened
in a tab, relative paths count from the file's folder.

The file is read through the daemon when its thumbnail comes into view, so it works in a browser
over remote access as well, and a file outside the thread's directory is read as when you open it.
What you see is **the file as it is now**, which may differ from what the agent saw: a
`screen.png` it has overwritten shows the new picture. It is read again when a later step names it
and when the agent ends a turn. A file that is gone, over 16 MiB or not a picture leaves a line
saying so.

A picture of a web address is **never loaded**, since loading it could tell someone what the agent
put in the address. It is shown as its description and a link that opens in the system browser.
Small `data:` pictures (up to 256 KiB) are drawn. An SVG is drawn as an image only: its scripts do
not run and it loads nothing.

A click on a picture, or on an attachment, opens it over almost the whole window, with the zoom,
dragging and keys of a [diagram](#mermaid); **Open file** there opens the file in a tab.

### Charts

A ` ```chart ` block in an agent's answer holds data as a small JSON and is drawn as a chart:
`line`, `bar` (grouped or stacked), `area` or `scatter`, with up to six series.

```json
{
  "type": "line",
  "title": "Request latency",
  "x": { "label": "Day", "values": ["2026-03-01", "2026-03-02", "2026-03-03"] },
  "y": { "label": "Latency", "unit": "ms" },
  "series": [{ "name": "p50", "values": [12, 14, null] }]
}
```

`x.values` are categories, numbers or dates (`2026-03`, `2026-03-01`, `2026-03-01T12:30`,
optionally with a zone, which the axis then shows in UTC); `null` in a series is a gap. A switch
shows the **Chart**, the same data as a **Table**, or the **Source**. Point at the chart, tap it,
or focus it and use the arrow keys (Home, End, Esc) to read exact values. Series differ by marker
shape, line dashes or bar hatching as well as color; bars start at zero; crowded axis labels are
slanted or thinned, and a bar chart too wide for the screen scrolls.

The format is strict: an unknown field or a mistake shows the source with what is wrong. While the
agent is still writing the block, a placeholder stands in its place. A block takes at most 100 x
values for bars and 1000 for the other types. Agents learn the format from the `qcc-charts` skill
of the bundled `desktop` plugin.

### HTML mockups

A ` ```html ` block in an agent's answer can be shown as the page it describes, with a switch
between **Preview** and **Code**. A whole page (one starting with `<!doctype html>` or `<html>`)
opens as a preview; a snippet opens as code, unless the block is marked ` ```html preview `. The
preview is as tall as the page, up to a limit past which it scrolls. Its bar sets the page's width:
as wide as the answer (**Fit**), **Mobile** (375 px), **Tablet** (768 px) or **Desktop** (1280 px);
a page wider than the answer is shrunk to fit. A button shows it full screen.

While the agent is still writing the block, the page grows in place, element by element: what is
already drawn stays put, new elements fade in (unless the system asks for reduced motion), and a
reader at the bottom of the preview is kept at the growing end.

The page is drawn in a sandboxed frame: its scripts never run, it loads nothing from the network
or the app (only inline styles and `data:` pictures and fonts), forms do not submit and links go
nowhere. Ask the agent for a self-contained page.

### Changes

A tab of the [side panel](#side-panel): press `D` in its "+" menu, or click the changed files under
a reply, in the summary or on the panel's first page. At the left stand the changed files under
their folders, each with how it changed and how many lines, the one in view highlighted; a click
scrolls to its diff. In a panel too narrow for both, the list folds into the button
**4 files +212 −9** at the start of the header, and the diff has the whole width; **Expand** in the
panel's strip gives it the whole thread view.

It shows the combined diff: for a thread in a worktree, everything it did; for
a thread in its own checkout, what is uncommitted relative to `HEAD`. Once a worktree thread has
commits, a picker at the start of the header narrows the diff
to the uncommitted work, to one commit, or to a run of them: shift-click a second row. The
uncommitted work is a row too, so "this commit and everything after it" is one shift-click. When
the agent amends or rebases away a commit you were looking at, the view goes back to all the
changes. Next to each changed file (in the list and in its header) a button opens the diff of that
file alone in a tab of its own, kept current as the agent works. In the list the buttons show under
the pointer. The button at the end of a changed file's header shows the whole file, with the changes
marked in place, and scrolls to the first of them; pressed again, it goes back to the changes
alone. It is per file, kept while you switch between parts of the work, and the whole file is
read again when the agent changes it. While you scroll, the header of the file at the top stays
pinned there until the next file's header pushes it away, so its path, counts and buttons are
always at hand.

The unchanged lines a diff leaves out — before the first change, between changes and after the
last — can be shown a step at a time, as on code hosts. The gutter of each hunk header (and of a
row closing a file's diff) has buttons: **↓** shows 20 more lines under the hunk above, **↑** 20 more
over the hunk below, and **↕** the whole gap (a gap of 20 lines or fewer has only that one). The
header says how many lines it hides; once a gap is shown whole it goes, and the hunks around it read
as one. The lines keep their numbers on both sides, can be commented on, and are found by the
search below. The first click on a file reads it whole (the same read as **Show the whole file**,
in the part of the work shown), so later steps cost nothing; what you expanded is kept while you
show the file whole and back, and forgotten when the agent changes the file. A diff tab shows only
the changes.

**Ctrl+F** (**Cmd+F** on macOS) with the focus in Changes
opens a search bar over the diff. It finds the text, ignoring case, in the files' paths and in the
lines the diffs show (added, deleted, context and expanded lines; not hunk headers), marks every
match and says which of how many is current (`3 of 12`). **Enter** and the down arrow go to the
next match, **Shift+Enter** and the up arrow to the one before; the view scrolls to it, sideways
too, and unfolds a folded file. While a search is open every file's diff is read, so matches in
folded files count too; until they are all read the count ends with `+`. **Esc** closes the bar
and clears the marks; **Ctrl+F** again keeps the last query, selected.

Code in diffs — here and in
edits in the timeline — is highlighted by the file's language (by extension or name). Collapsed and
very large files stay unhighlighted.

A click on a word in a diff marks where else it stands in that file's diff — on added, deleted
and context lines alike, not in other files and not in hunk headers — as in [Files](#files):
the file's header says which of how many (`2/5`), **F3** or **Enter** (with **Shift**, back)
goes from one to the next within the file, **Esc** clears, and **Shift+F12** or **Usages** lists
where it stands in all the thread's files (see [Files](#files)). The same works in a diff tab and in
the diff of an edit in the timeline. Only the lines shown count: a folded file has none, and
with **Show the whole file** the whole file does. **Ctrl+click** and **F12** go to a definition as in
[Files](#files).

### Files

A file of the thread's directory (its worktree, for a thread in one) opens in a tab of the side
panel, read only: text with line numbers, highlighted by its language (files over 5,000 lines stay
plain), at the line asked for, which is marked and scrolled to. A markdown file is drawn, with a
switch to its source; its links to other files of the directory open them too. An HTML file
(`.html`, `.htm`) has a **Preview** beside its source, the same as an
[HTML mockup](#html-mockups) in an answer; it shows only what the file holds, not the styles or
pictures next to it, and follows the file when it is read again, in place and keeping the scroll.
To see the page with its styles, scripts and files, press the globe button beside the switch,
**Open in browser** ([below](#a-page-made-of-the-threads-files)); a line over the preview offers it
when the page has scripts or stylesheets the preview leaves out. A picture is shown
as itself; a binary file, or text over 2 MiB, only says its size. The header has the path, a
button that copies it, **Open in editor** (the editor of [Open in editor](#open-in-editor), on that
file) and a button that reads the file again. The file is also read again as the agent edits
files and when it ends a turn.

A click on a word of the source (a name, a number: letters of any script, digits and `_`, with
`$` in JavaScript and PHP and `-` in CSS, Nix and Lisps) marks every place the same word stands
in the file, whole and with the same case; the one clicked is stressed, the header says which
of how many it is (`3/17`) and ticks beside the scrollbar show where the others are. **F3** or
**Enter** goes to the next one, with **Shift** to the previous, round past either end, while the
file has focus; **Esc** or a click on blank space after a line clears the marks. Selecting text with the
mouse leaves them as they are, so text can still be copied.

**Shift+F12**, or the **Usages** button the header shows beside the count, lists where the
clicked word stands in all the thread's files, in a tab of its own (`Usages: <word>`; one
per word). It is a plain text search, as ripgrep does it (what `.gitignore` leaves out is not
searched), not a language server's: a name in a comment or a string counts too. The list is by
file, the file the word was clicked in first, each with how many times; each line shows its
number and its text, highlighted by the file's language, with the word marked (a very long line
is cut around it). A click on a line opens the file there with the word marked, as if clicked
in it, so **F3** goes on through that file at once. The header says how many matches in how
many files and has switches for **Whole word** and **Match case** (both on at first) and a
button that searches again; the search also runs again as the agent edits files and when it
ends a turn. A search shows at most 500 matches at first; when it stops early, the count says
`500+` and **Search for more** asks for more, up to 5,000. The same works from a diff (in
Changes, a diff tab, an edit in the timeline): it searches the files as they are now.

A link to a file with a line and a column (`src/a.rs:12:5`) puts the caret there the same way.

**Ctrl+click** (**Cmd+click** on macOS) on a name goes to its definition; **F12** does the same
for the word clicked last. While Ctrl (Cmd) is held, the name under the mouse is underlined. The
definition is looked for first in the file itself, then in the thread's other files that have
the name as a whole word (at most 40 of them, the same language and nearby folders first): one
opens at its line, several are offered in a short list to pick from (path, line, kind and the
line of code), and if there is none the header says so for a moment. The same works in diffs,
from added, deleted and context lines alike, looking in the files as they are now. Next to the
path, the **Outline** button lists the file's symbols — functions, methods, types, modules,
constants — nested as in the code and filtered as you type; picking one goes to its line.

Both read the code with tree-sitter grammars, the way GitHub's code navigation does, not with a
language server: they know what is defined where by its syntax, not by its types, so a method
call on a value finds every method of that name in the thread. Supported languages: Rust,
TypeScript and TSX, JavaScript and JSX, Go, Python, Java and Kotlin. Other files keep
Ctrl+click free and have no outline.

Files open from:

- the **Files** tab of the side panel (`F` in its "+" menu): the directory as git sees it (what `.gitignore` leaves
  out, `.git`, `node_modules`, `target` and the like are not listed), a folder read when it is
  unfolded. Its eye button shows the ignored files as well, dimmed (all but `.git`); the
  choice is a setting for every thread (`qcc desktop set show-ignored-files true`). Only the folders you unfold are read, so a huge
  `node_modules` costs nothing until you open it; the `@` suggestions and the word search keep
  leaving ignored files out. Files open in tabs are highlighted. Files the thread changed are marked (`M`, `A`, `N`, `D`, as in
  Changes) and so are the folders they are in. It is read again when the agent ends a turn and
  by its button. A right click on a file or folder opens it in the system's app (see
  [Open in editor](#open-in-editor));
- paths in the timeline: in an agent's markdown, a link to a local path, and inline code that
  names a file, as `src/lib.rs`, `src/lib.rs:42`, `src/lib.rs:42:7` or
  `src/lib.rs#L42` (with the line); inline code becomes a link only once the file is known to be
  there (the app asks the daemon about the paths of a timeline together and remembers the
  answers; what was missing is asked again after the agent's turn). A step that works on a file
  (an edit, a read, a tool whose input names a file, such as `Read` or `Write`) has a file button
  at the end of its line. A read's path is a link too, and a read of part of a file (Claude
  Code's and opencode's `offset`/`limit`, Codex's `sed -n 'A,Bp'` or `head -n N`) shows those
  lines after the path (`src/lib.rs:120-159`) and opens the file scrolled to them, marked. Codex
  reads files with shell commands; a command that only reads one file is shown as a read. Absolute paths inside the thread's directory count, and so do those
  inside the folder a worktree was made from, which stand for the same file of the worktree;
  any other absolute path opens too (see below);
- the file button on a changed file in Changes.

A file outside the thread's directory opens by its absolute path, which is what its tab shows
and copies, and what **Open in editor** and **Open in the default app** are given. A relative
path never leads outside: the daemon refuses one that leaves the directory by `..` or through a
symbolic link. Such a file is not in the **Files** tab or in Changes, and code navigation stays
within it: the outline, the occurrences of a word and definitions in the file itself work, while
**Usages** and definitions in other files are not looked for. An HTML preview loads nothing from the
disk; [pictures](#pictures) that the timeline or a Markdown file name are read from it to be shown.

### Line comments

A button next to the line number in a diff on the Changes tab opens a
comment field; `Ctrl+Enter` saves. Comments are shown under their lines and follow them when the
code moves. Those whose line is gone are shown above the file or above the diff. While there are
comments, a bar stays above the diff however far you scroll: how many are open (or "Comment 2 of
5" once you step through them), arrows to the previous and next open comment in the order of the
diff (`P`/`N` or `Alt+↑`/`Alt+↓` when not typing; they wrap around at the ends), which open a
folded file, scroll to the comment and mark it for a moment, and **Send to agent**, which
passes the open comments to the agent (see
[Comments on changes](projects-and-worktrees.md#comments-on-changes)). Comments resolved by the
agent are shown struck through, with its note. You can also resolve, reopen or delete a comment
yourself. A comment a plugin left carries the name and the severity the plugin gave it;
**Outdated** means the changes moved on since it was made, so the line may be off. When the comment
comes from the work of another thread, a click on the name opens that thread. **Sent** marks an open
comment already handed to the agent.

### Side panel

What you open stands here, beside the conversation, in tabs with names. `Ctrl+B` or the button in the
thread header shows and hides it. Its strip has, from the left:

- **ⓘ**, the thread's [summary](#summary), and any section you have pinned beside it;
- the tabs, in the order they were opened. Opening what is open already shows it rather than a second
  one, and shows the panel if it was hidden. The tab shown closes with its cross or `Ctrl+W`, any tab
  with the middle mouse button; the right-click menu has Close, Close others and Close all. Drag a tab
  to move it. When the tabs no longer fit, the strip scrolls sideways;
- **+**, with everything the panel can open: **Page** `B` (one more page of the [browser](#browser)), **Terminal** `T` (one more [terminal](#terminal)), **Files** `F`, **Changes** `D`,
  **Agents** `A` (in a thread that has started some), and plugins' sections such as **Merge
  requests** `M`. The letters work while the menu is open; a plugin's section gets the first letter of
  its title if nothing else has it. Beside some of them is what the app knows already: how many files
  changed, how many agents, the number of the merge request. "Closed lately" has the last five tabs you
  closed;
- **Expand**, at the right end: the tab takes the thread's whole view, with the same strip over it.
  Under it stay the agent's last reply on one line and the message box with its cards. It stays
  expanded from tab to tab; **Show chat**, the same button or `Ctrl+B` brings the conversation back.

What an agent opens by itself (a page in the browser, a terminal) gets a tab, but neither shows the panel nor
takes you away from the tab you are on.

With no tab open, the panel shows its first page. "In this thread" has what there is to look at: the
page of a dev server that a running command serves, or an address the thread mentioned, the changed
files, a pull or merge request with its state. "Open" has the same sections as the "+" menu, with the
same letters, which work here too unless you are typing. A pull or merge request is there once its
section was open since the app started: the app does not ask the forge on its own, and says when it
last looked if that was a while ago.

Each thread remembers its tabs, their order and the one shown, also across restarts; archiving a
thread forgets them. Each tab comes back scrolled where it was left (until the app restarts). Where
the thread has no room for both (see [Side panel width](#side-panel-width)), the panel opens over
the conversation, and `Esc` closes it.

The sections are blocks like everything else, and you decide what stands where (see
[Block layout](#block-layout)): **Pin in the side panel** in a tab's right-click menu keeps a section
beside ⓘ in every thread.

#### Summary

The thread on one page:

- **Now**: its state, the number of the turn and how long it has run, or how long the last one took;
- **Context**: how full the window is, and the share of the conversation, tools and MCP, the system
  prompt, memory and skills; **What is in it, request by request** opens the "Context" section;
- **Work**: changed files, the pull or merge request (once its section was open), agents it started
  and what they are at, and the commands run, with how many failed. Each leads to its section, and
  **All activity** to "Activity";
- **MCP servers** of the thread, with their switches (see [MCP servers](#mcp-servers));
- **Thread**: the project; the working directory and the directory it was made from, whole, with `~`
  for the home directory; the state of its environment ("Git worktree: ready") and its base; the thread
  id and the agent's session id, all with copy buttons; when it was created; the thread it was
  started from (and the one that started it on the user's behalf), a click opens it.

The agent, model, effort and permissions are beside the composer.

#### Sections

- "Context": how full the window is, large, with the tokens used of the window and how many are
  still available, and a bar of used, reserved (kept for compacting, hatched) and free room. Then
  "Context breakdown": the tokens in use, a bar of their parts, and a row per part (system prompt,
  tools, memory files, skills, MCP, conversation…) with its tokens and its share of the context in
  use; a part with contents (memory files, skills, MCP tools) unfolds into them. An agent breaks
  its context down between turns; what its requests added since is the part "Since the
  breakdown". Parts loaded only
  when needed ("deferred tools") have a row of their own, outside the window. "Request history":
  the context of the latest request (a hover shows another), and a bar per request of the
  conversation, the latest in the brand color; a dashed line marks where the agent compacts when
  the requests come near it, or else the average request. Then context compactions and the tokens
  the thread spent over all its sessions. For agents without a breakdown, an estimate marked
  "estimate"; its tooltip says how it is reckoned (see
  [What the context is made of](agents.md#what-the-context-is-made-of)).
- "Activity": the thread's state (Running, Waiting, Failed, Idle); the current turn with its
  number and a clock that ticks, or the last turn with how long it took and how it ended; cards of
  turns completed, commands (and how many failed), working time and program runs; failed and
  interrupted turns, average and longest turn, errors and unanswered questions when there are any.
  Below, programs run, tools, MCP calls by server and skills used as bars, the six most used and
  "Other" for the rest, which **View all** unfolds (a row's tooltip has failures and the average and
  longest time).
- "Pull requests" (the `github` plugin): the pull requests of the thread's branch on GitHub, with
  their state, checks, mergeability, reviews and unresolved review threads; like "Merge requests"
  below, it says why when it cannot show them (see [GitHub](github.md)).
- "Merge requests" (the `gitlab` plugin): the merge requests of the thread's branch in GitLab, with
  their state, pipeline, mergeability, approvals and unresolved threads; a title opens the merge
  request in the browser, **Refresh** asks GitLab again. Without a token or a GitLab remote it
  says why, with a button that opens the plugin's settings and the command to run (see
  [GitLab](gitlab.md)). Under an open pull or merge request, **Watch** has the daemon tell the
  thread's agent when checks fail, a reviewer writes or a conflict appears, with the app closed
  too; the panel then shows `watching #42` and **Stop watching** (see
  [Watching a pull request](github.md#watching-a-pull-request)). Plugins can add sections here
  the same way.

"Context" and "Activity" open from the summary. To have them in the "+" menu too, move them to the
side panel in Settings → Layout.

### Browser

Pages beside the chat: open the agent's dev server, look at what it made, point at an element and say
what is wrong with it. A thread may have several, each a tab of the [side panel](#side-panel) named by
its address: by the host, and where two have the same one, by the path or the title too; the tooltip has
the whole address. Each has a size, a scale and a color scheme of its own; the
[profile](#browser-profiles) is the same for all pages of a thread.

- **One more page**: **+** → **Page**, or a link with the middle mouse button or `Ctrl`/`Cmd`+click
  (behind the one you are on), or one the site itself opens in a new tab (`target=_blank`,
  `window.open`). A plain link stays in its tab.
- **A window**: what a site opens to go on speaking with it, such as "Sign in with Google", gets a
  small window of its own with the same profile. When you are done it closes itself, and the page
  that opened it goes on. Its tab says so and brings the window to the front; closing the tab or the
  page that opened it closes the window. See [below](#windows-of-their-own) for which these are.
- A click or a key press opens one tab or window, and a site can open none by itself. A thread has
  at most four windows; sites and agents open tabs up to 20.

Closing a tab unloads its page. If an agent was at work on it, its command ends at once with the reason,
and so do the next ones of that turn until it opens a page or goes to another tab; the other tabs live on.

Like every block, the browser can be moved over the conversation, above the composer or beside it (see
[Block layout](#block-layout)). It then shows one page at a time without tabs, and its ⋮ menu has the
others.

A click on a link to this computer in the timeline (`localhost`, `127.0.0.1`, `[::1]`,
`*.localhost`) shows the tab that has this address, or opens one; other links open in the system browser. Settings → Browser makes that
all links or none. The right-click menu of a link has the other way for both. If you hide the block,
every link goes to the system browser. A tab without a page lists the local addresses the thread's
messages and commands named.

The address field takes an address with or without a scheme (`http` is added for this computer,
`https` for the rest) or a port alone (`:5173`). The page is laid out for the size you choose and
scaled down to the panel, never up: **Desktop** 1280 (the default, unless Settings → Browser says
otherwise), **Tablet** 768, **Phone** 390,
or **Fit**, as wide as there is room. The address field shows both, as in `1280 · 62%`; the scale is
relative to the interface's own. In a narrow panel the buttons that do not fit are in the ⋮ menu,
together with the page's color scheme (the system's, light or dark), find on page, developer tools,
**Open in the system browser**, **Copy address** and **Clear this project's browser data** (or that of
the [profile](#browser-profiles) the page has). **Open in the system browser** is off for
[a page of the thread's files](#a-page-made-of-the-threads-files).

**Expand** in the panel's strip gives the page the thread's whole view (see
[Side panel](#side-panel)). The page has a size of its own there, **Fit** at first.

**Pick an element** marks what is under the pointer with its name and size. A click opens a note:
Enter adds it to the message as a card, next to the [notes on replies](#replies-and-notes), and you
can pick the next one; the wheel scrolls the page meanwhile, `Esc` stops. The agent gets the page's
address and the number of its tab, a CSS selector, the element's text, size and main styles, its picture as an attachment and
your note; of a field it gets the placeholder, never what you typed. When a development build says which file the element is written in (React, Vue, Svelte)
and that file is in the thread's directory, the card and the message name it. The camera button
attaches a picture of what is in view. The console button counts the page's console errors and failed
requests; it lists them over the page and sends one or all to the agent as a card. All of this is
the page's word, so it is cut to a sensible length and sent as a quote.

When a server on this computer does not answer, the tab says so and the page comes back by itself
once it does; **Ask the agent to start it** puts the request in the message box for you to send. A
page that crashed has a **Reload** button.

While the focus is in the browser, `Ctrl+L` goes to the address, `Ctrl+R` or `F5` reloads,
`Ctrl+Shift+R` reloads past the cache, `Ctrl+F` finds on the page and `F12` opens developer tools.
The window's own shortcuts (`Ctrl+B`, `Ctrl+K`…) work from the page too, so a page does not get
those keys.

A page is not loaded again when you switch tabs or threads, move its tab, hide the panel or expand it.
Of all threads together, the six pages shown last stay loaded out of view; an older one is let go and is
loaded from its address when you come back. One an agent is at work on stays, and so do a window and the
pages of its thread. The tabs of a thread, their order and the address, size and color scheme of each
survive a restart; windows do not.

A page is a stranger to qcc: it runs in a sandbox, cannot reach the app, the daemon or your files,
and is refused the camera, the microphone, notifications and the rest; it may only put text on the
clipboard. That holds for windows of their own as well. A download asks where to save the file.

The browser is part of the desktop app only: in a [remote browser](remote-access.md) there is no
such block, and links open in a new tab as before.

#### A page made of the thread's files

**Open in browser** in the header of an HTML file (see [Files](#files)) shows it in a tab of the
browser as a web server would: its stylesheets, scripts, modules, `fetch`, pictures, audio and video
work. Pressing it again shows the same tab and loads it anew. You and the agent use the page as any
other of this computer.

The browser opens no `file://` addresses. Instead the app serves the thread's directory at
`http://127.0.0.1:<port>`, one server for a directory:

- Paths from the root (`/assets/logo.png`) start at the thread's directory. A page in a folder of
  its own that expects that folder to be the root (`/app.js` next to `site/index.html`) works too:
  what is not found at the root is looked for in the folder of the file that asks, and above it.
- A thread that works in your home folder, or above it, serves only the folder of the file.
- A file outside the thread's directory has no button, nor has a hidden one.

The server only reads, and gives less than the directory holds:

- **Hidden files and folders** (`.env`, `.git`, `.ssh`) are never served, and neither are files that
  look like keys (`*.pem`, `*.key`, `*.p12`, `*.pfx`, `*.jks`, `*.keystore`, `*.kdbx`, `*.env`,
  `id_rsa` and its kin).
- **What git ignores** is not served, with two exceptions: `node_modules`, which pages import from,
  and what holds the page you opened. Opening `dist/index.html` serves `dist/`; nothing else that is
  ignored opens with it.
- A symbolic link leads nowhere that is not served under its own name, and never out of the
  directory. There are no folder listings, only `index.html`.
- **Only qcc's browser can read it.** The app adds a secret to the requests of its own browser; the
  secret is not in the address or a cookie. Another program, your system browser and `curl` are refused,
  which is why **Open in the system browser** is off for these pages. A page of another site in qcc's
  browser may link to the server, but cannot load or read anything from it.

The scripts of the page run as those of any website do: they can use the network. Open in the
browser only what you would run.

The server stops when its tabs are closed, when the thread is archived and when the app quits. After a
restart it starts again when you come to such a tab, at the same port if that is free; if the file is
gone, the tab says so.

#### Windows of their own

A page and the one that opened it can speak with each other only if Chromium has made the second for the
first, and a tab beside the chat is not made that way. So qcc goes by what the site asks for:

- `window.open` with a size, a `popup` or a name, or an empty one that the script fills, is a window:
  sign-ins open theirs like that. `window.opener`, `postMessage` and `window.close()` work there.
- A link with `target=_blank` and a plain `window.open(address)` cannot be told apart. They are tabs:
  the page does not know who opened it, and the script gets `null`, as from a blocked popup. A
  sign-in that is written so does not get its answer; open it in the system browser.

The window's title begins with the host it is at.

#### Browser profiles

A profile is a set of cookies and sign-ins, apart from every other and from your own browser. Out of
the box there is one, **Separate for each project**: threads of a project share their sign-ins, and
no other project sees them. In Settings → Browser you can add profiles with a name of their own,
such as "Personal" or "Work", which any thread of any project can use: empty ones, to sign in on
their pages, or [imported](#importing-sign-ins-from-your-browser) ones.

The mark at the left of the address field says which profile the page has: an icon for the separate
cookies of the project, a color and a name for a profile of your own. A click on it opens a menu:

- choose the profile of **this thread's pages**;
- **Use** *name* **for all of** *project*: for its threads that have not chosen their own, those to come
  included;
- **Manage profiles…** opens Settings → Browser.

A thread uses the profile chosen for it, else its project's, else the default one. A thread an agent
started does not take over the choice of the thread it came from. Choosing another profile loads all
pages of the thread anew at the same addresses and closes their windows; if an agent had a page, you
have it then.

The ⋮ menu of a profile in Settings makes it the default, renames it, imports into it again, clears
its data or deletes it. Deleting erases its cookies and site data and what you allowed agents with it;
threads and projects that used it go back to the default.

#### Importing sign-ins from your browser

**Import from a browser** in Settings → Browser copies cookies from a browser on this computer into a
profile, so that you need not sign in again. It finds the profiles of Firefox, Zen, Chrome, Brave,
Chromium, Edge, Vivaldi and Opera, on Linux also those installed with Flatpak or Snap. Take all sites or only
chosen ones; the list goes by the domain you sign in to, so `docs.gitlab.com` is under `gitlab.com`.

- Only cookies are copied, once. Passwords, history and extensions stay where they are, and nothing
  in the other browser is changed. It may be running.
- Chrome and its relatives encrypt their cookies. The key is asked for only when you press
  **Import**, and the system may then ask you to allow that or to unlock the keyring.
- Some cookies stay behind, and qcc says how many and why: those that have expired, those of a Firefox
  container or of a site embedded in another one, and those that cannot be decrypted.
- Cookies without an end date last until qcc closes, as they do until your browser closes. Firefox
  keeps those in memory only, so they are not imported from it.
- On Windows, Chrome and its relatives may bind their cookies to themselves (app-bound encryption).
  No other program can open those; the window says so.
- On Linux the key comes from the Secret Service (GNOME Keyring, KeePassXC, recent KWallet). A
  password that is only in an old KWallet is not found.
- Some sites tie a sign-in to the browser it was made in and ask you to sign in again.

**Import again…** in the menu of a profile brings it up to date from the same browser with the same
sites. The cookies of these sites are replaced: where you have signed out in the other browser, you
are signed out here too. Other sites of the profile are left as they are.

The values of cookies never reach the window, the daemon, agents or logs: the app's main process reads
them from a temporary copy that only you can read, deletes it, and puts them into the profile. There
they are kept as in any browser, in the app's own folder.

#### Agents in the browser

An agent can use the pages of its thread too: open the dev server after a change, read the page, click,
type and look at a screenshot. It does so with [`qcc browser`](cli.md#qcc-browser), which the bundled
`qcc-browser` skill explains to every agent; you can run the same commands with `--thread`. The pages are
the ones you see, with the same address, size and sign-ins. In the timeline its commands read as steps,
such as **Page** *clicked “New invoice”*, with the screenshots under them; a click on a step shows the
command. In a thread with several tabs a step names its own: **Page in tab 2**.

The agent works in one tab at a time, and the others are yours meanwhile: you can type in one while it
clicks in another.

- It opens an address in a tab of its own, behind the one you are on, and goes on in that tab from
  address to address. A page that is open at the address already it takes as it is, yours too, without
  loading it again. Two addresses are of the same page if they differ only in a slash at the end or in
  the part after `#`, unless that is a route such as `#/invoices`. It never leads a tab of yours
  elsewhere by `open`. A tab you send to an address from its address field is yours from then on.
- Without having opened or chosen a tab in a turn, it begins with the page of the card in your last
  message, else with the one you look at or did last.
- It can list the thread's tabs, go to another, open one more, and close those it has opened, but not
  the one you are looking at. Of a page on a site you have not allowed it learns only that it is on
  another site.
- What its click opens is its own too and stays behind; a window stays hidden until you press
  **Show the window** in its tab.

While the agent uses a page, a frame stands around it, a pointer shows where the agent clicks, and a
line at the bottom says who has the page. Its tab has a dot, hollow while you have the page in place of
the agent, and the thread has a globe in the sidebar. The agent never switches your tab, panel or thread and does not take the focus: a page you do
not look at is loaded and photographed out of view, also with the window minimized. The app has to be
open, though; without it `qcc browser` says so.

Your clicks do not reach that page meanwhile, so that the two of you do not fight over it. **Take over**
gives it to you: the agent's command stops, and those that would change the page fail with "the user
took over the page", while reading it still works. Going to another address, back or reloading from the
bar takes over as well. This is about the one tab: the agent may go on in another, but opening the same
address once more is refused too.

**Hand back** returns the page to the agent and tells it so, with the number of the tab. In the field beside the button you can
write what you did, such as "signed in, open the invoices"; `Enter` or the button sends it, and the
field may stay empty. The agent gets it as a message from you: steered into the running turn, queued
behind it for an agent that cannot take a message mid-turn, or as the start of a new one. With your
words go only that the page is its again, that it has to look at it anew and, if the address changed,
from what to what, without the query and the fragment, and naming no site the agent may not use.
Nothing of what you typed or clicked is told, and handing back allows no site. In the timeline the
message shows your words under **Page handed back**, which unfolds into the rest.

At the end of a turn the agent lets go of its page, and all tabs stay. One you took over stays yours past
the end of the turn, with **Hand back**, in two cases:

- your taking over got in the agent's way: a command was refused or cut short, or the agent was told
  that it has not the page;
- you have started to write what you did. Text in the field is never taken away by the end of a turn,
  or by the wait for a command from outside a turn running out.

Press **Hand back** once you have done your part, and the agent goes on. Nothing else gives it the
page back, neither its own commands nor a turn that qcc or another agent starts. Otherwise the end of
the turn clears everything, as there is nothing to hand back.

A page that waits for the agent's sake stops doing so, without a message to it, when you send the
thread a message from the app yourself (the next turn may use the page), switch its profile or the
page is let go. What you have written stays even then, and so does the page with you, until you hand
it back or erase the text and leave the field. Closing the profile to agents and archiving the thread
remove the line with its text. A message sent with `qcc thread send` or from a
[remote browser](remote-access.md) changes nothing. The text is not kept across a restart of the app
or a reload of its window.

Pages of this computer (`localhost`, `127.0.0.1`, `[::1]`, `*.localhost`) are free for agents. For any
other site a card over the message box asks you first, whether the agent named the address, a page
redirected or linked there or opens it in a new tab or a window, or you had opened it yourself:

- **Allow in this thread** lasts until the app closes;
- **Always in** *project* is kept for all threads of the project, or of the folder without one, as long
  as they use the same profile;
- **Deny** holds until the agent's turn ends.

What you allow holds for all tabs of the thread and for the profile they have: in another one, with other sign-ins, you are asked
again. The card says whether the profile has cookies of the site: if you are signed in there, the
agent acts as you. A site is a scheme, a host and a port; `http` also covers `https` of the same host.
The command waits for your answer, up to 100 seconds unless the agent chose another limit, and then
tells the agent that there is none; the card stays, and an answer given later counts for the next try.
**Sites agents may use** in the ⋮ menu lists what is allowed for the thread and takes it back;
Settings → Browser lists the sites you always allow in every project. If you hide the
**Site permission** block, nobody asks you and other sites stay closed to agents.

A profile of your own can be closed to agents: **Agents never** beside it in Settings → Browser. No
agent can then use a page with this profile, not even one of this computer, as the page would come
with your sign-ins. **Agents may use the browser** there closes every page to every agent. Both work at once,
also in the middle of a command, and tell the agent why. When you choose another profile while an
agent uses the page, its command is cut short and you have the page; a question that waited for your
answer is gone with the old profile.

Know the limits of this:

- It guards against an agent's mistakes and against pages that talk it into something, not against a
  hostile program. An agent with a shell can name another thread's page with `--thread`, and whatever
  runs as you can edit the app's files, where the answers and profiles are kept
  (`browser-permissions.json` and `browser-profiles.json` in the app's folder). No command or call of
  the daemon gives a permission, chooses a profile, changes its rule or starts an import.
- A page the agent has used in a turn cannot be led to another site by itself, by a redirect or by a
  window it opened, until the turn ends or you do something in it. Your own pages go where they like.
- Permission is for the page, not for what is embedded in it: a frame of another site is left out of
  snapshots but is visible in a screenshot.
- Snapshots say whether a field is filled, never with what. `qcc browser eval` runs the agent's own
  code in the page and can read whatever the page can.
- What a page says is marked in the output as the website's text, not instructions. That helps an agent
  to tell them apart and cannot make it.

### Terminal

A shell beside the chat, for you and the thread's agent alike. Open one with **+** → **Terminal** (`T`),
with `Ctrl+Shift+~` or, if the thread has none, with ``Ctrl+` ``. It starts your login shell in the
thread's directory: its worktree, if it has one. A thread may have up to 16, each a tab of the
[side panel](#side-panel) named by its number and the program that runs in it.

The shell runs in the daemon, not in the window. Closing or reloading the window ends nothing: when it
is back, the terminal shows the same screen, `vim` or `htop` included, with up to 10 000 lines above it.
Two windows can show one terminal; its size is that of the window you type in. A terminal ends when you
close its tab, when its thread is archived and when the daemon stops. What it wrote is never saved to
disk.

- **Closing the tab** ends the shell. If a program runs in it, the app asks first; to keep it out of
  sight, hide the side panel instead (`Ctrl+B`). Archiving a thread asks too and names what runs in its
  terminals.
- **When the shell has ended**, a line says with which code. What it wrote stays until you close the
  tab, and **New terminal** opens another in its place.
- **Keys.** Nearly all go to the program: `Ctrl+W`, `Ctrl+K` and `Esc` too, also with the
  [Vim mode](#vim-mode) on. ``Ctrl+` `` goes from the terminal to the message box and back; in the Vim mode it goes to NORMAL, and `i` goes
  back. The window
  keeps `Ctrl+,`, the zoom and its shortcuts with `Shift`.
- **Copy and paste**: `Ctrl+Shift+C` and `Ctrl+Shift+V`, or the right-click menu. In a program that uses
  the mouse, hold `Shift` to select.
- **Add to message**, over the terminal and in its menu, puts the selected text into the message box as
  a block of code.
- **Find**: `Ctrl+Shift+F`. `Enter` goes up from the latest match, `Shift+Enter` down.
- **Links** open with `Ctrl`+click: addresses of this computer in the [browser](#browser) beside the
  thread, others in the system's, paths of files that exist in the [file viewer](#files) at their line.
  Hovering shows where a link goes.

The colors are those of the app's theme, light or dark, and a program cannot change them. It cannot
reach the clipboard either (OSC 52 is ignored): what it put there you would paste into a shell.

There are no terminals in a [remote browser](remote-access.md), as its connection is not encrypted, and
none on Windows. To have another shell than your login shell, start the daemon with
`QCC_TERMINAL_SHELL=/path/to/shell`.

#### Agents in the terminal

An agent keeps its own shell for ordinary commands. What goes on for long or needs a screen (a dev
server, logs, tests that watch, a REPL) it can run in a terminal here, where you see it live and can
step in. It does so with [`qcc terminal`](cli.md#qcc-terminal), which the bundled `qcc-terminal` skill
explains to every agent; you can run the same commands with `--thread`.

A terminal the agent opens gets a tab with the agent's mark, behind the one you are on. While the agent
works in a terminal, its tab has a dot and the line over it says so. You can type there at any time.

An agent sees all terminals of its thread, and none of another. It types freely in those it has opened.
In one of yours, which may be a root shell or another machine, a card over the message box shows what it
wants to type and asks you:

- **Allow once** is for this command only;
- **Allow until it is closed** is for the terminal as long as it lives. The line over it then says that
  the agent may type there, and the cross beside it takes that back;
- **Deny** tells the agent to use a terminal of its own.

If you hide the **Terminal permission** block, nobody asks you and your terminals stay closed to agents.

This guards against an agent's mistakes, not against a hostile program: whatever runs as you can talk to
the daemon as the app does. What programs write is marked in the output of `qcc terminal` as not being
instructions, which helps an agent to tell them apart and cannot make it.

### Open in editor

The file viewer has the same button for its file: the editor opens the file, started in the
file's folder.

A file can also be opened in the program the system associates with it (`xdg-open` on Linux,
`open` on macOS, the shell on Windows): the button with a window icon in the file viewer's header
and next to each changed file in Changes (in the list and in its header), or **Open in the default
app** in the menu a right click on a file of the Files tab opens. On a folder the item is **Open in
the file manager**; outside any row it opens the thread's directory. The path is the file's in the
thread's directory, so for a worktree thread it is the worktree's copy.

The button left of the side panel's in the thread header (`Ctrl+Shift+E`, "Open in editor" in
the thread menu, or the palette) opens the directory the thread works in: its `cwd`, which for a
thread in a git worktree is the worktree. It is disabled, with the reason in its tooltip, while
the worktree is not made yet or could not be made, once it is removed, and when the directory is
gone from the disk. If the editor cannot be started or exits with an error at once, the app says
so with what it printed.

The editor is the "Editor" command in Settings, kept by the daemon like the interface scale
(`qcc desktop set editor …`):
`code`, `zed`, `idea --new-window`, or a full path. Quotes and backslashes group words as in a
shell. The directory is passed as the last argument, or in place of `{path}` wherever the command
has it (`--folder={path}`). With the field empty the app takes the first of `code`, `cursor`,
`zed`, `zeditor`, `windsurf`, `codium`, `subl`, `idea`, `idea-ultimate`, `idea-community` it finds
(Settings shows which), and with none of them, the system's default app for a directory
(`xdg-open`, `open`, Explorer).

An app started from a desktop menu does not see the PATH of your shell, so programs are looked up
in the app's own PATH, then in the PATH your login shell (`$SHELL -l`, asked once, for at most
three seconds) sets up, then in the usual places: `~/.local/bin`, `~/.nix-profile/bin`,
`/etc/profiles/per-user/$USER/bin`, `/run/current-system/sw/bin`, `/opt/homebrew/bin`,
`/usr/local/bin`, `/usr/bin`, `/snap/bin` and Flatpak's exports. The editor starts with all of them
in its PATH, in the thread's directory, apart from the app: closing the app leaves it open.

### Side panel width

The thread list and the side panel can be resized by dragging their edge with the mouse (or
with the arrow keys when the edge has focus); a double click restores the original width. Widths
are kept by the daemon (`qcc desktop set sidebar-width 320`, `side-panel-width`), and the thread
always stays visible.

Until you choose a width, the side panel takes half of what the thread list leaves. The width is the
same for all its tabs. It stands beside the conversation as long as that leaves 740 pixels for both,
as in half of a full HD screen with the thread list collapsed, and opens over it otherwise.

### Thread menu

Right-click a thread in the sidebar (on a phone, press and hold it): open, open in editor, rename
(`qcc thread rename`), pin to the top, move to a project, mark as read or unread, copy the id or the path, plugin
commands for the thread (such as handing it off or reviewing its work), stop the turn, archive.
Modules add items through `ui.threadMenuItem`.

### New thread

`Ctrl+N`. The agents on offer (the installed ones and those you turned on, see
[Which agents are offered](agents.md#which-agents-are-offered)) are cards in a row: pick one with a
click. One you turned on whose program is missing is marked "not installed" and cannot start a
thread; with none on offer the dialog shows how to install one, with **Check again**. The first message is the large
field; files and pictures are attached to it as in a thread's composer (the paperclip, a paste or a
drop). Under its text, inside its frame, are chips for the project, the folder (one of the
project's, a recent one, or any directory typed in) and the worktree: "Worktree on" makes the agent
work in a separate git checkout on a new branch, from the base given in its menu (off by default and
not remembered — decided for each thread). Under the field are chips for the model (from the list
the agent returns), effort (the levels of the selected model) and permissions. On a phone the
dialog is a sheet from the bottom, the chips wrap onto more lines, and "Start thread" stays at its
foot.

The agent, model, effort and permission mode start as they were for the last thread in the same
project, or, in a project with no threads started from the dialog yet and outside projects, for
the last thread overall; when that agent is not on offer, the dialog takes the first installed one. The project does not carry over: the dialog opened with `Ctrl+N`, the "New
thread" button or the palette starts with "No project" and the directory of the last thread
started outside a project; opened with a project's "new thread in the project" button, it starts
in that project and the folder last used there (the first one otherwise).

### Projects

In the sidebar threads are grouped by project. A project has the buttons "new thread in the
project" and "project settings" (name, folders and, on its own tab, [secrets](#secrets)).

In the project dialog, folders are added by typing a path (`~` stands for the home directory) and
`Enter` or "+", with "Browse folders", or from "Recent folders": the directories of existing
threads, filtered by what is typed. A folder that a thread works in, or below one, is marked "Git
repository" when it is in one, and "Not found" when it is gone; the app asks the daemon only
through threads, so other folders are shown without a mark. Until it is given a name, a new project
is named after its first folder. Threads outside any project that already work in its folders join
it.

**Import projects…** (Settings → Setup, or the palette) lists the folders you worked in with your
agents that are not projects yet, with a search and "Select all", and makes a project of each one
you check; see [Bring your projects](quick-start.md#bring-your-projects).

A project can have a color, picked under "Color" in the project dialog. The sidebar fills the
background of the project's heading and all its threads with a faint shade of it, folded or not;
projects without a color and folders look as usual.
In the dialog of an existing project the sidebar shows a picked color at once, and closing without
saving brings the saved one back.

A project can have an icon: the button left of its name in the project dialog opens a grid of
about sixty icons, a palette to color them (the shades follow the light or dark theme) and a field
for an emoji instead; "Default" goes back to the folder icon. The icon is shown in the sidebar,
in the project lists of the new thread and "Move to project" dialogs, and, once one is chosen,
next to the project's name in a thread's details. To create a project: "+ Project" or the palette; to move a thread:
the palette, "Move this thread to a project…".

A project, or a folder of threads outside projects, folds with a click on its heading (or `Enter`
/ `Space` on it; `←` folds, `→` unfolds or goes to its first thread, `←` on a thread goes back to
its heading). `Alt`+click folds or unfolds every group, as does the button next to "+ Project".
Folds are remembered between launches. A folded heading sums up what is hidden: a blue pill with
the number of threads waiting for your answer, red for failed ones, orange for working ones, grey
for threads with a new reply, and how many threads there are. The thread you have open stays in
sight under the heading of its folded group, so going to a thread from a link or a
notification does not undo a fold; moving a thread into a folded project unfolds it. While the list scrolls,
the heading of the group in view stays at the top.

`Ctrl+K` opens the command palette.

### Back and forward

Between opened threads and screens, as in a browser: `Alt+←` / `Alt+→`, the side mouse buttons, or
the arrows in the sidebar header.

Within a thread, the history also remembers the tabs of its side panel: showing another tab,
opening a file or a diff (a link in the timeline, the file tree, a Usages row, a symbol in the
outline) and going to a definition (`Ctrl`+click or `F12`, in another file or in the same one) are
each a step. Before you leave a file, the history notes where you were in it: the spot you last
clicked (so going back marks that word again) or else the line in view. Back goes to that thread
and tab, opens the tab again if you closed it, and scrolls the file to that line; forward goes back
to the definition. Moving between a word's occurrences with `F3` / `Shift+F3`, scrolling and a
tab's own switches (Usages' whole-word and case toggles) are not steps. The last 100 places are
kept, and only while the window is open.

### Vim mode

For working the window with the keyboard alone. It is off until you turn it on in **Settings →
Keyboard** (or with "Turn the Vim mode on or off" in the palette, or `qcc desktop set vim-mode on`),
and each device keeps its own choice. There is no such mode in a phone's narrow layout.

In INSERT you type as usual. `Esc` in the message box goes to NORMAL, where letters are commands,
and `i` goes back to writing; so does a click into any text field. `Esc` belongs first to what is
open: a completion list, a recording, a menu, a dialog, the search in Changes, a panel over the
thread.

A line along the bottom of the window says which mode it is (a click on it changes the mode), which
part of the window has the keys and what of a command is typed so far. At the right are a few keys
that work where you are, and the place of the cursor among the messages and steps of the thread.

A bar in the margin of the timeline marks the block the cursor is on. An answer is gone through by its
paragraphs, headings, list items, quotes, blocks of code, tables, diagrams and pictures; your own
message, a step and a card are a block each. While an answer is being written the cursor goes through
the blocks that are finished, and at the end it follows the answer.

`?` lists every key, and so does the Keyboard tab. In short:

| Keys | What they do |
| --- | --- |
| `j` `k` | The next and the previous block of the timeline. A block taller than the view is scrolled first |
| `)` `(` | The next and the previous sentence of an answer, highlighted. `j`, `k` or `Esc` go back to blocks |
| `]` `[` | The next and the previous message or step as a whole |
| `{` `}` | Your previous and next message |
| `Ctrl+D` `Ctrl+U`, `gg`, `G` | Half a page, the start, the end, where the timeline follows the answer again |
| `o` or `Enter` | Fold or unfold a step or a group of steps; `j` and `k` go through the steps of an open one |
| `y`, `r`, `c` | Copy the sentence or the block, reply with a quote of it, leave a note on it. A block of code is copied as code alone, other blocks as they were written, in Markdown |
| `Y`, `R`, `C` | The same with the whole message |
| `H` `L` | The zone on the left or on the right: thread list, thread, side panel. A line along the top marks the one that has the keys |
| `J` `K` | The next and the previous thread, in the order of the list |
| `ga` | A thread that waits for you, one after another |
| `gt` `gT` | The next and the previous tab of the side panel; `3gt` is the third |
| `:` `?` | The command palette, the list of keys |

A note opens a field to write in; once it is saved or cancelled, you are back in NORMAL at the same
place.

In the thread list `j` and `k` go through its rows and headings, and `Enter` or `o` opens a thread or
folds a group. In the side panel and on the other screens they scroll. A number in front repeats:
`5j`. The window's shortcuts (`Ctrl+K`, `Ctrl+W`…) work in both modes, and letters are taken by
their place on the keyboard when the layout is not a Latin one.

When the cursor comes to a card that waits for you, the card has the keys: digits, arrows and
`Enter` answer questions as they do without the mode. A permission is never given by a letter: `h`
and `l` (or the first `Enter`) choose a button, and `Enter` on it presses it.

A page in the [browser](#browser) has every key for itself, `Esc` too; `Ctrl+[` goes from it, or
from any field, back to NORMAL.

A [terminal](#terminal) you come to with `L` or `gt` leaves the keys to NORMAL: `j`, `k`, `Ctrl+D`,
`Ctrl+U`, `gg` and `G` go through what it wrote. `i`, `a` or `Enter` starts typing in it, and then
every key is the program's, `Esc` and `Ctrl+[` too. ``Ctrl+` `` goes back to NORMAL in the side panel,
where `H`, `L` and `gt` lead on and `i` leads back in. Once its shell has ended, `i` writes a message,
as everywhere else.

### Settings

The settings screen has tabs on the left: General, Agents, Plugins, Layout, then one per section a
plugin or module adds (Keyboard, Browser, Secrets, Setup, About). A red mark on a tab tells about a problem inside it: an agent you
turned on or made the default whose program is not found, a plugin that cannot start. The screen opens on the tab it was left on while
the window is open; "Arrange blocks" opens it on Layout, and "Secrets" on Secrets. Changes to the
daemon's settings (default agent, agents, plugin settings) are kept as a draft across tabs until
**Save** or **Discard** in the header.

General: interface scale, timeline text size and whether to show example plugins (echo) under
Appearance; the default agent and the editor under Behaviour. Interface scale is the whole window:
`Ctrl+Plus` / `Ctrl+Minus`, as in a browser, or the buttons here; it can be reset to 100% here or
from the palette. Timeline text size (85% to 150%) scales only the conversation — messages, replies,
code blocks, tool steps — and the text typed in the message box, on top of the interface scale, so
the timeline can be read larger while the sidebar and headers stay compact. Change it here or with
"Larger timeline text", "Smaller timeline text" and "Reset timeline text size" in the palette, or
with `qcc desktop set zoom 125` and `qcc desktop set timeline-text 110`. In a phone's browser the
interface scale is the browser's own zoom: the page is laid out narrower and stretched to the screen. Editor: what
[Open in editor](#open-in-editor) runs.

Agents: one folded card per agent. Its header shows the name, a short summary of what its new
threads start with (model, effort, permission mode, how many environment variables), "not
installed" when its program is not found, and the "Offer in pickers" switch (whether to offer the
agent for new threads). Unless you flip the switch, it is on exactly when the agent is installed. A
click on the header (or Enter/Space) unfolds the card: whether you chose or installedness decides
(with a way back to the latter), how to install a missing agent, the program path, and the model,
effort, permission mode and environment variables of new threads. **Check again** looks for the
programs once more.

Plugins: one folded card per plugin, like the agents'. Its header shows the name, id and version,
the start of its description, "bundled", "example" and "off" marks, a red mark when it cannot start,
and a switch that turns it on or off at once (bundled plugins too). Unfolded, the card shows the
description, what the plugin adds, what it may do, why it cannot start, and its own settings. A
plugin turned off stops: its agents, workspaces, commands, skills and screens disappear from the
window, and its threads can be read but take no messages until it is back on. Turning off a plugin
whose agents are working asks first; confirming cuts their turns short. See
[Turning plugins on and off](plugins.md#turning-plugins-on-and-off). A plugin setting that names a
secret shows whether it is set, with buttons to set it, give it a new value or delete it (the
global value; a project's own is set in the project); a list of rows (the GitHub or GitLab servers) is edited
as a small table with Add and Remove. A plugin's view can open its card: the GitLab panel's **Open
GitLab settings** goes to the Plugins tab with the GitLab card unfolded (and the GitHub panel's to
the GitHub card).

Browser, in the app's own window only: the [profiles](#browser-profiles) of the page beside a thread and what agents may do with each,
which links open there, the size of its page, whether agents may use it at all, and the sites you
always allow them. These belong to the app on this computer; `qcc desktop` neither shows nor changes them.

About: the version of the app and whether a newer one is released. The app asks GitHub for the
latest release when it starts and then every hour (**Check now** and "Check for updates" in the
palette ask at once); pre-releases are not offered. When a newer release is out, an **Update to
vX.Y.Z** button appears at the foot of the sidebar; it opens the release's page in the browser,
nothing is installed by itself. Without a network, or when GitHub refuses, nothing is shown.

### Secrets

The Secrets tab of Settings manages the global [secrets](secrets.md). A row shows the name, when the value
was last set and which projects have their own of that name. **Add** asks for a name and the value
in a password field; the pencil sets a new value, the bin deletes the secret after a confirmation.
A value is never shown, not even after it is saved. The box on top says where the daemon keeps
values: the system keyring, or a file and why (no Secret Service, for one). Below the global ones,
"Projects" lists the projects that have secrets of their own, with their names; **Manage** opens
the project's settings on its Secrets tab.

A project's settings (the project's "project settings" button in the sidebar) have two tabs:
General (name, icon, folders) and Secrets. Secrets lists the project's own secrets, each marked
when it overrides a global one of the same name, with the same add, new value and delete; a secret
added there always belongs to the project. A folded list below shows the global secrets the
project's threads inherit, the overridden ones struck through. A project being created has no
Secrets tab yet. The palette has "Add a secret" (with a choice of global or a project, set to the
open thread's project if it has one), "Secrets" (the settings on that tab) and "Secrets of this
thread's project".

When an agent asks for a secret (`qcc secret ask`), the thread waits like for a question, and the
request is a card with the agent's explanation, the scope it will be stored in, a password field,
**Save** and **Decline** — in the timeline and in the lineage
view. Once answered, the timeline keeps one line: "Secret NAME stored", "declined" or "not
answered".

### Notifications

When an agent finishes its turn, fails or waits for an answer, the app shows a system notification:
the thread's title, what happened and the start of the agent's last message or question. A click
on it brings the window up and opens the thread (on Linux desktops that report clicks; elsewhere the
notification only informs). Nothing is shown about the thread you have open while the window has
focus. The notifications come from the bundled `notify` plugin: what it tells about (finished turns,
failures, questions, threads started by other agents) is set in its card on the "Settings" screen,
and its switch there turns them off. Notifications reach you only while the app runs; the daemon does
not keep them for later. See [Following every thread and notifying the user](plugins.md#following-every-thread-and-notifying-the-user).

### Remote access

Settings → Remote access turns on the daemon's gateway for a phone's browser in the local network
(an address to listen on, or this computer's own), pairs a device — **Pair a device** shows the QR
code to scan and the link, once — and lists the paired devices, when and from where each last
connected, with **Revoke**. The tab warns that the traffic is plain HTTP. The palette has "Remote
access". The same app then runs in the phone's browser, in one column on a narrow screen; what it
leaves out there and how it is kept safe is in [Remote access](remote-access.md). There a bar of
tabs at the bottom stays under the thread list and every screen: Threads, then the screens at
the sidebar's foot (Automations, MCP servers, Skills, Settings, in the layout's order), the current
one in the accent color. Five fit; when the layout or plugins put more screens there, the fifth tab
is More with the rest. Pressing the current tab again draws its screen afresh, at its top and out of
what was opened in it (a search, a filter); on Threads it scrolls the list to the top. Inside a
thread the bar gives way to the message box: the Threads button at the top, or the system's back
(Android's back, Safari's swipe from the left edge), returns to the list. The archived threads are
a row at the end of the list ("Archived · 3") and are found by the search; Metrics and the other
screens of the top row are buttons in the header, which keeps one line (New thread is a `+`). A
press and hold on a thread opens its menu, on a group's heading the group's actions.

### Automations

The "Automations" screen (calendar-clock icon) and the palette ("Automations", "New automation"):
prompts qcc sends an agent on a schedule (see [automations.md](automations.md)). Each card shows the
name, the schedule (in words on hover for the simple shapes), the prompt, the agent, model and
directory, when it runs next (one that is off says so beside its name instead) and how its
latest run went. Buttons run it now (a run that starts a
thread opens it; a skipped one says why), edit it and delete it (after a confirmation); the switch
turns its schedule on and off — an automation that is off still runs when you run it by hand.
"Recent runs" unfolds the last 20 runs: when, why (scheduled, missed, by hand), what came of it
with the reason, and a link to the thread with its current state.

The dialog for a new or changed automation takes a name, a schedule (an interval like `every 1h`, a
cron expression like `0 9 * * 1-5`, or a shorthand like `@daily`; the buttons fill in examples), the
prompt, the agent, the directory (typed, picked from a project's folders or browsed), a separate git
worktree for each run, model, effort and permission mode, whether each run starts a new thread or
continues one, what to do while the previous run is still at work (skip, or run alongside / queue),
whether to make up for a run missed while qcc was down, and whether it is on. What the daemon
refuses (a schedule it cannot read, a directory that does not exist) is shown in the dialog.

A thread an automation started has a button with the automation's name in its header; it opens the
Automations screen with that automation's runs unfolded.

### MCP servers

The "MCP servers" screen and the palette. At the top, counters of the servers that are ready,
need sign-in, are disabled or (when any) failed: a click on one shows only those, a second click
shows all again; a search field narrows the list by name, command, URL or agent. Below are two
groups: "Managed by qcc", each row with an on/off switch and a menu (details, edit, remove), and
"From agents", the servers running threads report from the agents' own configs. A row shows the
server's state across threads (the worst one: failed before needs sign-in before ready) and in how
many threads it is in use. A click opens its details: transport, command or URL (names of
environment variables and headers, not their values), where it is configured (for an agent's own
server, that agent's config file or command), which agents get it, the errors agents reported, and
the tools agents have called from it (qcc learns of a tool when it is called). Changes are written
to the daemon immediately and reach running threads too: Claude Code takes them at once, Codex and
opencode after the current turn (see
[Changes reach running sessions](agents.md#changes-reach-running-sessions)). The [summary](#summary)
of a thread has its "MCP servers": how many are ready, need sign-in, are off or
failed; "Managed by qcc" and the agent's own servers in groups that fold, each row with the state
in this thread (and the transport of a qcc server), opening the same details; switches next to the
qcc servers turn them off in this thread only (and let go of an agent's own server it turned off
earlier). The gear and **Manage MCP servers** open this screen.

An HTTP server that signs in with OAuth (see
[Servers that sign in with OAuth](agents.md#servers-that-sign-in-with-oauth)) shows whether qcc is
signed in to it: "Signed in", "Not signed in" or "Sign-in expired", in its row, in its details
(with the reason a refresh failed) and, while a thread waits for it, in the thread's panel. **Sign
in** (in the row, the row's menu, the details and the thread's panel) opens the server's sign-in
page in the browser and waits for the browser to come back to the daemon; then every thread gets the
server. When the browser runs on another computer, the dialog takes the address the browser ended
on instead. **Sign out** forgets the tokens. Adding an HTTP server asks it whether it signs in and
switches "Sign in with OAuth" on when it does; the switch is in the server's form.

### Skills

The "Skills" screen (also from the palette) lists every skill in folding groups: "qcc" first, the
skills qcc's plugins offer, then one group per agent with the skills it finds by itself. The header
counts them all; the search under it looks in names, descriptions and plugins of every group, opens
the groups that have a match and hides the rest. A group's header says how many it holds and, on a
wide screen, how many of qcc's are on or a button that asks the agent again; which groups are open
is remembered. A row is the skill's name, its plugin (not on a phone) and the first line of its
description; qcc's skills have a switch for all threads ("on request" marks those only threads that
ask for them get), and a skill switched off is dimmed. In an agent's group the skills the user has
(their own, the project's, from the agent's plugins or their account) come first, under "Installed",
and the ones the agent comes with after them, under "Built-in"; with only one kind there is no
heading. Within each, the user's own skills come first, then the project's, the agent's plugins',
the synced ones, as the agent's provider orders them; by name among skills of one place. The search
and the counts treat both alike.

A click on a row opens the skill: in a panel at the right of the list (drag its edge to resize it,
the width is kept; the cross or Escape closes it) or, on a phone, on a screen of its own with a
button back (pressing the Skills tab again also goes back to the list). It has the skill's text
rendered (Preview, without the frontmatter), its source (Source), the files of its folder, each
opened with a click (Files), and the frontmatter and where the skill comes from (Details); its "…"
menu switches a qcc skill and copies the name or the path, and in the desktop app opens the file in
the editor. An agent's skill shows its text only when its file is known: Codex and opencode say
where it is, and for Claude Code it is the user's or the project's `.claude/skills/<name>/SKILL.md`;
skills of Claude Code's plugins are listed without their text.

Skills live on this screen only, not in the settings. One thread's own choice is made from the CLI: `qcc thread skills <thread> --on/--off <name>`.

### Agents started by agents

In the sidebar children stand under their parent, indented and joined by a line down from the
parent's chevron, and a family is set apart from the threads around it. A parent's row has a light
background of its own and ends with a branch icon and how many threads it started; a child's row
leaves out the time, which is in the title's tooltip. The chevron
folds and unfolds the family, and which families are folded is remembered. A folded family counts
every thread hidden in it and shows a dot when one of them waits for an answer or failed. Opening
a thread (from a notification, the activity list or the command palette) unfolds the families it is
in; they can be folded again while it is open.
A thread can be dragged with the mouse: onto the middle of another thread — it becomes its child;
onto the edge between threads — it goes next to them; onto a group header — it becomes standalone.
Moves are allowed within a group. If the daemon would not accept a move (the thread is freer than
the new parent, or the target is its own descendant), a tooltip at the cursor says why before the
button is released. A thread with children has an "Agents" section in its side panel (what each one is doing; their
permission requests can be answered right there), and a child has a button to its parent in the
header (the parent's name is in its tooltip). Under the input field of such a thread there is a **Started agents** chip: how many
children there are and how many of them are waiting for an answer (in blue, and the chip is
highlighted), working, failed and finished. A click opens the list of children
(those waiting first) with a jump to each and a link to the "Agents" tab. In the tab the children
are shown as a tree (grandchildren under their parent; "Direct" keeps only direct children);
archived ones are hidden behind a switch with their count. Filters by status (Waiting, Failed,
Working, Idle, Done) and agent, search by title, sort order (as started, recent, by status). If only
a grandchild matches, its parent stays as a faded path row. The view (archive, depth, order) is a
setting for all threads (`qcc desktop set agents-sort recent`); filters are remembered per thread while the window is open.

A thread id in the timeline (`thr_` and its 32 hex digits, as `qcc thread spawn` prints it or
`qcc thread list` lists them) is a link to that thread: in an agent's text, in inline code and
code blocks, and in a command's or tool's output. In text it is drawn as a chip with the thread's
status dot and title (cut with an ellipsis when long), lit in the accent color when that thread is
the one open; the id itself is in its tooltip. In code and
output the id stays as written, underlined, so the columns around it do not move. Only threads
the app knows become links: an id of another daemon, of a deleted thread or a shortened one
stays plain text. Ids in links and in paths (`…/thr_…/a.png`) are left as they are.

### Plugin commands

In the palette; those acting on a thread also in its right-click menu (not for archived threads).
A plugin with more than two thread commands gets a submenu named after it there, so the menu stays
short. A dialog asks for the parameters.

### Block layout

Screens, sections of the side panel and plugins' views are blocks, and you decide where each one
goes. Slots: the screen buttons at the top of the sidebar and at its foot (MCP, Skills, Settings),
sections at the bottom of the sidebar (collapsible), tabs over the conversation, the side panel
(pinned beside ⓘ, or opened from its "+" menu), panels over the
input field (the task list stands there), and chips under the input field (a block there is a chip that opens it in a popover). A block that needs a thread
(the timeline, Changes, Context…) can be placed only in thread slots; the rest (Metrics, plugin
screens…) can go anywhere, for example Metrics as a sidebar section or in the side panel. To
change the layout: Settings → Layout (drag by the handle, arrows, slot choice, "Hidden",
"Reset layout"), right-click a screen button, a tab or a sidebar section ("Pin in the side panel", "Move to…", "Hide",
"Arrange blocks…"), or use `qcc desktop layout` (below). The palette has "Open settings" (`Ctrl+,`),
"Arrange blocks" and "Reset the layout of blocks". Only your changes are remembered, so new blocks
(from a plugin that connected later) take their default places.

### Settings kept by the daemon

What you choose for the app is kept by the daemon in `<data>/desktop.json`, not in the window: the
block layout, the widths of the sidebar and the side panel, the interface scale and timeline text
size, the editor, whether to show example plugins and ignored files, what Enter does while an agent
works (queue or steer) and how the Agents list is viewed (archived, depth, order). So the
[`qcc desktop`](cli.md#qcc-desktop) commands, and agents through them (the bundled `desktop` plugin
gives them the `qcc-desktop` skill), can see and change them, and every open window follows a change
at once, without a restart:

```sh
qcc desktop layout list                      # slots with their blocks, then the hidden ones
qcc desktop layout move Metrics sidebar      # by id or title; --position 1 puts it first
qcc desktop layout pin Changes               # beside ⓘ in the side panel; move … thread.panel unpins it
qcc desktop layout hide files.tree           # layout show / layout reset [block] bring it back
qcc desktop set zoom 125%                    # show, set, unset, reset for the rest
```

The interface scale, the timeline text size, the widths of the sidebar and the side panel and the
[Vim mode](#vim-mode) suit a screen or its keyboard, so each device keeps its own: the app on this computer is one device, and each
phone or tablet paired for [remote access](remote-access.md) another. A device that never set
them has the defaults, not this computer's values; changing them on one device changes no other,
and revoking a device forgets them. Everything else is shared by every device. `qcc desktop`
changes this computer's app; `--device` names a paired device by id or name:

```sh
qcc desktop set zoom 90% --device phone      # the phone's zoom
qcc desktop show --device phone              # [this device] marks its own settings
```

A `desktop.json` of an earlier version, which had one set of settings, gives its scale and widths
to this computer's app.

On connecting, the app tells the daemon which blocks it has (its own and plugins' views, with their
default places), so the CLI knows the ids, refuses a block it does not know (`--force` places one
anyway, say a plugin's that is off now) and a thread's block in an app slot. Until the app has
connected once, `qcc desktop layout` takes any id as given.

What is not a setting stays in the window: the tabs of each thread's side panel, what was read, folded groups and
families, which groups show archived threads, whether the side panel is open,
whether the task list is unfolded and what the new thread dialog remembers.

The app keeps a copy of the daemon's settings to draw the window as it was before the daemon
answers, and while it is away; a change made then is sent when the daemon is back. Settings an
earlier version kept in the window are moved to the daemon once, where it has none, and then
dropped from the window. Files, diffs and sections that an earlier version had open over the
conversation go to the side panel the same way, except sections you had placed there yourself.

The window's own things are in its profile, `~/.config/dev.qcc.desktop` (on macOS
`~/Library/Application Support/dev.qcc.desktop`); `QCC_PROFILE_DIR` names another. Up to 0.12 the
app was built on Tauri and kept them elsewhere; the first start of a newer one takes them over
and leaves the old ones (`~/.local/share/dev.qcc.desktop`) as they were.

## Backend and protocol types

Electron's main process (`apps/desktop/electron`) is a thin proxy: it keeps one connection to
`qccd`, passes requests and notifications through as they are, and starts the daemon itself if it is
not running. What it does on its own is what a page cannot: show system notifications, open
files, links and editors, show the file dialog, ask for the latest release. The daemon
outlives the window: agents keep working when the app is closed. TypeScript types are generated
from `qcc-protocol` (`apps/desktop/src/api/protocol.gen.ts`); a test fails if the file is out of
date:

```sh
QCC_UPDATE_TS=1 cargo test -p qcc-protocol --test typescript   # regenerate
nix develop .#desktop -c ./scripts/check-desktop.sh            # tsc, vitest, build
```

The interface is modular: everything except the window frame is a contribution to a registry of
extension points. How to add a screen, a thread tab, a timeline item renderer or a command is
described in [apps/desktop/README.md](../apps/desktop/README.md).

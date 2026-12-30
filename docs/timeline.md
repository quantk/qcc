# A thread in the app

What you see and do inside one thread of the [desktop app](desktop.md): the timeline of what the
agent does, its questions, the message box under it, and what a reply can draw.

The middle of a thread is always the conversation. What you open from it — a file, a diff, the
changes, a page — opens in a tab of the [side panel](side-panel.md) beside it. Only a block you
have [placed over the conversation](settings.md#block-layout) yourself gives the middle a row of
tabs, with the timeline as the first of them.

![A thread in a worktree: the agent's edits as diffs, the commands it ran, its answer and the turn summary under it; the side panel shows the context window](images/timeline.png)

## The timeline

The timeline shows the agent's messages and, between them, [what it did](#steps): commands, edits,
reads, tool calls and thoughts, folded into one line. Its questions and permission requests stand
apart.

### Commands

A command among the [steps](#steps) is one folded line, while it runs and after. While it runs, the
last line it printed is under it ([which agents say what a command prints](running-threads.md#output-while-a-command-runs)).

Unfolded, it shows the output in a low box that scrolls inside and stays at its end:

- Scroll up in it and what you read stays still, with "↓ 23 new lines" to get back to the end.
- The box says how many lines there are, `Live` while more may come, and has a copy button.
- Of a very long output it shows the end and says how many lines came before.
- The wheel scrolls the box once you move the pointer into it; while you scroll the timeline past
  it, the timeline keeps going.

A command the agent left running when it went on stays in the timeline as running, "in the
background", until it ends. A running command, monitor or sub-agent has a square that
stops it, where [the agent can do that](running-threads.md#stopping-one-task).

### Steps

All the agent does between two of its replies folds into one line that counts it: "9 steps
2 edits · 4 commands · 3 reads · 7m 02s", with the time from the start of the first step to the end
of the last. Click it for the steps, and a step for its diff, output or thought.

The line also says what should not be missed: `1 failed`, `1 declined`, `1 stopped by you`, and
`1 in the background` for a command left running. A single finished step is shown as it is, on its
own folded line. Thinking with nothing written is left out. Pictures the agent read are in a strip
under the line.

These are never folded in:

- questions and permission requests, and an error that ended the turn;
- sub-agents, and [subthreads](#subthreads) with the wait for them;
- a step with a note on it;
- what a plugin draws, and screenshots of a page.

What you unfold stays unfolded, also once the agent is done with it, and stays where it is on the
screen: the timeline stops following the end until you scroll. A jump to a step, from a note or from
the background tasks over the message box, unfolds the line it is in.

### While the agent works

As long as a turn goes on, the end of the timeline says so. The line of the steps under way has a
spinner, `Working`, how many steps there are and how long they have taken. Under it is the step the
agent is at, on one line; for thinking, with the sentence it is at. When several steps run at once,
it is the one started last; between steps, the one that ended last. Before the first step there is
only `Working`. Click the line for what the steps print.

| The line says | When |
| --- | --- |
| `no output for 3m` | the command under way has printed nothing for 3 minutes. Only for agents that [say what a command prints](running-threads.md#output-while-a-command-runs) |
| `Nothing from the agent for 2m` | nothing runs, and the agent has sent nothing for 2 minutes. It may be stuck, or be writing something long |
| `Waiting for your answer` | the turn waits for you; the question is under the line |

To see each step as it happens, turn on **Unfold steps while the agent works** in
[Settings → General](settings.md#general). The steps then stand unfolded, with short diffs and
thoughts open, until the agent replies.

### Outputs and durations

A tool's output unfolds to its first 12 lines, with "Show all N lines" under them.

A thread opens without the long outputs of its finished steps: they are loaded as you unfold a step,
copy its output or quote it, once each. Here that goes unnoticed; on a phone with a slow connection
the box shows a part of the output and "Loading the rest…" until all of it is there. If it cannot be
loaded, the box says why and has "Try again".

Steps say how long they took after their title, faintly: "Ran cargo test · 47s", "Thought for
12s".

- One that took under 2 seconds says nothing. So do imported or forked history and items an agent
  reports only once they are done.
- A step still running counts up once it has gone on for 5 seconds.
- Under the last reply of a finished turn, beside its copy button, is how long the whole turn took.
- Hover a duration to see when the step started and ended.

### Turn summary

Under the last reply of a turn, a line says how the turn came out, for example
`5 files edited +120 −34 · tests passed · commit abc1234`. It is read from the turn's own
timeline and says nothing it cannot tell from it:

| Part | What it counts |
| --- | --- |
| Files | Those the agent reported editing, each once. A file changed by a shell command is counted only when the agent says which. Lines are summed over every edit, so they can differ from the net diff; there is no total when an edit came without a diff. |
| Tests | The turn's last recognised test run (`cargo test`, `pytest`, `go test`, the `test` script of npm, pnpm, yarn or bun, vitest, jest, Gradle, Maven, `make test` and a few more), with "before the last edit" when files were edited after it. |
| Commits | Those `git commit` printed in a command that succeeded. Hover a hash for the subject. A later rebase or reset in the turn is not followed. |

- Click the count of files to open [Changes](side-panel.md#changes). The arrow beside it lists up
  to 12 files, each opening its diff. Both show what Changes shows, so work already committed in a
  thread without a worktree is not there.
- Tests are left out when the result is uncertain: piped into another command (`cargo test | tail`)
  without a failure in the output, followed by commands that hide the exit code, sent to the
  background or cut short.
- A turn with none of these, one still running and one that ended without a reply have no line.

### Code blocks and copying

A block of code that names its language is highlighted and carries the name on its border. A block
without one, in a language the app does not know, or a very large one (over 3000 lines, 100,000
characters or with a line over 2000) stays plain text. The button at its top right (shown on hover
and keyboard focus, always on a touch screen) copies the source exactly as written. The same holds
for markdown drawn elsewhere, such as a `.md` file or a skill.

Under each of the agent's replies, a copy button puts the reply on the clipboard as the markdown
the agent wrote.

### Sub-agents

A [sub-agent](running-threads.md#sub-agents) is one line in the timeline; unfold it for its log.

### Subthreads

Threads the agent starts through qcc (`qcc thread spawn`, see [Orchestration](orchestration.md))
show as a **Subthreads** card instead of the commands that started them. Several started one after
another share one card, and it follows the threads live.

Folded, the card says how many there are and how they are doing ("2 running · 1 completed", "1
needs approval · 2 running", "All agents finished", "2 completed · 1 failed"), how long the group
has taken, and has a segment per thread colored by its state:

| Color | The thread |
| --- | --- |
| amber | works |
| blue | waits for you |
| green | completed |
| red | failed |
| grey | was stopped or never ran |

While the spawn still runs, the card says "Creating 3 subthreads". Unfolded, each thread has a row
with its title, agent and model, repository chip, state, time and the last thing it did; click a
row to open the thread. **View all subthreads** leads to the
[Agents tab](side-panel.md#agents).

The agent's `qcc thread wait` is a line of its own, "Waiting for subthreads to finish" with an
hourglass and the time. It unfolds into the command and what it printed. A wait the agent sent to
the background stays "waiting" until the background task ends.

When subthreads finish while their agent is not waiting on them, qcc
[tells the agent](orchestration.md#when-a-child-finishes) with a message of its own. The timeline
shows it as a card, not as your message: "2 subthreads finished", "Sent to the agent by qcc, not
by you", a row per thread with its state and time, and "What the agent was told" folded under
them. The setting **Tell agents when their subthreads finish** (Settings → General) turns these
messages off.

### Links to threads

A full thread id in the timeline (`thr_` and its 32 hex digits, as `qcc thread spawn` prints it)
is a link to that thread:

- In the agent's text it is a chip with the thread's status dot and title, lit in the accent color
  when that thread is the one open. The id is in its tooltip.
- In code and in the output of commands and tools, the id stays as written, underlined, so columns
  do not move.

Only threads the app knows become links: an id of another daemon, of a deleted thread or a
shortened one stays plain text. Ids in links and in paths (`…/thr_…/a.png`) are left as they are.

## Questions and permission requests

When the agent asks for permission, the request is in the timeline, and the thread shows **Needs
your answer**. [The permission mode](permissions.md) decides what is asked.

[Questions from the agent](permissions.md#questions-from-agents) come in one card:

- Several questions get a tab each, named by the question's header and checked once answered, and
  a last **Submit** tab with every answer. You can go back and forth without losing any.
- A question's options are a list with descriptions: a radio button where one may be chosen
  (choosing it moves on), check boxes where several may. The last row, "Other", takes your own
  words.
- When an option has a preview, it is shown in a monospace block beside the list (below it in a
  narrow timeline) for the option under the mouse or the keyboard.
- **Submit** sends once every question has an answer. **Cancel** refuses the call, as a question
  nobody answers does.
- A single question has neither tabs nor the last step.

Click the card to [answer from the keyboard](keyboard.md#question-cards). Once answered, the
timeline keeps one line with each question's header and its answer.

A request for a secret (`qcc secret ask`) is a
[card with a password field](secrets.md#in-the-app).

## The composer

The message box has, besides the text:

- **Attachments**: files and images, added with the paperclip, `Ctrl+V` or drag and drop. See
  [Attachments](running-threads.md#attachments).
- **The send button**, which becomes **Queue** or **Steer** while the agent works. See
  [Messages during a turn](running-threads.md#messages-during-a-turn).
- **The context ring**: how full the context is. Hover it for the tokens against the limit and the
  last request's input, cache and output; when the limit is unknown it shows only the tokens. It
  has the same numbers as the [Context](context-and-limits.md#what-the-context-is-made-of) section.
- **Chips** for the agent, model, effort and permission mode.

An archived thread has no composer. Its header shows the agent, model, effort and permission mode
(if one was set) it ran with.

### Agent, model and effort chips

The **Agent and model** chip shows the thread's agent and model. For a thread that left the model
to the agent, it shows [the one the session says it took](models.md#the-model-a-session-runs).

It opens a searchable list of models grouped by agent, the current one checked:

- Only the thread's own agent is asked for its models when the list opens (asking may start an
  agent). Another agent's group is asked once it scrolls into view or you search, and says "asking
  the agent…" meanwhile.
- The search wants every word you type somewhere in a model's name, id or agent.
- A model of the same agent applies at once: the session goes on with it from the next message,
  keeping the effort if the new model takes it.
- A model of another agent asks first. The new agent starts its own session in the same directory
  and is given the conversation so far, at the picked model and its default effort.
- Text that matches no model can be used as a model id of the thread's agent, once every agent has
  answered.

The chip is a [block](settings.md#block-layout) you can move like the others.

When the model has [effort](models.md#effort) levels, a second chip chooses the effort. A third
chooses the [permission mode](permissions.md) (**Permission mode**, also a block of its own), for
agents that have modes. A thread started by
another may not run looser than its parent, so only the stricter modes are offered there, and
"Default permissions" (the agent's own configuration) only if the parent has no mode either. All
three are locked while a turn runs.

Effort and permission mode show how strong the setting is, on the chip and in its list, where each
level also has a line on what it means:

- **Effort**: rising bars for how far up the model's own list of levels it is, from cool to vivid.
  "Default" stays grey; it shows the level the session says it runs or, before it says, the level
  the model defaults to, when the model says.
- **Permission mode**: an eye for read only, a hand for ask every time, a pencil for accept edits,
  a checked shield for auto review, a crossed-out shield for full access, from green to red.

The bar under the message box stays one line. As it narrows, chips keep only their marks, and one
that still does not fit is left out whole. Their tooltips still name everything; the send button is
always there, and the context stays in the [Context](side-panel.md#sections) section.

### Skills, commands and files

Type `/` at the start of a message or after a space for a list of
[skills](skills.md#in-the-app) and the agent's [slash commands](skills.md#slash-commands).

Type `@` the same way for the files and folders of the thread's working directory (its worktree,
for a thread in one). What git ignores, `.git`, `node_modules`, `target` and the like are left
out.

Both lists narrow as you type, fuzzily (`cmpsr` finds `src/Composer.tsx`), and show at most 50
entries:

- `↑` and `↓` move; `Enter` or a click puts the entry in (`/name ` or `@path `) instead of
  sending.
- `Tab` does the same, except that on a folder it puts in `@folder/` and lists what is inside.
- `Esc` closes the list until the next word. A path with spaces is written in quotes.

### Task list

When the agent keeps a [task list](running-threads.md#task-list), it stands over the composer.

## Activity line

Right over the composer stands one line about what goes on in the background, while there is
something to show:

| It shows | When |
| --- | --- |
| "Spawning 3 subthreads" | the agent is starting threads |
| "Waiting on 2 subthreads", a segment per thread, how many finished (`1/3`) and for how long | the agent waits on them with `qcc thread wait`. Threads that only work on their own are not shown |
| "1 subthread needs attention" | a thread started from here waits for your answer, waited on or not |
| "Preparing worktree", or a failure | the thread's worktree is being made |
| "Waiting for approval" | the agent asks you something in the timeline |
| "Running cargo build", "3 background tasks" | the agent [waits on something in the background](running-threads.md#background-waits) |
| "Stopped cargo test · the agent will know with your next message" | you [stopped a task](running-threads.md#stopping-one-task) and the agent is at rest |

- The most pressing entry leads the line (a failure, then what waits for you, then work under way),
  and `+2` counts the others. A click unfolds them all: a row per thread (click it to open the
  thread), and per background task its kind, label and when it fires ("fires in 4m", "gives up in
  5m" for a monitor, "every minute, next in 30s") or how long it has run.
- "All completed" goes away after a few seconds. When a thread failed or was stopped, the line
  stays until you dismiss it (×) or send the next message.
- A background task the agent can stop has a square, on the line when it is the only one and on its row
  otherwise; **Stop all** stops every such task. On "Waiting on 2 subthreads" the square
  stops the waiting, not the threads.
- On the "Stopped" line, **Tell agent now** sends the agent a message at once, which starts a
  turn; × only puts the line away.

The line is a [block](settings.md#block-layout): moved to the chips, it shows the leading entry.

## Replies and notes

**Reply** and **Note** collect remarks and questions while you read a long reply, to be sent
together.

- Select text anywhere in the timeline and a **Reply** button appears over the selection. It makes
  a card quoting the selection in the composer and puts the cursor in it. The button goes away
  with the selection, on scrolling, on `Esc` or on a click elsewhere.
- **Note**, beside it, lets you write where you are and read on: a popover opens under the passage,
  which stays highlighted while you write. `Enter` saves, `Shift+Enter` breaks the line, `Esc`
  cancels, and a click elsewhere keeps the popover open once you have typed something.
- The note button under a reply leaves a note on the whole reply.

Both make the same card inside the message box, above your text: a number, the quote on one line,
and your text under it, which you can edit there. The cross removes the card. A click on the quote
scrolls to its passage.

The same number stands at the end of the passage in the reply; click it or the highlighted text to
open the text in a popover, where the bin deletes the card (so does saving an empty note). The
passage is looked for in the reply as drawn, ignoring whitespace, so a selection across bold, code,
links or list items is found. When the same text occurs twice, the occurrence where you selected
wins. A card whose passage cannot be found has no number and is otherwise the same.

With two cards or more, a menu over them picks their order, which the numbers and the message
follow:

- **As in the reply** (the default): by where the quoted passages are in the thread. Offered with
  two or more notes on the thread's replies; notes on a web page have no place there.
- **As added**: the order you made them in.
- **Custom**: your own. Drag a card by its handle, or press `Alt+↑` or `Alt+↓` on it. A card made
  after that goes to the end.

Cards go out with your next message, not by themselves. You can send with nothing else typed, and
the button says how many there are (**Send · 3 notes**). Each card becomes a short markdown quote
(at most four lines and 280 characters), followed by your text. After the cards come a `---` rule
and whatever you typed:

```markdown
> use a mutex around the cache

Why not a channel here?

> retries three times

Is three enough for the flaky CI?

---

Otherwise looks good, go ahead.
```

The timeline draws such a message as pairs of quote and answer, with your other text under a line;
a click on a quote scrolls to its passage. A message you wrote yourself is drawn this way only if
it begins with a quote with a blank line under it.

Once sent, the passages stay underlined with dots in the reply, with a marker that shows what you
wrote. Each thread keeps its own cards, like the text in its composer. They are lost when the app
closes (the marks of sent ones too: what reached the agent is in your message).

## Fork and rewind from a reply

Beside the copy button of a turn's last reply:

- **Rewind here** takes the thread back to that reply. See
  [Rewinding a thread](fork-and-rewind.md#rewinding-a-thread).
- The **…** menu has **Fork the thread from here…** and **Rewind the thread to here…**. See
  [Forking a thread](fork-and-rewind.md#forking-a-thread).

## Voice input

The microphone button beside the paperclip dictates into the message box:

- Click it, talk, and press **Done** or `Enter`.
- Or hold `Ctrl+Shift+Space` (`Cmd+Shift+Space` on macOS) while you talk and let go. A short tap
  starts a recording and a second tap ends it.
- `Esc` or **✕** drops the recording, also while it is being turned into text. The message stays as
  it was.

While you talk, a bar takes the place of the composer's lower row: how long the recording goes on,
how loud you are, and **Done**. A recording ends by itself after three minutes; for the last thirty
seconds the clock counts down. Leaving the thread ends the recording too, and the text waits in that
thread's draft.

Nothing is sent by itself: `Enter` during a recording only ends it, and the next one sends the
message.

### Live text

With a model on your computer the words appear at the cursor while you talk. Grey words may still
change; the others are settled at every pause. When you are done, the whole recording is recognized
once more in one piece, so a word may still get better.

What you say becomes a part of the text around the cursor: in the middle of a sentence it starts
with a small letter and loses its period, and spaces are put in where they are missing. A selection
is replaced. The new words are marked for a moment, and `Ctrl+Z` takes them back alone.

On a slow computer the text comes only at the pauses. Codex takes whole recordings, so with it there
is no live text.

### What turns speech into text

You choose it in Settings → [Voice](settings.md#voice):

| | Understands | Download | Where the recording goes |
| --- | --- | --- | --- |
| **GigaAM v4** | Russian and English | 255 MB | stays on the computer |
| **Parakeet v3** | 25 European languages, Russian and English among them | 740 MB | stays on the computer |
| **Codex** | many languages | none | to OpenAI |

- **The models** run on the computer where qcc's daemon runs, offline once they are downloaded from
  Hugging Face. Recordings are never written to the disk. The model is loaded with the first
  recording and leaves the memory five minutes after the last one. An Intel or AMD processor has to
  have AVX2 (Intel's since 2013 and AMD's since 2015, except some Pentium and Celeron models);
  without it the settings say so, and Codex still works.
- **Codex** sends the recording to OpenAI through your Codex sign-in (`~/.codex/auth.json`: a
  ChatGPT sign-in or an API key), as Codex's own voice input does, so it needs `codex login`.
  OpenAI may keep the recording for a while on its side.

Until you choose, Codex is used if you are signed in to it. A model you download becomes the one in
use. From then on your choice stands: when a model cannot be used, or you delete it, qcc says so and
never sends a recording to the cloud instead.

In the browser app the sound goes from the phone or tablet to your computer, and on from there as
the table says.

### When something goes wrong

- **No sound**: the bar says which microphone it hears nothing from and lets you choose another; the
  recording goes on with it. A microphone that is not connected is replaced by the system's, and
  the bar says that too.
- **The model breaks off**: it is started once more with everything you have said so far. If it
  breaks off again, the live text stops with the reason, and the recording goes on.
- **No text in the end**: the recording is kept while the window is open, with **Try again** over the
  message box. If you have switched to Codex meanwhile, the button says that the recording will be
  sent there.

The button is not shown where the page cannot record: in the browser app over plain HTTP
(browsers give the microphone only to HTTPS and `localhost`, see [Remote access](remote-access.md)).
On macOS the system asks once whether qcc may use the microphone. Like other chips, the button is
a block (**Voice input**) you can move or hide. Turning off the plugins `local-voice` and
`codex-transcribe` takes voice input away.

### Authors of the models

- [GigaAM v4](https://huggingface.co/ai-sage/GigaAM-v4) by Sber, MIT license.
- [Parakeet TDT 0.6B v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3) by NVIDIA,
  [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
- [Silero VAD](https://github.com/snakers4/silero-vad) by the Silero Team, MIT license: tells speech
  from silence, and comes with either model.

qcc downloads them as converted and quantized for
[transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) by its authors, and runs them with
it.

## What the timeline draws

Besides text, a reply can draw diagrams, charts, pictures and page mockups, play video and sound,
and show 3D models.

### What agents are told

The bundled `desktop` plugin starts every session of every agent with a short list of what the
timeline draws and when it is worth it: Markdown tables, [Mermaid](#mermaid) diagrams,
[charts](#charts), [HTML mockups](#html-mockups), [pictures](#pictures) and
[video, sound and 3D models](#video-sound-and-3d-models) named by their path, and file paths in
backticks, which become links. The list asks the agent to use them only when they
are clearer than prose, and says that outside the app a reply reads as its source. It also tells
the agent about [`qcc browser`](browser.md#agents-in-the-browser) and
[`qcc terminal`](terminal.md#agents-in-the-terminal).

The format of charts is in the `qcc-charts` skill; with that skill off, the list says to use a
table instead. To stop all of this, turn the plugin off (`qcc plugin disable desktop`, which also
takes away its skills). Sessions started after that do not get the list.

### Mermaid

A ` ```mermaid ` block in an answer is drawn as a diagram, fitted to the width of the answer, in
the light or dark theme, with a switch to the source. A block with an error is shown as source
plus the error text. HTML in labels and scripts are forbidden.

A click on the diagram, or the button in its bar, opens it over almost the whole window. The wheel
or a pinch zooms at the pointer; dragging moves the diagram. The bar has zoom out, the current
scale, zoom in, fit and close; the keys are `+`, `-`, `0` (fit) and `Esc`. With `Ctrl`, `+` and `-`
still scale the whole app.

### Pictures

When the agent reads a picture file (`png`, `jpeg`, `gif`, `webp`, `svg`), a thumbnail appears
under the "Read" line. Pictures read by folded steps are one row of small tiles, the last five,
with a button for the earlier ones.

Pictures in an agent's markdown that name a file (a relative or absolute path or a `file://` URL)
are drawn too. A path with spaces is written `<my shot.png>` or `my%20shot.png`. In a Markdown
file open in a tab, relative paths count from the file's folder.

The file is read through the daemon when its thumbnail comes into view, so it works over remote
access too, and a file outside the thread's directory is read as when you open it. What you see is
**the file as it is now**, which may differ from what the agent saw: it is read again when a later
step names it and when the agent ends a turn. A file that is gone, over 16 MiB or not a picture
leaves a line saying so.

A picture of a web address is **never loaded**, since loading it could tell someone what the agent
put in the address. It shows as its description and a link that opens in the system browser. Small
`data:` pictures (up to 256 KiB) are drawn. An SVG is drawn as an image only: its scripts do not
run and it loads nothing.

A click on a picture or an attachment opens it large, with the zoom and keys of a
[diagram](#mermaid). **Open file** there opens the file in a tab.

### Video, sound and 3D models

Markdown that names a file the way a picture is named, `![caption](/path/file)`, shows these too:

| Kind | Files | In a reply |
| --- | --- | --- |
| Video | `mp4`, `webm`, `m4v`, `mov`, `ogv` | a player with seeking and full screen |
| Sound | `mp3`, `wav`, `ogg`, `opus`, `m4a`, `flac` | one line with the file's name and a player |
| 3D model | `stl` (ASCII or binary), `glb` | a still picture; click to turn the model around |

Nothing plays by itself. Nothing of a file is read before it comes into view, and of a video or a
sound only what describes it (its length, the size of its frame) before you press play. It is then
read in parts as it plays and as you seek, so a file of hundreds of megabytes is never held whole
in memory. A video or a sound that plays keeps playing when you scroll away from it; a paused one
starts from the beginning after it has left the view.

Which codecs play is up to the engine that draws the app (in the
[browser app](remote-access.md#the-app-in-a-browser), the browser's): H.264, VP8, VP9 and AV1
video do; MPEG-4 Part 2 and Theora (most `ogv` files) do not. A file that is gone or cannot be
played leaves a line saying so.

A 3D model is turned around over almost the whole window: drag to turn, `Shift`-drag or drag with
the right button to move, scroll or pinch to zoom. The arrow keys turn, `+` and `-` zoom, `0`
goes back to the first view and `Esc` closes; **Open file** opens the file in a tab. An `stl` is
taken as Z up and drawn in one plain color (or its own vertex colors), a `glb` as Y up with its
materials, lit by the app and not by the file's own lights. Animations are not played.

A model of more than 64 MiB or 2 million triangles is not shown. Nor is a `glb` that refers to
files outside itself (a model loads nothing from the network or the disk) or that needs Draco,
Meshopt or KTX2 decompression. CAD and Blender files (`step`, `FCStd`, `blend`) are not read: ask
the agent to export them to `glb` or `stl`.

### Charts

A ` ```chart ` block holds data as a small JSON and is drawn as a chart: `line`, `bar` (grouped or
stacked), `area` or `scatter`, with up to six series.

```json
{
  "type": "line",
  "title": "Request latency",
  "x": { "label": "Day", "values": ["2026-03-01", "2026-03-02", "2026-03-03"] },
  "y": { "label": "Latency", "unit": "ms" },
  "series": [{ "name": "p50", "values": [12, 14, null] }]
}
```

- `x.values` are categories, numbers or dates (`2026-03`, `2026-03-01`, `2026-03-01T12:30`,
  optionally with a zone, which the axis then shows in UTC). `null` in a series is a gap.
- A switch shows the **Chart**, the same data as a **Table**, or the **Source**.
- Point at the chart, tap it, or focus it and use the arrow keys (`Home`, `End`, `Esc`) to read
  exact values.
- A block takes at most 100 x values for bars and 1000 for the other types.
- Series differ by marker, line dashes or bar hatching as well as color. Bars start at zero, crowded
  axis labels are slanted or thinned, and a bar chart too wide for the screen scrolls.

The format is strict: an unknown field or a mistake shows the source with what is wrong. While the
agent is still writing the block, a placeholder stands in its place.

### HTML mockups

A ` ```html ` block can be shown as the page it describes, with a switch between **Preview** and
**Code**. A whole page (starting with `<!doctype html>` or `<html>`) opens as a preview; a snippet
opens as code, unless the block is marked ` ```html preview `.

The bar sets the page's width: as wide as the answer (**Fit**), **Mobile** (375 px), **Tablet** (768
px) or **Desktop** (1280 px), shrunk to fit when wider than the answer. The preview is as tall as
the page, up to a limit past which it scrolls. A button shows it full screen. While the agent is
still writing the block, the page grows in place.

The page is drawn in a sandboxed frame: its scripts never run, it loads nothing from the network
or the app (only inline styles and `data:` pictures and fonts), forms do not submit and links go
nowhere. Ask the agent for a self-contained page.

#### Interactive mockups

In a block marked ` ```html interactive ` the page's scripts run, so an agent can give you sliders,
switches and color pickers, or a few variants side by side to click on. Ask for one when a choice is
easier to see than to describe.

The values the page reports stand under it. **Add to message** puts them into your draft, as they are
shown; you add what you like and send it yourself. The page cannot send anything, and the button is
off until the page reports a value.

The scripts start by themselves once the agent has written the block, and the square button in the
bar stops them, also when a page hangs: the rest of the window goes on working. The values stay when
you open the page full screen, scroll away, switch to another thread or change the theme. What the
page keeps besides them (a tab opened in it, text not reported) is lost when it is drawn anew: after
you switch threads or look at its code, and sometimes after you scroll far away. All of it is lost
when the app restarts.

What such a page cannot do:

- reach the network, by any of the ways a page has: requests, pictures, fonts, frames, links, WebRTC,
  DNS lookups;
- reach the app, your threads and files, other mockups, or what the app stores;
- leave its frame, open windows, submit forms, save files, read the clipboard, or use the camera or
  the microphone;
- flood the app with messages: it is stopped.

It can still use the processor and memory while it runs (stop it if the computer gets busy), and put
text on the clipboard when you click in it, as any web page can.

Only an agent's own replies run scripts. HTML files and Markdown files in the file viewer never do.
In a browser ([remote access](remote-access.md#the-app-in-a-browser)) it depends on the browser.

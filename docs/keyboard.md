# Keyboard shortcuts and Vim mode

Every shortcut of the desktop app in one place, and the Vim mode for working the window with the
keyboard alone. On macOS `Cmd` works wherever this page says `Ctrl`, except for the keys of the
Vim mode, which take `Ctrl` itself.

## Shortcuts

### Anywhere

| Keys | What they do |
| --- | --- |
| `Ctrl+K` | Command palette |
| `Ctrl+N` | [New thread](desktop.md#new-thread) |
| `Ctrl+Shift+F` | Find a thread (in a terminal: find in it) |
| `Ctrl+,` | Settings |
| `Alt+1` … `Alt+9` | [Screens](desktop.md#screens), in the order of their buttons |
| `Alt+←` `Alt+→` | [Back and forward](desktop.md#back-and-forward) (also the side mouse buttons) |
| `Ctrl+B` | Show or hide the [side panel](side-panel.md) |
| `Ctrl+Shift+B` | Show or hide the thread list |
| `Ctrl+W` | Close the side panel's tab |
| `Ctrl+Shift+E` | [Open the thread's directory in the editor](side-panel.md#open-in-editor) |
| `Ctrl+Plus` `Ctrl+Minus` | Interface scale |
| ``Ctrl+` `` | To the [terminal](terminal.md) and back |
| `Ctrl+Shift+~` | New terminal |
| `Ctrl+Shift+Space` | [Voice input](timeline.md#voice-input): hold to talk, or tap to start and stop |

### In the composer

| Keys | What they do |
| --- | --- |
| `Enter` | Send; while the agent works, queue or steer as the button says; during a [voice recording](timeline.md#voice-input), end it |
| `Alt+Enter` | The other of queue and steer |
| `Shift+Enter` | New line |
| `Ctrl+V` | Paste text, images or copied files |
| `/` `@` | [Skills, commands and files](timeline.md#skills-commands-and-files) |
| `↑` `↓` `Enter` `Tab` `Esc` | In those lists: move, take, take or go into a folder, close |
| `Alt+↑` `Alt+↓` | On a [reply card](timeline.md#replies-and-notes): move it |

### Question cards

Click the card first.

| Keys | What they do |
| --- | --- |
| `↑` `↓` | Move through the options |
| `1` … `9` | Pick an option |
| `Space` | Pick the highlighted one |
| `←` `→` `Tab` `Shift+Tab` | Go between questions |
| `Enter` | Go on; on the last step, send |
| `Esc` | Leave the "Other" field |

### Changes and files

| Keys | What they do |
| --- | --- |
| `Ctrl+F` | [Search in Changes](side-panel.md#search-in-changes); `Enter`, `Shift+Enter`, `Esc` |
| `P` `N`, `Alt+↑` `Alt+↓` | Previous and next open [line comment](side-panel.md#line-comments) |
| `P` `N`, `Alt+↑` `Alt+↓` | In a review: previous and next [thread](reviews.md#going-through-the-threads) |
| `A` `S` | On the thread gone to: open its [Agent tab](reviews.md#in-a-thread) to ask, [skip](reviews.md#skipping) or reopen |
| `C` | On the same: open the tab of the code host to [comment](reviews.md#comments-to-the-author) or reply |
| `←` `→` | On a tab of a thread: go to the other one |
| `R` | On the same: [resolve](reviews.md#closing-a-thread) on the code host, or reopen |
| `V` | On the same: [compare it with the code](reviews.md#one-thread) |
| `1` `2` `3` `0` | On the same: high, medium, low or no [severity](reviews.md#how-serious-a-thread-is) |
| `Alt+C` | In the field under picked lines of a review: [comment to the author](reviews.md#writing-it-yourself) instead of asking the agent, and back |
| `Ctrl+Enter` | Save a line comment, or the draft of a comment to the author |
| `F3` `Enter`, with `Shift` back | Next place of the clicked word |
| `Shift+F12` | [Usages](side-panel.md#words-and-usages) of the word |
| `F12`, `Ctrl`+click | [Go to definition](side-panel.md#go-to-definition-and-outline) |
| `Esc` | Clear the word marks |

### In the browser

These work while the focus is in the [browser](browser.md). The window's own shortcuts work from
the page too, so a page does not get those keys.

| Keys | What they do |
| --- | --- |
| `Ctrl+L` | Go to the address field |
| `Ctrl+R`, `F5` | Reload |
| `Ctrl+Shift+R` | Reload past the cache |
| `Ctrl+F` | Find on the page |
| `F12` | Developer tools |
| `Esc` | Stop finding or picking an element |

### In the terminal

The program gets nearly every key. The window keeps ``Ctrl+` ``, `Ctrl+,`, the zoom and its
shortcuts with `Shift`.

| Keys | What they do |
| --- | --- |
| `Ctrl+Shift+C` `Ctrl+Shift+V` | Copy, paste |
| `Ctrl+Shift+F` | Find; `Enter` up, `Shift+Enter` down |
| `Ctrl`+click | Open a link |

### Diagrams, charts and pictures

| Keys | What they do |
| --- | --- |
| `+` `-` `0` `Esc` | In a [diagram or picture](timeline.md#mermaid) opened large: zoom, fit, close |
| `←` `→` `↑` `↓` `+` `-` `0` `Esc` | In a [3D model](timeline.md#video-sound-and-3d-models) opened large: turn, zoom, first view, close |
| `←` `→` `Home` `End` `Esc` | On a focused [chart](timeline.md#charts): read values |

### Thread list

With the focus on a group heading or a thread:

| Keys | What they do |
| --- | --- |
| `Enter` `Space` | Fold or unfold a group |
| `←` `→` | Fold, unfold or go to the first thread; `←` on a thread goes to its heading |
| `Alt`+click | Fold or unfold every group |

In the new thread and fork dialogs, `Ctrl+Enter` starts.

## Vim mode

For working the window with the keyboard alone. It is off until you turn it on in **Settings →
Keyboard** (or "Turn the Vim mode on or off" in the palette, or `qcc desktop set vim-mode on`), and
each device keeps its own choice. There is no such mode in a phone's narrow layout.

In INSERT you type as usual. `Esc` in the message box goes to NORMAL, where letters are commands,
and `i` goes back to writing; so does a click into any text field. `Esc` belongs first to what is
open: a completion list, a recording, a menu, a dialog, the search in Changes, a panel over the
thread.

A line along the bottom of the window says which mode it is (click it to change), which part of
the window has the keys and what of a command is typed so far. At the right are a few keys that
work where you are, and the place of the cursor in the thread.

A bar in the margin of the timeline marks the block the cursor is on. An answer is gone through by
its paragraphs, headings, list items, quotes, code blocks, tables, diagrams and pictures; your own
message, a step and a card are a block each. While an answer is being written, the cursor goes
through the finished blocks and at the end follows the answer.

`?` lists every key, and so does the Keyboard tab. In short:

| Keys | What they do |
| --- | --- |
| `j` `k` | Next and previous block of the timeline. A block taller than the view is scrolled first |
| `)` `(` | Next and previous sentence of an answer. `j`, `k` or `Esc` go back to blocks |
| `]` `[` | Next and previous message or step |
| `{` `}` | Your previous and next message |
| `Ctrl+D` `Ctrl+U` `gg` `G` | Half a page, the start, the end (where the timeline follows the answer again) |
| `o` `Enter` | Fold or unfold a step or group; `j` and `k` go through the steps of an open one |
| `y` `r` `c` | Copy the sentence or block, reply with a quote of it, leave a note on it. A code block is copied as code alone, other blocks as written, in Markdown |
| `Y` `R` `C` | The same with the whole message |
| `H` `L` | The zone to the left or right: thread list, thread, side panel. A line along the top marks the one with the keys |
| `J` `K` | Next and previous thread of the list |
| `ga` | A thread that waits for you, one after another |
| `gt` `gT` | Next and previous tab of the side panel; `3gt` is the third |
| `:` `?` | Command palette, list of keys |

A number in front repeats: `5j`. The window's shortcuts work in both modes, and letters are taken
by their place on the keyboard when the layout is not a Latin one.

- **Notes**: a note opens a field; once saved or cancelled, you are back in NORMAL at the same
  place.
- **Thread list**: `j` and `k` go through rows and headings, `Enter` or `o` opens a thread or folds
  a group. In the side panel and on other screens they scroll.
- **Cards that wait for you** have the keys when the cursor comes to them: digits, arrows and
  `Enter` answer questions. A permission is never given by a letter: `h` and `l` (or the first
  `Enter`) choose a button, and `Enter` presses it.
- **Browser**: a page has every key, `Esc` too; `Ctrl+[` goes from it, or from any field, back to
  NORMAL.
- **Terminal**: one you come to with `L` or `gt` leaves the keys to NORMAL: `j`, `k`, `Ctrl+D`,
  `Ctrl+U`, `gg` and `G` go through what it wrote. `i`, `a` or `Enter` starts typing, and then
  every key is the program's, `Esc` and `Ctrl+[` too. ``Ctrl+` `` goes back to NORMAL. Once the
  shell has ended, `i` writes a message.

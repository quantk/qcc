# Terminal

A shell beside the chat, for you and the thread's agent alike. It runs in the daemon, so closing
the window ends nothing.

There are no terminals in a [remote browser](remote-access.md), as its connection is not encrypted,
and none on Windows.

![A terminal the agent opened, beside the conversation: a test watcher shows one failing test and then, after the agent's fix, all six passing](images/terminal.png)

## Opening a terminal

Use **+** → **Terminal** (`T`) in the [side panel](side-panel.md), `Ctrl+Shift+~`, or, if the
thread has none, ``Ctrl+` ``. It starts your login shell in the thread's directory (its worktree,
if it has one). A thread may have up to 16, each a tab named by its number and the program that
runs in it. To use another shell, start the daemon with `QCC_TERMINAL_SHELL=/path/to/shell`.

## What survives

After you close or reload the window, the terminal shows the same screen, `vim` or `htop`
included, with up to 10,000 lines above it. Two windows can show one terminal; its size is that of
the window you type in.

A terminal ends when you close its tab, its thread is archived or the daemon stops. What it wrote
is never saved to disk.

- **Closing the tab** ends the shell. If a program runs in it, the app asks first; to keep it out
  of sight, hide the side panel instead (`Ctrl+B`). Archiving a thread asks too and names what
  runs in its terminals.
- **When the shell has ended**, a line says with which code. What it wrote stays until you close
  the tab, and **New terminal** opens another in its place.

## Keys, copy and find

- Nearly all keys go to the program, `Ctrl+W`, `Ctrl+K` and `Esc` included, also in
  [Vim mode](keyboard.md#vim-mode). ``Ctrl+` `` goes from the terminal to the message box and back
  (in Vim mode it goes to NORMAL, and `i` goes back). The window keeps `Ctrl+,`, zoom and its
  shortcuts with `Shift`.
- **Copy and paste**: `Ctrl+Shift+C` and `Ctrl+Shift+V`, or the right-click menu. In a program
  that uses the mouse, hold `Shift` to select.
- **Add to message**, over the terminal and in its menu, puts the selected text into the message
  box as a block of code.
- **Find**: `Ctrl+Shift+F`. `Enter` goes up from the latest match, `Shift+Enter` down.
- **Links** open with `Ctrl`+click: addresses of this computer in the [browser](browser.md), others
  in the system's, paths of existing files in the [file viewer](side-panel.md#files) at their line.
  Hover to see where a link goes.

The colors are those of the app's theme, and a program cannot change them. It cannot reach the
clipboard either (OSC 52 is ignored).

## Agents in the terminal

An agent keeps its own shell for ordinary commands. What goes on for long or needs a screen (a dev
server, logs, watching tests, a REPL) it can run in a terminal here, where you see it live and can
step in. It does so with [`qcc terminal`](cli.md#qcc-terminal), which the bundled `qcc-terminal`
skill explains to every agent; you can run the same commands with `--thread`.

A terminal the agent opens gets a tab with its mark, behind yours. While the agent works in a
terminal, its tab has a dot and a line over it says so. You can type there at any time.

qcc can run a command for an agent in bash, zsh, fish and shells of the `sh` family. In another
(nushell, say) the agent is told that the command was not started, and types in the terminal
instead.

An agent sees all terminals of its thread and none of another. It types freely in those it opened.
In one of yours, which may be a root shell or another machine, a card over the message box shows
what it wants to type and asks:

- **Allow once** is for this command only;
- **Allow until it is closed** is for the terminal as long as it lives. A line over it says the
  agent may type there, and the cross beside it takes that back;
- **Deny** tells the agent to use a terminal of its own.

If you hide the **Terminal permission** block, nobody asks you and your terminals stay closed to
agents.

This guards against an agent's mistakes, not against a hostile program: whatever runs as you can
talk to the daemon as the app does. What programs write is marked in the output of `qcc terminal`
as not being instructions.

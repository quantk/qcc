# Fork and rewind

Try another way from any earlier reply: **fork** a new thread from it, or **rewind** the thread
itself back to it, with the files as they were then.

## Forking a thread

```sh
qcc thread turns <thread-id>                            # the ended turns, numbered, and which can be forked from
qcc thread fork <thread-id> [<turn>] [--prompt '…']     # a new thread that goes on from that turn [default: the latest]
qcc thread fork <thread-id> 2 --env git-worktree        # …in a worktree of its own
qcc thread fork <thread-id> 2 --same-dir                # …in the thread's own directory
qcc thread fork <thread-id> 2 --files                   # …in a new worktree with the files as they were after turn 2
```

A fork is a new thread whose agent goes on from the end of a turn: it knows the conversation up to
there and nothing after. The original thread is left as it is. The agent makes the fork itself from
its own session, so it has everything it had at that point, tool calls and output included.

| Agent | Forks from |
| --- | --- |
| Claude Code | any turn |
| Codex | any turn |
| opencode, Antigravity | only the latest turn (ACP copies the whole session) |
| Cursor, DeepSeek Harness | cannot |

A turn without a point to fork from cannot be forked either: turns made before qcc could fork, or one
in which the agent said nothing. `thread turns` says why.

**Where the fork works.** Without `--files` only the conversation is forked; the files are as they
are now. A fork works in the thread's own directory, or in a new worktree from the current commit
there (`--env git-worktree`). A thread with a worktree of its own gets one for its fork by default,
since two agents in one directory step on each other's files. Uncommitted work does not go into the
new worktree.

The fork keeps the agent, model, effort, permission mode, skills and project, and stands beside the
thread (under the same parent), not under it. Its `thread show` says `forked from thread … at turn
…`, and its transcript starts with the conversation it was forked from.

**In the app**, use **Fork the thread from here…** in the **…** menu beside a turn's last reply. The
dialog asks where the fork works and for an optional first message, offers to restore the files when
a checkpoint holds them, and opens the fork. An entry that cannot be used is greyed out, with the
reason in its tooltip. A fork has a button back to its thread in the header, and its timeline starts
with "Forked from …"; **Show the conversation before** unfolds the original up to the fork, dimmed.

### Going back to the files of a turn

Before each turn but the first, qcc saves the thread's files as a **checkpoint**, so a fork can start
with the files as they were after any earlier turn, and a [rewind](#rewinding-a-thread) can put them
back. Use `qcc thread fork <id> <turn> --files`, or **Restore the files as they were after this
reply** in the fork dialog. `thread turns` shows which turns have one (`files: checkpoint …`); for
the latest turn, the files as they are now are saved when the fork is made.

- Checkpoints are saved by the `git-worktree` plugin, for a thread in a worktree of its own and for
  one working right in a git checkout. Everything git does not ignore is saved, committed or not, new
  files included, as a commit kept by a ref `refs/qcc/checkpoints/<thread>/<commit>`. Your branches,
  index and files are left alone, and nothing is pushed unless you push those refs.
- The latest 100 checkpoints of a thread are kept. If untracked files take more than 100 MiB, or the
  directory is not a git checkout with a commit, none is saved and the turn goes on. The plugin's
  setting **Checkpoints before turns** turns saving off.
- A fork with `--files` always gets a new worktree, on a new branch from the commit the checkpoint
  was saved on, with the rest as uncommitted changes. Nothing is overwritten. To bring its work back,
  use `thread deliver` as for any worktree.
- Only the files go back. What the agent did outside them (commands, pushes, messages) stays done,
  and so do files git ignores.
- A checkpoint holds the files as they were when the next turn started, so it includes what you
  changed between turns.

## Rewinding a thread

When an agent went the wrong way, take the thread itself back to an earlier reply: the same thread
goes on from there, in the same directory.

```sh
qcc thread rewind <thread-id> <turn> [--files] [--dry-run]   # turn: its number in `thread turns`, or its id
qcc thread rewind <thread-id> --undo [--dry-run]
```

In the app: **Rewind here** beside a reply (on hover, next to the copy button), or **Rewind the
thread to here…** in the **…** menu. The dialog says how many turns the agent forgets and, when a
checkpoint holds the files, lists every file that would be overwritten, deleted or brought back, with
**Put the files back too**.

- **The conversation.** The next session is made from the session of that turn at its end, as a fork
  is, so the agent knows the conversation up to that reply and nothing after. Later turns stay in the
  timeline: a **Rewound to turn N** mark folds them (**Show the rewound turns** brings them back,
  dimmed), `thread turns` marks them `rewound`, and the transcript leaves them out. You can go back to
  a rewound turn as well.
- **The files** (`--files`, or the box). The thread's files are put back from the checkpoint saved
  before the next turn: files it holds are written, others are deleted. First, the files as they are
  now, your own edits included, are saved as a checkpoint. All or nothing. Files git ignores, your
  branches, commits, `HEAD` and staged changes are not touched. The latest reply has no checkpoint
  after it, so only the conversation can go back to it.
- **Undo.** Until the next turn starts, **Undo rewind** on the mark (or `--undo`) puts the
  conversation back and, if the rewind restored the files, the files too. After a turn, the saved
  files are still in the checkpoint printed by `qcc thread events` on the rewind's line, and a fork
  with the files can start from it.

Rewinding is refused:

- while a turn runs or the thread waits for an answer (stop it first);
- with the files, when another thread works in the same git checkout;
- for an agent that cannot fork (Cursor, DeepSeek Harness; opencode and Antigravity only to their
  latest reply);
- for a reply from before a new conversation, from before the thread moved into a worktree, or by
  another agent than the thread has now. Fork from it instead.

Idle threads in the same checkout are named in the dialog: their agents will find the files changed.

To plugins the thread is the same: its branch, directory and worktree stay; only the files change.

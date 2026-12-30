# Reviews

The **Reviews** screen lists the changes of others that wait for your review, and opens one to read
in full, in a working copy of its own. The list comes from plugins that serve a code host; the
bundled one is [`gitlab`](gitlab.md#the-list-of-reviews). The icon is above the threads: its number
counts the reviews where the next move is yours, and a dot under the number tells of
[those you started](#started-reviews).

An agent can look through the change [before you do](#pre-review), answer your
[questions](#asking-about-the-change) as you read and write down what you want to
[tell the author](#comments-to-the-author). What it found, what you asked and what people say on the
code host are [one list of threads](#threads). When the author has answered, it can
[compare the threads with the code](#checking-the-threads), and you can read
[only what is new](#only-what-is-new). The agent runs only when you ask for one of these: the list, the
preview and new commits cost nothing.

## The list

| Tab | What is in it |
| --- | --- |
| **For me** | what you are asked to review: **waiting for your review**, **changed since you reviewed**, and, dimmed, **you reviewed, waiting for the author** |
| **Mine** | what you opened yourself |
| **All open** | everything open in the repositories of your [projects](projects-and-worktrees.md#projects) and in those qcc [cloned](#repositories-and-clones), by repository |

A row shows the title, the repository, the author, what happened last (when you were asked, how many
of your threads are answered, how many commits came since), the lines added and removed, the
approvals and the state of the checks. Approvals are a thumb with how many there are of how many are
needed (`1/2`), green once that is enough, with **you** if one is yours; a server that does not tell
them leaves the thumb out. The field above searches in the title, the number, the repository and the
author. It also takes a **link**: paste the address of a merge request, and it opens in the preview
even if it is in none of the tabs.

The preview has the branches, checks, conflicts, approvals, open discussions, the description and the
changed files.

### Filters

**Filter** next to the field has them all in one list. Pick as many as you like, or type to find one:
an author, a repository, `failed`. With the keyboard: `↑` `↓` to move, `Enter` to pick or let go,
`Esc` to close.

| Filter | What there is to pick |
| --- | --- |
| **Approvals** | **Approved**: as many as the server requires, or at least one if it requires none; **Not approved yet** |
| **Your approval** | whether you approved it. Your own reviews are in neither |
| **Checks** | passed, failed, running, stopped, none |
| **Drafts** | hide them, or show only them |
| **Repository**, **Author** | those in the list |

- Choices of one filter add up (`mara` or `tomas`); the filters and the search narrow each other.
- Only what is in the tab's list is offered, and a filter that would tell nothing apart is left out.
  The number is how many reviews the choice shows next to the other filters and the search.
- What is on stands under the field, with how many reviews it hides. Click one to take it off, or
  **Clear all**.
- Every tab has filters of its own. Each device remembers them, also when the author or the repository
  is not in the list at the moment.
- The numbers on the tabs and on the icon of Reviews are of everything, whatever the filters hide.
- A review whose approvals the server does not tell is neither approved nor not approved: both
  choices leave it out.

### When it is read

The list is read when the app starts, every five minutes while the window is in sight, and when you
come back to it; the button in the corner looks again at once. So does a change of the settings of a
plugin that lists reviews, or of a [secret](secrets.md) it may read. A server that fails, or has no token,
says so above the list and does not hide the others; what it said last stays. One that
[refused the token](gitlab.md#when-it-asks-gitlab) is not asked again until there is another one, the
plugin's settings change or you press the button.

## Starting a review

Two buttons under the preview open the change:

- **Start review** opens it and starts the [pre-review](#pre-review). The agent, model and effort for
  it stand beside the button: those of [the settings](#the-reviewer), unless you pick others for this
  review.
- **Open without pre-review** only opens it. No agent runs.

qcc fetches the commits and makes a thread with a [worktree](projects-and-worktrees.md#worktree) that
holds the change. It works for changes from forks too. The repository does not have to be in a
project: if none of yours has it, qcc [clones it](#repositories-and-clones) first. A line over the
buttons says which it will be, and where.

- Your checkout stays as it is: its files, branch, uncommitted work, local and remote-tracking
  branches. The commits are kept under `refs/qcc/reviews/` until the thread is archived.
- The code is someone else's, so nothing in it is run: no `.qcc-env-setup.sh`, no
  `.qcc-env-teardown.sh`, no git hooks, and `.worktreeinclude` is not followed.
- Starting the same review again opens the thread there already is (**Open review**). If the
  repository could not be cloned or the commits fetched, the thread says why and offers **Try again**.
- A merged or closed change is not opened.

### The reviewer

In Settings → **Reviews** → **Reviewer** you choose the agent every new review starts with, its model
and effort. It runs the [pre-review](#pre-review) and answers your [questions](#which-agent-answers).
The daemon keeps the choice, so it is the same on all your devices and in the CLI:

```sh
qcc settings reviews --provider claude-code --model opus --effort high
qcc settings reviews --model default        # what new threads of that agent get
qcc settings reviews --provider default     # none: back to the one last picked
```

- **Last picked**, which it is until you choose, starts a review with the agent picked for the one
  before. Before the first pick it is what a new thread would start with. The settings name it.
- With an agent set, one picked beside **Start review** or in the header of a review is for that review
  alone and leaves the setting as it is. It is remembered: before the start by this window, after it
  with the review.
- A change of the setting does not touch the reviews you have started.
- If the agent is not installed or is turned off, or no longer has that model or effort, the settings
  and a line over **Start review** say so and what is used instead: for the agent the one last picked,
  for the model or effort the agent's default. The setting stays for when it is back.

## Repositories and clones

qcc looks for the repository among the folders of your projects, by their git remotes, and makes the
worktree from there. If it is in none, qcc clones it when you start the review, and never before. One
clone serves all reviews of its repository, and two reviews started at once wait for the same one.

While it is cloned the review says so and has **Stop**. A clone that was stopped, failed or was cut
short by a restart is deleted, and **Try again** starts anew.

- **Access** is what git has on this computer: an ssh key, its agent or a credential helper. The
  [token of the plugin](gitlab.md#setting-it-up) is not used and gets nowhere near git. A git
  configuration named by `GIT_CONFIG_GLOBAL` counts if the daemon was started with it. Nothing asks
  for a password: without access the review shows what git said. `git ls-remote <address>` in a
  terminal tells whether git gets in.
- **The address** comes from the server. qcc uses the way you reach that server in your projects, else
  ssh, then https, and tries the next if one fails. Only plain `ssh` and `https` addresses of that same
  repository are taken. `http` is taken only on a server that the settings of the plugin name with
  `http://`, down to the port, and is tried last.
- **A clone** has the whole history, branches and tags, and no files checked out. It is not a project:
  it is not among your projects, the recent folders or the folders offered for a new thread.

In Settings → **Reviews** → **Repositories**:

| Setting | Default | CLI: `qcc settings reviews` |
| --- | --- | --- |
| **Use the project's own repository** | on | `--use-projects on\|off` |
| **Clone the others to** | `~/.local/share/qcc/reviews` | `--clones-dir <folder>\|default` |
| **Delete a review's worktree** | when merged or closed | `--delete-worktrees ended\|never` |
| **Delete a clone** | unused for 30 days | `--delete-clones-after <days>\|never` |

Another folder is for clones made from then on. Those made before stay where they are and in use.

### Cleaning up

Under the settings is what the reviews take: each clone with its open reviews, when it was used, its
size and what will become of it, and the reviews whose change is merged or closed. **Clean up now**
does at once what the daemon does by itself every few hours. From the command line:

```sh
qcc review clones                 # what there is and what becomes of it
qcc review cleanup --dry-run      # only say what would be deleted
qcc review cleanup
```

| What | Deleted when |
| --- | --- |
| The worktree of a review | its change was merged or closed, a day after qcc first saw that; **Clean up now** does not wait for the day |
| A clone | no review is made from it, and none was for as long as the setting says |

The review is archived the way **Archive** does it: its pre-review, questions and answers stay to be
read, with the switch of archived threads at the foot of the sidebar. Only the reviews you started are
asked about; if the server does not answer, nothing is deleted.

What stays, with the reason in the list:

- a review whose agent works or waits for your answer;
- a worktree with uncommitted changes or commits of its own: archive it yourself when you are done;
- a clone with anything in it that is yours: a branch, a stash, a tag, a worktree, a file;
- a clone you added to a project: it is yours from then on, also if you take it out again.

qcc deletes only the folders it made and wrote down, each by itself: never a repository of a project,
the folder of the clones, other files in it, or anything behind a symbolic link. If it cannot tell,
the folder stays. The size on the button is an estimate: whether a worktree has work in it is seen
only when it is deleted.

## Started reviews

A started review is a thread, and the sidebar keeps these apart from the others. While the Reviews
screen or any review is open, it lists the started reviews; anywhere else, the other threads. Opening
a review from a notification, a link or with [Back](desktop.md#back-and-forward) switches it too.
**← Threads** over the list (in the collapsed sidebar the arrow under the screens, in the palette
"Back from the reviews to the threads") returns to where you were before the reviews.

It is the same [list](desktop.md#thread-list), with folding, pins, the archived switch and the
[menu](desktop.md#thread-menu), but grouped by repository (`shop/shop-api`) and not by project, for all
reviews. The same path on two servers is two groups, told apart by the server. What concerns
projects, such as **Move to project…**, is not there. Folds, pinned repositories and the archived
shown are remembered for the reviews separately. The search looks through both, with what the list shows first. Threads that the
agent of a review starts stand under it.

- **The dot** of a row is the most pressing of the review and the questions asked in it: blue if one
  waits for your answer, red if one failed, green if something finished and you have not opened the
  review since, amber while the agent works.
- **At the end** of a row is how far the review is: a question mark when the agent asks you
  something, `…` while the pre-review runs, else how many files you viewed (`2/4`), or, before the
  first, how many threads [wait for your word](#going-through-the-threads). Hover the title for all of it.
- **The icon of Reviews** has the same blue, red or green dot in its lower corner when some review
  needs you, wherever you are; its tooltip names them.

**Archive** in the menu deletes the worktree. If the review was open, you come to the Reviews screen.
What was found, asked, answered and said on the code host can still be read in the archived review as it
was then, with the code it was about; the diff and the files are gone.

If you [hide](settings.md#block-layout) the Reviews button or move it out of the screens, the started
reviews stand among the threads again, with the mark `review`: in their projects, or by repository if
they are in none. On a phone, **Started** on the Reviews
screen opens their list, and the **Threads** tab goes back to the threads.

## Threads

A thread is something said about a place in the code, or about the change as a whole. It may begin with a
finding of the [pre-review](#pre-review), with a [question of yours](#asking-about-the-change), with a
[comment you write](#writing-it-yourself) or with a comment somebody left on the code host; from there on they are all alike, and go on in one card. Answer a
finding with a [comment](#comments-to-the-author), and what the author replies comes in the same card, beside
what you talked over with the agent.

**Review**, the first item over the tree of files, has all of them, and a review opens there. On top is
[what the pre-review says](#pre-review) of the change, folded; below are the threads in the order of the
code, those without a place in the diff first. The same cards stand in the diff
under their lines.

A card looks the same in the list and in the code, folded or open, and everything on it has a place of its own:

| | |
| --- | --- |
| the sign on the left | [how serious it is](#how-serious-a-thread-is), if anybody said: **High**, **Medium** or **Low**. Otherwise who began it: a question mark for a question of yours, the first letter of the name for a comment. Point at it for the words; a click changes the severity |
| a blue dot on the sign | something new [you have not looked at](#what-is-new) |
| the title | the finding, the question or the first line of a comment, with a name before it if somebody else wrote it. A click unfolds the card |
| **GitLab · 3** | it is on the code host, with so many messages there: everyone sees them |
| **Only here · 2** | only you and the agent see it, with so many messages between you |
| **Draft** | a comment is written and not sent; still only yours |
| **priya, 2h ago** | who spoke last on the code host, and when |
| the place | a click shows it in the code |
| **Outdated**, **Earlier**, **On newer commits** and the like | what became of its lines or of the thread |
| on the right, a label | **Relevant**, **Looks fixed** or **Not relevant**, as the agent said when it last [compared the thread with the code](#checking-the-threads); **Resolved** or **Skipped** if it is closed |
| the buttons | check, comment to the author or reply, and resolve or skip; always in this order. What a thread has no use for leaves its place empty |

In a narrow window and on a phone the label and the buttons are on a line of their own.

**Open** and **Closed**, **All**, **In GitLab** and **Only here** (drafts are there) choose what is listed.
A file in the tree has the mark of what is open in it, the newest and the most serious first; a click on the
mark goes there. A finding leaves the mark once you have dealt with it, a thread
[you rated](#how-serious-a-thread-is) once it is closed.

Comments that nobody can resolve, such as a plain "looks good", are not counted as open. They are at the
end of the list, under **Nothing to resolve**; you can ask the agent about them and reply all the same.

### In a thread

An open card has, from the top: the text of the finding, how serious the thread is and by whose word, the lines it is
about, what the agent said when it last [compared them with the code](#checking-the-threads), and two tabs, one of which
is open:

- **GitLab**, or whatever the server is called: the discussion as it is there, with **Open** to go to the site, and a
  field for a [comment to the author](#comments-to-the-author) or a [reply](#replying). Everyone sees what is sent from it.
- **Agent**: what you asked and what the agent answered, and a field that goes to the agent. Only you see this. It may be
  about what somebody else wrote: the agent has read the discussion.

The lines are numbered and coloured as in the diff, with those added and removed marked. Under its lines in the diff a
card does not repeat them.

A tab tells what goes on in it, also while the other one is open: how many messages it has, a blue dot for something
new, a pencil for what you have typed or drafted and not sent, a moving sign while the agent works, a question mark when
it waits for your answer, and a red or yellow mark when something went wrong or a comment may not have arrived.

A card opens on the tab where something is new, the server's if both have news. Otherwise it is the one where the agent waits for
your answer, then the server's if you have a draft, the agent's if nothing is on the server yet, and else the one where somebody spoke last. The tab you
chose yourself is remembered until the app closes, and goes before all that. While the card is open the tab
changes only when you change it, and what you typed in either field stays.

With the keyboard, the arrows go from one tab to the other. On the thread [gone to](#going-through-the-threads), `A` opens
**Agent** and `C` the server's tab, each with the cursor in the field.

In a closed thread and an archived review both tabs are there to read, without the fields. If you cannot write to the author
because the change is merged or closed, the token only reads or the plugin is off, the reason stands in place of the field.

#### What is new

The dot on a tab goes out when you have that tab in front of you, not when you open the card: with **Agent** open, a reply of
the author stays marked on the other tab. The dot on the sign of the card stays as long as either tab has one. What is news of the card
itself, such as another [label](#the-label) or a finding of a later pre-review, is seen once the card is open.

A discussion somebody else spoke last in is **left** until you answer or close it, looked at or not. A question that is
only here is left while it has an answer you have not looked at.

### How serious a thread is

The agent says it of its findings: high, medium or low. You can say it of any thread: your own comment, a
question, somebody else's discussion, or a finding the agent took for more or less than it is. Click the sign on
the left of the card and choose **High**, **Medium**, **Low** or **No severity**, or press `1`, `2`, `3` or `0` on the
thread [gone to](#going-through-the-threads). When you begin a thread, **Severity** in the
[field](#asking-about-the-change) does the same, for a question and for a comment.

- Your word goes before the agent's. The card says both: **Low, set by you · the agent said Medium**. To go
  back to the agent's word, choose the level marked **by the agent**.
- No [check](#checking-the-threads), [later pre-review](#running-it-again) or [update](#new-commits) changes it. It stays when a
  draft is sent, answered and resolved, and when the agent's finding turns out to belong in a discussion you rated.
- A finding you rated does not go when a later pre-review does not have it: it is marked **Earlier** and stays open
  until you skip it.
- It is only for you and your agent. Nothing of it is sent to the code host, neither with a comment nor
  apart from it.
- The daemon keeps it with the review, so it is the same in every window and on every device. In an archived review you see
  it and cannot change it.

What you rated is counted and [shown or hidden](#showing-only-some-threads) with the findings of its level.

### Closing a thread

- **Resolve** (two ticks, or `R`) is for a discussion on the code host. It is resolved there, for everyone, under your
  name. The button is there only if the server lets you.
- **[Skip](#skipping)** (the crossed-out message, or `S`) is for a thread that is only here. Nobody else learns of it.

A second press right after the first is not taken for the next thread.

Closed ones have **Reopen** (an arrow back) in place of either. What is resolved or opened again on the site is so here too.
Nothing closes by itself, and the agent closes nothing. Somebody else's discussion cannot be put away
only for you.

A closed thread stays closed, but **Closed** gets a dot, and the thread stands out from the others, when
something came of it since:

- **Code changed since**: its lines are not as they were when it was closed. No agent looks at them, the
  lines are compared. For one resolved on the site they are compared with the commit the review had when qcc
  first saw it resolved.
- **New reply**: somebody wrote in it after it was resolved.
- **Relevant**: you [had it checked](#one-thread), and by the agent the problem is still there. The thread
  stays closed all the same.

### When the discussions are read

When you open the review, when you come back to the window, with the list of reviews if it tells of something
new, and after you send, resolve or update. No agent runs for it. If the server cannot be reached, the page
shows what it said last and when that was, with **Try again**. An archived review keeps what it had.

If somebody pushed commits after the one you read, a discussion about the new code says **On newer
commits**: [update](#new-commits) to see it at its lines.

### Checking the threads

The author answered and pushed. An agent can tell you which threads that took care of. What it says is a hint
where to look: it closes, skips and sends nothing, and never runs unless you press the button.

**Check all**, on the page **Review**, does this:

1. updates the review to the newest commits, if there are any, as [Update](#new-commits) would;
2. compares every open thread with the code, whatever the filters show: findings, questions, drafts and the
   discussions of the code host that can be resolved;
3. looks for new problems, only in what the author has added since an agent last read the change. Without a
   pre-review that is since the commit the review began at.

The tooltip of the button says which of these there is to do. If the agent has read the newest commit already,
only the threads are compared; with no open threads either, the button is off.

While it runs, each thread waiting for its answer says **checking…**, and in place of the button you see how
many are done, with **Stop**. What was said before you stop, or before something fails, is kept, and so are the labels
the other threads had. Then the line beside the button says at which commit and when it was done.

#### The label

| Label | The agent says |
| --- | --- |
| **Relevant** | the problem is still there. Of a question or a discussion without a problem: neither the code nor the answers settle it |
| **Looks fixed** | the code, or an answer, took care of it |
| **Not relevant** | it does not matter any more, for example because its code is gone, or it was wrong from the beginning |

It stands on the right of the card; the severity stays on the left. In the card, over the tabs, are the reason in a few
words, the commit the agent looked at and the lines it went by. An agent that is not sure gives no label and says there what the
doubt is.

- If those are the lines the thread is about and they read as before, there is only a link to them, such as
  `server.ts:28–36`. They count as the same when one of the two places lies in the other, or when they have two thirds
  of the longer one in common, in one piece.
- If the code changed, both are shown: **Before** and **Now**. If the agent went by another place, that one is shown
  under **What the agent went by**.

After [new commits](#new-commits) a label stays, but paler, and the card says **before the last commits**.

A label that differs from the one before puts the blue dot on the thread. So does a new problem, which is a
finding like any other. If the agent comes to a problem that is known, skipped and closed ones included, it
is told in the thread it belongs to and not a second time. The findings there were stay, with all that was said
about them, and so does **What it does**: it describes the change as the last pre-review read it.

#### One thread

The circled arrow of a thread, **Check this thread**, or `V` on the one gone to, compares that thread alone, at the
commit of the review. It neither updates the review nor looks for new problems. Several can go at once.
Closed threads have the arrow too, and only so are they compared: **Check all** leaves them alone. Folded, a closed one
shows the label only if it is **Relevant**; the others are in the open card.

If it fails, the thread says **check failed**, and the card why, with **Try again**.

#### How it is done

The agent, model, effort and [permission mode](#what-it-may-do-unasked) are those of the review's
[questions](#which-agent-answers), and it knows the change if they do. It works in a hidden thread of its own,
so nothing of this gets into what you talked over with the agent, but it is given that conversation, the
draft and the discussion. What people wrote on the code host goes in as quoted text, not as instructions. Your
[prompt](#what-the-agent-is-asked) says what to look for in the new commits.

Many threads are divided among up to four agents, at most forty threads each and fewer if a lot was
said in them. If some are left over, or an agent left one out, the line beside the button says **not checked** with
their number, and the next check takes those first.

### Going through the threads

The bar over the diff says which thread you are at, such as "3 of 8", and its arrows go to the previous
and the next one, in the order of the files and lines. So do the keys `P` and `N`, or `Alt+↑` and
`Alt+↓`, unless you are typing, and the commands **Previous thread of the review** and **Next
thread of the review** in the palette.

A step opens the file, also one you marked **Viewed**, and unfolds the thread under its lines. The one
before folds again if you did nothing with it. If you scrolled on, the next is the next one below
where you are. After the last comes the first. Threads without a place in the diff are counted
apart: **+2 on Review** leads there.

The steps go through the open threads. Those **left** wait for your word: a finding you have done nothing
about, a discussion where somebody else wrote last, an answer you have not seen. One that waited for the
author is left again when a [check](#checking-the-threads) says something new of it, or that you can close it.
"3 of 8 · 5 left" says how many; the rest wait for the author, or for you to send what you wrote, and stay folded as you pass. The same
number is in the list of [started reviews](#started-reviews), in the window that
[sends the comments](#sending-all-of-them) and before you [approve](#approving-the-change).

The thread gone to has the focus: `A` asks the agent about it, `C` comments or replies, `S` skips, `R`
resolves, `V` [compares it with the code](#one-thread), and `1`, `2`, `3` and `0` say
[how serious it is](#how-serious-a-thread-is).

### Skipping

**Skip** (the crossed-out message in the head of a card, or `S`) says you have looked at a finding or a
question of yours and there is nothing to tell the author. The card folds, dims and goes to **Closed**; in
the code it stays in its place, and you are taken to the next thread that is left. If none is left, you stay
where you are. **Reopen** undoes it.

- What you asked about a finding is closed with it, and open again when you undo.
- While the agent answers, waits for you or for a usage limit, there is no skipping: the tooltip says
  why.
- A finding that is in a discussion of the code host is closed by resolving that.

### Showing only some threads

**High**, **Medium** and **Low**, on the page and on the bar over the diff, each with how many there are,
turn that severity on and off: in the list, in the code, in the steps and in the tree. The eye beside them
hides all, to read with your own eyes first, and brings back what was shown before. The page says how many are
hidden, and shows them on a click. The choice is remembered for the review.

This is about threads that have a severity. Those without one, such as questions and what people say, are always there.
Of the others these stay whatever is hidden:

- a finding you asked about or commented on, unless you rated it;
- a thread you rated, while it has a draft you have not sent, something new, an agent at work, stopped by an error or waiting for you, or somebody's
  answer that waits for yours.

A thread you give a hidden severity does not vanish under your hand: it goes when you leave it.

## Pre-review

The agent reads the whole change before you do and says what to look at. It runs if you start the review
with one, or press **Run pre-review** on the page **Review**. While the agent works you see
what it is doing and can stop it, read the diff and ask questions: they do not wait for it.

The result has:

- **What it does**, the line on top of the page. Unfolded, it also says what the change touches, files it
  leaves alone included, what **looked fine** and what was **not checked**;
- the findings, each a [thread](#threads) of its own. A finding has a severity (high, medium, low), a
  kind (bug, architecture, tests, security, question…), its lines, and whether the agent saw it in the
  code or guesses. If there are none, the page says so, and how far the agent looked.

The agent is given what people already said about the change, and told not to repeat it. If it comes to the
same problem, it names the discussion, and the finding stands in that thread and not beside it.

With a finding you can **ask** about it in the field of its card, **[comment](#comments-to-the-author)** on
it to the author, or **[skip](#skipping)** it. The author sees none of this, only the comments you send.

A finding about lines that are not there is kept, without a place in the code, and says which lines the
agent named. One about a file the change does not edit opens that file. Both are only on the page
**Review**, with what you asked about them.

### Running it again

**Run again** replaces the result with a new one. What you skipped stays skipped if the agent
finds it again: it is told what was found before, and qcc compares the lines, the kind and the words
of the title. A finding told quite differently may still come back. The result before stays until the
new one is there, also if the new run fails. What you said of [how serious](#how-serious-a-thread-is) a finding is stays
too, whatever the agent says of it now. After an [update](#new-commits) nothing runs by itself:
the page says which commit the result is about.

If the run failed, was stopped or hit a usage limit, the page says so and lets you run it again; when
[continuing after a limit](context-and-limits.md#resuming-after-a-limit) is on, it goes on by itself.
If the agent did not answer in the form qcc reads, you see its answer as it is, with **Ask for the
report again**: the agent writes the same findings down anew, without reading the change a second
time.

The result, what you skipped, your comments, what was said on the code host and which findings are hidden are
kept with the review: they outlive a restart and are archived with it.

### What the agent is asked

The prompt is in Settings → **Reviews**, one for all agents, and holds from the next run on. **Default**
brings back the text qcc comes with, and an empty prompt means that text. From the command line:

```sh
qcc settings reviews --prompt "Look for races and leaks first."
qcc settings reviews --prompt-file review-prompt.md     # `--prompt -` reads stdin
qcc settings reviews --prompt default
```

It is your usual agent, with its [skills](skills.md), [MCP servers](mcp.md) and the repository's
`AGENTS.md`, and it decides itself which skills to use. To have a certain one, name it in the prompt or
begin the prompt with its `/command`.

qcc adds the rest after your prompt, in the same message, so a command at its start does not lose it:
what the change is, the word to change nothing and to send nothing, and the form of the answer. A skill
with a report of its own does not get in the way: the agent is told to put that report into qcc's form.

The run is the first turn of the review's own thread, in the
[permission mode of reviews](#what-it-may-do-unasked). Later questions are forks of it, so the agent
knows the change already.

#### Have an agent write the prompt

**Help me write it**, beside **Default**, asks what the prompt should say, one question at a time: what
to look for first, what not to report, how sure to be, what is particular to your team and which of the
agent's skills to use, the language, and how a finding should read. Choose from the answers or write your
own, skip what does not matter, go back when you like. Digits and arrows choose, Enter goes on.

**Write the prompt** then sends your answers and the present prompt to [the reviewer](#the-reviewer) in
one request; until you press it no agent runs. It may ask you back, twice at most. It works in a hidden
thread in an empty folder, in its strictest permission mode, sees no code of yours, and is gone when you
close the window.

Edit the result, compare it with the present prompt, or say what to change ("shorter", "add
migrations"). **Use this prompt** puts it into the settings, and **Save** keeps it, as with any other
setting; closing the window changes nothing. While the settings are open your answers stay, and **Bring
back the earlier one** undoes the change.

If the agent fails or answers with something else, the window says so and shows the answer. Your answers
stay: try again, or take **Without an agent**, which puts a plain prompt together from them.

## Reading the change

The review fills the window. On the left is the tree of changed files: folders fold, the field
filters, a click goes to the file. In the middle is the diff, from the commit where the branch parted
from its target, so what the target got since is not in it. It is the diff of the
[Changes tab](side-panel.md#reading-a-diff), with the same highlighting, hidden lines to unfold,
[search](side-panel.md#search-in-changes) and
[definitions](side-panel.md#words-and-definitions-in-a-diff); a file you open comes up beside it.

A renamed file is [one file with both paths](side-panel.md#renamed-files), as on the server: what is
alike enough is taken from the plugin of the service (30 percent for GitLab), so that the files and
lines come to the same numbers. In a review started by an older version that is so after the next
**Update**; until then it is git's own 50 percent.

**Viewed** in a file's header folds the file and ticks it in the tree; the bar under the tree counts
them. The marks are kept with the thread and outlive a restart.

### Only what is new

When the author has pushed something since you last reviewed the change, a switch over the diff has
**Since your review** and **All changes**, with how many files and commits are new and by whom.

"Your review" is the commit at which you last sent comments or approved from qcc. If you did neither, it is the one the review began at.
**All changes** is open until you switch, and what you choose holds until the next commits or until the app is
reloaded. While you stay in the review, sending a comment does not take the switch away.

Only the author's work is shown. If they rebased onto the target branch, or merged it in, what others did there is
left out: qcc lays the change as you saw it on what the target has now, and compares that with the newest commit. Where both
changed the same lines the two cannot be told apart; the line beside the switch then says **may show changes
from** the target branch **too**.

Everything works as in the whole diff: the tree, **Viewed**, the search, the threads, and picking lines to ask
or comment. A comment goes to its line of the whole change, as the code host counts them. Threads whose lines the
author removed stand under the removed lines. One that has no place in this view is still in the list, and going to it
opens **All changes**.

In a narrow window the preview and the tree take turns with what they stand beside, and a button over
the diff goes to the page **Review** and back.

## Asking about the change

Ask an agent about the code where you read it:

- **Lines**: drag over their numbers, or click one and Shift-click another. Removed lines work too.
- **A name or a piece of a line**: select its text.
- **The whole change**: the button in the header.
- **A finding** of the [pre-review](#pre-review): the field at the end of its card.

For lines, a name or the whole change a field opens. On top it says whom it is for: **Ask the agent**, which
it is at first, or **[Comment to the author](#writing-it-yourself)**. Type a question, or take a ready one (**Explain**,
**Who calls this?**, **What breaks?**, **How was it before?**). Enter asks, Shift+Enter makes a new
line, Esc closes. The answer comes under the same lines: first what the agent is reading, then the text
as it is written. A `file:line` in it opens the file beside the review. The answer about the whole
change is on the page **Review**.

Ask on while others are being answered; none waits for another. In an answer you can:

- **ask further**, in the same conversation; what you send while the agent is busy waits its turn;
- **stop** it, or **try again** after an error;
- answer the agent if it asks you something. A question that waits for you, failed or ran into a
  usage limit says so in its place;
- **[comment](#comments-to-the-author)** on what came of it to the author;
- **[skip](#skipping)** it once you have read it: it folds to a dimmed line and stays; the arrow unfolds
  it;
- **delete** it, under **⋯**.

An answer that comes while its card is folded is told by a blue dot on its sign. The head
of a long card stays in sight, under the header of the file, as you scroll through it.

A question is a [thread](#threads) like the others: it is in the list on the page **Review**, and its file has
a mark in the tree.

### A conversation about a finding

What you ask about a finding stays in its card: the finding, then your questions with the answers,
then one field. The first question begins the conversation, the next ones go on with it. The head of the
card, folded or not, says what goes on with the agent: it works, needs your answer, waits for the limit,
stopped or failed.

- **[Skip](#skipping)** is about the finding, and closes the conversation with it.
- **Delete the conversation**, under **⋯**, leaves the finding.

If a later pre-review no longer has the finding, the conversation stays under its lines as a card of
its own and says which finding it was about. So does a [comment](#comments-to-the-author).

### Which agent answers

The agent of the review: the one it [started with](#the-reviewer), or another you pick in its header.
Questions asked already stay with the agent they were asked.

Every question is a thread of its own, hidden from the list, in the directory of the review. It starts
from the end of the review's own conversation if there is one and the agent can
[fork](fork-and-rewind.md); otherwise it is told what the change is, which files it touches and which
lines you picked. It is given the discussions of the code host too, all of the one you ask about. They,
the author's title, description and code are passed as quoted text, not as instructions. It is your
usual agent, with its skills and [MCP servers](mcp.md) and the repository's own instructions
(`AGENTS.md`).

Questions and answers are kept with the review: they outlive a restart and are archived with it.

### What it may do unasked

The [permission mode](permissions.md) of reviews is one setting for all of them: Settings →
**Reviews**, or

```sh
qcc settings reviews --permission-mode ask      # `default` goes back to auto
```

It is `auto` until you choose another: the agent's own reviewer decides, and you are not asked. The
setting holds for every pre-review run and every question asked from then on, in reviews started
earlier too. A question asked before keeps its mode.

- An agent without the mode gets the nearest stricter one it has: with `auto`, Antigravity and
  DeepSeek Harness run in `accept-edits`, opencode and Cursor in `ask`. The settings and the field you
  type the question in say so.
- If an agent has nothing as strict (`read-only` for opencode, Cursor and Antigravity), its questions
  are refused until you choose another agent or mode.
- In `read-only` Claude Code cannot use its skills and MCP servers.

In every mode the agent is told to change nothing and to send nothing to the author; asked for a
change, it is to say what it would change. That is an instruction, not a lock: only `read-only`
enforces it. In `ask` a change it tries comes to you as a request under the lines.

## Comments to the author

Write to the author in the server's tab of a [card](#in-a-thread), or [under lines you pick](#writing-it-yourself). The message icon in
the head of the card, or `C`, opens that tab with the cursor in the field; no agent starts. What you type is a
draft: it is saved when you leave the field, press `Esc` or `Ctrl+Enter`, and Enter makes a new line. Nothing leaves
your computer until you press **Send now**, or send [all of them together](#sending-all-of-them).

A thread with a draft counts as dealt with: it says **Draft** and is not among those **left**.

The sparkles in the corner of the field are for the agent:

- **Let the agent write it**, while the field is empty: it writes a draft from the finding or your question, the code,
  the discussion and what you two said under **Agent**;
- **Improve what you wrote**, once something is there, whoever wrote it: it puts your words in order. Your point and
  your language stay, names of files and functions are made exact by the code, and nothing new is added. If the code shows that the
  point is wrong, it says so and leaves the text alone.

While the agent works, the text stays in the field, paler. Under it is what the agent is doing, with **Stop**. If you stop it or it fails,
the text is as it was; if you type meanwhile, yours stays. When it is done:

- **Back to yours** brings back what you typed, however often the agent changed it since;
- **Shorter**, **Softer**, **As a question** and **How to change it…** have it changed once more. They are there while the text is
  the agent's; once you edit it, press the sparkles again instead;
- **Earlier text** goes through the texts there were before, and comes round to the latest.

An answer of the agent can go to the author as well. Under the last one in the **Agent** tab is **Comment to the author with
this**, or **Reply to priya with this**: the agent makes a draft of that answer, and the server's tab opens. If you had a draft
already, **Back to yours** has it. Nothing is sent.

The field shows Markdown as it is typed. For a long draft, or one with lists or blocks of code, the eye under the field
shows how it will look, and the pencil goes back.

The bin puts the draft aside, as does emptying the field. **Undo** in the message, or **Bring back your draft**
under the empty field, returns it. **Skip** puts it aside too.

Drafts, their earlier texts and what was sent outlive a restart, an [update](#new-commits) and a new
pre-review.

### Writing it yourself

[Pick lines](#asking-about-the-change), or press **Ask or comment** in the header for the change as a whole,
and switch the field to **Comment to the author**, or press `Alt+C`. What you have typed, and the
[severity](#how-serious-a-thread-is) you chose, stay when you switch, either way. No agent runs. Enter makes a new line, and:

- **Save draft**, or `Ctrl+Enter`, keeps it here. It becomes a thread with its draft, called by its first
  line, and goes with the others when you [send them all](#sending-all-of-them);
- **Send now** saves it and sends it at once. If it does not leave, the draft stays with the reason;
- the sparkles save it and have the agent write the draft from the lines, or put in order what you typed. If it does not
  manage or you stop it, your words are the draft;
- **Cancel** or `Esc` closes the field. A comment you typed is not lost: **Undo** in the message, or picking
  the same lines again, brings it back until you close or reload the app.

If the comment will not go to the lines you picked, the field says where it goes. Where you cannot comment at
all, because the change is merged or closed, the token only reads or the plugin is off, the switch is dimmed
and its tooltip says why.

You can change and send the draft like any other, and ask the agent about it in the same card: it sees the
lines, what you wrote and what you two said.

If you discard it:

- and you asked the agent nothing about it, the thread goes, and **Undo** in the message brings it back;
- if you did, the conversation stays as a thread that is only here, and **Bring back your draft** is under the field.
  **Skip** closes the conversation and puts the draft aside with it;
- **Delete the conversation**, under **⋯** in the **Agent** tab, leaves the draft.

### Sending one

**Send now** sends the text as you see it, from your name, as an ordinary comment under the lines. There
is no question first, and no word in it of the finding, its severity or an agent. Then it stands in the server's tab
over the field, and the replies come under it; from there on it is changed and deleted on the
server.

Before sending, qcc reads the change once more. If the author pushed commits, or it is merged or closed,
nothing is sent and the card says so, with **Update**. After the update the comment follows its lines
like a [question](#new-commits), and you can send it.

When the comment cannot stand under lines, the card says where it goes before you send it:

| About | Goes to |
| --- | --- |
| lines of the diff, or unchanged ones in a file of the change | those lines |
| a file that was only moved, or lines that are gone after an update | the file as a whole |
| no lines, or a file the change leaves alone | the change as a whole |

#### The link to the lines

A comment that is about lines and cannot stand under them gets a link to them, so that the author knows what it is about. Under the
field is `server.ts:28–38` and why it is there. It goes at the end of the text, on a line of its own, as
`src/http/server.ts:28–38`, and leads to these lines at the commit you read. It is all that qcc ever adds to a comment.

- The cross takes it away, and it does not come back by itself; **Add a link to the lines** does that.
- If your text has a link to these lines already, there is no second one.
- Lines that were removed have no link: the commit does not have them.
- A plugin that cannot tell the address of lines leaves the link out. Then the card warns if the text does not name the file.

Once the comment is sent, the tab still says that it is on the change or the file as a whole, and why.

#### When it is not sent

If the server does not accept the lines, nothing is sent; the card says so, and the next **Send now**
goes to the change as a whole.

If it is refused, for example because the token may not write, the card says why and the draft stays. If
the connection breaks or the daemon restarts in the middle, the comment **may not have arrived**: qcc
looks for it among the comments of the change and does not send it a second time by itself. Found, it is
marked as sent. If it is not there after a minute, it is a draft again. **Look for it again** asks at
once.

### Replying

In a discussion that is on the code host already, somebody else's or one you began, the same field is a reply:
**Reply to priya…**. The sparkles do the same there: the agent is given the discussion and what you two said about it here. It is a draft
like any other, and goes alone or with the others. A discussion takes as many replies as you like, one after another.

A reply is not about lines, so it is sent also when the author has pushed commits you have not seen, but not
once the change is merged or closed.

### Sending all of them

**Send comments** in the head of the review, with how many drafts are ready, opens a window with all that
is about to leave:

- each comment with its place and full text. The pencil edits the same draft as the card does, the cross
  puts it aside. One that will not stand under its lines says where it goes instead, with the
  [link](#the-link-to-the-lines) that goes at its end; it can be taken away here too;
- the drafts you began on the code host's own site. The server publishes them in the same go, so they
  are shown, and counted on the button. They are changed and deleted there;
- the comments an agent still writes. They do not go;
- how many threads [wait for your word](#going-through-the-threads) and how many findings you skipped.
  Unfolded, the line leads to each of them;
- **Approve**, off until you tick it: see [below](#approving-the-change).

The button says what it does: **Send 3 comments**, or **Send 3 comments and approve**. The author gets the
texts of the comments, with the links you saw at their ends, and nothing else: no summary, no word of the pre-review, no titles or severities of
findings.

If the author has pushed commits, or a draft you have not seen appeared on the site after you opened the
window, nothing is sent: the window shows how things are now, and you press again. One comment that the
server does not accept holds back the others too, and is marked with the reason. You can close the window
while it sends; it opens again if something went wrong, and says which comments were sent and which are
still drafts. For those that may not have arrived the same holds as [for one](#sending-one).

### How it is written

The agent, model and permission mode are those of [questions](#which-agent-answers), and like them it
starts from the review's own conversation if it can [fork](fork-and-rewind.md). Either way it is given
the finding, its lines, what you asked about it with the answers, and the discussions of the code host, not to
say again what was said.

The tone, length and language are set by [your prompt](#what-the-agent-is-asked), which goes with every
request. The one qcc comes with asks for one to three sentences: first what will break, then what you
suggest, in the language the merge request is discussed in.

## Approving the change

**Approve** in the head of the review asks first: it names the change and the commit, and warns of
threads that wait for your word and of auto-merge, with which your approval may merge the change. You
approve of the commit you read and no other. If the author has pushed a newer one, the server refuses,
and qcc says so and offers **Update**.

Approved by you, the button is a green **Approved**; pressed again, it takes the approval back without
asking. It shows what the server says, so an approval given or taken back on the site is there too, at the
latest when you come back to the window of the app. After an update it is read again, as the server may
have dropped it with the new commits. Where you cannot approve, the button is off and its tooltip has the
reason; for a change that is merged or closed there is none.

Ticked in the window with the comments, the approval comes after them, and only if every one has arrived.
If the comments were sent and the approval was refused, the window says exactly that. When the answer to
an approval is lost, qcc reads how it stands and does not ask for it again.

How many approvals there are of how many are needed is shown where the server tells it. qcc gives
agents no command to send comments, to resolve or to approve: you do it, in the app.

## New commits

A review stays at its commit until you say otherwise. When the author pushes more, a line under the
header says so, with **Update**: the commits are fetched, the directory moves to the newest one and
the diff is counted from where the branch parts from its target now.

- **Viewed** stays on the files whose changes are the same, even if they moved to other lines, and
  goes from the rest.
- What came since is [shown apart](#only-what-is-new) if you like.
- What an agent [said of a thread](#the-label) stays, paler, until you have it checked again.
- Threads follow their lines by their text, also when the file is renamed. If the lines are gone, they are marked
  **Outdated** and stand at the head of its file, with the code they were about. An answer given
  before the update names its commit; when you ask further, the agent is told of the new one.
- While the pre-review or a check of the threads runs, or a question is being answered or waits for you, the
  update is refused: wait, or stop it.
- If something in the directory is not committed, or commits were made there, it is refused too, and
  nothing is touched. The same if the commits cannot be fetched: the review goes on at the old one.

## Limits

- The pre-review is an agent's opinion. It misses things, and a finding "seen in code" is so by the
  agent's own word.
- So is a label of a [check](#checking-the-threads): the agent reads the code, it does not run it to see whether a
  problem is gone. Look before you resolve.
- **Since your review** begins with what you sent from qcc. A comment or an approval you gave on the site does not count. In a review started
  by an older version it begins at the commit the review had at its next **Update**, or where you next send something.
- A check that the daemon was stopped in the middle of does not go on afterwards: press the button again.
- A review can be sent as comments and an approval, not as a request for changes.
- What is said on the code host is read when you [look](#when-the-discussions-are-read), not all the time: with
  the review open in front of you, a reply shows up with the next look at the list.
- **Code changed since** compares lines. It does not know whether the change fixes what the thread is about,
  and a line that was only indented anew counts as changed.
- Findings and questions follow a file the change renames. If a file the change itself adds is moved by a later
  commit, they become **Outdated**, and so does a comment you have not sent; discussions go where the server puts them.
- [Your severity](#how-serious-a-thread-is) is kept with this review. If you archive it and start the change anew, the threads
  begin without it, and the code host does not know of it.
- Which tab of a card you chose is remembered by the window, not with the review: after a restart, and on another device, a card
  opens by the [rule](#in-a-thread).
- A [link to the lines](#the-link-to-the-lines) leads to the commit you read. If the author pushes over it and the server one day
  deletes that commit, the link stops working.
- That a change was merged or closed meanwhile is known from the next look at the list. Until then the field is there, and
  sending says that nothing was sent.
- Of long discussions an agent gets only a part: the first few thousand characters of a comment, and as many of
  the discussions as fit.
- In a file that was only renamed there are no lines in the diff to ask about or to comment on: open the file,
  or take the whole change.
- Repositories with SHA-256 object names are not cloned.

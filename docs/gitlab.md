# GitLab

The bundled `gitlab` plugin shows the merge requests of the branch a thread works on in the panel
beside the thread ("Merge requests"), with their state, pipeline, mergeability, approvals and open
discussions. It works with gitlab.com and with self-hosted GitLab. It can
[watch](#watching-a-merge-request) a thread's merge request and tell the agent when the pipeline
fails, a reviewer writes or a conflict appears, and it can [review](#reviewing-a-merge-request) a
merge request: read its diff and discussions, draft comments and replies, hand files and
discussions to the agent. It also fills the app's [Reviews](reviews.md) screen with the merge
requests that [wait for you](#the-list-of-reviews), sends the [comments](#comments-from-a-review)
you write there and [approves](#approving) for you. It never merges or creates anything, and writes a
comment or an approval to GitLab only when you confirm it or press the button that sends it.

## Setting it up

Everything is in the GitLab plugin's card on the Plugins tab of the app's "Settings" screen (unfold
it), under **GitLab instances**: a row per GitLab server, with its base URL and the secret that
holds its token. The default is one row, `https://gitlab.com`, with the token `GITLAB_TOKEN`.

1. **The server.** Give its base URL; for GitLab served under a path, the path too
   (`https://example.com/gitlab`). **Add** adds a row for another server.
2. **The token.** In GitLab, make a personal (or project, or group) access token: User settings →
   Access tokens. **`read_api`** is enough to see merge requests, to watch them and to read them in
   a review; to **post** comments and replies, there or from a [review](#comments-from-a-review), to
   [resolve](#discussions-in-a-review) and to [approve](#approving), the token needs the **`api`** scope (and a role in the
   project that may do it). The plugin asks GitLab what scopes the token has when a review opens and says in the panel when it can only read. Under the row's token the card says whether
   it is set; **Set** asks for the value and stores it as a global [secret](secrets.md), at once
   and never to be shown again (the pencil replaces it, the bin deletes it). Leave the token's name
   empty for `GITLAB_TOKEN`; a server with a token of its own needs another name, which must start
   with `GITLAB_` (the plugin's permission allows only those, see below).
3. **Save** the settings (the token itself is already stored).

The plugin looks a token up the way `qcc secret exec` does in that thread: the thread's project's
secret first, then the global one. So a project can have a token of its own under the same name;
the card names the projects that do. Those are set on the Secrets tab of the project's settings or
with
`qcc secret set GITLAB_TOKEN --project Shop`.

From a terminal, the same setting takes the rows the short way — separated by commas, each a URL
optionally followed by a space and the token's name — and the daemon keeps them as a list of rows
(`qcc plugin settings gitlab` shows it):

```sh
qcc plugin set gitlab instances "https://gitlab.com, https://gitlab.example.com GITLAB_WORK_TOKEN"
qcc secret set GITLAB_TOKEN --global            # asks for the value without echo
qcc secret set GITLAB_WORK_TOKEN --global
```

That is all: open a thread whose folder is a checkout of a GitLab project (a worktree of
`env-git-worktree` or the repository itself), then the "Merge requests" tab of its panel.

## What it shows

For the thread's folder the plugin asks `git` for the branch (`git symbolic-ref --short HEAD`) and
the `origin` remote (`git remote get-url origin`). The remote's host is matched with an instance's
host; SSH (`git@host:group/sub/project.git`, `ssh://git@host:2222/…`) and HTTPS remotes
(`https://host:8443/…`, credentials in the URL are ignored) all work, ports aside. The project is
the remote's path, subgroups included.

Then it asks the API for every merge request whose source is that branch, in any state, and shows
the open ones first, then the latest merged or closed, five at most. Each one shows:

- `!iid` and the title, a link that opens the merge request in the browser, and the target branch;
- the state: opened, draft, merged, closed;
- for an open one: the status of its head pipeline, its mergeability (`detailed_merge_status` in
  words: ready to merge, pipeline must pass, conflicts, needs rebase, …), approvals (`1/2` where
  GitLab has approval rules, otherwise who approved) and the number of unresolved discussion
  threads (`100+` past one page of discussions).

Instead of merge requests the panel explains, when it can't show them, why. A problem fixed in the
settings (a server or a token) comes with an **Open GitLab settings** button that opens the
plugin's card, unfolded, on the Plugins tab of the settings, and the command that fixes it from a terminal:

- the folder is not a git repository, or the thread is not on a branch;
- there is no `origin` remote, or it is on a host that is not among the instances (with the command
  that adds it to those there are);
- the instances setting cannot be read;
- there is no token: `No token for gitlab.example.com …` and the command to store it,
  `qcc secret set GITLAB_TOKEN --global`;
- GitLab refused: a wrong or expired token (401), a token without `read_api` or without access to
  the project (403, 404), too many requests (429);
- the branch has no merge requests: "No merge requests for branch X."

## When it asks GitLab

Every answer is kept, per thread, and the panel says how old it is. The plugin asks again:

- when the panel is drawn and the last answer is more than a minute old;
- every minute while the panel was looked at in the last three minutes;
- after an agent's turn in that thread (it may have pushed or opened a merge request), at most
  once every five seconds;
- when you press **Refresh**.

One look is one request for the list and three for each open merge request (itself, for its head
pipeline; its approvals; its discussions), for at most three open ones. A server that answers
`429 Too Many Requests` is left alone for as long as its `Retry-After` says (a minute when it does
not say), for every thread. Requests time out after 20 seconds. Changing the `instances` setting
drops what is known and looks again.

A token GitLab refused as wrong, expired or revoked (401) is not sent again by itself, neither from a
panel, a watch nor the [list of reviews](#the-list-of-reviews): they go on saying that it was refused. GitLab is
asked again when there is another token, when the plugin's settings change, and when you press **Refresh**.
What you do yourself, such as opening a review or sending a comment, always asks; if that works, the
refusal is forgotten. So it is when the daemon restarts.

## Watching a merge request

The plugin can watch the open merge request of a thread's branch and tell the thread's agent when there is
news, so that it deals with a failed pipeline or a reviewer's remark without you passing it on. The
watch works while the app is closed: the daemon looks.

Turn it on with **Watch** in the panel (it shows under an open merge request) or from a terminal; from
inside an agent `--thread` can be omitted, so the agent can watch its own merge request after opening it:

```sh
qcc gitlab watch --thread <id>      # start, or resume a paused watch
qcc gitlab unwatch --thread <id>    # stop
```

While it is on, the panel shows `watching !42` and how many times it woke the agent, with
**Stop watching**. The watch follows the merge request that was open when it began, and the agent is told
when, since the last time it was told (or since the watch began):

- **The pipeline fails** on a head commit it had not failed on: the failed jobs (those allowed to
  fail aside), with their links, and the link to the pipeline;
- **A comment comes**: a note in the merge request's discussions (a comment, a reply, a comment on
  a line), with its author, its file and line and its text. GitLab's own notes ("added 1 commit")
  are left out;
- **A conflict appears** with the target branch (`has_conflicts`).

What was already there when the watch began is not news. All the news of one look goes in one
message, which quotes the remarks (cut at about 1,200 characters each, ten at most) and says it
comes from the watch and not from you. It asks the agent to push only if pushing is part of its task
in that thread: qcc never pushes itself, so a watch is useful in a thread whose agent may push, or
when you push yourself.

Remarks by the token's own user are never news: those are yours, or the agent's own replies when it
comments with your token, and answering them would go round in circles.

**When it looks.** Every two minutes, whether or not the panel is open, and some fifteen seconds
after each of the agent's turns. For a watched thread a look also asks for the token's user (`/user`) and, when the head pipeline
failed, its failed jobs: one or two requests more every two minutes. When the network or GitLab is down, or GitLab asks to slow
down, the look fails quietly and the news waits for the next one.

**When it wakes the agent.** Not while the agent works or waits for your answer: the news waits for
the turn to end (and news that is no longer true by then, like checks that passed meanwhile, is
dropped). Not within five minutes of the last wake: the news waits, gathering. After five wakes in a
row the watch pauses, and the last message says so; **Resume** (or `qcc gitlab watch`) starts it
again, taking what happened meanwhile as seen. The count starts over when the pipeline passes after
failing.

**When it stops.** By itself when the merge request is merged or closed (the panel says why), when the
branch no longer has it, and when the thread is archived or deleted. Watches are kept in the
plugin's storage and outlive a restart of the daemon.

## Reviewing a merge request

**Review** under an open merge request in the panel (or the box under the list: a number, `!42`, or
the link of any merge request on a server of the settings, so a merge request that is not the
thread's branch can be reviewed too) opens it in the panel in place of the list. **← Merge requests**
goes back; the open review and its drafts are kept.

- **Files**: the changed files (new, deleted, renamed, with `+added −removed` and how many open
  discussions each has). Picking one shows its diff with the old and new line numbers in the left
  columns, the discussions on it, and **Send to agent**. A diff GitLab did not send (too large,
  collapsed, binary) says so, and a long one is cut after 400 rows. Past a hundred files the review
  reads five pages.
- **Discussions**: the open ones first, resolved ones and plain comments folded. Each has its notes
  with authors, a reply box and **Send to agent**; **Send N open to agent** sends all the open ones.
  A discussion on a line is a link to that file and line of the thread's own changes **when the
  thread's checkout is on the merge request's source branch** (otherwise it is plain text: the
  thread's files are not the merge request's). A discussion made on an earlier version of the merge
  request says so and is not linked to a line that may have moved.
- **Drafts**: see below.

**To the agent.** Files and discussions go to the thread's agent as one message that begins with the
merge request (its number, title, link, project, server, branches, head commit) and says whether the
thread's checkout is on that branch; each note carries the link of the note in GitLab. The message
says nothing was written to GitLab and that replying there is the user's to confirm. Sending uses the
plugin's ordinary `threads.send`.

**Writing: drafts, then a confirmation.** A comment on a line, a general comment and a reply are
drafts: they are kept on your machine (the plugin's storage, per thread and merge request, so they
outlive a restart) and nothing is sent to GitLab. To comment on a line, pick the file, give the
number from the diff's left (removed line) or right (added or unchanged line) column, choose the
column and write the comment; a line that is not in the diff is refused, because GitLab takes
comments only on changed lines and the ones around them. **Review and post N to GitLab…** lists
exactly what will be written, to which merge request, on which server and as which user; only **Post
to GitLab** sends it. Drafts are posted one by one in order; the first failure stops the rest and
keeps them.

**When the branch moves.** A line comment is anchored to the merge request's head commit (and to the
text of its line). Before posting the plugin reads the merge request once more; if it has new commits
(or is no longer open) nothing is posted: the review is refreshed, each draft follows its line's text
to where it is now, and you confirm again. A draft whose line is no longer in the diff is marked
*outdated* and cannot be posted on a line; make it a general comment that quotes the line, or delete
it. The same re-anchoring happens whenever the review is refreshed.

**Token scope.** Reading needs `read_api`; posting needs `api`. A token with only `read_api` can
review and draft but not post: the panel says so and the post button is withheld. (GitLab before 15.5
does not tell a token's scopes; the plugin then lets you try and shows GitLab's refusal.) A refused
write (401 or 403) says the token needs the `api` scope and a role that may comment; the drafts are
kept.

**Self-hosted GitLab.** The review uses only the REST API v4 under the instance's URL. The files come
from `/merge_requests/:iid/diffs` (GitLab 15.7 and later) and fall back to `/changes` on older ones.

## The list of reviews

The [Reviews](reviews.md) screen lists open merge requests of every server in the settings, in no
thread, so the tokens have to be **global** secrets. `read_api` is enough to read; to send comments
and approve the token needs `api`. Where they come from:

| Group | Merge requests |
| --- | --- |
| Waiting for your review | you are a reviewer and wrote nothing yet, or were asked again after you did |
| Changed since you reviewed | you wrote something, and since then the author answered or pushed commits |
| You reviewed, waiting for the author | you wrote something or approved, and nothing came after |
| Mine | you are the author |

GitLab has no such groups of its own. The plugin works them out from the discussions, the notes
GitLab adds by itself ("added 3 commits", "requested review from") and the state of the reviewers, so
they are close, not exact:

- only merge requests that name you as a **reviewer** are for you; an assignee, a mention or an
  approval rule does not count;
- after a rebase the number of new commits includes the old ones GitLab counts again;
- of a merge request with more than five hundred discussions the rest is not read;
- the lines added and removed, the approvals and the state of the pipeline come from GraphQL, for ten
  merge requests at a time; a server that refuses it leaves them out of the list. The preview then has
  what the REST API says: after a push that started no pipeline, that is still the pipeline of an older
  commit;
- how many approvals are needed is told only by GitLab editions with approval rules. There a merge
  request is approved when every rule is met, elsewhere with the first approval. What a server does
  not know, such as these numbers or, in an old one, who approved, is left out, and the rest is there.

A review is made from a repository of your projects or from a
[clone](reviews.md#repositories-and-clones). GitLab tells the addresses to clone from
(`ssh_url_to_repo` and `http_url_to_repo` of the project); git uses its own access, never the token of
the plugin. Plain `http` is used only for a server named here with `http://`, and only at that host and
port: a GitLab on `http://127.0.0.1:8929` has to have that as its `external_url`, or the address it
tells is refused.

GitLab takes two files for one renamed when they are 30 percent alike, git by itself when they are 50.
A review follows GitLab. Beyond a thousand files gone and a thousand new, GitLab may still find
renames that the review [does not look for](side-panel.md#renamed-files).

Each list has the hundred updated last, and **All open** reads at most forty repositories; the screen
says when something was left out. The lists are kept for a minute, and the discussions of a merge
request until it is updated, gets new commits, has more comments or resolved discussions than
before, or you approve it or take that back. `Retry-After` is honoured as [above](#when-it-asks-gitlab), one pause for
the panel and the list. A server that does not answer keeps what it said last.

## Discussions in a review

A [review](reviews.md#threads) has all discussions of its merge request, resolved ones and those about the
merge request as a whole included. The notes GitLab writes itself ("added 1 commit") are left out. Reading
them takes one request for each hundred, and one of GraphQL for what you may do; no more than five hundred
are read, and the page says if there are more.

- **When.** On opening the review and on coming back to the window, at most every ten seconds; after
  sending, resolving and updating; and with the list of reviews, only for the merge requests that it says
  were updated.
- **Where.** At the lines GitLab names. It moves an open discussion to the new commit when the lines are
  still there; a resolved one may stay at the old commit, and the review looks for its lines by their text.
- **Commits.** Which are new [since your review](reviews.md#only-what-is-new) is told by git in the review's
  worktree, not by GitLab. A comment written in that view goes to the lines the merge request's own diff has.
- **Resolve** and **Reopen** change the discussion in GitLab. You may do that as the author of the merge
  request or with the Developer role; for others, and for a token without the `api` scope, the button is not
  there.
- **Plain comments** cannot be resolved in GitLab. A [reply](reviews.md#replying) to one makes it a discussion
  that can.
- **A comment you sent** is found in its discussion by its id, also when it was sent
  [with others](#several-at-once).

## Comments from a review

A [comment to the author](reviews.md#comments-to-the-author) becomes an ordinary discussion of the merge
request, and a [reply](reviews.md#replying) a note in the discussion it answers, written by the user of the
token. **Send now** posts one at once; several are
[sent together](#several-at-once).

- **Where.** A comment on lines goes to those of the diff, removed and unchanged ones included, with
  both paths of a renamed file; several lines are marked as a range. A file that was only renamed has no
  lines, and the comment is one on the file: GitLab takes those since 16.4. An older one refuses, and the
  next **Send now** goes to the merge request as a whole. That is also where a comment without lines
  goes, and one on a file the merge request does not change: GitLab takes no comments there.
- **The link to the lines.** A comment that cannot stand under its lines
  [ends with a link](reviews.md#the-link-to-the-lines) to them: the file at the commit of the review in the project the
  merge request goes to (`/-/blob/<commit>/<path>?plain=1#L28-38`). That project has the commits of every merge request
  it got, so the link opens for a merge request from a fork, without access to the fork, and after a rebase.
- **Lines that begin with `/`.** GitLab would run `/close` or `/approve` as a command of yours. Outside
  blocks of code the plugin puts a backslash before such a line. It reads the same in GitLab, and nothing
  runs.
- **Before sending** the plugin reads the merge request. If its latest commit is not the one of the
  review, or it is merged or closed, nothing is sent. A reply is sent whatever the latest commit is.
- **When the answer is lost**, the plugin looks through the notes of the merge request for one of yours
  with the same text from that time, and does not send it again.
- **Where you cannot comment**, the review says so before you write: the token has no `api` scope, or GitLab
  does not let you comment on the merge request because its discussion is locked or your role is too low.
- **When GitLab refuses**, the card has its words: a token without the `api` scope or a role that may
  comment (403), a wrong or expired one (401), a merge request the token does not see (404). The draft
  stays.

### Several at once

[Send comments](reviews.md#sending-all-of-them) uploads each comment as a draft of a GitLab review
(`draft_notes`) and publishes them in one request (`draft_notes/bulk_publish`), so the author is notified
once. The request has no summary (`note`) and no verdict (`reviewer_state`).

- **Your drafts on the site.** GitLab publishes all the drafts you have on the merge request, which is why
  the window shows those you began there. Right before publishing the plugin reads the merge request and
  its drafts again: with a draft you have not seen, or a new commit, nothing is published. It also names the
  drafts to publish (`ids`), which GitLab heeds since 19.7; before that, a draft begun in the instant between
  the two requests is published too.
- **Nothing is left behind.** When it stops before publishing, the plugin deletes the drafts it uploaded,
  by their ids, and never yours. It remembers them across a restart of the daemon: what an interrupted
  sending left on the server is deleted before the comments can be sent again.
- **What GitLab does not publish**, such as a comment on lines it does not know, is a draft in qcc again.
- **Without draft notes.** A GitLab that answers 404 or 405 to them gets the comments one by one, as with
  **Send now**. The drafts you began on the site then stay there, the app says so, and the approval waits.

### Approving

[Approve](reviews.md#approving-the-change) sends the commit you read (`sha`), and GitLab refuses if the
merge request has another one by now. It may also ask for your password at each approval, if the project is
set so; then the approval is refused, and you give it on the site.

Whether you may approve is what GitLab says (`user_can_approve`): not your own merge request where that
is forbidden, not with a role that is too low. It says the same to a token that only reads, so the plugin
also asks for the scopes of the token. How many approvals are needed is told by paid editions with approval
rules; the free one has no such number, and the app shows none.

## Permissions

`gitlab` is an ordinary plugin with no privileges; its manifest asks for:

| permission | why |
| --- | --- |
| `threads` | `threads.get`: the folder a thread works in and whether it is busy or archived; `threads.send`: the watch's message to a watched thread and what you send from a review. It never starts a thread. |
| `reviews` | the merge requests on the Reviews screen, their discussions, and the comments, replies, resolving and approvals you do from there |
| `kv` | the watches, the review's drafts and the ids of comments being sent, kept across restarts |
| `process = ["git"]` | the branch and the remote of that folder |
| `secrets = ["GITLAB_*"]` | the tokens: `GITLAB_TOKEN` and the other names starting with `GITLAB_` |
| `http = ["https://*", "http://*"]` | the API of whatever server the user names; plain http only for one named with `http://` |
| `timers`, `turn-events` | looking again while the panel is open or the thread is watched, and after a turn |

A token never leaves the plugin but in the `PRIVATE-TOKEN` header (`Authorization` for GraphQL) of a
request to the instance it belongs to; the plugin does not log or show it, and the daemon logs only which secret a plugin read.
How plugins get secrets and send requests is in [Writing a plugin](plugins.md#secrets-and-http).

## Limits

- Only `origin` is looked at. A fork whose merge requests live in the upstream project shows none.
- Remotes are matched by host alone. A GitLab whose SSH host differs from its web host (say
  `ssh.gitlab.example.com`) needs an `origin` with the web host, or is not found.
- Only `PRIVATE-TOKEN` is sent: personal, project and group access tokens work; OAuth tokens do
  not.
- The panel shows what GitLab said at the last look, up to a minute old, and nothing while no
  panel of the thread is open; the thread's row in the sidebar has no merge request mark.
- The watch is per thread and looks at one merge request; the thread's row in the sidebar does not show it,
  only the panel does. It does not tell of pipeline that recover, approvals, new commits or edited
  remarks, nor of GitLab's "changes requested" reviews (only notes count).
- Past the first hundred discussions the watch does not see a note.
- The review in the panel is for merge requests that are open; it does not resolve or reopen discussions, approve
  or merge, and does not edit or delete notes. Comments are on lines of the diff (one line, not a
  range) or on the merge request as a whole. Comments on image or binary diffs are not offered.
- Files and discussions are handed to the agent as a message; they do not become the line comments
  of the thread's own diff (those are anchored to the thread's checkout, which need not be the merge
  request).
- Discussions on more than five hundred notes and merge requests of more than five hundred changed
  files are read only in part.
- Drafts of an archived thread stay in the plugin's storage.

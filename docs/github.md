# GitHub

The bundled `github` plugin shows the pull requests of the branch a thread works on in the panel
beside the thread ("Pull requests"), with their state, checks, mergeability, reviews and unresolved
review threads. It works with github.com, with GitHub Enterprise Cloud (`*.ghe.com`) and with
GitHub Enterprise Server. It never creates, comments on or merges anything. It can also
[watch](#watching-a-pull-request) a thread's pull request and tell the agent when checks fail, a
reviewer writes or a conflict appears.

## Setting it up

Everything is in the GitHub plugin's card on the Plugins tab of the app's "Settings" screen (unfold
it), under **GitHub instances**: a row per GitHub, with its URL and the secret that holds its
token. The default is one row, `https://github.com`, with the token `GITHUB_TOKEN`.

1. **The server.** For github.com, `https://github.com`; for GitHub Enterprise, the URL of the
   server as you open it in the browser (`https://github.example.com`, `https://octo.ghe.com`), not
   of its API. **Add** adds a row for another server. The plugin finds the API itself:
   `https://api.github.com` for github.com, `https://api.<name>.ghe.com` for GitHub Enterprise
   Cloud with data residency, and `/api/graphql` of the server for GitHub Enterprise Server.
2. **The token.** On GitHub, under Settings → Developer settings → Personal access tokens, make
   a classic token with the **`repo`** scope (for public repositories alone, no scope at all), or a
   fine-grained one with read-only access to the repositories' **Pull requests**, **Commit
   statuses** and **Contents**. A pull request whose checks the token may not read is shown
   without them. The token `gh` uses works too:
   `gh auth token | qcc secret set GITHUB_TOKEN --global`. Under the row's token the card says
   whether it is set; **Set** asks for the value and stores it as a global [secret](secrets.md), at
   once and never to be shown again (the pencil replaces it, the bin deletes it). Leave the token's
   name empty for `GITHUB_TOKEN`; a server with a token of its own needs another name, which must
   start with `GITHUB_` (the plugin's permission allows only those, see below).
3. **Save** the settings (the token itself is already stored).

An organization that uses SAML single sign-on also has to authorize the token (Configure SSO next
to it on GitHub), or GitHub answers as if the repository were not there.

The plugin looks a token up the way `qcc secret exec` does in that thread: the thread's project's
secret first, then the global one. So a project can have a token of its own under the same name;
the card names the projects that do. Those are set on the Secrets tab of the project's settings or
with `qcc secret set GITHUB_TOKEN --project Shop`.

From a terminal, the same setting takes the rows the short way — separated by commas, each a URL
optionally followed by a space and the token's name — and the daemon keeps them as a list of rows
(`qcc plugin settings github` shows it):

```sh
qcc plugin set github instances "https://github.com, https://github.example.com GITHUB_WORK_TOKEN"
qcc secret set GITHUB_TOKEN --global            # asks for the value without echo
qcc secret set GITHUB_WORK_TOKEN --global
```

That is all: open a thread whose folder is a checkout of a GitHub repository (a worktree of
`env-git-worktree` or the repository itself), then the "Pull requests" tab of its panel.

## What it shows

For the thread's folder the plugin asks `git` for the branch (`git symbolic-ref --short HEAD`) and
the `origin` remote (`git remote get-url origin`). The remote's host is matched with an instance's
host; SSH (`git@github.com:owner/repo.git`, `ssh://git@host/…`) and HTTPS remotes
(`https://github.com/owner/repo.git`, credentials in the URL are ignored) all work, ports aside. The
repository is the remote's path, `owner/name`.

Then it asks GitHub's GraphQL API, in one query, for the latest ten pull requests whose head is that
branch of that repository (a fork's branch of the same name is another branch and is left out), and
shows the open ones first, then the latest merged or closed, five at most. Each one shows:

- `#number` and the title, a link that opens the pull request in the browser, and the base branch;
- the state: open, draft, merged, closed;
- for an open one:
  - its checks: the combined state of the check runs and commit statuses of its head commit
    (passed, failed, errored, running, expected);
  - its mergeability (`mergeStateStatus` in words: ready to merge, blocked, behind the base branch,
    conflicts, checking, …);
  - its reviews: the review decision where branch protection asks for reviews (review required,
    changes requested, approved), and who approved and who asked for changes;
  - the number of unresolved review threads (`50+` past the first fifty threads).

Instead of pull requests the panel explains, when it can't show them, why. A problem fixed in the
settings (a server or a token) comes with an **Open GitHub settings** button that opens the plugin's
card, unfolded, on the Plugins tab of the settings, and the command that fixes it from a terminal:

- the folder is not a git repository, or the thread is not on a branch;
- there is no `origin` remote, or it is on a host that is not among the instances (with the command
  that adds it to those there are), or its path is not `owner/name`;
- the instances setting cannot be read;
- there is no token: `No token for github.com …` and the command to store it,
  `qcc secret set GITHUB_TOKEN --global`;
- GitHub refused: a wrong or expired token (401), a token that may not read the repository (403, or
  "no such repository, or the token cannot see it"), too many requests (rate limits), no GitHub API
  at the URL (404: the server is not a GitHub);
- the branch has no pull requests: "No pull requests for branch X."

## When it asks GitHub

Every answer is kept, per thread, and the panel says how old it is. The plugin asks again:

- when the panel is drawn and the last answer is more than a minute old;
- every minute while the panel was looked at in the last three minutes;
- after an agent's turn in that thread (it may have pushed or opened a pull request), at most once
  every five seconds;
- when you press **Refresh**.

One look is one GraphQL query. GitHub counts a query's cost by how many nodes it may return; this
one costs a few points of the 5,000 an hour a token has. A server that asks to slow down is left
alone, for every thread: for as long as its `Retry-After` says (secondary rate limits), until
`X-RateLimit-Reset` when the hour's points are spent (at most an hour), or a minute when it does not
say. Requests time out after 20 seconds. Changing the `instances` setting drops what is known and
looks again.

A token GitHub refused as wrong, expired or revoked (401) is not sent again by itself, neither from a
panel nor for a watch: the panel goes on saying that it was refused. GitHub is asked again when there is
another token, when the plugin's settings change, when you press **Refresh**, and after a restart of the
daemon.

## Watching a pull request

The plugin can watch the open pull request of a thread's branch and tell the thread's agent when there is
news, so that it deals with a failed checks or a reviewer's remark without you passing it on. The
watch works while the app is closed: the daemon looks.

Turn it on with **Watch** in the panel (it shows under an open pull request) or from a terminal; from
inside an agent `--thread` can be omitted, so the agent can watch its own pull request after opening it:

```sh
qcc github watch --thread <id>      # start, or resume a paused watch
qcc github unwatch --thread <id>    # stop
```

While it is on, the panel shows `watching #42` and how many times it woke the agent, with
**Stop watching**. The watch follows the pull request that was open when it began, and the agent is told
when, since the last time it was told (or since the watch began):

- **Checks fail** on a head commit they had not failed on: the check runs and commit statuses that
  failed, with their links, and the link to the pull request's checks;
- **A review or comment comes**: a review that requests changes or has text of its own (approvals
  and empty reviews are left out; the comments of a review come on their own), a comment on the
  pull request, or a review comment, with its author, its file and line and its text;
- **A conflict appears** with the base branch (`mergeable` turns `CONFLICTING`).

What was already there when the watch began is not news. All the news of one look goes in one
message, which quotes the remarks (cut at about 1,200 characters each, ten at most) and says it
comes from the watch and not from you. It asks the agent to push only if pushing is part of its task
in that thread: qcc never pushes itself, so a watch is useful in a thread whose agent may push, or
when you push yourself.

Remarks by the token's own user are never news: those are yours, or the agent's own replies when it
comments with your token, and answering them would go round in circles.

**When it looks.** Every two minutes, whether or not the panel is open, and some fifteen seconds
after each of the agent's turns. For a watched thread the query also asks for the token's user, the head commit's check runs and
commit statuses (fifty), the latest twenty reviews and twenty comments, and the latest five
comments of each of the fifty review threads; it then costs a few points more. Every two minutes
that is a small part of the 5,000 points an hour. When the network or GitHub is down, or GitHub asks to slow
down, the look fails quietly and the news waits for the next one.

**When it wakes the agent.** Not while the agent works or waits for your answer: the news waits for
the turn to end (and news that is no longer true by then, like checks that passed meanwhile, is
dropped). Not within five minutes of the last wake: the news waits, gathering. After five wakes in a
row the watch pauses, and the last message says so; **Resume** (or `qcc github watch`) starts it
again, taking what happened meanwhile as seen. The count starts over when the checks passes after
failing.

**When it stops.** By itself when the pull request is merged or closed (the panel says why), when the
branch no longer has it, and when the thread is archived or deleted. Watches are kept in the
plugin's storage and outlive a restart of the daemon.

## Permissions

`github` is an ordinary plugin with no privileges; its manifest asks for:

| permission | why |
| --- | --- |
| `threads` | `threads.get`: the folder a thread works in and whether it is busy or archived; `threads.send`: the watch's message to a watched thread. It never starts a thread. |
| `kv` | the watches, kept across restarts |
| `process = ["git"]` | the branch and the remote of that folder |
| `secrets = ["GITHUB_*"]` | the tokens: `GITHUB_TOKEN` and the other names starting with `GITHUB_` |
| `http = ["https://*", "http://*"]` | the API of github.com and of whatever GitHub Enterprise server the user names; plain http only for one named with `http://` |
| `timers`, `turn-events` | looking again while the panel is open or the thread is watched, and after a turn |

A token never leaves the plugin but in the `Authorization` header of a request to the instance it
belongs to; the plugin does not log or show it, and the daemon logs only which secret a plugin read.
How plugins get secrets and send requests is in [Writing a plugin](plugins.md#secrets-and-http).

## Limits

- Only `origin` is looked at. A fork whose pull requests live in the upstream repository shows
  none: the pull requests are looked for in the repository `origin` points to.
- Remotes are matched by host alone. `ssh.github.com` (SSH over port 443) and a GitHub Enterprise
  whose SSH host differs from its web host need an `origin` with the web host, or are not found.
- The query asks for the latest ten pull requests of the branch, fifty review threads and ten
  reviewers of each; past those the panel says `+` or leaves them out.
- GitHub Enterprise Server must be recent enough for `mergeStateStatus` and `statusCheckRollup` in
  its GraphQL API; an older one answers the query with an error the panel shows.
- The panel shows what GitHub said at the last look, up to a minute old, and nothing while no panel
  of the thread is open; the thread's row in the sidebar has no pull request mark.
- The watch is per thread and looks at one pull request; the thread's row in the sidebar does not show it,
  only the panel does. It does not tell of checks that recover, approvals, new commits or edited
  remarks.
- Past the latest twenty reviews and comments and five comments of each of fifty review threads,
  the watch does not see a remark.

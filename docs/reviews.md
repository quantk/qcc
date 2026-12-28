# Reviews

The **Reviews** screen lists the changes of others that wait for your review, and opens one to read
in full, in a working copy of its own. The list comes from plugins that serve a code host; the
bundled one is [`gitlab`](gitlab.md#the-list-of-reviews). The icon is above the threads, and its
number counts the reviews where the next move is yours.

Reading costs nothing: no agent runs until you write to one.

## The list

| Tab | What is in it |
| --- | --- |
| **For me** | what you are asked to review: **waiting for your review**, **changed since you reviewed**, and, dimmed, **you reviewed, waiting for the author** |
| **Mine** | what you opened yourself |
| **All open** | everything open in the repositories of your [projects](projects-and-worktrees.md#projects), by repository |

A row shows the title, the repository, the author, what happened last (when you were asked, how many
of your threads are answered, how many commits came since), the lines added and removed and the state
of the checks. The field above filters by all of these words. It also takes a **link**: paste the
address of a merge request, and it opens in the preview even if it is in none of the tabs.

The preview has the branches, checks, conflicts, approvals, open discussions, the description and the
changed files.

The list is read when the app starts, every five minutes while the window is in sight, and when you
come back to it; the button in the corner looks again at once. A server that fails, or has no token,
says so above the list and does not hide the others; what it said last stays.

## Starting a review

**Start review** finds the repository among the folders of your projects by their git remotes,
fetches the commits and makes a thread with a [worktree](projects-and-worktrees.md#worktree) that
holds the change. It works for changes from forks too.

- Your checkout stays as it is: its files, branch, uncommitted work, local and remote-tracking
  branches. The commits are kept under `refs/qcc/reviews/` until the thread is archived.
- The code is someone else's, so nothing in it is run: no `.qcc-env-setup.sh`, no
  `.qcc-env-teardown.sh`, no git hooks, and `.worktreeinclude` is not followed.
- The repository has to be in a project. If it is not, the preview says so; clone it and
  [add the folder](projects-and-worktrees.md#projects).
- Starting the same review again opens the thread there already is (**Open review**). If the commits
  could not be fetched, the thread says why and offers **Try again**.
- A merged or closed change is not opened.

The thread is a usual one: it has the mark `review` in the sidebar, belongs to the project, and is
archived from its [menu](desktop.md#thread-menu), which deletes the worktree.

## Reading the change

The review fills the window. On the left is the tree of changed files: folders fold, the field
filters, a click goes to the file. In the middle is the diff, from the commit where the branch parted
from its target, so what the target got since is not in it. It is the diff of the
[Changes tab](side-panel.md#reading-a-diff), with the same highlighting, hidden lines to unfold,
[search](side-panel.md#search-in-changes) and
[definitions](side-panel.md#words-and-definitions-in-a-diff); a file you open comes up beside it.

**Viewed** in a file's header folds the file and ticks it in the tree; the bar under the tree counts
them. The marks are kept with the thread and outlive a restart.

A review stays at the commit it was started at. When the author pushes more, a line under the header
says so; to read the new commits, archive the review and start it again. In a narrow window the
preview and the tree take turns with what they stand beside.

## Limits

- Comments are not written from this screen. The review in the
  [GitLab panel](gitlab.md#reviewing-a-merge-request) of a thread can.
- A renamed file shows as one deleted and one added.
- Repositories are not cloned for you.

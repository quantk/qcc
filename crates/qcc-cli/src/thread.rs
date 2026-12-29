use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context as _, bail};
use clap::Subcommand;
use qcc_client::protocol::jsonrpc::codes;
use qcc_client::protocol::methods::{
    Delivery, Empty, FileContent, MessageContext, NewAttachment, RewindPreview, SendMode,
    SkillList, StopMode, ThreadArchiveParams, ThreadCancelResume, ThreadCancelResumeParams,
    ThreadChanges, ThreadChangesParams, ThreadCompact, ThreadCompactParams, ThreadDeliver,
    ThreadDeliverParams, ThreadDiff, ThreadDiffParams, ThreadFork, ThreadForkParams, ThreadGet,
    ThreadGetParams, ThreadIsolate, ThreadIsolateParams, ThreadList, ThreadListDir,
    ThreadListDirParams, ThreadListParams, ThreadPaths, ThreadPathsParams, ThreadReadFile,
    ThreadReadFileParams, ThreadRename, ThreadRenameParams, ThreadReportStopped,
    ThreadReportStoppedParams, ThreadReset, ThreadResetParams, ThreadRewind, ThreadRewindParams,
    ThreadRewindPreview, ThreadSearch, ThreadSearchParams, ThreadSend, ThreadSendParams,
    ThreadSetAgent, ThreadSetAgentParams, ThreadSetAutoResume, ThreadSetAutoResumeParams,
    ThreadSetMcp, ThreadSetMcpParams, ThreadSetMode, ThreadSetModeParams, ThreadSetParent,
    ThreadSetParentParams, ThreadSetProject, ThreadSetProjectParams, ThreadSetSkill,
    ThreadSetSkillParams, ThreadSpawn, ThreadSpawnParams, ThreadStop, ThreadStopParams,
    ThreadStopTask, ThreadStopTaskParams, ThreadTurns, ThreadTurnsParams, ThreadUnqueue,
    ThreadUnqueueParams, ThreadWait, ThreadWaitParams, TurnFiles,
};
use qcc_client::protocol::paths;
use qcc_client::{Client, EventStream};
use qcc_domain::{
    ChangeKind, ChangeScope, ChangedFile, CommentId, DeliverMode, EventPayload, Item, ItemShape,
    PermissionMode, ProviderId, Thread, ThreadEvent, ThreadId, ThreadState, ThreadStatus, TurnId,
    TurnStatus, WaitKind,
};
use serde::Serialize;

use crate::project::find_project;
use crate::{out, print_json, progress, render};

/// Which part of a thread's work `changes` and `diff` show; all of it by default.
#[derive(clap::Args)]
pub(crate) struct Scope {
    /// Only what is not committed yet.
    #[arg(long, conflicts_with_all = ["from", "to", "since"])]
    uncommitted: bool,
    /// Only the changes after this commit, as `qcc thread changes` lists them;
    /// after the base when only `--to` is given.
    #[arg(long, value_name = "COMMIT")]
    from: Option<String>,
    /// Only the changes up to this commit, included; up to the directory as it is
    /// now, uncommitted work too, when only `--from` is given.
    #[arg(long, value_name = "COMMIT")]
    to: Option<String>,
    /// Only what is new since the directory was at this commit, without what came from the
    /// target branch meanwhile: for the thread of a review, whose commits may have been
    /// rebased since.
    #[arg(long, value_name = "COMMIT", conflicts_with_all = ["from", "to"])]
    since: Option<String>,
}

impl Scope {
    fn scope(self) -> ChangeScope {
        match self {
            Self { uncommitted: true, .. } => ChangeScope::Unsaved,
            Self { since: Some(revision), .. } => ChangeScope::Since { revision },
            Self { from: None, to: None, .. } => ChangeScope::All,
            Self { from, to, .. } => ChangeScope::Revisions { from, to },
        }
    }
}

/// Where an environment works and what it calls its branch, when the user says.
#[derive(clap::Args)]
pub(crate) struct Placement {
    /// Where the environment makes the thread's directory, instead of qcc's data
    /// directory: for git-worktree the worktree itself, e.g.
    /// `tasks/BGT-123/bgt-auth`. Relative to the current directory. It must not
    /// exist yet or be empty, and inside another git checkout it must be ignored
    /// there. Archiving the thread removes it.
    #[arg(long, value_name = "DIR")]
    env_dir: Option<PathBuf>,
    /// What the environment calls the thread's branch, e.g. `feature/BGT-123`
    /// [default: qcc/<thread id>]. A branch that exists already, locally or on a
    /// remote, is refused without --reuse-branch. Archiving the thread keeps a
    /// branch named here unless nothing was committed on it.
    #[arg(long, value_name = "NAME")]
    branch: Option<String>,
    /// Continue on --branch if it exists already: the local branch, or else the
    /// one fetched from a remote. Changes are then counted from where the branch
    /// stood.
    #[arg(long, requires = "branch")]
    reuse_branch: bool,
}

impl Placement {
    fn into_params(self) -> anyhow::Result<(Option<String>, Option<String>, bool)> {
        Ok((self.env_dir.map(plain_path).transpose()?, self.branch, self.reuse_branch))
    }
}

#[derive(Subcommand)]
pub(crate) enum ThreadCommand {
    /// Start a new thread with a provider.
    Spawn {
        /// Provider id, as listed by `qcc plugin list` [default: the parent's].
        #[arg(long)]
        provider: Option<String>,
        /// The first message to the agent.
        #[arg(long)]
        prompt: Option<String>,
        /// Attach a file to the first message: qcc keeps a copy, and the agent looks at an
        /// image or reads the file. Repeatable.
        #[arg(long = "attach", value_name = "FILE")]
        attach: Vec<PathBuf>,
        /// Working directory of the thread [default: the current directory].
        #[arg(long)]
        cwd: Option<PathBuf>,
        /// Give the thread a working directory of its own, made from --cwd by this
        /// environment (`git-worktree`: a worktree on a new branch).
        #[arg(long, value_name = "ENVIRONMENT")]
        env: Option<String>,
        /// What the environment starts from: for git-worktree a branch, tag or
        /// commit [default: the current HEAD].
        #[arg(long, value_name = "REF", requires = "env")]
        base: Option<String>,
        #[command(flatten)]
        placement: Box<Placement>,
        #[arg(long)]
        model: Option<String>,
        /// How hard the model thinks: a level `qcc provider models` lists for it
        /// [default: the parent's, the one set for the agent, or the agent's own].
        #[arg(long, value_name = "LEVEL")]
        effort: Option<String>,
        /// Parent thread [default: $QCC_THREAD_ID, set inside agent sessions].
        #[arg(long, env = paths::THREAD_ID_ENV)]
        parent: Option<String>,
        /// Start a thread of the user's own, under no other, even from inside an agent
        /// session: the session's thread is recorded as the one that started it.
        #[arg(long)]
        root: bool,
        /// Keep the thread out of lists and overviews; it is reached by its id.
        #[arg(long)]
        hidden: bool,
        /// Tell the parent's agent when the thread finishes, with a message qcc sends
        /// it [default: `qcc settings report-children`, on unless set off].
        #[arg(long, conflicts_with = "no_notify")]
        notify: bool,
        /// Do not tell the parent's agent when the thread finishes.
        #[arg(long)]
        no_notify: bool,
        /// Project id or name [default: the parent's, or the project whose folder
        /// holds --cwd].
        #[arg(long)]
        project: Option<String>,
        /// How much the agent may do unasked: read-only, ask, accept-edits, auto or
        /// full [default: the agent's own configuration].
        #[arg(long, value_name = "MODE")]
        permission_mode: Option<PermissionMode>,
        /// Give the thread a skill offered on request (`qcc skill list`). Repeatable.
        #[arg(long = "skill", value_name = "NAME")]
        skills: Vec<String>,
        /// Leave out a skill every session gets. Repeatable.
        #[arg(long = "without-skill", value_name = "NAME")]
        without_skills: Vec<String>,
        /// Stream the thread's events until the first turn settles.
        #[arg(long)]
        follow: bool,
    },
    /// Send a message to a thread. While a turn is running the message is queued
    /// behind it, or fed into it with --steer.
    Send {
        thread: String,
        text: String,
        /// Feed the message into the running turn instead of queueing it. Queued
        /// anyway if the provider cannot steer.
        #[arg(long)]
        steer: bool,
        /// Tell the agent the message is about this thread. Repeatable.
        #[arg(long = "about", value_name = "THREAD")]
        about: Vec<String>,
        /// Hand the agent this comment on its changes in full (`qcc comment list`).
        /// Repeatable.
        #[arg(long = "comment", value_name = "ID")]
        comments: Vec<String>,
        /// Attach a file to the message: qcc keeps a copy, and the agent looks at an
        /// image or reads the file. Repeatable.
        #[arg(long = "attach", value_name = "FILE")]
        attach: Vec<PathBuf>,
        /// Stream the thread's events until the turn that takes this message settles.
        #[arg(long)]
        follow: bool,
    },
    /// Change a thread's permission mode: read-only, ask, accept-edits, auto, full,
    /// or `default` for the agent's own configuration.
    Mode { thread: String, mode: String },
    /// Whether the thread goes on by itself once a usage limit that cut its turn off
    /// starts over: `on`, `off`, or `default` for what `qcc settings
    /// resume-after-limit` says. The thread then waits, and the wait shows in
    /// `thread show`.
    AutoResume { thread: String, state: String },
    /// Call off a thread's wait for a usage limit to start over. The thread stays as
    /// the limit left it until someone writes to it.
    CancelResume { thread: String },
    /// The skills a thread's sessions get; with --on and --off, turn skills on or
    /// off for this thread alone. Off takes effect with its next session; on is told
    /// to a running session with the next message.
    Skills {
        thread: String,
        /// Turn this skill on in the thread. Repeatable.
        #[arg(long = "on", value_name = "NAME")]
        on: Vec<String>,
        /// Turn this skill off in the thread. Repeatable.
        #[arg(long = "off", value_name = "NAME")]
        off: Vec<String>,
    },
    /// The MCP servers of a thread's session and the ones it keeps off; with --off
    /// and --on, turn servers set up in qcc (`qcc mcp list`) off or on for this
    /// thread alone, not the threads it starts. The agent's own servers are shown,
    /// not switched.
    Mcp {
        thread: String,
        /// Keep this server off in the thread. Repeatable.
        #[arg(long = "off", value_name = "NAME")]
        off: Vec<String>,
        /// Turn this server on again. Repeatable.
        #[arg(long = "on", value_name = "NAME")]
        on: Vec<String>,
    },
    /// Name a thread.
    Rename { thread: String, title: String },
    /// Start the conversation afresh in the same thread: the next message starts a
    /// new session. What came before stays in the timeline as an earlier conversation.
    Reset { thread: String },
    /// List the turns of a thread that ended, numbered, and whether the thread can be
    /// forked from each one.
    Turns { thread: String },
    /// Fork a thread from the end of one of its turns: a new thread whose agent goes on
    /// from there with the conversation up to it. The thread itself is left as it is.
    /// Only the conversation is forked unless `--files` is given; then the fork gets a
    /// new directory whose files are as they stood after the turn.
    Fork {
        thread: String,
        /// The turn to fork from: its number in `qcc thread turns`, or its id
        /// [default: the latest one it can be forked from].
        turn: Option<String>,
        /// Make the fork a working directory of its own from the thread's
        /// [default: the thread's own environment, if it has one].
        #[arg(long, value_name = "ENVIRONMENT", conflicts_with = "same_dir")]
        env: Option<String>,
        /// Work in the thread's own directory, even if it has an environment.
        #[arg(long)]
        same_dir: bool,
        /// Start the fork's files as they stood after the turn, from the checkpoint
        /// `qcc thread turns` shows, in a new directory of the environment that
        /// saved it. The thread's own directory is left as it is.
        #[arg(long, conflicts_with = "same_dir")]
        files: bool,
        /// The fork's first message.
        #[arg(long)]
        prompt: Option<String>,
        /// Stream the fork's events until its first turn settles.
        #[arg(long, requires = "prompt")]
        follow: bool,
    },
    /// Take a thread back to the end of one of its turns, in place: its agent goes on
    /// from there and forgets the turns after it, which stay in the timeline marked
    /// as rewound. With `--files`, the files of its directory are put back as they
    /// stood after the turn, from the checkpoint `qcc thread turns` shows; the files
    /// as they are are saved as a checkpoint first, so `--undo` can put them back.
    /// Files git ignores are left alone. Refused while a turn runs.
    Rewind {
        thread: String,
        /// The turn to go back to: its number in `qcc thread turns`, or its id.
        #[arg(required_unless_present = "undo", conflicts_with = "undo")]
        turn: Option<String>,
        /// Put the files back too.
        #[arg(long, conflicts_with = "undo")]
        files: bool,
        /// Undo the latest rewind, files included if it put them back; possible until
        /// the next turn starts.
        #[arg(long)]
        undo: bool,
        /// Only show what would happen: the turns the agent would forget and the
        /// files that would change.
        #[arg(long)]
        dry_run: bool,
    },
    /// Show what the agent's context window holds, part by part, as it last said;
    /// for agents that do not break it down, only how full it is.
    Context { thread: String },
    /// Ask the agent to compact its context: to sum up the conversation so far and
    /// go on from the summary. Only for agents that can (`qcc plugin list`).
    Compact {
        thread: String,
        /// Stream the thread's events until the compaction settles.
        #[arg(long)]
        follow: bool,
    },
    /// Bring what a thread did in its worktree back to the directory it was made
    /// from: as uncommitted changes, or with --merge as a merge of its branch.
    Deliver {
        thread: String,
        #[arg(long)]
        merge: bool,
    },
    /// Move a thread that works in its directory into a worktree of its own, between
    /// turns. With --carry its uncommitted changes go along and leave the directory.
    Isolate {
        thread: String,
        #[arg(long, value_name = "ENVIRONMENT", default_value = "git-worktree")]
        env: String,
        #[arg(long)]
        carry: bool,
        #[command(flatten)]
        placement: Box<Placement>,
    },
    /// Put a thread into a project (id or name), or take it out with `none`.
    Project { thread: String, project: String },
    /// Place a thread under another thread, or let it stand on its own with `none`.
    Parent { thread: String, parent: String },
    /// Take a queued message back before it is delivered and print it. The id is the
    /// `queue_id` that `thread send --json` printed.
    Unqueue { thread: String, queue_id: String },
    /// Go on with another agent, model or effort. Another agent starts a new session
    /// and is told the conversation so far; `qcc provider models` lists the models
    /// and their effort levels.
    Agent {
        thread: String,
        provider: String,
        /// Absent: the agent's default model.
        #[arg(long)]
        model: Option<String>,
        /// Absent: the agent's default effort.
        #[arg(long, value_name = "LEVEL")]
        effort: Option<String>,
    },
    /// Interrupt the running turn of a thread.
    Stop {
        thread: String,
        /// Also release the provider session.
        #[arg(long)]
        release: bool,
    },
    /// Stop single tasks the agent of a thread runs: a command, a monitor, a sub-agent.
    /// A running turn goes on, and an idle agent is not woken: it is told that the
    /// user stopped them with the next message, or at once with `--tell`. Without
    /// tasks, lists what runs.
    StopTask {
        thread: String,
        /// Task ids, from the list or from `qcc thread show`.
        #[arg(value_name = "TASK")]
        tasks: Vec<String>,
        /// Every task in the background that can be stopped.
        #[arg(long, conflicts_with = "tasks")]
        all: bool,
        /// Tell the agent now, which starts a turn.
        #[arg(long)]
        tell: bool,
    },
    /// Wait until threads finish and print each one's state and last message. A
    /// thread has finished when it is idle, failed or archived and its agent waits on
    /// nothing in the background, or when it waits for the user to answer. Exit code
    /// 0: every last turn completed (or the thread waits for the user); 1: one failed
    /// or was interrupted; 124: the timeout ran out first.
    ///
    /// Not needed just to hear back: a thread started with `qcc thread spawn` tells
    /// its parent's agent when it finishes (see `--no-notify`).
    Wait {
        #[arg(required = true)]
        threads: Vec<String>,
        /// Return when any of them finishes.
        #[arg(long)]
        any: bool,
        /// Return once no turn runs, even while an agent still waits on work in the
        /// background and will come back on its own.
        #[arg(long)]
        turn: bool,
        /// Give up after this many seconds.
        #[arg(long, value_name = "SECONDS")]
        timeout: Option<u64>,
    },
    /// List threads, oldest first, children under their parents.
    List {
        /// Include archived threads.
        #[arg(long)]
        archived: bool,
        /// Only the children of this thread.
        #[arg(long, value_name = "THREAD")]
        parent: Option<String>,
        /// Only threads in this state: working, waiting (for the user), idle, failed
        /// or archived.
        #[arg(long, value_name = "STATE")]
        state: Option<String>,
        /// Include hidden threads, which plugins keep for their own use.
        #[arg(long)]
        hidden: bool,
    },
    /// List the files a thread changed in its environment, and the commits it made
    /// there.
    Changes {
        thread: String,
        #[command(flatten)]
        scope: Scope,
    },
    /// Find files and folders in a thread's working directory by a fuzzy query, as
    /// the app's composer does after `@`: best first, one path a line, a folder
    /// with `/` at its end.
    Paths {
        thread: String,
        /// Characters of the path, in order; every path, shortest first, without it.
        #[arg(default_value = "")]
        query: String,
        /// At most this many paths.
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Print a text file of a thread's working directory, as the app's viewer reads
    /// it. A relative path is under that directory and may not lead out of it; an
    /// absolute one is read wherever it is.
    Cat {
        thread: String,
        path: String,
        /// Refuse text longer than this many bytes (2 MiB by default).
        #[arg(long)]
        max_bytes: Option<u64>,
    },
    /// List a folder of a thread's working directory as the app's file tree does:
    /// what git ignores is left out, folders first with `/` at their end.
    Ls {
        thread: String,
        /// Relative to the working directory; the directory itself without it.
        #[arg(default_value = "")]
        path: String,
        /// List what git ignores too (all but `.git`), marked `(ignored)`.
        #[arg(long)]
        ignored: bool,
    },
    /// Find a word in the files of a thread's working directory, as the app's
    /// viewer looks up where a name is used: one match a line, as
    /// `path:line:column: text`. The query is literal text, not a pattern; what git
    /// ignores, binary files and files over 2 MiB are left out.
    Search {
        thread: String,
        query: String,
        /// Match inside longer identifiers too, not only the whole word.
        #[arg(long)]
        partial: bool,
        /// Let letters match in either case.
        #[arg(short, long)]
        ignore_case: bool,
        /// At most this many matches (500 by default, up to 5000).
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Print everything a thread changed in its environment as a unified diff.
    Diff {
        thread: String,
        /// Only these files, by their paths in `qcc thread changes`.
        paths: Vec<String>,
        #[command(flatten)]
        scope: Scope,
        /// Show each changed file whole, its unchanged lines as context, not just a
        /// few lines around each change.
        #[arg(long)]
        full: bool,
    },
    /// Put a thread away: release its session and remove its environment. The
    /// timeline stays readable.
    ///
    /// The threads started under it go too, at any depth, deepest first; those
    /// still working are stopped. One that refuses (uncommitted work without
    /// --force) stays, and so do the threads above it; the rest go.
    Archive {
        thread: String,
        /// Remove the environments even if uncommitted work is lost.
        #[arg(long)]
        force: bool,
        /// End what still runs in the terminals of the threads.
        #[arg(long)]
        stop_terminals: bool,
        /// Archive only this thread and leave the threads under it as they are.
        #[arg(long)]
        no_descendants: bool,
    },
    /// Show a thread and its timeline.
    Show {
        thread: String,
        /// Only the last N lines of the timeline (with --json, its last N events).
        #[arg(long, value_name = "N")]
        last: Option<usize>,
    },
    /// Print a thread's events.
    Events {
        thread: String,
        /// Only events after this sequence number.
        #[arg(long, default_value_t = 0)]
        after: u64,
        /// Keep printing events as they are appended.
        #[arg(long)]
        follow: bool,
    },
}

/// One task the agent runs now, as `thread stop-task` lists it.
#[derive(Debug, Serialize)]
pub struct RunningTask {
    pub id: String,
    pub kind: WaitKind,
    pub label: String,
    pub can_stop: bool,
}

/// What runs in the background, and the commands the running turn waits for.
fn running_tasks(thread: &Thread, events: &[ThreadEvent]) -> Vec<RunningTask> {
    let mut open: Vec<Item> = Vec::new();
    for event in events {
        match &event.payload {
            EventPayload::ItemStarted { item, .. } => open.push(item.clone()),
            EventPayload::ItemTaskChanged { item_id, task } => {
                if let Some(item) = open.iter_mut().find(|item| &item.id == item_id) {
                    item.task = Some(task.clone());
                }
            }
            EventPayload::ItemCompleted { item, .. } => open.retain(|known| known.id != item.id),
            _ => {}
        }
    }
    let mut tasks: Vec<RunningTask> = thread
        .waits
        .iter()
        .map(|wait| RunningTask {
            id: wait.id.clone(),
            kind: wait.kind,
            label: wait.label.clone(),
            can_stop: wait.can_stop,
        })
        .collect();
    for item in open {
        let Some(task) = item.task else { continue };
        if tasks.iter().any(|known| known.id == task.id) {
            continue;
        }
        let (kind, label) = match item.shape {
            ItemShape::Command { command, .. } => (WaitKind::Command, command),
            ItemShape::Tool { subagent: Some(agent), .. } => (WaitKind::Agent, agent.description),
            ItemShape::Tool { name, .. } => (WaitKind::Other, name),
            _ => continue,
        };
        tasks.push(RunningTask { id: task.id, kind, label, can_stop: task.can_stop });
    }
    tasks
}

/// Files to attach, by absolute path: the daemon reads them, from wherever it runs.
fn attachments(files: Vec<PathBuf>) -> anyhow::Result<Vec<NewAttachment>> {
    files
        .into_iter()
        .map(|file| {
            let path = std::path::absolute(&file)
                .with_context(|| format!("cannot attach {}", file.display()))?;
            Ok(NewAttachment { path: Some(path.display().to_string()), ..NewAttachment::default() })
        })
        .collect()
}

/// An absolute path without `.` and `..`, counted from the current directory. The
/// `..` are taken out by name, as a shell's `cd ..` does: the path may not exist yet.
fn plain_path(path: PathBuf) -> anyhow::Result<String> {
    use std::path::Component;
    let mut plain = PathBuf::new();
    for part in std::path::absolute(&path)?.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                plain.pop();
            }
            part => plain.push(part),
        }
    }
    Ok(plain.display().to_string())
}

/// Exit code of a wait that ran out of time, as `timeout(1)` has it.
const TIMED_OUT: u8 = 124;

pub(crate) async fn run(
    client: &Arc<Client>,
    command: ThreadCommand,
    json: bool,
) -> anyhow::Result<ExitCode> {
    match command {
        ThreadCommand::Spawn {
            provider,
            prompt,
            attach,
            cwd,
            env,
            base,
            placement,
            model,
            effort,
            parent,
            root,
            hidden,
            project,
            permission_mode,
            skills,
            without_skills,
            notify,
            no_notify,
            follow,
        } => {
            let project = match project {
                Some(project) => Some(find_project(client, &project).await?.id),
                None => None,
            };
            let cwd = match cwd {
                Some(cwd) => std::path::absolute(cwd)?,
                None => std::env::current_dir()?,
            };
            let (environment_dir, branch, reuse_branch) = placement.into_params()?;
            if env.is_none() && (environment_dir.is_some() || branch.is_some()) {
                bail!(
                    "--env-dir and --branch mean something only to an environment; \
                     add --env git-worktree"
                );
            }
            // Without a prompt no turn starts, so there is nothing to follow.
            let follow = follow && prompt.is_some();
            let parent = parent.filter(|parent| !parent.is_empty()).map(ThreadId::new);
            // On its own, a thread started from inside a session is that session's
            // doing on the user's behalf, not its child.
            let (parent, started_by) = if root { (None, parent) } else { (parent, None) };
            let provider = match (provider, &parent) {
                (Some(provider), _) => ProviderId::new(provider),
                // A child takes after its parent.
                (None, Some(parent)) => {
                    client
                        .call::<ThreadGet>(ThreadGetParams { thread_id: parent.clone() })
                        .await?
                        .thread
                        .provider
                }
                (None, None) => crate::provider::default_provider(client).await?,
            };
            let result = client
                .call::<ThreadSpawn>(ThreadSpawnParams {
                    provider,
                    cwd: cwd.display().to_string(),
                    environment: env,
                    base,
                    environment_dir,
                    branch,
                    reuse_branch,
                    prompt,
                    attachments: attachments(attach)?,
                    model,
                    effort,
                    parent,
                    project,
                    permission_mode,
                    skills_enabled: skills,
                    skills_disabled: without_skills,
                    started_by,
                    hidden,
                    report_to_parent: if no_notify { Some(false) } else { notify.then_some(true) },
                })
                .await?;
            if follow {
                if !json {
                    eprintln!("thread {}", result.thread.id);
                }
                let stream = client.events(result.thread.id, 0, true).await?;
                return follow_turn(stream, json, None).await;
            }
            if json {
                print_json(&result)?;
            } else {
                out(result.thread.id.as_str());
            }
        }

        ThreadCommand::Send { thread, text, steer, about, comments, attach, follow } => {
            let thread_id = ThreadId::new(thread);
            // Read the cursor first so the stream starts at this message.
            let cursor = client
                .call::<ThreadGet>(ThreadGetParams { thread_id: thread_id.clone() })
                .await?
                .thread
                .last_seq;
            let delivery = if steer { SendMode::Steer } else { SendMode::Queue };
            let sent = client
                .call::<ThreadSend>(ThreadSendParams {
                    thread_id: thread_id.clone(),
                    text,
                    delivery,
                    context: about
                        .into_iter()
                        .map(|thread| MessageContext::Thread { thread_id: ThreadId::new(thread) })
                        .chain((!comments.is_empty()).then(|| MessageContext::Comments {
                            comment_ids: comments.into_iter().map(CommentId::new).collect(),
                        }))
                        .collect(),
                    attachments: attachments(attach)?,
                    from: crate::secret::current_thread(),
                })
                .await?;
            if !json {
                match sent.delivery {
                    Delivery::Started => {}
                    Delivery::Steered => eprintln!("steered into the running turn"),
                    Delivery::Queued => eprintln!("queued behind the running turn"),
                }
            }
            if follow {
                let stream = client.events(thread_id, cursor, true).await?;
                // A queued message's turn is not the one running now.
                return follow_turn(stream, json, sent.queue_id).await;
            }
            if json {
                print_json(&sent)?;
            }
        }

        ThreadCommand::Mode { thread, mode } => {
            let permission_mode = match mode.as_str() {
                "default" => None,
                mode => Some(mode.parse::<PermissionMode>().map_err(anyhow::Error::msg)?),
            };
            let result = client
                .call::<ThreadSetMode>(ThreadSetModeParams {
                    thread_id: ThreadId::new(thread),
                    permission_mode,
                })
                .await?;
            if json {
                print_json(&result)?;
            }
        }

        ThreadCommand::AutoResume { thread, state } => {
            let enabled = match state.as_str() {
                "default" => None,
                "on" => Some(true),
                "off" => Some(false),
                other => anyhow::bail!("{other:?} is not `on`, `off` or `default`"),
            };
            let result = client
                .call::<ThreadSetAutoResume>(ThreadSetAutoResumeParams {
                    thread_id: ThreadId::new(thread),
                    enabled,
                })
                .await?;
            if json {
                print_json(&result)?;
            }
        }

        ThreadCommand::CancelResume { thread } => {
            let result = client
                .call::<ThreadCancelResume>(ThreadCancelResumeParams {
                    thread_id: ThreadId::new(thread),
                })
                .await?;
            if json {
                print_json(&result)?;
            }
        }

        ThreadCommand::Context { thread } => {
            let thread = client
                .call::<ThreadGet>(ThreadGetParams { thread_id: ThreadId::new(thread) })
                .await?
                .thread;
            if json {
                print_json(&serde_json::json!({
                    "context": thread.context,
                    "context_used": thread.usage.context_used,
                    "context_window": thread.usage.context_window,
                }))?;
            } else {
                out(render::context(&thread));
            }
        }

        ThreadCommand::Mcp { thread, off, on } => {
            let thread_id = ThreadId::new(thread);
            let mut thread = client
                .call::<ThreadGet>(ThreadGetParams { thread_id: thread_id.clone() })
                .await?
                .thread;
            let switches = off.into_iter().map(|name| (name, false));
            for (server, enabled) in switches.chain(on.into_iter().map(|name| (name, true))) {
                let params = ThreadSetMcpParams { thread_id: thread_id.clone(), server, enabled };
                thread = client.call::<ThreadSetMcp>(params).await?.thread;
            }
            if json {
                print_json(&serde_json::json!({
                    "mcp_servers": thread.mcp_servers,
                    "mcp_disabled": thread.mcp_disabled,
                }))?;
            } else if thread.mcp_servers.is_empty() && thread.mcp_disabled.is_empty() {
                out("no MCP servers reported, none kept off");
            } else {
                out(render::mcp_servers(&thread));
            }
        }

        ThreadCommand::Skills { thread, on, off } => {
            let thread_id = ThreadId::new(thread);
            let mut thread = client
                .call::<ThreadGet>(ThreadGetParams { thread_id: thread_id.clone() })
                .await?
                .thread;
            let switches = off.into_iter().map(|name| (name, false));
            for (skill, enabled) in switches.chain(on.into_iter().map(|name| (name, true))) {
                let params = ThreadSetSkillParams { thread_id: thread_id.clone(), skill, enabled };
                thread = client.call::<ThreadSetSkill>(params).await?.thread;
            }
            let listed = client.call::<SkillList>(Empty {}).await?;
            let rows: Vec<(String, bool, bool)> = listed
                .skills
                .iter()
                .map(|skill| {
                    let on = !skill.disabled
                        && if skill.on_request {
                            thread.skills_enabled.contains(&skill.name)
                        } else {
                            !thread.skills_disabled.contains(&skill.name)
                        };
                    (skill.name.clone(), on, skill.on_request)
                })
                .collect();
            if json {
                let skills: Vec<_> = rows
                    .iter()
                    .map(|(name, on, on_request)| {
                        serde_json::json!({"name": name, "on": on, "on_request": on_request})
                    })
                    .collect();
                print_json(&serde_json::json!({
                    "skills": skills,
                    "skills_enabled": thread.skills_enabled,
                    "skills_disabled": thread.skills_disabled,
                }))?;
            } else if rows.is_empty() {
                out("no plugin offers skills");
            } else {
                for (name, on, on_request) in rows {
                    let state = if on { "on" } else { "off" };
                    let request = if on_request { "  (on request)" } else { "" };
                    out(format!("{name:<24} {state}{request}"));
                }
            }
        }

        ThreadCommand::Deliver { thread, merge } => {
            let mode = if merge { DeliverMode::Merge } else { DeliverMode::Apply };
            let params = ThreadDeliverParams { thread_id: ThreadId::new(thread), mode };
            let result = client.call::<ThreadDeliver>(params).await?;
            if json {
                print_json(&result)?;
            } else {
                out(result.message);
            }
        }

        ThreadCommand::Isolate { thread, env, carry, placement } => {
            let (environment_dir, branch, reuse_branch) = placement.into_params()?;
            let params = ThreadIsolateParams {
                thread_id: ThreadId::new(thread),
                environment: env,
                carry_changes: carry,
                environment_dir,
                branch,
                reuse_branch,
            };
            let result = client.call::<ThreadIsolate>(params).await?;
            if json {
                print_json(&result)?;
            }
        }

        ThreadCommand::Turns { thread } => {
            let params = ThreadTurnsParams { thread_id: ThreadId::new(thread) };
            let result = client.call::<ThreadTurns>(params).await?;
            if json {
                print_json(&result)?;
            } else {
                for turn in &result.turns {
                    out(render_turn(turn));
                }
            }
        }

        ThreadCommand::Fork { thread, turn, env, same_dir, files, prompt, follow } => {
            let thread_id = ThreadId::new(thread);
            let turn_id = match turn {
                None => None,
                Some(turn) => Some(turn_id(client, &thread_id, turn).await?),
            };
            let environment = match (env, same_dir) {
                (Some(env), _) => Some(env),
                (None, true) => None,
                // The environment that saved the checkpoint makes the directory.
                (None, false) if files => None,
                // Two agents in one directory step on each other: a fork of a thread
                // with a directory of its own gets one too.
                (None, false) => client
                    .call::<ThreadGet>(ThreadGetParams { thread_id: thread_id.clone() })
                    .await?
                    .thread
                    .environment
                    .map(|environment| environment.id),
            };
            let params = ThreadForkParams { thread_id, turn_id, environment, prompt, files };
            let result = client.call::<ThreadFork>(params).await?;
            if follow {
                if !json {
                    eprintln!("thread {}", result.thread.id);
                }
                let stream = client.events(result.thread.id, 0, true).await?;
                return follow_turn(stream, json, None).await;
            }
            if json {
                print_json(&result)?;
            } else {
                out(result.thread.id.as_str());
            }
        }

        ThreadCommand::Rewind { thread, turn, files, undo, dry_run } => {
            let thread_id = ThreadId::new(thread);
            let turn_id = match turn {
                None => None,
                Some(turn) => Some(turn_id(client, &thread_id, turn).await?),
            };
            let params = ThreadRewindParams { thread_id, turn_id, files, undo };
            if dry_run {
                let preview = client.call::<ThreadRewindPreview>(params).await?;
                if json {
                    print_json(&preview)?;
                } else {
                    out(render_rewind_preview(&preview, undo));
                }
                let blocked = preview.blocker.is_some();
                return Ok(if blocked { ExitCode::FAILURE } else { ExitCode::SUCCESS });
            }
            let result = client.call::<ThreadRewind>(params).await?;
            if json {
                print_json(&result)?;
            } else {
                for file in &result.files {
                    out(render_restored_file(file));
                }
                if let Some(saved) = &result.saved {
                    let short = saved.get(..12).unwrap_or(saved);
                    out(format!(
                        "the files as they were before are kept in checkpoint {short}; \
                         `qcc thread rewind {} --undo` puts them back",
                        result.thread.id
                    ));
                }
            }
        }

        ThreadCommand::Reset { thread } => {
            let params = ThreadResetParams { thread_id: ThreadId::new(thread) };
            let result = client.call::<ThreadReset>(params).await?;
            if json {
                print_json(&result)?;
            }
        }

        ThreadCommand::Compact { thread, follow } => {
            let thread_id = ThreadId::new(thread);
            // Read the cursor first so the stream starts before the compaction's turn.
            let cursor = client
                .call::<ThreadGet>(ThreadGetParams { thread_id: thread_id.clone() })
                .await?
                .thread
                .last_seq;
            let params = ThreadCompactParams { thread_id: thread_id.clone() };
            let result = client.call::<ThreadCompact>(params).await?;
            if follow {
                let stream = client.events(thread_id, cursor, true).await?;
                return follow_turn(stream, json, None).await;
            }
            if json {
                print_json(&result)?;
            }
        }

        ThreadCommand::Rename { thread, title } => {
            let params = ThreadRenameParams { thread_id: ThreadId::new(thread), title };
            let result = client.call::<ThreadRename>(params).await?;
            if json {
                print_json(&result)?;
            }
        }

        ThreadCommand::Project { thread, project } => {
            let project = match project.as_str() {
                "none" => None,
                project => Some(find_project(client, project).await?.id),
            };
            let result = client
                .call::<ThreadSetProject>(ThreadSetProjectParams {
                    thread_id: ThreadId::new(thread),
                    project,
                })
                .await?;
            if json {
                print_json(&result)?;
            }
        }

        ThreadCommand::Parent { thread, parent } => {
            let parent = (parent != "none").then(|| ThreadId::new(parent));
            let result = client
                .call::<ThreadSetParent>(ThreadSetParentParams {
                    thread_id: ThreadId::new(thread),
                    parent,
                })
                .await?;
            if json {
                print_json(&result)?;
            }
        }

        ThreadCommand::Unqueue { thread, queue_id } => {
            let result = client
                .call::<ThreadUnqueue>(ThreadUnqueueParams {
                    thread_id: ThreadId::new(thread),
                    queue_id,
                })
                .await?;
            if json {
                print_json(&result)?;
            } else {
                out(result.text);
            }
        }

        ThreadCommand::Agent { thread, provider, model, effort } => {
            let result = client
                .call::<ThreadSetAgent>(ThreadSetAgentParams {
                    thread_id: ThreadId::new(thread),
                    provider: ProviderId::new(provider),
                    model,
                    effort,
                })
                .await?;
            if json {
                print_json(&result)?;
            }
        }

        ThreadCommand::Stop { thread, release } => {
            let mode = if release { StopMode::Release } else { StopMode::Interrupt };
            client
                .call::<ThreadStop>(ThreadStopParams { thread_id: ThreadId::new(thread), mode })
                .await?;
            if json {
                print_json(&Empty {})?;
            }
        }

        ThreadCommand::StopTask { thread, tasks, all, tell } => {
            let thread_id = ThreadId::new(thread);
            let result =
                client.call::<ThreadGet>(ThreadGetParams { thread_id: thread_id.clone() }).await?;
            if tasks.is_empty() && !all && !tell {
                let mut stream = client.events(thread_id, 0, false).await?;
                let mut events = Vec::new();
                while let Some(event) = stream.next().await {
                    events.push(event);
                }
                let running = running_tasks(&result.thread, &events);
                if json {
                    print_json(&running)?;
                } else if running.is_empty() {
                    out("nothing runs");
                } else {
                    running.iter().for_each(|task| out(render::task(task)));
                }
                return Ok(ExitCode::SUCCESS);
            }
            let tasks = if all {
                let waits = result.thread.waits.iter().filter(|wait| wait.can_stop);
                waits.map(|wait| wait.id.clone()).collect()
            } else {
                tasks
            };
            let mut failed = false;
            for task_id in tasks {
                let params = ThreadStopTaskParams { thread_id: thread_id.clone(), task_id };
                let task = params.task_id.clone();
                if let Err(error) = client.call::<ThreadStopTask>(params).await {
                    failed = true;
                    eprintln!("{task}: {error}");
                }
            }
            if tell {
                client.call::<ThreadReportStopped>(ThreadReportStoppedParams { thread_id }).await?;
            }
            if json {
                print_json(&Empty {})?;
            }
            if failed {
                return Ok(ExitCode::FAILURE);
            }
        }

        ThreadCommand::Changes { thread, scope } => {
            let params = ThreadChangesParams {
                thread_id: ThreadId::new(thread),
                scope: scope.scope(),
                renames: true,
            };
            let result = client.call::<ThreadChanges>(params).await?;
            if json {
                print_json(&result)?;
            } else {
                out(render::changes(&result.changes));
            }
        }

        ThreadCommand::Paths { thread, query, limit } => {
            let params = ThreadPathsParams { thread_id: ThreadId::new(thread), query, limit };
            let result = client.call::<ThreadPaths>(params).await?;
            if json {
                print_json(&result)?;
            } else {
                for found in &result.paths {
                    out(format!("{}{}", found.path, if found.dir { "/" } else { "" }));
                }
                if result.incomplete {
                    out("(the folder is too large to search whole; some paths are missing)");
                }
            }
        }

        ThreadCommand::Search { thread, query, partial, ignore_case, limit } => {
            let params = ThreadSearchParams {
                thread_id: ThreadId::new(thread),
                query,
                whole_word: !partial,
                case_sensitive: !ignore_case,
                limit,
            };
            let result = client.call::<ThreadSearch>(params).await?;
            if json {
                print_json(&result)?;
            } else {
                for found in &result.matches {
                    out(format!(
                        "{}:{}:{}: {}",
                        found.path, found.line, found.column, found.line_text
                    ));
                }
                if result.incomplete {
                    out("(the search stopped early; there are more matches)");
                }
            }
        }

        ThreadCommand::Cat { thread, path, max_bytes } => {
            let params = ThreadReadFileParams { thread_id: ThreadId::new(thread), path, max_bytes };
            let result = client.call::<ThreadReadFile>(params).await?;
            if json {
                print_json(&result)?;
            } else {
                match result.content {
                    FileContent::Text { text } => {
                        use std::io::Write as _;
                        let mut stdout = std::io::stdout().lock();
                        if stdout.write_all(text.as_bytes()).and_then(|()| stdout.flush()).is_err()
                        {
                            return Ok(ExitCode::SUCCESS);
                        }
                    }
                    FileContent::Image { mime, .. } => {
                        bail!("{} is a picture ({mime}, {} bytes)", result.path, result.size)
                    }
                    FileContent::Binary => {
                        bail!("{} is not text ({} bytes)", result.path, result.size)
                    }
                    FileContent::TooLarge { limit } => bail!(
                        "{} is {} bytes, more than {limit}; see --max-bytes",
                        result.path,
                        result.size
                    ),
                }
            }
        }

        ThreadCommand::Ls { thread, path, ignored } => {
            let params = ThreadListDirParams {
                thread_id: ThreadId::new(thread),
                path,
                include_ignored: ignored,
            };
            let result = client.call::<ThreadListDir>(params).await?;
            if json {
                print_json(&result)?;
            } else {
                for entry in &result.entries {
                    out(format!(
                        "{}{}{}",
                        entry.path,
                        if entry.dir { "/" } else { "" },
                        if entry.ignored { " (ignored)" } else { "" }
                    ));
                }
                if result.incomplete {
                    out("(the folder has more entries than are listed)");
                }
            }
        }

        ThreadCommand::Diff { thread, paths, scope, full } => {
            let params = ThreadDiffParams {
                thread_id: ThreadId::new(thread),
                paths,
                moved: Vec::new(),
                scope: scope.scope(),
                full,
            };
            let result = client.call::<ThreadDiff>(params).await?;
            if json {
                print_json(&result)?;
            } else {
                // The patch as it is, so it can be piped into `git apply`.
                use std::io::Write;
                let mut stdout = std::io::stdout().lock();
                if stdout.write_all(result.diff.as_bytes()).and_then(|()| stdout.flush()).is_err() {
                    std::process::exit(0);
                }
                if result.truncated {
                    eprintln!("qcc: the diff is too large and was cut short");
                }
            }
        }

        ThreadCommand::Archive { thread, force, stop_terminals, no_descendants } => {
            let params = ThreadArchiveParams {
                thread_id: ThreadId::new(thread),
                force,
                descendants: !no_descendants,
                stop_terminals,
                progress: None,
            };
            let result = progress::archive(client, params).await?;
            if json {
                print_json(&result)?;
            } else {
                for line in render::archived(&result) {
                    println!("{line}");
                }
            }
            if !result.refused.is_empty() {
                for line in render::not_archived(&result) {
                    eprintln!("{line}");
                }
                let lost = result.refused.iter().any(|r| r.code == codes::ENVIRONMENT_ERROR);
                let hint = if lost && !force { "; --force discards uncommitted work" } else { "" };
                bail!(
                    "{} of the threads {} not archived{hint}",
                    result.refused.len() + result.kept.len(),
                    if result.refused.len() + result.kept.len() == 1 { "was" } else { "were" },
                );
            }
        }

        ThreadCommand::List { archived, parent, state, hidden } => {
            let state = state.as_deref().map(parse_state).transpose()?;
            let params = ThreadListParams { include_archived: archived, state };
            let mut result = client.call::<ThreadList>(params).await?;
            if !hidden {
                result.threads.retain(|thread| !thread.hidden);
            }
            if let Some(parent) = &parent {
                result
                    .threads
                    .retain(|thread| thread.parent.as_ref().map(ThreadId::as_str) == Some(parent));
            }
            if json {
                print_json(&result)?;
            } else if parent.is_some() {
                for thread in &result.threads {
                    out(render::thread_line(thread));
                }
            } else {
                for line in render::thread_tree(&result.threads) {
                    out(line);
                }
            }
        }

        ThreadCommand::Wait { threads, any, turn, timeout } => {
            let result = client
                .call::<ThreadWait>(ThreadWaitParams {
                    thread_ids: threads.into_iter().map(ThreadId::new).collect(),
                    any,
                    turn,
                    timeout_ms: timeout.map(|seconds| seconds.saturating_mul(1000)),
                })
                .await?;
            if json {
                print_json(&result)?;
            } else {
                for (index, waited) in result.threads.iter().enumerate() {
                    if index > 0 {
                        out("");
                    }
                    out(render::waited(waited));
                }
            }
            if result.timed_out {
                if !json {
                    eprintln!("qcc: timed out; the threads still working have not finished");
                }
                return Ok(ExitCode::from(TIMED_OUT));
            }
            let bad = result.threads.iter().any(|waited| {
                waited.state == ThreadState::Failed
                    || (waited.state.is_settled()
                        && matches!(
                            waited.thread.last_turn_status,
                            Some(TurnStatus::Failed | TurnStatus::Interrupted)
                        ))
            });
            return Ok(if bad { ExitCode::FAILURE } else { ExitCode::SUCCESS });
        }

        ThreadCommand::Show { thread, last } => {
            let thread_id = ThreadId::new(thread);
            let result =
                client.call::<ThreadGet>(ThreadGetParams { thread_id: thread_id.clone() }).await?;
            let mut stream = client.events(thread_id, 0, false).await?;
            let mut events = Vec::new();
            while let Some(event) = stream.next().await {
                events.push(event);
            }
            if json {
                #[derive(Serialize)]
                struct Shown<'a> {
                    thread: &'a qcc_domain::Thread,
                    events: &'a [ThreadEvent],
                }
                let from = last.map_or(0, |last| events.len().saturating_sub(last));
                print_json(&Shown { thread: &result.thread, events: &events[from..] })?;
            } else {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|elapsed| elapsed.as_millis() as u64)
                    .unwrap_or(0);
                out(render::thread_details(&result.thread, now));
                let lines: Vec<String> = events.iter().filter_map(render::event).collect();
                let from = last.map_or(0, |last| lines.len().saturating_sub(last));
                if from > 0 {
                    out(format!("({from} earlier lines left out)"));
                }
                for line in &lines[from..] {
                    out(line);
                }
            }
        }

        ThreadCommand::Events { thread, after, follow } => {
            let mut stream = client.events(ThreadId::new(thread), after, follow).await?;
            while let Some(event) = stream.next().await {
                print_event(&event, json)?;
            }
            if follow {
                bail!("connection to qccd lost");
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

pub(crate) fn print_event(event: &ThreadEvent, json: bool) -> anyhow::Result<()> {
    if json {
        print_json(event)?;
    } else if let Some(text) = render::event(event) {
        out(text);
    }
    Ok(())
}

/// Print events until the turn settles. The exit code says how it went, so scripts
/// and agents can branch on it.
async fn follow_turn(
    mut stream: EventStream,
    json: bool,
    queue_id: Option<String>,
) -> anyhow::Result<ExitCode> {
    // For a queued message, turns that settle before it is delivered are not its own.
    let mut waiting_for = queue_id;
    while let Some(event) = stream.next().await {
        print_event(&event, json)?;
        match &event.payload {
            EventPayload::InputSubmitted { queue_id: Some(delivered), .. }
                if waiting_for.as_ref() == Some(delivered) =>
            {
                waiting_for = None;
            }
            EventPayload::InputDropped { queue_id: dropped }
                if waiting_for.as_ref() == Some(dropped) =>
            {
                stream.close().await;
                return Ok(ExitCode::FAILURE);
            }
            EventPayload::TurnCompleted { .. } if waiting_for.is_some() => {}
            EventPayload::TurnCompleted { status, .. } => {
                stream.close().await;
                return Ok(match status {
                    TurnStatus::Completed => ExitCode::SUCCESS,
                    TurnStatus::Failed | TurnStatus::Interrupted => ExitCode::FAILURE,
                });
            }
            // The session never got as far as a turn.
            EventPayload::ThreadStatusChanged { status: ThreadStatus::Failed }
            | EventPayload::SessionEnded { .. } => {
                stream.close().await;
                return Ok(ExitCode::FAILURE);
            }
            _ => {}
        }
    }
    bail!("connection to qccd lost")
}

fn parse_state(text: &str) -> anyhow::Result<ThreadState> {
    Ok(match text {
        "working" => ThreadState::Working,
        "waiting" => ThreadState::Waiting,
        "idle" => ThreadState::Idle,
        "failed" => ThreadState::Failed,
        "archived" => ThreadState::Archived,
        other => bail!("unknown state {other:?}; use working, waiting, idle, failed or archived"),
    })
}

/// A turn by its number in `qcc thread turns`, or by its id.
async fn turn_id(client: &Client, thread_id: &ThreadId, turn: String) -> anyhow::Result<TurnId> {
    let Ok(number) = turn.parse::<u32>() else {
        return Ok(TurnId::new(turn));
    };
    let params = ThreadTurnsParams { thread_id: thread_id.clone() };
    let turns = client.call::<ThreadTurns>(params).await?.turns;
    match turns.into_iter().find(|summary| summary.number == number) {
        Some(summary) => Ok(summary.turn_id),
        None => bail!("thread {thread_id} has no ended turn {number}"),
    }
}

fn render_restored_file(file: &ChangedFile) -> String {
    let what = match file.kind {
        ChangeKind::Added => "comes back",
        ChangeKind::Deleted => "is removed",
        ChangeKind::Modified | ChangeKind::Untracked => "changes",
    };
    format!("{what:<10}  {}", file.path)
}

fn render_rewind_preview(preview: &RewindPreview, undo: bool) -> String {
    if let Some(why) = &preview.blocker {
        return format!("cannot rewind: {why}");
    }
    let mut lines = vec![if undo {
        format!(
            "undoing the rewind to turn {}: the agent gets back {} later turn(s)",
            preview.number, preview.later_turns
        )
    } else {
        format!(
            "back to turn {}: the agent forgets the {} turn(s) after it",
            preview.number, preview.later_turns
        )
    }];
    if let Some(why) = &preview.files_blocker {
        lines.push(format!("the files cannot be put back: {why}"));
    } else if let (Some(checkpoint), Some(cwd)) = (&preview.checkpoint, &preview.cwd) {
        let short = checkpoint.get(..12).unwrap_or(checkpoint);
        if preview.files.is_empty() {
            lines.push(format!("the files in {cwd} are already as in checkpoint {short}"));
        } else {
            lines.push(format!("files in {cwd}, from checkpoint {short}:"));
            lines.extend(
                preview.files.iter().map(|file| format!("  {}", render_restored_file(file))),
            );
        }
    }
    for other in &preview.sharing {
        lines.push(format!("thread {other} works in the same checkout too"));
    }
    lines.join("\n")
}

fn render_turn(turn: &qcc_client::protocol::methods::TurnSummary) -> String {
    let status = match turn.status {
        TurnStatus::Completed => "completed",
        TurnStatus::Failed => "failed",
        TurnStatus::Interrupted => "interrupted",
    };
    let mut line =
        format!("{:>3}  {status:<11}  {}", turn.number, turn.prompt.as_deref().unwrap_or("—"));
    if let Some(reply) = &turn.reply {
        line.push_str(&format!("\n     → {reply}"));
    }
    if turn.rewound {
        line.push_str("\n     rewound: the agent no longer knows this turn");
    }
    if let Some(why) = &turn.fork_blocker {
        line.push_str(&format!("\n     cannot fork: {why}"));
    } else if let Some(why) = &turn.rewind_blocker {
        line.push_str(&format!("\n     cannot rewind: {why}"));
    }
    match &turn.files {
        Some(TurnFiles::Checkpoint { checkpoint, .. }) => {
            let short = checkpoint.get(..12).unwrap_or(checkpoint);
            line.push_str(&format!("\n     files: checkpoint {short} (fork/rewind --files)"));
        }
        Some(TurnFiles::Now { .. }) => {
            line.push_str("\n     files: as they are now (fork --files)");
        }
        None => {}
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_counted_from_the_current_directory_and_made_plain() {
        let here = std::env::current_dir().unwrap();
        let plain = |path: &str| plain_path(PathBuf::from(path)).unwrap();
        assert_eq!(plain("tasks/T-1/app"), here.join("tasks/T-1/app").display().to_string());
        assert_eq!(plain("./tasks/../other/./app/"), here.join("other/app").display().to_string());
        assert_eq!(plain("/tasks/T-1/../T-2/app"), "/tasks/T-2/app");
        assert_eq!(plain("/../tasks"), "/tasks");
    }
}

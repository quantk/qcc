//! Plain-text rendering for people. Scripts and agents use `--json`.

use qcc_client::protocol::methods::{
    CommandContribution, PluginInfo, ThreadArchiveResult, WaitedThread,
};
use qcc_domain::{
    AgentWait, Attachment, ChangeKind, ContextKind, EnvironmentChanges, EnvironmentState,
    EventPayload, InteractionId, InteractionRequest, Item, ItemShape, ItemStatus, LimitStatus,
    McpState, PermissionMode, ProviderLimits, Question, ReviewState, SettingKind, SubAgent, Thread,
    ThreadEvent, ThreadId, ThreadReview, ThreadState, ThreadStatus, Todo, TodoStatus, TurnStatus,
    WaitKind,
};

use crate::thread::RunningTask;

fn status(status: ThreadStatus) -> &'static str {
    match status {
        ThreadStatus::Idle => "idle",
        ThreadStatus::Active => "active",
        ThreadStatus::Failed => "failed",
    }
}

pub fn thread_line(thread: &Thread) -> String {
    let mut line = format!(
        "{}  {:<8}  {:<12}  {}",
        thread.id,
        if thread.archived { "archived" } else { status(thread.status) },
        thread.provider,
        thread.title.as_deref().unwrap_or("(untitled)")
    );
    // An idle thread may still come back on its own: say what it waits on.
    for (does, passive) in [("waits on", false), ("left running:", true)] {
        let kinds: Vec<&str> = thread
            .waits
            .iter()
            .filter(|wait| wait.passive == passive)
            .map(|wait| wait_kind(wait.kind))
            .collect();
        if !kinds.is_empty() {
            line.push_str(&format!("  ({does} {})", kinds.join(", ")));
        }
    }
    line
}

fn wait_kind(kind: WaitKind) -> &'static str {
    match kind {
        WaitKind::Command => "command",
        WaitKind::Monitor => "monitor",
        WaitKind::Agent => "sub-agent",
        WaitKind::Timer => "timer",
        WaitKind::Schedule => "schedule",
        WaitKind::Other => "task",
    }
}

/// The time of day in UTC, as `HH:MM`: enough to say when a wait ends.
fn utc_clock(ms: u64) -> String {
    let minutes = ms / 60_000 % 1440;
    format!("{:02}:{:02} UTC", minutes / 60, minutes % 60)
}

fn waits(thread: &Thread, now: u64) -> Vec<String> {
    // What brings the agent back, then what it only left running.
    let (left, awaited): (Vec<_>, Vec<_>) = thread.waits.iter().partition(|wait| wait.passive);
    let headed = |heading, waits: Vec<_>| {
        waits
            .into_iter()
            .enumerate()
            .map(move |(at, wait)| (if at == 0 { heading } else { "" }, wait))
    };
    headed("waits", awaited)
        .chain(headed("runs", left))
        .map(|(heading, wait): (&str, &AgentWait)| {
            let mut line =
                format!("{:<10}{:<10} {}", heading, wait_kind(wait.kind), clip(&wait.label, 80));
            if let Some(every) = &wait.every {
                line.push_str(&format!("  ({})", every.to_lowercase()));
            }
            let when = match (wait.kind, wait.at) {
                (_, Some(due)) if due <= now => None,
                (WaitKind::Monitor, Some(due)) => Some(format!("gives up in {}", span(due - now))),
                (_, Some(due)) => Some(format!("in {}", span(due - now))),
                (_, None) => None,
            };
            if let Some(when) = when {
                line.push_str(&format!("  {when}"));
            }
            if thread.stopping.iter().any(|task| task.id == wait.id) {
                line.push_str("  (stopping)");
            } else if wait.can_stop {
                line.push_str(&format!("  [task {}]", wait.id));
            }
            line
        })
        .collect()
}

/// A task the agent runs, for the list of what can be stopped.
pub fn task(task: &RunningTask) -> String {
    let id = if task.can_stop { task.id.as_str() } else { "(cannot be stopped)" };
    format!("{id:<20}  {:<10} {}", wait_kind(task.kind), clip(&task.label, 80))
}

/// Threads as a tree: children under their parents, oldest first at each level.
/// A thread whose parent is not in the list stands at the top.
pub fn thread_tree(threads: &[Thread]) -> Vec<String> {
    fn walk(threads: &[Thread], parent: Option<&ThreadId>, depth: usize, out: &mut Vec<String>) {
        for thread in threads.iter().filter(|thread| {
            match (&thread.parent, parent) {
                (Some(own), Some(parent)) => own == parent,
                // A root, or an orphan whose parent was left out.
                (own, None) => own.as_ref().is_none_or(|own| !threads.iter().any(|t| &t.id == own)),
                (None, Some(_)) => false,
            }
        }) {
            out.push(format!("{}{}", "  ".repeat(depth), thread_line(thread)));
            // Ids are unique, so no thread is its own ancestor in a listing.
            if depth < 32 {
                walk(threads, Some(&thread.id), depth + 1, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(threads, None, 0, &mut out);
    out
}

/// What `thread archive` archived, deepest first and the thread asked for last.
pub fn archived(result: &ThreadArchiveResult) -> Vec<String> {
    let mut lines: Vec<String> = result
        .archived
        .iter()
        .map(|thread| {
            let stopped = result.stopped.contains(&thread.id);
            format!("{}{}", thread_line(thread), if stopped { "  (stopped)" } else { "" })
        })
        .collect();
    if result.thread.archived {
        lines.push(thread_line(&result.thread));
    }
    lines
}

/// What `thread archive` left, and why.
pub fn not_archived(result: &ThreadArchiveResult) -> Vec<String> {
    let refused = result.refused.iter().map(|r| format!("{}: {}", r.thread_id, r.message));
    let kept =
        result.kept.iter().map(|id| format!("{id}: kept, a thread under it was not archived"));
    refused.chain(kept).collect()
}

pub fn state(state: ThreadState) -> &'static str {
    match state {
        ThreadState::Working => "working",
        ThreadState::Waiting => "waiting for the user",
        ThreadState::Idle => "idle",
        ThreadState::Failed => "failed",
        ThreadState::Archived => "archived",
    }
}

pub fn waited(waited: &WaitedThread) -> String {
    let thread = &waited.thread;
    let turn = match (waited.state, thread.last_turn_status) {
        (ThreadState::Idle | ThreadState::Archived, Some(TurnStatus::Completed)) => {
            ", last turn completed"
        }
        (ThreadState::Idle | ThreadState::Archived, Some(TurnStatus::Failed)) => {
            ", last turn failed"
        }
        (ThreadState::Idle | ThreadState::Archived, Some(TurnStatus::Interrupted)) => {
            ", last turn interrupted"
        }
        _ => "",
    };
    let mut text =
        format!("== {}  {}{turn}  ({})", thread.id, state(waited.state), thread.provider);
    // Only `--turn` lets a wait end while the agent will still come back on its own.
    if waited.state.is_settled() && !waited.state.is_done(thread) {
        text.push_str(&format!(
            "
(still waits on {} in the background and goes on by itself)",
            plural_waits(thread.waits.iter().filter(|wait| !wait.passive).count())
        ));
    }
    if let Some(message) = &waited.last_message {
        text.push_str(&format!("\n{}", message.trim_end()));
    }
    text
}

fn plural_waits(count: usize) -> String {
    if count == 1 { "1 task".to_owned() } else { format!("{count} tasks") }
}

pub fn command(command: &CommandContribution) -> String {
    let info = &command.command;
    let mut usage = format!("qcc {} {}", command.plugin, info.id);
    if info.thread {
        usage.push_str(" --thread <id>");
    }
    for param in &info.params {
        let flag = if param.positional {
            format!("<{}>…", param.label.to_lowercase())
        } else {
            format!("--{} <{}>", param.name, param.label.to_lowercase())
        };
        usage.push_str(&if param.required { format!(" {flag}") } else { format!(" [{flag}]") });
    }
    format!("{usage}\n  {}", info.description)
}

pub fn thread_details(thread: &Thread, now: u64) -> String {
    let mut lines = vec![
        format!("thread    {}", thread.id),
        format!("title     {}", thread.title.as_deref().unwrap_or("(untitled)")),
        format!("status    {}", status(thread.status)),
        format!("provider  {}", thread.provider),
        format!("cwd       {}", thread.cwd),
    ];
    match (&thread.model, &thread.session_model) {
        (Some(model), Some(running)) if running != model => {
            lines.push(format!("model     {model} (the agent runs {running})"));
        }
        (Some(model), _) => lines.push(format!("model     {model}")),
        (None, Some(running)) => lines.push(format!("model     {running} (the agent's default)")),
        (None, None) => {}
    }
    match (&thread.effort, &thread.session_effort) {
        (Some(effort), Some(running)) if running != effort => {
            lines.push(format!("effort    {effort} (the agent runs {running})"));
        }
        (Some(effort), _) => lines.push(format!("effort    {effort}")),
        (None, Some(running)) => lines.push(format!("effort    {running} (the agent's default)")),
        (None, None) => {}
    }
    if thread.archived {
        lines[2] = "status    archived".into();
    }
    if let Some(environment) = &thread.environment {
        let state = match environment.state {
            EnvironmentState::Pending => "pending",
            EnvironmentState::Ready => "ready",
            EnvironmentState::Failed => "failed",
            EnvironmentState::Removed => "removed",
        };
        lines.push(format!(
            "env       {} ({state}), from {}",
            environment.id, environment.source_dir
        ));
    }
    if let Some(mode) = thread.permission_mode {
        lines.push(format!("mode      {}", mode.as_str()));
    }
    if let Some(parent) = &thread.parent {
        lines.push(format!("parent    {parent}"));
    }
    if let Some(by) = &thread.started_by {
        lines.push(format!("started   by thread {by}"));
    }
    if let Some(origin) = &thread.forked_from {
        lines.push(format!("forked    from thread {} at turn {}", origin.thread, origin.turn));
    }
    if let Some(automation) = &thread.automation {
        lines.push(format!("started   by automation {automation}"));
    }
    if thread.hidden {
        lines.push("hidden    kept out of lists".to_owned());
    }
    if !thread.skills_enabled.is_empty() {
        lines.push(format!("skills    {} on", thread.skills_enabled.join(", ")));
    }
    if !thread.skills_disabled.is_empty() {
        lines.push(format!("skills    {} off", thread.skills_disabled.join(", ")));
    }
    let mcp = mcp_servers(thread);
    if !mcp.is_empty() {
        lines.extend(mcp.lines().map(str::to_owned));
    }
    if !thread.todos.is_empty() {
        lines.push(format!("todos     {} done", todo_count(&thread.todos)));
        lines.extend(thread.todos.iter().map(|todo| format!("          {}", todo_line(todo))));
    }
    lines.extend(waits(thread, now));
    if let Some(resume) = &thread.pending_resume {
        let when = resume.at.saturating_sub(now);
        lines.push(format!(
            "resumes   after the {} usage limit, at {} (in {})",
            resume.window,
            utc_clock(resume.at),
            span(when)
        ));
    }
    lines.push(String::new());
    lines.join("\n")
}

/// What the context window holds, one part per line, with its share of the window.
pub fn context(thread: &Thread) -> String {
    let percent = |tokens: u64, window: Option<u64>| match window {
        Some(window) if window > 0 => format!("{:>5.1}%", tokens as f64 * 100.0 / window as f64),
        _ => String::new(),
    };
    let Some(context) = &thread.context else {
        return match (thread.usage.context_used, thread.usage.context_window) {
            (Some(used), Some(window)) => format!(
                "context  {used} of {window} tokens ({})\n(the agent does not break it down)",
                percent(used, Some(window)).trim()
            ),
            (Some(used), None) => format!("context  {used} tokens, the window unknown"),
            _ => "the agent has not said how full its context is".to_owned(),
        };
    };
    let mut lines = vec![match context.window {
        Some(window) => format!(
            "context  {} of {window} tokens ({}){}",
            context.used,
            percent(context.used, Some(window)).trim(),
            if context.estimated { ", estimated" } else { "" }
        ),
        None => format!("context  {} tokens", context.used),
    }];
    for category in &context.categories {
        let note = match category.kind {
            ContextKind::Used => "",
            ContextKind::Free => "  (free)",
            ContextKind::Buffer => "  (reserved)",
            ContextKind::Deferred => "  (deferred, not in the window)",
        };
        lines.push(format!(
            "  {:<28} {:>9} {}{note}",
            clip(&category.name, 28),
            category.tokens,
            percent(category.tokens, context.window)
        ));
    }
    lines.join("\n")
}

/// The session's MCP servers, then those the thread keeps off that the session does
/// not report.
pub fn mcp_servers(thread: &Thread) -> String {
    let mut lines = Vec::new();
    let mut add = |name: &str, state: &str| {
        let label = if lines.is_empty() { "mcp" } else { "" };
        lines.push(format!("{label:<9} {name} {state}"));
    };
    for server in &thread.mcp_servers {
        let state = match server.state {
            McpState::Starting => "starting",
            McpState::Ready => "ready",
            McpState::Failed => "failed",
            McpState::NeedsAuth => "needs auth",
            McpState::Disabled => "off",
        };
        // Agents put whole transport dumps here; the first words say enough.
        let error = server
            .error
            .as_deref()
            .map(|error| format!(": {}", clip(error, 160)))
            .unwrap_or_default();
        let kept_off = thread.mcp_disabled.contains(&server.name);
        let pending = if kept_off && server.state != McpState::Disabled {
            " (kept off; the session has not taken it yet)"
        } else {
            ""
        };
        add(&server.name, &format!("{state}{error}{pending}"));
    }
    for name in &thread.mcp_disabled {
        if !thread.mcp_servers.iter().any(|server| &server.name == name) {
            add(name, "off");
        }
    }
    lines.join("\n")
}

/// The first line of `text`, cut to `max` characters.
fn clip(text: &str, max: usize) -> String {
    let line = text.lines().next().unwrap_or("");
    match line.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line.to_owned(),
    }
}

pub fn changes(changes: &EnvironmentChanges) -> String {
    let mut lines = Vec::new();
    if let Some(branch) = &changes.branch {
        lines.push(format!("branch  {branch}"));
    }
    if let Some(base) = &changes.base {
        lines.push(format!("base    {base}"));
    }
    if changes.files.is_empty() {
        lines.push("no changes".into());
    }
    for file in &changes.files {
        let kind = match file.kind {
            _ if file.old_path.is_some() => 'R',
            ChangeKind::Added => 'A',
            ChangeKind::Modified => 'M',
            ChangeKind::Deleted => 'D',
            ChangeKind::Untracked => '?',
        };
        let stat = match (file.additions, file.deletions) {
            (Some(additions), Some(deletions)) => format!("  +{additions} -{deletions}"),
            _ => String::new(),
        };
        let from = file.old_path.as_ref().map(|old| format!("{old} -> ")).unwrap_or_default();
        lines.push(format!("{kind}  {from}{}{stat}", file.path));
    }
    if !changes.revisions.is_empty() {
        lines.push(String::new());
        lines.push("commits since the base, newest first:".into());
        for revision in &changes.revisions {
            let id = revision.id.get(..10).unwrap_or(&revision.id);
            lines.push(format!("{id}  {}", revision.title));
        }
    }
    lines.join("\n")
}

pub fn plugin(plugin: &PluginInfo) -> String {
    let status = match (&plugin.error, plugin.enabled) {
        (_, false) => "  disabled",
        (Some(_), true) => "  failed",
        (None, true) => "",
    };
    let mut lines = vec![format!(
        "{} {}{status}{}{}",
        plugin.id,
        plugin.version,
        if plugin.bundled { "  (bundled)" } else { "" },
        if plugin.example { "  (example)" } else { "" }
    )];
    if let Some(description) = &plugin.description {
        lines.push(format!("  {description}"));
    }
    if let Some(error) = &plugin.error {
        lines.push(format!("  error        {error}"));
    }
    for provider in &plugin.providers {
        lines.push(format!("  provider     {}  {}", provider.id, provider.name));
        let capabilities = &provider.capabilities;
        let modes: Vec<&str> = capabilities.permission_modes.iter().map(|m| m.as_str()).collect();
        if !modes.is_empty() {
            lines.push(format!("    modes      {}", modes.join(", ")));
        }
        let mut can = Vec::new();
        for (name, on) in [
            ("resume", capabilities.resume),
            ("steer", capabilities.steer),
            ("mcp_live", capabilities.mcp_live),
            ("compact", capabilities.compact),
            ("context_usage", capabilities.context_usage),
            ("live_output", capabilities.live_output),
            ("images", capabilities.images),
        ] {
            if on {
                can.push(name);
            }
        }
        if !can.is_empty() {
            lines.push(format!("    can        {}", can.join(", ")));
        }
    }
    for environment in &plugin.environments {
        lines.push(format!("  environment  {}  {}", environment.id, environment.name));
    }
    for command in &plugin.commands {
        lines.push(format!("  command      {} {}  {}", plugin.id, command.id, command.title));
    }
    for skill in &plugin.skills {
        lines.push(format!("  skill        {skill}"));
    }
    let permissions = &plugin.permissions;
    let mut granted = Vec::new();
    for (name, on) in [
        ("deltas", permissions.deltas),
        ("kv", permissions.kv),
        ("timers", permissions.timers),
        ("threads", permissions.threads),
        ("skills", permissions.skills),
        ("turn-events", permissions.turn_events),
        ("comments", permissions.comments),
        ("files", permissions.files),
        ("own-files", permissions.own_files),
        ("thread-events", permissions.thread_events),
        ("notifications", permissions.notifications),
        ("session-context", permissions.session_context),
        ("native-memory", permissions.native_memory),
        ("project-keys", permissions.project_keys),
        ("read-native-memory", permissions.read_native_memory),
        ("agent-folders", permissions.agent_folders),
        ("transcription", permissions.transcription),
        ("reviews", permissions.reviews),
    ] {
        if on {
            granted.push(name.to_owned());
        }
    }
    if !permissions.process.is_empty() {
        granted.push(format!("process({})", permissions.process.join(", ")));
    }
    if !permissions.home_files.is_empty() {
        let dirs: Vec<String> =
            permissions.home_files.iter().map(|dir| format!("~/{dir}")).collect();
        granted.push(format!("home-files({})", dirs.join(", ")));
    }
    if !permissions.output_files.is_empty() {
        granted.push(format!("output-files({})", permissions.output_files.join(", ")));
    }
    if !permissions.secrets.is_empty() {
        granted.push(format!("secrets({})", permissions.secrets.join(", ")));
    }
    if !permissions.http.is_empty() {
        granted.push(format!("http({})", permissions.http.join(", ")));
    }
    let granted = if granted.is_empty() { "none".to_owned() } else { granted.join(", ") };
    lines.push(format!("  permissions  {granted}"));
    lines.join("\n")
}

fn indent(text: &str) -> String {
    text.lines().map(|line| format!("  {line}")).collect::<Vec<_>>().join("\n")
}

/// `:12-41` for a limited read, `:12` for one that only began past the start.
fn line_span(start_line: Option<u32>, line_count: Option<u32>) -> String {
    let start = start_line.unwrap_or(1);
    match line_count {
        Some(count) if count > 1 => format!(":{start}-{}", start + count - 1),
        _ if start_line.is_some() || line_count.is_some() => format!(":{start}"),
        _ => String::new(),
    }
}

fn todo_count(todos: &[Todo]) -> String {
    let done = todos.iter().filter(|todo| todo.status == TodoStatus::Completed).count();
    format!("{done}/{}", todos.len())
}

fn todo_line(todo: &Todo) -> String {
    let mark = match todo.status {
        TodoStatus::Pending => ' ',
        TodoStatus::InProgress => '~',
        TodoStatus::Completed => 'x',
    };
    format!("[{mark}] {}", todo.text)
}

fn item(item: &Item) -> Option<String> {
    let suffix = match item.status {
        ItemStatus::Completed | ItemStatus::Pending => "",
        ItemStatus::Failed => "  (failed)",
        ItemStatus::Declined => "  (declined)",
        ItemStatus::Interrupted => "  (interrupted)",
    };
    Some(match &item.shape {
        ItemShape::AgentMessage { text } if text.trim().is_empty() => return None,
        ItemShape::AgentMessage { text } => format!("{}{suffix}", text.trim_end()),
        ItemShape::Reasoning { text } => format!("(thinking) {}", text.trim_end()),
        ItemShape::Plan { text } => format!("(plan)\n{}", indent(text.trim_end())),
        ItemShape::Todos { todos } => {
            let mut lines = vec![format!("(todos {}){suffix}", todo_count(todos))];
            lines.extend(todos.iter().map(|todo| format!("  {}", todo_line(todo))));
            lines.join("\n")
        }
        ItemShape::Command { command, output, exit_code, .. } => {
            let mut line = format!("$ {command}{suffix}");
            if let Some(code) = exit_code.filter(|code| *code != 0) {
                line.push_str(&format!("  (exit {code})"));
            }
            match output.as_deref().map(str::trim_end).filter(|o| !o.is_empty()) {
                Some(output) => format!("{line}\n{}", indent(output)),
                None => line,
            }
        }
        ItemShape::FileChange { path, .. } => format!("[edit] {path}{suffix}"),
        ItemShape::FileRead { path, start_line, line_count } => {
            format!("[read] {path}{}{suffix}", line_span(*start_line, *line_count))
        }
        ItemShape::Search { query } => format!("[search] {query}{suffix}"),
        ItemShape::Tool { subagent: Some(subagent), output, .. } => {
            let mut head = format!("[agent] {}{suffix}", subagent_title(subagent));
            if let Some(spent) = subagent_spent(subagent) {
                head.push_str(&format!("  ({spent})"));
            }
            match output.as_deref().map(str::trim_end).filter(|o| !o.is_empty()) {
                Some(output) => format!("{head}\n{}", indent(output)),
                None => head,
            }
        }
        ItemShape::Tool { name, output, .. } => {
            match output.as_deref().map(str::trim_end).filter(|o| !o.is_empty()) {
                Some(output) => format!("[tool] {name}{suffix}\n{}", indent(output)),
                None => format!("[tool] {name}{suffix}"),
            }
        }
        ItemShape::Extension { kind, .. } => format!("[{kind}]{suffix}"),
    })
}

fn subagent_title(subagent: &SubAgent) -> String {
    match &subagent.kind {
        Some(kind) => format!("{kind}: {}", subagent.description),
        None => subagent.description.clone(),
    }
}

/// `12345 tokens, 2 tool calls, 1.5s`: what the agent says the sub-agent spent.
fn subagent_spent(subagent: &SubAgent) -> Option<String> {
    let plural =
        |count: u64, one: &str| format!("{count} {one}{}", if count == 1 { "" } else { "s" });
    let parts: Vec<String> = [
        subagent.tokens.map(|tokens| plural(tokens, "token")),
        subagent.tool_uses.map(|uses| plural(uses, "tool call")),
        subagent.duration_ms.map(|ms| format!("{:.1}s", ms as f64 / 1000.0)),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// A sub-agent's steps come before its call settles, so its start is told, and
/// the steps are set off under it.
fn step(item: &Item, text: String) -> String {
    if item.parent.is_none() {
        return text;
    }
    text.lines().map(|line| format!("  | {line}")).collect::<Vec<_>>().join("\n")
}

fn attachment_line(attachment: &Attachment) -> String {
    format!("  [attached {} ({}, {} bytes)]", attachment.name, attachment.mime, attachment.size)
}

/// One event as text; `None` for events that only matter to programs.
pub fn event(event: &ThreadEvent) -> Option<String> {
    Some(match &event.payload {
        EventPayload::InputSubmitted { text, notes, attachments, steered, .. } => {
            let mut lines = vec![format!("> {text}")];
            if *steered {
                lines[0].push_str("  (into the running turn)");
            }
            lines.extend(notes.iter().map(|note| format!("  (qcc: {note})")));
            lines.extend(attachments.iter().map(attachment_line));
            lines.join("\n")
        }
        EventPayload::InputQueued { text, attachments, .. } => {
            let mut lines = vec![format!("(queued) {text}")];
            lines.extend(attachments.iter().map(attachment_line));
            lines.join("\n")
        }
        EventPayload::InputDropped { .. } => "(a queued message was dropped)".to_owned(),
        EventPayload::PermissionModeChanged { permission_mode } => {
            format!("permission mode: {}", permission_mode.map_or("default", |mode| mode.as_str()))
        }
        EventPayload::ResumeScheduled { at, window } => {
            format!("(the {window} usage limit ran out; the thread goes on at {})", utc_clock(*at))
        }
        EventPayload::ResumeCancelled => "(the wait for the usage limit was cancelled)".to_owned(),
        EventPayload::AutoResumeChanged { enabled } => format!(
            "resume after a usage limit: {}",
            enabled.map_or("as the settings say", |on| if on { "on" } else { "off" })
        ),
        EventPayload::ReportToParentChanged { enabled } => format!(
            "tell the parent when finished: {}",
            enabled.map_or("as the settings say", |on| if on { "on" } else { "off" })
        ),
        EventPayload::AgentChanged { provider, model, effort } => {
            let mut line = format!("agent: {provider}");
            if let Some(model) = model {
                line.push_str(&format!(", model {model}"));
            }
            if let Some(effort) = effort {
                line.push_str(&format!(", effort {effort}"));
            }
            line
        }
        EventPayload::ItemCompleted { item: completed, .. } => step(completed, item(completed)?),
        EventPayload::ItemStarted { item: started, .. } => match &started.shape {
            ItemShape::Tool { subagent: Some(subagent), .. } => step(
                started,
                format!("[agent] {} (started)", subagent_title(subagent)),
            ),
            _ => return None,
        },
        EventPayload::TurnCompleted { status, error, .. } => match (status, error) {
            (TurnStatus::Completed, _) => return None,
            (TurnStatus::Failed, Some(error)) => format!("turn failed: {error}"),
            (TurnStatus::Failed, None) => "turn failed".to_owned(),
            (TurnStatus::Interrupted, _) => "turn interrupted".to_owned(),
        },
        EventPayload::InteractionRequested { interaction_id, request, .. } => {
            let (headline, options, allow_text) = match request {
                InteractionRequest::Approval { title, detail, options } => {
                    let headline = match detail {
                        Some(detail) => format!("{title} {detail}"),
                        None => title.clone(),
                    };
                    (headline, options, false)
                }
                InteractionRequest::Question { question, options, allow_text } => {
                    (question.clone(), options, *allow_text)
                }
                InteractionRequest::Questions { questions } => {
                    return Some(questions_prompt(&event.thread_id, interaction_id, questions));
                }
                InteractionRequest::Secret { name, prompt, scope } => {
                    return Some(format!(
                        "? the agent asks for the secret {name} ({scope}): {prompt}\n  answer: \
                         qcc secret answer {} {interaction_id}   (reads the value; --decline \
                         to refuse)",
                        event.thread_id
                    ));
                }
            };
            let mut answers: Vec<String> =
                options.iter().map(|option| format!("--option {}", option.id)).collect();
            if allow_text {
                answers.push("--text <answer>".to_owned());
            }
            format!(
                "? {headline}\n  answer: qcc interaction resolve {} {interaction_id} {}",
                event.thread_id,
                answers.join(" | ")
            )
        }
        EventPayload::ItemTaskChanged { task, .. } if task.background => {
            "(a command goes on in the background)".to_owned()
        }
        EventPayload::TaskStopped { task } => {
            format!("(the user stopped: {})", clip(&task.label, 80))
        }
        EventPayload::TaskStopFailed { task, message } => {
            format!("(could not stop {}: {message})", clip(&task.label, 80))
        }
        EventPayload::ProviderError { message } => format!("error: {message}"),
        EventPayload::ProviderWarning { message } => format!("warning: {message}"),
        EventPayload::SessionEnded { reason: Some(reason) } => format!("session ended: {reason}"),
        EventPayload::EnvironmentReady { cwd } => format!("working directory: {cwd}"),
        EventPayload::EnvironmentRemoved => "(the working directory was removed)".to_owned(),
        EventPayload::ThreadArchived => "(archived)".to_owned(),
        EventPayload::TitleChanged { title } => format!("(renamed: {title})"),
        EventPayload::SessionTitled { title } => format!("(the agent named it: {title})"),
        EventPayload::SessionModelChanged { model, effort } => match (model, effort) {
            (Some(model), Some(effort)) => format!("(the agent runs {model}, effort {effort})"),
            (Some(model), None) => format!("(the agent runs {model})"),
            (None, Some(effort)) => format!("(the agent runs effort {effort})"),
            (None, None) => return None,
        },
        EventPayload::EnvironmentDetached { message } => {
            format!("could not move into the environment: {message}")
        }
        EventPayload::EnvironmentAttached { environment } => {
            format!("(moving into a new {} environment)", environment.id)
        }
        EventPayload::ProjectChanged { project } => match project {
            Some(project) => format!("(project {project})"),
            None => "(no project)".to_owned(),
        },
        EventPayload::McpDisabledChanged { disabled } => match disabled.is_empty() {
            true => "(every MCP server on)".to_owned(),
            false => format!("(MCP servers off: {})", disabled.join(", ")),
        },
        EventPayload::ConversationReset => "── a new conversation ──".to_owned(),
        EventPayload::ThreadRewound { number, files, .. } => match files {
            Some(files) => format!(
                "── rewound to turn {number}, with the files ({} changed; the files before: \
                 checkpoint {}) ──",
                files.changed,
                short_commit(&files.saved)
            ),
            None => format!("── rewound to turn {number} ──"),
        },
        EventPayload::RewindUndone { files, .. } => match files {
            Some(_) => "── rewind undone, with the files ──".to_owned(),
            None => "── rewind undone ──".to_owned(),
        },
        EventPayload::ContextCompacted { compaction } => {
            let why = if compaction.automatic { "the agent compacted its context" } else { "context compacted" };
            match (compaction.tokens_before, compaction.tokens_after) {
                (Some(before), Some(after)) => format!("({why}: {before} → {after} tokens)"),
                _ => format!("({why})"),
            }
        }
        EventPayload::SkillsChanged { enabled, disabled } => {
            let mut parts = Vec::new();
            if !enabled.is_empty() {
                parts.push(format!("skills on: {}", enabled.join(", ")));
            }
            if !disabled.is_empty() {
                parts.push(format!("skills off: {}", disabled.join(", ")));
            }
            if parts.is_empty() {
                "(the skills every session gets)".to_owned()
            } else {
                format!("({})", parts.join("; "))
            }
        }
        EventPayload::ParentChanged { parent } => match parent {
            Some(parent) => format!("(moved under {parent})"),
            None => "(no longer under another thread)".to_owned(),
        },
        EventPayload::ReviewAttached { review } => {
            let ThreadReview { label, title, url, head, .. } = review;
            format!("(review of {label} {title}, {url}, at commit {})", short_commit(head))
        }
        EventPayload::PrereviewReported { report } => match report.findings.len() {
            0 => "(the pre-review found nothing)".to_owned(),
            1 => "(the pre-review found 1 thing to look at)".to_owned(),
            count => format!("(the pre-review found {count} things to look at)"),
        },
        EventPayload::FindingsAdded { findings, .. } => match findings.len() {
            1 => "(a check of the new commits found 1 thing to look at)".to_owned(),
            count => format!("(a check of the new commits found {count} things to look at)"),
        },
        EventPayload::ReviewApproved { head } => {
            format!("(approved at commit {})", short_commit(head))
        }
        EventPayload::EnvironmentCloning => "(cloning the repository)".to_owned(),
        EventPayload::ReviewEnded { ended } => match ended.as_ref().map(|ended| ended.state) {
            Some(ReviewState::Merged) => "(the change is merged)".to_owned(),
            Some(ReviewState::Closed) => "(the change is closed)".to_owned(),
            Some(ReviewState::Open) | None => "(the change is open again)".to_owned(),
        },
        // The failure follows as a provider error, in full.
        EventPayload::EnvironmentFailed { .. }
        | EventPayload::EnvironmentPreparing
        | EventPayload::ThreadCreated { .. }
        | EventPayload::ReviewFileViewed { .. }
        | EventPayload::QuestionChanged { .. }
        | EventPayload::ReviewCommentChanged { .. }
        | EventPayload::ReviewSubmissionChanged { .. }
        | EventPayload::PrereviewChanged { .. }
        | EventPayload::FindingDismissed { .. }
        | EventPayload::FindingsHidden { .. }
        | EventPayload::ThreadStatusChanged { .. }
        | EventPayload::SessionStarted { .. }
        | EventPayload::SessionIdentified { .. }
        | EventPayload::SessionEnded { reason: None }
        | EventPayload::TurnStarted { .. }
        | EventPayload::ItemTextDelta { .. }
        | EventPayload::ItemTaskChanged { .. }
        | EventPayload::UsageUpdated { .. }
        | EventPayload::ContextUsageUpdated { .. }
        // `thread show` lists the servers and the waits; every change is not news.
        | EventPayload::McpServersChanged { .. }
        | EventPayload::WaitsChanged { .. }
        | EventPayload::TaskStopping { .. }
        | EventPayload::InteractionResolved { .. }
        // `thread turns` tells which turn's files a checkpoint holds.
        | EventPayload::CheckpointSaved { .. }
        | EventPayload::ProviderUnhandled { .. } => return None,
    })
}

pub fn setting_kind(kind: &SettingKind) -> String {
    match kind {
        SettingKind::Text => "text".into(),
        SettingKind::Flag => "true or false".into(),
        SettingKind::Choice { options } => options.join(" | "),
        SettingKind::Provider => "an agent provider".into(),
        SettingKind::Model { provider } => format!("a model of the agent in {provider}"),
        SettingKind::Effort { model, .. } => format!("an effort level of the model in {model}"),
        SettingKind::PermissionMode => PermissionMode::ALL.map(PermissionMode::as_str).join(" | "),
        SettingKind::Secret => "the name of a secret; its value: qcc secret set".into(),
        SettingKind::Records { columns } => {
            let columns: Vec<String> = columns
                .iter()
                .map(|column| match &column.default {
                    Some(default) => format!("[{} = {default}]", column.id),
                    None => column.id.clone(),
                })
                .collect();
            format!("rows of: {}, separated by commas, or JSON", columns.join(" "))
        }
    }
}

/// A span of time the way people say it: `45m`, `2h 10m`, `3d 4h`.
pub fn span(ms: u64) -> String {
    let minutes = ms / 60_000;
    match minutes {
        0 => "<1m".to_owned(),
        1..60 => format!("{minutes}m"),
        60..1440 => format!("{}h {}m", minutes / 60, minutes % 60),
        _ => format!("{}d {}h", minutes / 1440, minutes % 1440 / 60),
    }
}

/// A provider's usage limits: a heading with the plan and how old the news is, then
/// a line per window.
pub fn limits(limits: &ProviderLimits, now: u64) -> Vec<String> {
    let plan = limits.plan.as_deref().map(|plan| format!(" ({plan})")).unwrap_or_default();
    let age = span(now.saturating_sub(limits.updated_at));
    let mut lines = vec![format!("{}{plan}  as of {age} ago", limits.provider)];
    if limits.windows.is_empty() {
        lines.push("  no usage limits on this account".to_owned());
    }
    for window in &limits.windows {
        let name = match &window.scope {
            Some(scope) => format!("{} · {scope}", window.label),
            None => window.label.clone(),
        };
        let reset = match window.resets_at {
            // The window started over since: what was spent is no longer.
            Some(at) if at <= now => "reset since".to_owned(),
            Some(at) => format!("resets in {}", span(at - now)),
            None => String::new(),
        };
        let status = match window.status {
            Some(LimitStatus::Exceeded) => "  limit reached",
            Some(LimitStatus::Warning) => "  warning",
            _ => "",
        };
        lines.push(
            format!("  {name:<20} {:>4}%  {reset}{status}", window.used_percent)
                .trim_end()
                .to_owned(),
        );
    }
    lines
}

/// Each question with its options' ids, and how to answer them all.
fn questions_prompt(
    thread: &ThreadId,
    interaction: &InteractionId,
    questions: &[Question],
) -> String {
    let mut lines = Vec::new();
    for question in questions {
        let header =
            question.header.as_deref().map(|header| format!("[{header}] ")).unwrap_or_default();
        let several = if question.multi_select { " (several may apply)" } else { "" };
        lines.push(format!("? {header}{}{several}", question.question));
        for option in &question.options {
            let description =
                option.description.as_deref().map(|text| format!(" — {text}")).unwrap_or_default();
            lines.push(format!("    {}  {}{description}", option.id, option.label));
        }
    }
    let command = format!("qcc interaction resolve {thread} {interaction}");
    match questions {
        [only] => {
            let mut answers: Vec<String> =
                only.options.iter().map(|option| format!("--option {}", option.id)).collect();
            if only.multi_select {
                answers.push("--answer <id>,<id>".to_owned());
            }
            if only.allow_text {
                answers.push("--text <answer>".to_owned());
            }
            lines.push(format!("  answer: {command} {}", answers.join(" | ")));
        }
        _ => lines.push(format!(
            "  answer: {command} --answer <ids>[=<text>] (once per question, in order) | --cancel"
        )),
    }
    lines.join("\n")
}

fn short_commit(commit: &str) -> &str {
    commit.get(..12).unwrap_or(commit)
}

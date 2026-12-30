use std::sync::Arc;

use qcc_domain::{
    AgentCommand, Delta, EnvironmentState, EventPayload, InteractionId, InteractionRequest,
    InteractionResolution, Item, ItemShape, ItemStatus, LiveOutput, PermissionMode, ProjectId,
    ProviderId, Redactor, StoppedTask, Thread, ThreadEvent, ThreadStatus, TurnStatus, UserInput,
    WaitKind,
};

use crate::assembler::{DeltaAssembler, GrammarViolation};
use crate::live::{LiveOutputs, OutputUpdate};
use crate::mint::IdMint;
use crate::redact::Redaction;
use crate::timeline::Timeline;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EngineError {
    #[error("interaction {0} is not pending")]
    InteractionNotPending(InteractionId),
    #[error("{0}")]
    InvalidAnswer(String),
    #[error("the agent runs no task {0:?} now")]
    NoSuchTask(String),
    #[error("{0:?} cannot be stopped from qcc: its agent offers no way to")]
    CannotStop(String),
}

/// An answer the engine recorded.
#[derive(Debug, PartialEq)]
pub struct Resolved {
    /// The provider-side id the resolution has to be delivered with.
    pub request_id: String,
    /// The answer as it goes to the provider: a single question's `Selected` or
    /// `Text` becomes `Answers`.
    pub resolution: InteractionResolution,
    pub events: Vec<ThreadEvent>,
}

/// One thread: its projection, its assembler and its sequence counter.
///
/// Every method that changes the thread returns the events it produced, already
/// sequenced and folded into [`ThreadEngine::thread`]. The caller persists them.
pub struct ThreadEngine {
    thread: Thread,
    assembler: DeltaAssembler,
    timeline: Timeline,
    session_live: bool,
    failed: bool,
    /// Input was handed to the provider and its turn has not opened yet.
    awaiting_turn: bool,
    /// The last thing the agent waited on in the background ended, and it has not taken
    /// that up yet: the sequence number of the `thread/waits` event that said so.
    ended_wait: Option<u64>,
    redaction: Redaction,
    /// The slash commands the live session offers, once it said.
    session_commands: Option<Vec<AgentCommand>>,
    outputs: LiveOutputs,
    /// Of the tasks being stopped, those whose items completed: they ended by
    /// themselves before the stop got to them.
    ended_first: Vec<String>,
}

/// As long as a title from the first message may be: a title, not a paragraph.
const AGENT_TITLE_MAX_CHARS: usize = 200;

impl ThreadEngine {
    /// `thread` is the initial projection (`last_seq` 0).
    pub fn create(mut thread: Thread, mint: Box<dyn IdMint>, now: u64) -> (Self, Vec<ThreadEvent>) {
        thread.status = ThreadStatus::Idle;
        thread.last_seq = 0;
        thread.created_at = now;
        thread.updated_at = now;
        let created = EventPayload::ThreadCreated { thread: Box::new(thread.clone()) };
        let mut engine = Self {
            thread,
            assembler: DeltaAssembler::new(mint),
            timeline: Timeline::default(),
            session_live: false,
            failed: false,
            awaiting_turn: false,
            ended_wait: None,
            redaction: Redaction::default(),
            session_commands: None,
            outputs: LiveOutputs::default(),
            ended_first: Vec::new(),
        };
        let events = engine.emit(vec![created], now);
        (engine, events)
    }

    /// Rebuild an engine from a persisted thread after a restart.
    ///
    /// No provider session survives a restart, so whatever `history` left open is
    /// settled as interrupted. `history` may be empty when the thread is not active.
    pub fn recover<'a>(
        thread: Thread,
        history: impl IntoIterator<Item = &'a EventPayload>,
        mint: Box<dyn IdMint>,
        now: u64,
    ) -> (Self, Vec<ThreadEvent>) {
        let mut timeline = Timeline::default();
        for payload in history {
            // A journal written by an older build may violate today's grammar; the
            // fold is still the best description of what is open.
            let _ = timeline.apply(payload);
        }
        let failed = thread.status == ThreadStatus::Failed;
        let mut engine = Self {
            thread,
            assembler: DeltaAssembler::new(mint),
            timeline,
            session_live: false,
            failed,
            awaiting_turn: false,
            ended_wait: None,
            redaction: Redaction::default(),
            session_commands: None,
            outputs: LiveOutputs::default(),
            ended_first: Vec::new(),
        };
        let mut settlement: Vec<EventPayload> = engine
            .thread
            .stopping
            .iter()
            .map(|task| EventPayload::TaskStopFailed {
                task: task.clone(),
                message: "qcc was restarted meanwhile, and the agent's session ended".into(),
            })
            .collect();
        settlement.extend(engine.timeline.settlement(TurnStatus::Interrupted, None));
        // Whatever the agent waited on went with its session.
        if !engine.thread.waits.is_empty() {
            settlement.push(EventPayload::WaitsChanged { waits: Vec::new() });
        }
        // Nobody goes on making the directory of a review, and no message is going to
        // ask for it: say so, so that the user can try again.
        let unmade = engine.thread.review.is_some()
            && engine
                .thread
                .environment
                .as_ref()
                .is_some_and(|environment| environment.state == EnvironmentState::Pending);
        if unmade {
            let message = "qcc was restarted while the change was being fetched".to_owned();
            settlement.push(EventPayload::EnvironmentFailed { message: message.clone() });
            settlement.push(EventPayload::ProviderError { message });
            engine.failed = true;
        }
        let events = engine.emit(settlement, now);
        (engine, events)
    }

    pub fn thread(&self) -> &Thread {
        &self.thread
    }

    /// From now on, the values `redactor` knows appear in this thread's events as
    /// `[secret:NAME]`.
    pub fn set_redactor(&mut self, redactor: Arc<Redactor>) {
        self.redaction.set(redactor);
    }

    /// Whether a provider session is attached. Input for a thread without one has to
    /// start (or resume) a session first.
    pub fn session_live(&self) -> bool {
        self.session_live
    }

    /// The slash commands the live session offers, as it last said; `None` without a
    /// live session or before it said.
    pub fn session_commands(&self) -> Option<&[AgentCommand]> {
        self.session_commands.as_deref().filter(|_| self.session_live)
    }

    /// What the running items have printed so far.
    pub fn live_outputs(&self) -> Vec<LiveOutput> {
        self.outputs.snapshot()
    }

    /// What they printed since the last call: whoever follows the thread is told.
    pub fn take_output_updates(&mut self) -> Vec<OutputUpdate> {
        self.outputs.take_updates()
    }

    pub fn has_output_updates(&self) -> bool {
        self.outputs.has_updates()
    }

    pub fn take_violations(&mut self) -> Vec<GrammarViolation> {
        self.assembler.take_violations()
    }

    /// Whether a turn is running or about to: input was handed to the provider and
    /// its turn has not opened yet. New input has to be steered or queued.
    pub fn busy(&self) -> bool {
        self.turn_open() || self.awaiting_turn
    }

    /// Something the agent waited on in the background ended, no turn runs, and the one
    /// the agent takes it up in is still to open. An agent says first that the wait is
    /// over and starts the turn a moment later; between the two only this tells the
    /// thread from one that is done.
    ///
    /// The turn may never come (the user stopped the task, say), and nothing says so:
    /// the caller gives up on it with [`ThreadEngine::wake_missed`], which takes the
    /// number returned here.
    pub fn wake_due(&self) -> Option<u64> {
        let idle = self.session_live && !self.busy() && !self.thread.last_turn_cut_short();
        self.ended_wait.filter(|_| idle)
    }

    /// The turn [`ThreadEngine::wake_due`] told of did not open in time. Nothing changes
    /// when it did, or when another wait has ended since.
    pub fn wake_missed(&mut self, wake: u64) {
        self.ended_wait.take_if(|ended| *ended == wake);
    }

    pub fn turn_open(&self) -> bool {
        self.timeline.open_turn().is_some()
    }

    pub fn has_queued_input(&self) -> bool {
        !self.timeline.queued_inputs().is_empty()
    }

    /// A user message that starts a turn. The caller delivers it to the provider.
    pub fn submit_input(&mut self, input: UserInput, now: u64) -> Vec<ThreadEvent> {
        self.assembler.note_input();
        self.awaiting_turn = !self.turn_open();
        let UserInput { text, notes, attachments, origin } = input;
        let submitted = EventPayload::InputSubmitted {
            text,
            notes,
            attachments,
            steered: false,
            queue_id: None,
            origin,
        };
        self.emit(vec![submitted], now)
    }

    pub fn steer_input(&mut self, input: UserInput, now: u64) -> Vec<ThreadEvent> {
        let UserInput { text, notes, attachments, origin } = input;
        let submitted = EventPayload::InputSubmitted {
            text,
            notes,
            attachments,
            steered: true,
            queue_id: None,
            origin,
        };
        self.emit(vec![submitted], now)
    }

    pub fn queue_input(&mut self, input: UserInput, now: u64) -> Vec<ThreadEvent> {
        let queue_id = self.assembler.mint_queue_id();
        let UserInput { text, notes, attachments, origin } = input;
        let queued = EventPayload::InputQueued { queue_id, text, notes, attachments, origin };
        self.emit(vec![queued], now)
    }

    /// Take the oldest queued message off the queue if the thread can start a turn.
    /// Returns it for the caller to deliver, with `notes` added to its own: what
    /// qcc has to tell the agent now. One message per turn: the next one waits
    /// until this one's turn has come and gone.
    pub fn deliver_queued(
        &mut self,
        notes: &[String],
        now: u64,
    ) -> Option<(UserInput, Vec<ThreadEvent>)> {
        if self.busy() {
            return None;
        }
        let (queue_id, mut input) = self.timeline.queued_inputs().first().cloned()?;
        input.notes.extend_from_slice(notes);
        self.assembler.note_input();
        self.awaiting_turn = true;
        let submitted = EventPayload::InputSubmitted {
            text: input.text.clone(),
            notes: input.notes.clone(),
            attachments: input.attachments.clone(),
            steered: false,
            queue_id: Some(queue_id),
            origin: input.origin.clone(),
        };
        Some((input, self.emit(vec![submitted], now)))
    }

    pub fn drop_queued(&mut self, now: u64) -> Vec<ThreadEvent> {
        let dropped = self
            .timeline
            .queued_inputs()
            .iter()
            .map(|(queue_id, _)| EventPayload::InputDropped { queue_id: queue_id.clone() })
            .collect();
        self.emit(dropped, now)
    }

    /// Take one message off the queue before it is delivered. Returns the message as
    /// it was queued — text, notes and attachments — with the events that drop it,
    /// or `None` when nothing with that id is queued (it may have been delivered).
    pub fn unqueue(&mut self, queue_id: &str, now: u64) -> Option<(UserInput, Vec<ThreadEvent>)> {
        let (_, input) =
            self.timeline.queued_inputs().iter().find(|(id, _)| id == queue_id)?.clone();
        let dropped = EventPayload::InputDropped { queue_id: queue_id.to_owned() };
        Some((input, self.emit(vec![dropped], now)))
    }

    /// The provider was asked to compact the session's context, which it does in a
    /// turn of its own: until that turn has come and gone, input waits.
    pub fn compact_requested(&mut self) {
        self.assembler.note_input();
        self.awaiting_turn = !self.turn_open();
    }

    /// The provider refused the submitted input: no turn will open for it.
    pub fn input_rejected(&mut self) {
        self.awaiting_turn = false;
    }

    pub fn set_permission_mode(
        &mut self,
        permission_mode: Option<PermissionMode>,
        now: u64,
    ) -> Vec<ThreadEvent> {
        if self.thread.permission_mode == permission_mode {
            return Vec::new();
        }
        self.emit(vec![EventPayload::PermissionModeChanged { permission_mode }], now)
    }

    pub fn set_report_to_parent(&mut self, enabled: Option<bool>, now: u64) -> Vec<ThreadEvent> {
        if self.thread.report_to_parent == enabled {
            return Vec::new();
        }
        self.emit(vec![EventPayload::ReportToParentChanged { enabled }], now)
    }

    pub fn set_auto_resume(&mut self, enabled: Option<bool>, now: u64) -> Vec<ThreadEvent> {
        if self.thread.auto_resume == enabled {
            return Vec::new();
        }
        self.emit(vec![EventPayload::AutoResumeChanged { enabled }], now)
    }

    /// The thread waits for a usage limit to start over at `at`. The same wait again
    /// changes nothing.
    pub fn schedule_resume(&mut self, at: u64, window: String, now: u64) -> Vec<ThreadEvent> {
        let same = self.thread.pending_resume.as_ref().is_some_and(|p| p.at == at);
        if same {
            return Vec::new();
        }
        self.emit(vec![EventPayload::ResumeScheduled { at, window }], now)
    }

    pub fn cancel_resume(&mut self, now: u64) -> Vec<ThreadEvent> {
        if self.thread.pending_resume.is_none() {
            return Vec::new();
        }
        self.emit(vec![EventPayload::ResumeCancelled], now)
    }

    /// Go on with another agent, model or effort. The caller releases a live session
    /// first: all three are fixed when a session is constructed.
    pub fn set_agent(
        &mut self,
        provider: ProviderId,
        model: Option<String>,
        effort: Option<String>,
        now: u64,
    ) -> Vec<ThreadEvent> {
        let thread = &self.thread;
        if thread.provider == provider && thread.model == model && thread.effort == effort {
            return Vec::new();
        }
        self.emit(vec![EventPayload::AgentChanged { provider, model, effort }], now)
    }

    pub fn set_title(&mut self, title: String, now: u64) -> Vec<ThreadEvent> {
        if self.thread.title.as_deref() == Some(title.as_str()) {
            return Vec::new();
        }
        self.emit(vec![EventPayload::TitleChanged { title }], now)
    }

    pub fn set_project(&mut self, project: Option<ProjectId>, now: u64) -> Vec<ThreadEvent> {
        if self.thread.project == project {
            return Vec::new();
        }
        self.emit(vec![EventPayload::ProjectChanged { project }], now)
    }

    pub fn set_parent(
        &mut self,
        parent: Option<qcc_domain::ThreadId>,
        now: u64,
    ) -> Vec<ThreadEvent> {
        if self.thread.parent == parent {
            return Vec::new();
        }
        self.emit(vec![EventPayload::ParentChanged { parent }], now)
    }

    /// Record a step in the life of the thread's environment or of the thread
    /// itself (`environment/*`, `thread/archived`, `thread/reset`). These carry no
    /// timeline grammar.
    pub fn record(&mut self, payload: EventPayload, now: u64) -> Vec<ThreadEvent> {
        self.emit(vec![payload], now)
    }

    /// The working directory is there. Unless a session starts in it next, which settles
    /// how the thread is, an earlier failure to make it is over.
    pub fn environment_ready(
        &mut self,
        cwd: String,
        session_starts: bool,
        now: u64,
    ) -> Vec<ThreadEvent> {
        if !session_starts && !self.session_live {
            self.failed = false;
        }
        self.emit(vec![EventPayload::EnvironmentReady { cwd }], now)
    }

    pub fn session_started(
        &mut self,
        provider_session: Option<String>,
        resumed: bool,
        now: u64,
    ) -> Vec<ThreadEvent> {
        self.session_live = true;
        self.failed = false;
        self.emit(vec![EventPayload::SessionStarted { provider_session, resumed }], now)
    }

    /// The provider session could not start or died: record why, settle open work as
    /// failed and mark the thread failed until a session starts again.
    pub fn session_failed(&mut self, message: String, now: u64) -> Vec<ThreadEvent> {
        self.session_live = false;
        self.failed = true;
        self.awaiting_turn = false;
        let mut payloads = vec![EventPayload::ProviderError { message: message.clone() }];
        self.assembler.settle_session(TurnStatus::Failed, Some(message), &mut payloads);
        self.emit(payloads, now)
    }

    pub fn apply_deltas(
        &mut self,
        deltas: impl IntoIterator<Item = Delta>,
        now: u64,
    ) -> Vec<ThreadEvent> {
        let mut payloads = Vec::new();
        // What the batch has made of the MCP servers so far; reported whole.
        let mut mcp = self.thread.mcp_servers.clone();
        let mut waits = self.thread.waits.clone();
        for delta in deltas {
            match delta {
                Delta::McpStatus { server } => {
                    match mcp.iter_mut().find(|known| known.name == server.name) {
                        Some(known) if *known == server => continue,
                        Some(known) => *known = server,
                        None => mcp.push(server),
                    }
                    payloads.push(EventPayload::McpServersChanged { servers: mcp.clone() });
                }
                Delta::McpRemoved { name } => {
                    let before = mcp.len();
                    mcp.retain(|known| known.name != name);
                    if mcp.len() != before {
                        payloads.push(EventPayload::McpServersChanged { servers: mcp.clone() });
                    }
                }
                Delta::Waits { waits: reported } => {
                    let reported: Vec<_> =
                        reported.into_iter().map(|report| report.resolve(&waits, now)).collect();
                    if reported != waits {
                        waits.clone_from(&reported);
                        payloads.push(EventPayload::WaitsChanged { waits: reported });
                    }
                }
                Delta::TaskStopFailed { id, message } => {
                    if let Some(task) = self.stopping(&id) {
                        payloads.push(EventPayload::TaskStopFailed { task, message });
                    }
                }
                Delta::SessionTitle { title } => {
                    let title: String = title.trim().chars().take(AGENT_TITLE_MAX_CHARS).collect();
                    let title = title.trim_end().to_owned();
                    if !title.is_empty()
                        && !self.thread.named
                        && self.thread.title.as_deref() != Some(title.as_str())
                    {
                        payloads.push(EventPayload::SessionTitled { title });
                    }
                }
                Delta::SessionModel { model, effort } => {
                    if (&self.thread.session_model, &self.thread.session_effort)
                        != (&model, &effort)
                    {
                        payloads.push(EventPayload::SessionModelChanged { model, effort });
                    }
                }
                Delta::ItemOutputDelta { key, text } => {
                    if let Some(item) = self.assembler.printing_item(&key) {
                        self.outputs.push(item, self.redaction.output(item, &text), now);
                    }
                }
                Delta::SessionCommands { commands } => self.session_commands = Some(commands),
                Delta::SessionReset => {
                    self.session_commands = None;
                    // The servers of the old session say nothing about the new one.
                    if !mcp.is_empty() {
                        mcp.clear();
                        payloads.push(EventPayload::McpServersChanged { servers: Vec::new() });
                    }
                    payloads.extend(self.assembler.apply(Delta::SessionReset));
                }
                delta => {
                    for payload in self.assembler.apply(delta) {
                        // An item whose task is known from the start starts with it.
                        if let EventPayload::ItemTaskChanged { item_id, task } = &payload
                            && let Some(EventPayload::ItemStarted { item, .. }) =
                                payloads.last_mut()
                            && item.id == *item_id
                        {
                            item.task = Some(task.clone());
                        } else {
                            payloads.push(payload);
                        }
                    }
                }
            }
        }
        if payloads.iter().any(|p| matches!(p, EventPayload::SessionEnded { .. })) {
            self.session_live = false;
            self.awaiting_turn = false;
        }
        self.emit(payloads, now)
    }

    /// The user wants a task the agent runs stopped. Nothing to journal when that is
    /// under way already. The caller asks the provider; the engine tells by the
    /// task's item and wait when it is done.
    pub fn stop_task(&mut self, id: &str, now: u64) -> Result<Vec<ThreadEvent>, EngineError> {
        if self.stopping(id).is_some() {
            return Ok(Vec::new());
        }
        let (task, can_stop) =
            self.running_task(id).ok_or_else(|| EngineError::NoSuchTask(id.to_owned()))?;
        if !can_stop {
            return Err(EngineError::CannotStop(task.label));
        }
        Ok(self.emit(vec![EventPayload::TaskStopping { task }], now))
    }

    pub fn task_stop_failed(&mut self, id: &str, message: String, now: u64) -> Vec<ThreadEvent> {
        self.apply_deltas([Delta::TaskStopFailed { id: id.to_owned(), message }], now)
    }

    fn stopping(&self, id: &str) -> Option<StoppedTask> {
        self.thread.stopping.iter().find(|task| task.id == id).cloned()
    }

    /// A task as it runs now, and whether it can be stopped.
    fn running_task(&self, id: &str) -> Option<(StoppedTask, bool)> {
        let item = self.timeline.item_of_task(id);
        let wait = self.thread.waits.iter().find(|wait| wait.id == id);
        if item.is_none() && wait.is_none() {
            return None;
        }
        let own = item.map(|item| describe_task(&item.shape));
        let kind = wait.map(|wait| wait.kind).or(own.as_ref().map(|(kind, _)| *kind));
        let label = match (own, wait) {
            // A command says more than what the agent calls it.
            (Some((WaitKind::Command, command)), _) => command,
            (_, Some(wait)) => wait.label.clone(),
            (Some((_, name)), None) => name,
            (None, None) => String::new(),
        };
        let task = StoppedTask {
            id: id.to_owned(),
            kind: kind.unwrap_or(WaitKind::Other),
            label,
            item_id: item.map(|item| item.id.clone()),
            background: wait.is_some() || item.is_some_and(Item::in_background),
        };
        let can_stop = wait.is_some_and(|wait| wait.can_stop)
            || item.and_then(|item| item.task.as_ref()).is_some_and(|task| task.can_stop);
        Some((task, can_stop))
    }

    /// The tasks being stopped that run no more.
    fn settled_stops(&mut self) -> Vec<EventPayload> {
        let over: Vec<StoppedTask> = self
            .thread
            .stopping
            .iter()
            .filter(|task| self.running_task(&task.id).is_none())
            .cloned()
            .collect();
        over.into_iter()
            .map(|task| {
                if self.ended_first.contains(&task.id) {
                    let message = "it had ended before it could be stopped".to_owned();
                    EventPayload::TaskStopFailed { task, message }
                } else {
                    EventPayload::TaskStopped { task }
                }
            })
            .collect()
    }

    pub fn set_mcp_disabled(&mut self, disabled: Vec<String>, now: u64) -> Vec<ThreadEvent> {
        let disabled = sorted(disabled);
        if disabled == self.thread.mcp_disabled {
            return Vec::new();
        }
        self.emit(vec![EventPayload::McpDisabledChanged { disabled }], now)
    }

    /// The skills the thread takes beyond, and leaves out of, what every session gets.
    pub fn set_skills(
        &mut self,
        enabled: Vec<String>,
        disabled: Vec<String>,
        now: u64,
    ) -> Vec<ThreadEvent> {
        let (enabled, disabled) = (sorted(enabled), sorted(disabled));
        if enabled == self.thread.skills_enabled && disabled == self.thread.skills_disabled {
            return Vec::new();
        }
        self.emit(vec![EventPayload::SkillsChanged { enabled, disabled }], now)
    }

    /// Ask the user something on the core's own behalf (see
    /// [`DeltaAssembler::own_interaction`]).
    ///
    /// [`DeltaAssembler::own_interaction`]: crate::DeltaAssembler::own_interaction
    pub fn request_interaction(
        &mut self,
        request: InteractionRequest,
        now: u64,
    ) -> (InteractionId, Vec<ThreadEvent>) {
        let payload = self.assembler.own_interaction(request);
        let EventPayload::InteractionRequested { interaction_id, .. } = &payload else {
            unreachable!("own_interaction makes a request");
        };
        let id = interaction_id.clone();
        (id, self.emit(vec![payload], now))
    }

    /// Record the user's answer, checked against what was asked (see
    /// [`InteractionRequest::accept`]).
    pub fn resolve_interaction(
        &mut self,
        interaction_id: InteractionId,
        resolution: InteractionResolution,
        now: u64,
    ) -> Result<Resolved, EngineError> {
        let request = self
            .assembler
            .pending_request(&interaction_id)
            .ok_or_else(|| EngineError::InteractionNotPending(interaction_id.clone()))?;
        let resolution = request.accept(resolution).map_err(EngineError::InvalidAnswer)?;
        let request_id = self
            .assembler
            .take_interaction(&interaction_id)
            .ok_or_else(|| EngineError::InteractionNotPending(interaction_id.clone()))?;
        let resolved =
            EventPayload::InteractionResolved { interaction_id, resolution: resolution.clone() };
        let events = self.emit(vec![resolved], now);
        Ok(Resolved { request_id, resolution, events })
    }

    /// Settle whatever is still open as interrupted. The backstop after a provider was
    /// asked to interrupt: a bridge that already settled its turn makes this a no-op.
    pub fn force_settle(&mut self, now: u64) -> Vec<ThreadEvent> {
        let mut payloads = Vec::new();
        self.assembler.settle(TurnStatus::Interrupted, None, &mut payloads);
        self.emit(payloads, now)
    }

    pub fn session_released(&mut self, reason: Option<String>, now: u64) -> Vec<ThreadEvent> {
        if !self.session_live {
            return Vec::new();
        }
        self.apply_deltas([Delta::SessionEnded { reason }], now)
    }

    fn emit(&mut self, payloads: Vec<EventPayload>, now: u64) -> Vec<ThreadEvent> {
        let mut events = Vec::with_capacity(payloads.len() + 1);
        for mut payload in payloads {
            if let EventPayload::ItemCompleted { item, .. } = &mut payload {
                if let Some(printed) = self.outputs.remove(&item.id) {
                    keep_printed(item, printed);
                }
                if item.status == ItemStatus::Completed
                    && let Some(task) = &item.task
                    && self.stopping(&task.id).is_some()
                {
                    self.ended_first.push(task.id.clone());
                }
            }
            let payload = self.redaction.payload(payload);
            let applied = self.timeline.apply(&payload);
            debug_assert!(applied.is_ok(), "assembler broke the timeline grammar: {applied:?}");
            match &payload {
                EventPayload::TurnStarted { .. } => {
                    self.awaiting_turn = false;
                    self.ended_wait = None;
                }
                // Within a turn the agent hears of an ended wait along with the result of a
                // tool. Its words alone may be the answer it was at already.
                EventPayload::ItemStarted { item, .. }
                | EventPayload::ItemCompleted { item, .. }
                    if item.parent.is_none() && !item.shape.is_text() && !item.in_background() =>
                {
                    self.ended_wait = None;
                }
                EventPayload::SessionStarted { .. } => self.ended_wait = None,
                _ => {}
            }
            let awaited = self.thread.awaits_background();
            let waits_changed = matches!(payload, EventPayload::WaitsChanged { .. });
            self.push(payload, now, &mut events);
            if waits_changed && awaited && !self.thread.awaits_background() {
                self.ended_wait = Some(self.thread.last_seq);
            }
        }
        for payload in self.settled_stops() {
            self.push(payload, now, &mut events);
        }
        if self.thread.stopping.is_empty() {
            self.ended_first.clear();
        }
        let status = if self.timeline.open_turn().is_some() {
            ThreadStatus::Active
        } else if self.failed {
            ThreadStatus::Failed
        } else {
            ThreadStatus::Idle
        };
        if status != self.thread.status {
            self.push(EventPayload::ThreadStatusChanged { status }, now, &mut events);
        }
        events
    }

    fn push(&mut self, payload: EventPayload, now: u64, events: &mut Vec<ThreadEvent>) {
        let event = ThreadEvent {
            thread_id: self.thread.id.clone(),
            seq: self.thread.last_seq + 1,
            ts: now,
            payload,
        };
        self.thread.apply(&event);
        events.push(event);
    }
}

/// What kind of task an item is, and what it is called.
fn describe_task(shape: &ItemShape) -> (WaitKind, String) {
    match shape {
        ItemShape::Command { command, .. } => (WaitKind::Command, command.trim().to_owned()),
        ItemShape::Tool { subagent: Some(agent), .. } => {
            (WaitKind::Agent, agent.description.clone())
        }
        ItemShape::Tool { name, input, .. } => {
            let said = input.get("description").and_then(serde_json::Value::as_str);
            (WaitKind::Other, said.unwrap_or(name).to_owned())
        }
        _ => (WaitKind::Other, String::new()),
    }
}

/// Names sorted and without repeats, as the thread keeps its lists.
pub(crate) fn sorted(mut names: Vec<String>) -> Vec<String> {
    names.sort();
    names.dedup();
    names
}

/// An item that ends without saying its output, as one cut off by the end of its session,
/// keeps what it printed as far as it was followed.
fn keep_printed(item: &mut Item, printed: String) {
    if let ItemShape::Command { output, .. } | ItemShape::Tool { output, .. } = &mut item.shape
        && output.is_none()
    {
        *output = Some(printed);
    }
}

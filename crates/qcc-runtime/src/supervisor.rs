use std::collections::HashMap;
use std::sync::Arc;

use qcc_domain::{
    AutomationId, EventPayload, ForkOrigin, PermissionMode, ProjectId, ProviderId, Redactor,
    Thread, ThreadEnvironment, ThreadEvent, ThreadId, ThreadStatus, ThreadUsage,
};

use crate::engine::{ThreadEngine, sorted};
use crate::mint::IdMint;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SupervisorError {
    #[error("thread {0} does not exist")]
    UnknownThread(ThreadId),
    #[error("thread {0} already exists")]
    ThreadExists(ThreadId),
}

pub struct NewThread {
    pub id: ThreadId,
    pub provider: ProviderId,
    pub cwd: String,
    pub environment: Option<ThreadEnvironment>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub parent: Option<ThreadId>,
    pub project: Option<ProjectId>,
    pub permission_mode: Option<PermissionMode>,
    /// Skills offered on request it gets, and skills of every session it goes without.
    pub skills_enabled: Vec<String>,
    pub skills_disabled: Vec<String>,
    pub started_by: Option<ThreadId>,
    pub hidden: bool,
    pub automation: Option<AutomationId>,
    /// The turn of another thread this one goes on from.
    pub fork: Option<ForkStart>,
}

/// What a forked thread starts from: the provider session of the turn it was forked
/// from, and the point in it.
pub struct ForkStart {
    pub origin: ForkOrigin,
    pub provider_session: String,
    pub point: String,
}

impl NewThread {
    pub fn into_thread(self, now: u64) -> Thread {
        let (forked_from, provider_session, fork_at) = match self.fork {
            Some(fork) => (Some(fork.origin), Some(fork.provider_session), Some(fork.point)),
            None => (None, None, None),
        };
        Thread {
            id: self.id,
            provider: self.provider,
            cwd: self.cwd,
            environment: self.environment,
            model: self.model,
            effort: self.effort,
            session_model: None,
            session_effort: None,
            parent: self.parent,
            started_by: self.started_by,
            hidden: self.hidden,
            automation: self.automation,
            project: self.project,
            permission_mode: self.permission_mode,
            auto_resume: None,
            report_to_parent: None,
            pending_resume: None,
            title: None,
            named: false,
            status: ThreadStatus::Idle,
            provider_session,
            created_at: now,
            updated_at: now,
            last_seq: 0,
            queued_inputs: 0,
            pending_interactions: Vec::new(),
            mcp_servers: Vec::new(),
            mcp_disabled: Vec::new(),
            skills_enabled: sorted(self.skills_enabled),
            skills_disabled: sorted(self.skills_disabled),
            conversations: 0,
            activity: None,
            todos: Vec::new(),
            waits: Vec::new(),
            stopping: Vec::new(),
            stopped: Vec::new(),
            turn_started_at: None,
            last_turn_status: None,
            last_turn_at: None,
            usage: ThreadUsage::default(),
            context: None,
            archived: false,
            handover: false,
            forked_from,
            fork_at,
            review: None,
            question: None,
            prereview: None,
            review_comments: Vec::new(),
            review_submission: None,
        }
    }
}

pub struct Supervisor {
    engines: HashMap<ThreadId, ThreadEngine>,
    mint: Box<dyn Fn() -> Box<dyn IdMint> + Send>,
    redactor: Arc<Redactor>,
}

impl Supervisor {
    /// `mint` makes the id source of each thread's assembler.
    pub fn new(mint: impl Fn() -> Box<dyn IdMint> + Send + 'static) -> Self {
        Self { engines: HashMap::new(), mint: Box::new(mint), redactor: Arc::default() }
    }

    pub fn create(
        &mut self,
        new: NewThread,
        now: u64,
    ) -> Result<Vec<ThreadEvent>, SupervisorError> {
        if self.engines.contains_key(&new.id) {
            return Err(SupervisorError::ThreadExists(new.id));
        }
        let id = new.id.clone();
        let (mut engine, events) = ThreadEngine::create(new.into_thread(now), (self.mint)(), now);
        engine.set_redactor(self.redactor.clone());
        self.engines.insert(id, engine);
        Ok(events)
    }

    pub fn recover<'a>(
        &mut self,
        thread: Thread,
        history: impl IntoIterator<Item = &'a EventPayload>,
        now: u64,
    ) -> Vec<ThreadEvent> {
        let id = thread.id.clone();
        let (mut engine, events) = ThreadEngine::recover(thread, history, (self.mint)(), now);
        engine.set_redactor(self.redactor.clone());
        self.engines.insert(id, engine);
        events
    }

    /// Secret values every thread's events are to be cleared of, from now on.
    pub fn set_redactor(&mut self, redactor: Redactor) {
        self.redactor = Arc::new(redactor);
        for engine in self.engines.values_mut() {
            engine.set_redactor(self.redactor.clone());
        }
    }

    pub fn thread(&self, id: &ThreadId) -> Option<&Thread> {
        self.engines.get(id).map(ThreadEngine::thread)
    }

    pub fn threads(&self) -> impl Iterator<Item = &Thread> {
        self.engines.values().map(ThreadEngine::thread)
    }

    pub fn engine_ref(&self, id: &ThreadId) -> Option<&ThreadEngine> {
        self.engines.get(id)
    }

    pub fn engine(&mut self, id: &ThreadId) -> Result<&mut ThreadEngine, SupervisorError> {
        self.engines.get_mut(id).ok_or_else(|| SupervisorError::UnknownThread(id.clone()))
    }
}

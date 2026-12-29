use std::collections::{BTreeMap, HashSet};

use qcc_domain::{
    EventPayload, InteractionId, InteractionResolution, Item, ItemId, ItemStatus, TurnId,
    TurnStatus, UserInput,
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TimelineViolation {
    #[error("turn {0} started while turn {1} is open")]
    TurnWhileTurnOpen(TurnId, TurnId),
    #[error("turn id {0} was used before")]
    TurnIdReused(TurnId),
    #[error("turn {0} completed but it is not the open turn")]
    TurnNotOpen(TurnId),
    #[error("turn {0} completed with item {1} still open")]
    TurnCompletedWithOpenItem(TurnId, ItemId),
    #[error("turn {0} completed with interaction {1} still pending")]
    TurnCompletedWithPendingInteraction(TurnId, InteractionId),
    #[error("item {0} refers to turn {1}, which is not its turn")]
    ItemOutsideTurn(ItemId, TurnId),
    #[error("item {0} started while it is already open")]
    ItemAlreadyOpen(ItemId),
    #[error("item {0} started in a non-pending state")]
    ItemStartedSettled(ItemId),
    #[error("event for item {0}, which no item/started opened")]
    ItemNotOpen(ItemId),
    #[error("item {0} completed in a pending state")]
    ItemCompletedPending(ItemId),
    #[error("interaction {0} requested twice")]
    InteractionRequestedTwice(InteractionId),
    #[error("interaction {0} resolved but it is not pending")]
    InteractionNotPending(InteractionId),
    #[error("queued input {0} delivered or dropped but it is not queued")]
    InputNotQueued(String),
}

/// What is open on a thread right now: the fold of its events.
///
/// The assembler's output always satisfies this grammar; the checker exists so tests,
/// the conformance kit and crash recovery can rely on the same rules.
#[derive(Debug, Default, Clone)]
pub struct Timeline {
    open_turn: Option<TurnId>,
    /// Each with its turn: a sub-agent's step may be open in a turn that ended.
    open_items: BTreeMap<u64, (TurnId, Item)>,
    next_item_ordinal: u64,
    pending_interactions: Vec<InteractionId>,
    seen_turns: HashSet<TurnId>,
    /// Inputs waiting for the running turn to end: `(queue id, input)`, oldest first.
    queued: Vec<(String, UserInput)>,
}

impl Timeline {
    pub fn open_turn(&self) -> Option<&TurnId> {
        self.open_turn.as_ref()
    }

    pub fn pending_interactions(&self) -> &[InteractionId] {
        &self.pending_interactions
    }

    /// The open item the agent runs as the task `id`.
    pub fn item_of_task(&self, id: &str) -> Option<&Item> {
        self.open_items
            .values()
            .map(|(_, item)| item)
            .find(|item| item.task.as_ref().is_some_and(|task| task.id == id))
    }

    pub fn queued_inputs(&self) -> &[(String, UserInput)] {
        &self.queued
    }

    /// Apply one event. A violating event is still applied on a best-effort basis so
    /// that the fold stays usable for recovery.
    pub fn apply(&mut self, payload: &EventPayload) -> Result<(), TimelineViolation> {
        match payload {
            EventPayload::TurnStarted { turn_id } => {
                let fresh = self.seen_turns.insert(turn_id.clone());
                let previous = self.open_turn.replace(turn_id.clone());
                if let Some(previous) = previous {
                    return Err(TimelineViolation::TurnWhileTurnOpen(turn_id.clone(), previous));
                }
                if !fresh {
                    return Err(TimelineViolation::TurnIdReused(turn_id.clone()));
                }
                Ok(())
            }
            EventPayload::TurnCompleted { turn_id, .. } => {
                if self.open_turn.as_ref() != Some(turn_id) {
                    return Err(TimelineViolation::TurnNotOpen(turn_id.clone()));
                }
                self.open_turn = None;
                let outliving = detached(self.open_items.values().map(|(_, item)| item));
                let open_item = self
                    .open_items
                    .values()
                    .find(|(_, item)| !outliving.contains(&item.id))
                    .map(|(_, item)| item.id.clone());
                let pending = self.pending_interactions.first().cloned();
                self.open_items.retain(|_, (_, item)| outliving.contains(&item.id));
                self.pending_interactions.clear();
                if let Some(item_id) = open_item {
                    return Err(TimelineViolation::TurnCompletedWithOpenItem(
                        turn_id.clone(),
                        item_id,
                    ));
                }
                if let Some(interaction_id) = pending {
                    return Err(TimelineViolation::TurnCompletedWithPendingInteraction(
                        turn_id.clone(),
                        interaction_id,
                    ));
                }
                Ok(())
            }
            EventPayload::ItemStarted { turn_id, item } => {
                // A sub-agent's step joins its parent's turn, which may have ended.
                let in_turn = if item.parent.is_some() {
                    self.seen_turns.contains(turn_id)
                } else {
                    self.open_turn.as_ref() == Some(turn_id)
                };
                if !in_turn {
                    return Err(TimelineViolation::ItemOutsideTurn(
                        item.id.clone(),
                        turn_id.clone(),
                    ));
                }
                if self.ordinal_of(&item.id).is_some() {
                    return Err(TimelineViolation::ItemAlreadyOpen(item.id.clone()));
                }
                self.open_items.insert(self.next_item_ordinal, (turn_id.clone(), item.clone()));
                self.next_item_ordinal += 1;
                if item.status != ItemStatus::Pending {
                    return Err(TimelineViolation::ItemStartedSettled(item.id.clone()));
                }
                Ok(())
            }
            EventPayload::ItemTextDelta { item_id, text } => {
                let ordinal = self
                    .ordinal_of(item_id)
                    .ok_or_else(|| TimelineViolation::ItemNotOpen(item_id.clone()))?;
                if let Some((_, item)) = self.open_items.get_mut(&ordinal)
                    && let Some(buffer) = item.shape.text_mut()
                {
                    buffer.push_str(text);
                }
                Ok(())
            }
            EventPayload::ItemTaskChanged { item_id, task } => {
                let ordinal = self
                    .ordinal_of(item_id)
                    .ok_or_else(|| TimelineViolation::ItemNotOpen(item_id.clone()))?;
                if let Some((_, item)) = self.open_items.get_mut(&ordinal) {
                    item.task = Some(task.clone());
                }
                Ok(())
            }
            EventPayload::ItemCompleted { turn_id, item } => {
                let ordinal = self
                    .ordinal_of(&item.id)
                    .ok_or_else(|| TimelineViolation::ItemNotOpen(item.id.clone()))?;
                let (started_in, _) =
                    self.open_items.remove(&ordinal).expect("found by its ordinal");
                if &started_in != turn_id {
                    return Err(TimelineViolation::ItemOutsideTurn(
                        item.id.clone(),
                        turn_id.clone(),
                    ));
                }
                if item.status == ItemStatus::Pending {
                    return Err(TimelineViolation::ItemCompletedPending(item.id.clone()));
                }
                Ok(())
            }
            EventPayload::InteractionRequested { interaction_id, .. } => {
                if self.pending_interactions.contains(interaction_id) {
                    return Err(TimelineViolation::InteractionRequestedTwice(
                        interaction_id.clone(),
                    ));
                }
                self.pending_interactions.push(interaction_id.clone());
                Ok(())
            }
            EventPayload::InteractionResolved { interaction_id, .. } => {
                let before = self.pending_interactions.len();
                self.pending_interactions.retain(|id| id != interaction_id);
                if self.pending_interactions.len() == before {
                    return Err(TimelineViolation::InteractionNotPending(interaction_id.clone()));
                }
                Ok(())
            }
            EventPayload::InputQueued { queue_id, text, notes, attachments, origin } => {
                let input = UserInput {
                    text: text.clone(),
                    notes: notes.clone(),
                    attachments: attachments.clone(),
                    origin: origin.clone(),
                };
                self.queued.push((queue_id.clone(), input));
                Ok(())
            }
            EventPayload::InputSubmitted { queue_id: Some(queue_id), .. }
            | EventPayload::InputDropped { queue_id } => {
                let before = self.queued.len();
                self.queued.retain(|(id, _)| id != queue_id);
                if self.queued.len() == before {
                    return Err(TimelineViolation::InputNotQueued(queue_id.clone()));
                }
                Ok(())
            }
            EventPayload::ThreadCreated { .. }
            | EventPayload::ThreadArchived
            | EventPayload::EnvironmentAttached { .. }
            | EventPayload::EnvironmentDetached { .. }
            | EventPayload::EnvironmentPreparing
            | EventPayload::EnvironmentCloning
            | EventPayload::EnvironmentReady { .. }
            | EventPayload::EnvironmentFailed { .. }
            | EventPayload::EnvironmentRemoved
            | EventPayload::CheckpointSaved { .. }
            | EventPayload::PermissionModeChanged { .. }
            | EventPayload::ResumeScheduled { .. }
            | EventPayload::ResumeCancelled
            | EventPayload::AutoResumeChanged { .. }
            | EventPayload::ReportToParentChanged { .. }
            | EventPayload::AgentChanged { .. }
            | EventPayload::ProjectChanged { .. }
            | EventPayload::ParentChanged { .. }
            | EventPayload::TitleChanged { .. }
            | EventPayload::SessionTitled { .. }
            | EventPayload::SessionModelChanged { .. }
            | EventPayload::ThreadStatusChanged { .. }
            | EventPayload::SessionStarted { .. }
            | EventPayload::SessionIdentified { .. }
            | EventPayload::SessionEnded { .. }
            | EventPayload::InputSubmitted { .. }
            | EventPayload::UsageUpdated { .. }
            | EventPayload::McpServersChanged { .. }
            | EventPayload::WaitsChanged { .. }
            | EventPayload::TaskStopping { .. }
            | EventPayload::TaskStopped { .. }
            | EventPayload::TaskStopFailed { .. }
            | EventPayload::McpDisabledChanged { .. }
            | EventPayload::SkillsChanged { .. }
            | EventPayload::ReviewAttached { .. }
            | EventPayload::ReviewFileViewed { .. }
            | EventPayload::ReviewEnded { .. }
            | EventPayload::QuestionChanged { .. }
            | EventPayload::ReviewCommentChanged { .. }
            | EventPayload::ReviewSubmissionChanged { .. }
            | EventPayload::PrereviewChanged { .. }
            | EventPayload::PrereviewReported { .. }
            | EventPayload::FindingsAdded { .. }
            | EventPayload::ReviewApproved { .. }
            | EventPayload::FindingDismissed { .. }
            | EventPayload::FindingsHidden { .. }
            | EventPayload::ContextCompacted { .. }
            | EventPayload::ContextUsageUpdated { .. }
            | EventPayload::ConversationReset
            | EventPayload::ThreadRewound { .. }
            | EventPayload::RewindUndone { .. }
            | EventPayload::ProviderError { .. }
            | EventPayload::ProviderWarning { .. }
            | EventPayload::ProviderUnhandled { .. } => Ok(()),
        }
    }

    /// Check a whole timeline; returns every violation with the index of its event.
    pub fn check<'a>(
        payloads: impl IntoIterator<Item = &'a EventPayload>,
    ) -> Vec<(usize, TimelineViolation)> {
        let mut timeline = Self::default();
        payloads
            .into_iter()
            .enumerate()
            .filter_map(|(index, payload)| timeline.apply(payload).err().map(|v| (index, v)))
            .collect()
    }

    /// Events that close everything still open: pending interactions are cancelled,
    /// open items and the open turn are settled with `status`.
    ///
    /// Used when the owner of the open work is gone (daemon restart, dead provider).
    pub fn settlement(&self, status: TurnStatus, error: Option<String>) -> Vec<EventPayload> {
        let mut events = Vec::new();
        for interaction_id in &self.pending_interactions {
            events.push(EventPayload::InteractionResolved {
                interaction_id: interaction_id.clone(),
                resolution: InteractionResolution::Cancelled,
            });
        }
        // Sub-agents that outlived their turn are gone with the owner as well.
        for (turn_id, item) in self.open_items.values() {
            let mut item = item.clone();
            let turn_status = if Some(turn_id) == self.open_turn.as_ref() {
                status
            } else {
                TurnStatus::Interrupted
            };
            item.status = settled_item_status(&item, turn_status);
            events.push(EventPayload::ItemCompleted { turn_id: turn_id.clone(), item });
        }
        if let Some(turn_id) = self.open_turn.clone() {
            events.push(EventPayload::TurnCompleted { turn_id, status, error, point: None });
        }
        events
    }

    fn ordinal_of(&self, item_id: &ItemId) -> Option<u64> {
        self.open_items
            .iter()
            .find(|(_, (_, item))| &item.id == item_id)
            .map(|(ordinal, _)| *ordinal)
    }
}

/// The open items a turn's end leaves open: what runs in the background, sub-agent steps whose parent call is no
/// longer open (it settled while its sub-agent went on in the background), and the
/// steps under those.
pub(crate) fn detached<'a>(open: impl Iterator<Item = &'a Item>) -> HashSet<ItemId> {
    let open: Vec<&Item> = open.collect();
    let mut attached: HashSet<&ItemId> = open
        .iter()
        .filter(|item| item.parent.is_none() && !item.in_background())
        .map(|item| &item.id)
        .collect();
    loop {
        let before = attached.len();
        for item in &open {
            if item.parent.as_ref().is_some_and(|parent| attached.contains(parent)) {
                attached.insert(&item.id);
            }
        }
        if attached.len() == before {
            break;
        }
    }
    open.iter()
        .filter(|item| item.in_background() || !attached.contains(&item.id))
        .map(|item| item.id.clone())
        .collect()
}

/// Status of an item its bridge left open when the turn settled. Streamed text keeps
/// what it received; anything else did not finish unless the turn itself completed.
pub(crate) fn settled_item_status(item: &Item, turn: TurnStatus) -> ItemStatus {
    if item.shape.is_text() {
        return ItemStatus::Completed;
    }
    match turn {
        TurnStatus::Completed => ItemStatus::Completed,
        TurnStatus::Failed => ItemStatus::Failed,
        TurnStatus::Interrupted => ItemStatus::Interrupted,
    }
}

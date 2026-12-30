use std::collections::HashMap;

use qcc_domain::{
    Delta, EventPayload, InteractionId, InteractionRequest, InteractionResolution, Item, ItemId,
    ItemKey, ItemStatus, TurnId, TurnStatus,
};

use crate::mint::IdMint;
use crate::timeline::{detached, settled_item_status};

/// A delta the grammar does not allow in the current state. The delta is dropped before
/// any state changes; the violation is reported so a broken bridge is visible.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GrammarViolation {
    #[error("turn.open while a turn is open")]
    TurnAlreadyOpen,
    #[error("turn.boundary with no turn open")]
    BoundaryWithoutTurn,
    #[error("{0} with no turn open")]
    NoOpenTurn(&'static str),
    #[error("item.open for {0:?}, which is already open")]
    ItemAlreadyOpen(ItemKey),
    #[error("text stream delta for {0:?}, which is not a text item")]
    NotATextItem(ItemKey),
    #[error("item.close for {0:?} with a pending status")]
    CloseWithPendingStatus(ItemKey),
    #[error("interaction.request {0:?} is already pending")]
    InteractionAlreadyPending(String),
}

struct OpenItem {
    key: ItemKey,
    /// The parent's key, for a sub-agent's step.
    parent: Option<ItemKey>,
    turn: TurnId,
    item: Item,
}

/// Where an item goes: its turn, and its parent if a sub-agent's call owns it.
struct Place {
    turn: TurnId,
    parent: Option<(ItemKey, ItemId)>,
}

struct PendingInteraction {
    id: InteractionId,
    request_id: String,
    /// What was asked: an answer is checked against it.
    request: InteractionRequest,
}

/// Consumes a bridge's deltas and constructs canonical event payloads.
///
/// Invariants it owns:
///
/// * turn, item and interaction ids are minted here and nowhere else;
/// * only `turn.open` and a claiming `turn.boundary` open a turn;
/// * every item's first event is `item/started` and it settles exactly once;
/// * when a turn settles, nothing stays open underneath it, except the steps of a
///   sub-agent whose call already settled and what the agent runs in the
///   background: they settle on their own or with the session.
pub struct DeltaAssembler {
    mint: Box<dyn IdMint>,
    turn: Option<TurnId>,
    open: Vec<OpenItem>,
    /// Provider-named items that already settled in this provider session, with
    /// their turn: repeated closes are deduplicated, an explicit reopen reuses the
    /// id, and a sub-agent's later steps find their parent.
    settled: HashMap<String, (ItemId, TurnId)>,
    /// Input was submitted and no turn has opened since.
    input_pending: bool,
    interactions: Vec<PendingInteraction>,
    violations: Vec<GrammarViolation>,
}

impl DeltaAssembler {
    pub fn new(mint: Box<dyn IdMint>) -> Self {
        Self {
            mint,
            turn: None,
            open: Vec::new(),
            settled: HashMap::new(),
            input_pending: false,
            interactions: Vec::new(),
            violations: Vec::new(),
        }
    }

    /// Record that user input was handed to the provider. A later claiming boundary
    /// may own a turn because of it.
    pub fn note_input(&mut self) {
        if self.turn.is_none() {
            self.input_pending = true;
        }
    }

    /// An id for a queued input, from the same source as every other timeline id.
    pub fn mint_queue_id(&mut self) -> String {
        self.mint.queued()
    }

    pub fn take_violations(&mut self) -> Vec<GrammarViolation> {
        std::mem::take(&mut self.violations)
    }

    pub fn pending_request(&self, id: &InteractionId) -> Option<&InteractionRequest> {
        self.interactions.iter().find(|pending| &pending.id == id).map(|pending| &pending.request)
    }

    /// Forget a pending interaction and return the provider-side request id the
    /// resolution has to be sent back with.
    pub fn take_interaction(&mut self, id: &InteractionId) -> Option<String> {
        let index = self.interactions.iter().position(|pending| &pending.id == id)?;
        Some(self.interactions.remove(index).request_id)
    }

    pub fn apply(&mut self, delta: Delta) -> Vec<EventPayload> {
        let mut out = Vec::new();
        match delta {
            Delta::TurnOpen => {
                if self.turn.is_some() {
                    self.violations.push(GrammarViolation::TurnAlreadyOpen);
                } else {
                    self.start_turn(&mut out);
                }
            }
            Delta::TurnBoundary { status, error, claim_if_idle, point } => {
                if self.turn.is_none() {
                    if !claim_if_idle {
                        self.violations.push(GrammarViolation::BoundaryWithoutTurn);
                        return out;
                    }
                    if !self.input_pending {
                        return out;
                    }
                    self.start_turn(&mut out);
                }
                self.settle_into(status, error, point, &mut out);
            }
            Delta::ItemOpen { key, shape, parent } => {
                let Some(place) = self.place(parent, "item.open") else {
                    return out;
                };
                if self.position(&key).is_some() {
                    self.violations.push(GrammarViolation::ItemAlreadyOpen(key));
                    return out;
                }
                if !shape.is_text() {
                    self.release_streams(&place, &mut out);
                }
                let item = self.new_item(&key, &place, shape);
                out.push(EventPayload::ItemStarted {
                    turn_id: place.turn.clone(),
                    item: item.clone(),
                });
                self.open.push(OpenItem::new(key, place, item));
            }
            Delta::ItemClose { key, shape, status, parent } => {
                if !status.is_terminal() {
                    self.violations.push(GrammarViolation::CloseWithPendingStatus(key));
                    return out;
                }
                let (turn_id, item) = match self.position(&key) {
                    Some(index) => {
                        // The carried shape wins, including a mid-flight reclassification.
                        let open = self.open.remove(index);
                        (open.turn, Item { status, shape, ..open.item })
                    }
                    None => {
                        let Some(place) = self.place(parent, "item.close") else {
                            return out;
                        };
                        if self.is_settled(&key) {
                            return out;
                        }
                        if !shape.is_text() {
                            self.release_streams(&place, &mut out);
                        }
                        let item = self.new_item(&key, &place, shape);
                        out.push(EventPayload::ItemStarted {
                            turn_id: place.turn.clone(),
                            item: item.clone(),
                        });
                        (place.turn, Item { status, ..item })
                    }
                };
                self.remember_settled(&key, &item.id, &turn_id);
                out.push(EventPayload::ItemCompleted { turn_id, item });
            }
            Delta::ItemTextDelta { key, channel, text, parent } => {
                let index = match self.position(&key) {
                    Some(index) => index,
                    None => {
                        let Some(place) = self.place(parent, "item.text-delta") else {
                            return out;
                        };
                        let item = self.new_item(&key, &place, channel.shape(String::new()));
                        out.push(EventPayload::ItemStarted {
                            turn_id: place.turn.clone(),
                            item: item.clone(),
                        });
                        self.open.push(OpenItem::new(key.clone(), place, item));
                        self.open.len() - 1
                    }
                };
                let item = &mut self.open[index].item;
                let Some(buffer) = item.shape.text_mut() else {
                    self.violations.push(GrammarViolation::NotATextItem(key));
                    return out;
                };
                if !text.is_empty() {
                    buffer.push_str(&text);
                    out.push(EventPayload::ItemTextDelta { item_id: item.id.clone(), text });
                }
            }
            Delta::ItemTextClose { key, channel, text, parent } => {
                let (turn_id, item) = match self.position(&key) {
                    Some(index) => {
                        if !self.open[index].item.shape.is_text() {
                            self.violations.push(GrammarViolation::NotATextItem(key));
                            return out;
                        }
                        let open = self.open.remove(index);
                        let mut item = open.item;
                        if let (Some(buffer), Some(text)) = (item.shape.text_mut(), text) {
                            *buffer = text;
                        }
                        item.status = ItemStatus::Completed;
                        (open.turn, item)
                    }
                    None => {
                        let Some(place) = self.place(parent, "item.text-close") else {
                            return out;
                        };
                        // Nothing was streamed: only a provider-final text makes an item.
                        let Some(text) = text else {
                            return out;
                        };
                        if self.is_settled(&key) {
                            return out;
                        }
                        let item = self.new_item(&key, &place, channel.shape(text));
                        out.push(EventPayload::ItemStarted {
                            turn_id: place.turn.clone(),
                            item: item.clone(),
                        });
                        (place.turn, Item { status: ItemStatus::Completed, ..item })
                    }
                };
                self.remember_settled(&key, &item.id, &turn_id);
                out.push(EventPayload::ItemCompleted { turn_id, item });
            }
            // The engine keeps the output of running items: it is not journaled.
            Delta::ItemOutputDelta { .. } => {}
            Delta::ItemTask { key, task } => {
                if let Some(index) = self.position(&key) {
                    let item = &mut self.open[index].item;
                    if item.task.as_ref() != Some(&task) {
                        item.task = Some(task.clone());
                        out.push(EventPayload::ItemTaskChanged { item_id: item.id.clone(), task });
                    }
                }
            }
            Delta::Usage { usage } => out.push(EventPayload::UsageUpdated { usage }),
            Delta::ContextUsage { context } => {
                out.push(EventPayload::ContextUsageUpdated { context });
            }
            Delta::ContextCompacted { compaction } => {
                out.push(EventPayload::ContextCompacted { compaction });
            }
            // The account's, not the thread's: the core keeps it per provider before
            // deltas reach a thread, so one arriving here has nowhere to go.
            Delta::RateLimits { .. } => {}
            Delta::InteractionRequest { request_id, item, request } => {
                if self.interactions.iter().any(|pending| pending.request_id == request_id) {
                    self.violations.push(GrammarViolation::InteractionAlreadyPending(request_id));
                    return out;
                }
                let interaction_id = self.mint.interaction();
                let item_id = item
                    .and_then(|key| self.position(&key))
                    .map(|index| self.open[index].item.id.clone());
                self.interactions.push(PendingInteraction {
                    id: interaction_id.clone(),
                    request_id,
                    request: request.clone(),
                });
                out.push(EventPayload::InteractionRequested {
                    interaction_id,
                    turn_id: self.turn.clone(),
                    item_id,
                    request,
                });
            }
            Delta::SessionIdentity { provider_session } => {
                out.push(EventPayload::SessionIdentified { provider_session });
            }
            Delta::SessionReset => {
                self.settle_session(TurnStatus::Interrupted, None, &mut out);
                self.settled.clear();
            }
            Delta::SessionEnded { reason } => {
                self.settle_session(TurnStatus::Interrupted, None, &mut out);
                self.settled.clear();
                out.push(EventPayload::SessionEnded { reason });
            }
            Delta::ProviderError { message } => out.push(EventPayload::ProviderError { message }),
            Delta::ProviderWarning { message } => {
                out.push(EventPayload::ProviderWarning { message });
            }
            Delta::Unhandled { payload } => out.push(EventPayload::ProviderUnhandled { payload }),
            // The engine keeps the MCP servers: they belong to the thread, not a turn.
            // So does the session's naming, model and commands: they are the thread's.
            Delta::McpStatus { .. }
            | Delta::McpRemoved { .. }
            | Delta::Waits { .. }
            | Delta::TaskStopFailed { .. }
            | Delta::SessionTitle { .. }
            | Delta::SessionModel { .. }
            | Delta::SessionCommands { .. } => {}
        }
        out
    }

    /// A request the core makes of the user itself, not on behalf of the provider.
    /// It is pending like a provider's, so a turn that ends cancels it too; its
    /// request id is never sent to the provider.
    pub fn own_interaction(&mut self, request: InteractionRequest) -> EventPayload {
        let interaction_id = self.mint.interaction();
        let request_id = format!("qcc:{interaction_id}");
        self.interactions.push(PendingInteraction {
            id: interaction_id.clone(),
            request_id,
            request: request.clone(),
        });
        EventPayload::InteractionRequested {
            interaction_id,
            turn_id: self.turn.clone(),
            item_id: None,
            request,
        }
    }

    /// The open item a live output delta is about, unless it is streamed text.
    pub(crate) fn printing_item(&self, key: &ItemKey) -> Option<&ItemId> {
        let item = &self.open[self.position(key)?].item;
        (!item.shape.is_text()).then_some(&item.id)
    }

    /// Close everything that is open: pending interactions are cancelled; open items
    /// and the open turn, if any, settle with `status`.
    pub fn settle(
        &mut self,
        status: TurnStatus,
        error: Option<String>,
        out: &mut Vec<EventPayload>,
    ) {
        if self.turn.is_some() {
            self.settle_into(status, error, None, out);
        } else {
            self.cancel_interactions(out);
        }
    }

    /// Like [`Self::settle`], and the steps of sub-agents that outlived their
    /// turns settle too: the session they ran in is gone.
    pub fn settle_session(
        &mut self,
        status: TurnStatus,
        error: Option<String>,
        out: &mut Vec<EventPayload>,
    ) {
        self.settle(status, error, out);
        for open in std::mem::take(&mut self.open) {
            let mut item = open.item;
            item.status = settled_item_status(&item, TurnStatus::Interrupted);
            self.remember_settled(&open.key, &item.id, &open.turn);
            out.push(EventPayload::ItemCompleted { turn_id: open.turn, item });
        }
    }

    fn start_turn(&mut self, out: &mut Vec<EventPayload>) {
        let turn_id = self.mint.turn();
        self.turn = Some(turn_id.clone());
        self.input_pending = false;
        out.push(EventPayload::TurnStarted { turn_id });
    }

    fn settle_into(
        &mut self,
        status: TurnStatus,
        error: Option<String>,
        point: Option<String>,
        out: &mut Vec<EventPayload>,
    ) {
        let Some(turn_id) = self.turn.take() else {
            return;
        };
        self.cancel_interactions(out);
        let outliving = detached(self.open.iter().map(|open| &open.item));
        let (outlive, settle): (Vec<_>, Vec<_>) = std::mem::take(&mut self.open)
            .into_iter()
            .partition(|open| outliving.contains(&open.item.id));
        self.open = outlive;
        for open in settle {
            let mut item = open.item;
            item.status = settled_item_status(&item, status);
            self.remember_settled(&open.key, &item.id, &open.turn);
            out.push(EventPayload::ItemCompleted { turn_id: open.turn, item });
        }
        self.input_pending = false;
        out.push(EventPayload::TurnCompleted { turn_id, status, error, point });
    }

    fn cancel_interactions(&mut self, out: &mut Vec<EventPayload>) {
        for pending in std::mem::take(&mut self.interactions) {
            out.push(EventPayload::InteractionResolved {
                interaction_id: pending.id,
                resolution: InteractionResolution::Cancelled,
            });
        }
    }

    /// A non-text item ends the anonymous text streams before it, of the same agent:
    /// later text mints a fresh item instead of continuing above the tool call.
    fn release_streams(&mut self, place: &Place, out: &mut Vec<EventPayload>) {
        let parent = place.parent.as_ref().map(|(key, _)| key);
        let (streams, rest): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.open).into_iter().partition(|open| {
                matches!(open.key, ItemKey::Stream(_))
                    && open.item.shape.is_text()
                    && open.parent.as_ref() == parent
            });
        self.open = rest;
        for open in streams {
            let mut item = open.item;
            item.status = ItemStatus::Completed;
            out.push(EventPayload::ItemCompleted { turn_id: open.turn, item });
        }
    }

    /// A sub-agent's step goes into its parent's turn, open or not; any other item
    /// needs the open turn.
    fn place(&mut self, parent: Option<ItemKey>, delta: &'static str) -> Option<Place> {
        if let Some(parent) = parent
            && let Some((id, turn)) = self.owner(&parent)
        {
            return Some(Place { turn, parent: Some((parent, id)) });
        }
        let Some(turn) = self.turn.clone() else {
            self.violations.push(GrammarViolation::NoOpenTurn(delta));
            return None;
        };
        Some(Place { turn, parent: None })
    }

    fn owner(&self, key: &ItemKey) -> Option<(ItemId, TurnId)> {
        if let Some(index) = self.position(key) {
            let open = &self.open[index];
            return Some((open.item.id.clone(), open.turn.clone()));
        }
        match key {
            ItemKey::Provider(id) => self.settled.get(id).cloned(),
            ItemKey::Stream(_) => None,
        }
    }

    fn new_item(&mut self, key: &ItemKey, place: &Place, shape: qcc_domain::ItemShape) -> Item {
        Item {
            id: self.id_for(key),
            status: ItemStatus::Pending,
            parent: place.parent.as_ref().map(|(_, id)| id.clone()),
            task: None,
            cut: None,
            shape,
        }
    }

    fn position(&self, key: &ItemKey) -> Option<usize> {
        self.open.iter().position(|open| &open.key == key)
    }

    fn is_settled(&self, key: &ItemKey) -> bool {
        matches!(key, ItemKey::Provider(id) if self.settled.contains_key(id))
    }

    /// A provider-named item that settled earlier keeps its id when it reopens.
    fn id_for(&mut self, key: &ItemKey) -> ItemId {
        if let ItemKey::Provider(id) = key
            && let Some((item_id, _)) = self.settled.remove(id)
        {
            return item_id;
        }
        self.mint.item()
    }

    fn remember_settled(&mut self, key: &ItemKey, item_id: &ItemId, turn_id: &TurnId) {
        if let ItemKey::Provider(id) = key {
            self.settled.insert(id.clone(), (item_id.clone(), turn_id.clone()));
        }
    }
}

impl OpenItem {
    fn new(key: ItemKey, place: Place, item: Item) -> Self {
        Self { key, parent: place.parent.map(|(key, _)| key), turn: place.turn, item }
    }
}

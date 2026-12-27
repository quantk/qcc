//! Who watches a terminal, and how much each may be behind.

use std::time::Duration;

use tokio::time::Instant;

use crate::{Cell, Size};

pub type ViewId = u64;

/// What a viewer hears, in this order: a snapshot, then all that comes after it. Another
/// snapshot replaces everything before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewEvent {
    /// The terminal as it is after `offset` bytes of output.
    Snapshot { offset: u64, size: Size, data: Vec<u8> },
    /// More output; `offset` counts its last byte.
    Output { offset: u64, data: Vec<u8> },
    /// The lines are wrapped anew, and terminals differ in where that leaves the cursor.
    Resized { offset: u64, size: Size, cursor: Option<Cell> },
}

/// Whether a viewer that tells its size wants the terminal to take it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    /// The user is working in this one.
    Take,
    /// Only if no other viewer has the size.
    IfFree,
}

pub(crate) type Sink = Box<dyn Fn(ViewEvent) + Send>;

/// How much a viewer may leave unread. The program waits for the one that is full.
const WINDOW: u64 = 512 << 10;
const LOW: u64 = WINDOW / 2;
/// How long the program waits. A viewer that does not catch up by then hears nothing until
/// it does, and then gets a snapshot in place of what it missed.
const PATIENCE: Duration = Duration::from_millis(500);
/// The same for one that has already failed to catch up.
const LITTLE_PATIENCE: Duration = Duration::from_millis(30);

struct Viewer {
    id: ViewId,
    sink: Sink,
    sent: u64,
    acked: u64,
    /// Offset of a snapshot the viewer has not confirmed.
    snapshot: Option<u64>,
    state: State,
    patience: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Live,
    Full { until: Instant },
    Behind,
}

#[derive(Default)]
pub(crate) struct Viewers(Vec<Viewer>);

impl Viewers {
    pub(crate) fn add(&mut self, id: ViewId, sink: Sink) {
        self.remove(id);
        self.0.push(Viewer {
            id,
            sink,
            sent: 0,
            acked: 0,
            snapshot: None,
            state: State::Behind,
            patience: PATIENCE,
        });
    }

    pub(crate) fn remove(&mut self, id: ViewId) {
        self.0.retain(|viewer| viewer.id != id);
    }

    pub(crate) fn listening(&self) -> bool {
        self.0.iter().any(|viewer| viewer.state != State::Behind)
    }

    pub(crate) fn snapshot(&mut self, id: ViewId, offset: u64, size: Size, data: Vec<u8>) {
        let Some(viewer) = self.0.iter_mut().find(|viewer| viewer.id == id) else { return };
        (viewer.sink)(ViewEvent::Snapshot { offset, size, data });
        viewer.sent = offset;
        viewer.acked = offset;
        viewer.snapshot = Some(offset);
        viewer.state = State::Live;
    }

    /// Those who hear of output, for whom the screen has to be drawn anew.
    pub(crate) fn live(&self) -> Vec<ViewId> {
        let live = self.0.iter().filter(|viewer| viewer.state != State::Behind);
        live.map(|viewer| viewer.id).collect()
    }

    pub(crate) fn output(&mut self, offset: u64, data: &[u8]) {
        for viewer in self.0.iter_mut().filter(|viewer| viewer.state != State::Behind) {
            (viewer.sink)(ViewEvent::Output { offset, data: data.to_vec() });
            viewer.sent = offset;
            if viewer.state == State::Live && viewer.sent - viewer.acked >= WINDOW {
                viewer.state = State::Full { until: Instant::now() + viewer.patience };
            }
        }
    }

    pub(crate) fn resized(&self, offset: u64, size: Size, cursor: Option<Cell>) {
        for viewer in self.0.iter().filter(|viewer| viewer.state != State::Behind) {
            (viewer.sink)(ViewEvent::Resized { offset, size, cursor });
        }
    }

    /// The viewer has read all up to `offset`. True when it is ready for a snapshot.
    pub(crate) fn acked(&mut self, id: ViewId, offset: u64) -> bool {
        let Some(viewer) = self.0.iter_mut().find(|viewer| viewer.id == id) else { return false };
        viewer.acked = viewer.acked.max(offset.min(viewer.sent));
        if viewer.snapshot.is_some_and(|snapshot| offset >= snapshot) {
            viewer.snapshot = None;
        }
        if viewer.snapshot.is_some() || viewer.sent - viewer.acked > LOW {
            return false;
        }
        match viewer.state {
            State::Live => false,
            State::Full { .. } => {
                viewer.state = State::Live;
                viewer.patience = PATIENCE;
                false
            }
            State::Behind => true,
        }
    }

    /// Until when the program has to wait for someone.
    pub(crate) fn paused_until(&self) -> Option<Instant> {
        let full = self.0.iter().filter_map(|viewer| match viewer.state {
            State::Full { until } => Some(until),
            State::Live | State::Behind => None,
        });
        full.max()
    }

    pub(crate) fn give_up_on_slow(&mut self, now: Instant) {
        for viewer in &mut self.0 {
            if matches!(viewer.state, State::Full { until } if until <= now) {
                viewer.state = State::Behind;
                viewer.patience = LITTLE_PATIENCE;
            }
        }
    }
}

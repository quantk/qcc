//! Hourly totals of spending and of tool use, kept in tables of their own so that
//! reading them does not cost a pass over the journal. An append adds to them in its
//! own transaction.

use qcc_domain::{
    EventPayload, ItemShape, Thread, ThreadEvent, ThreadUsage, ToolBucket, ToolUse, UsageBucket,
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::{Result, Store, USAGE_BUCKET_MS, decode, encode, replay, set_version};

/// The version of what [`apply`] folds into the totals. Raise it when the same
/// journal should give other totals: on open they are then counted again from it.
pub(crate) const VERSION: i64 = 1;

/// A bucket is kept as JSON, like every other record; the columns beside it are what
/// tells one bucket from another.
const SCHEMA: &str = "
    CREATE TABLE usage_hours (
        thread_id   TEXT NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
        hour        INTEGER NOT NULL,
        data        TEXT NOT NULL,
        PRIMARY KEY (thread_id, hour)
    ) STRICT, WITHOUT ROWID;

    CREATE TABLE tool_hours (
        thread_id   TEXT NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
        hour        INTEGER NOT NULL,
        tool        TEXT NOT NULL,
        data        TEXT NOT NULL,
        PRIMARY KEY (thread_id, hour, tool)
    ) STRICT, WITHOUT ROWID;

    CREATE TABLE open_tool_uses (
        thread_id   TEXT NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
        item_id     TEXT NOT NULL,
        started_at  INTEGER NOT NULL,
        PRIMARY KEY (thread_id, item_id)
    ) STRICT, WITHOUT ROWID;
";

pub(crate) fn create(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(SCHEMA)?;
    recount(tx)
}

/// Count the totals anew from the whole journal.
pub(crate) fn recount(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(
        "DELETE FROM usage_hours; DELETE FROM tool_hours; DELETE FROM open_tool_uses;",
    )?;
    replay(tx, |thread, event| apply(tx, thread, event))?;
    set_version(tx, "totals", VERSION)
}

/// Fold one event into its thread's projection and into the totals. An append and a
/// recount both go through here, so they cannot come to differ.
pub(crate) fn apply(tx: &Transaction<'_>, thread: &mut Thread, event: &ThreadEvent) -> Result<()> {
    let before = thread.usage;
    thread.apply(event);
    count_spending(tx, event, &before, &thread.usage)?;
    count_tool_use(tx, event)
}

fn count_spending(
    tx: &Transaction<'_>,
    event: &ThreadEvent,
    before: &ThreadUsage,
    after: &ThreadUsage,
) -> Result<()> {
    // Most events spend nothing, a text delta among them: they cost no query.
    if before == after {
        return Ok(());
    }
    let hour = hour_of(event.ts);
    let change = UsageBucket::between(event.thread_id.as_str(), hour, before, after);
    if change.is_empty() {
        return Ok(());
    }
    let thread_id = event.thread_id.as_str();
    let kept: Option<String> = tx
        .prepare_cached("SELECT data FROM usage_hours WHERE thread_id = ?1 AND hour = ?2")?
        .query_row(params![thread_id, hour.cast_signed()], |row| row.get(0))
        .optional()?;
    let bucket = match kept {
        Some(data) => {
            let mut bucket: UsageBucket = decode(&data)?;
            bucket.add(&change);
            bucket
        }
        None => change,
    };
    tx.prepare_cached(
        "INSERT INTO usage_hours (thread_id, hour, data) VALUES (?1, ?2, ?3) \
         ON CONFLICT (thread_id, hour) DO UPDATE SET data = excluded.data",
    )?
    .execute(params![thread_id, hour.cast_signed(), encode(&bucket)?])?;
    Ok(())
}

/// A use counts once it ends, in the hour it ended.
fn count_tool_use(tx: &Transaction<'_>, event: &ThreadEvent) -> Result<()> {
    let thread_id = event.thread_id.as_str();
    match &event.payload {
        // The daemon may restart before the use ends, so its start is stored.
        // A step can start as a todo list and end as a tool, so only what never ends
        // as a use is left out.
        EventPayload::ItemStarted { item, .. }
            if !(item.shape.is_text() || matches!(item.shape, ItemShape::Extension { .. })) =>
        {
            tx.prepare_cached(
                "INSERT OR REPLACE INTO open_tool_uses (thread_id, item_id, started_at) \
                 VALUES (?1, ?2, ?3)",
            )?
            .execute(params![thread_id, item.id.as_str(), event.ts.cast_signed()])?;
        }
        EventPayload::ItemCompleted { item, .. } => {
            let Some(tool) = ToolUse::of(item) else { return Ok(()) };
            let started: Option<i64> = tx
                .prepare_cached(
                    "DELETE FROM open_tool_uses WHERE thread_id = ?1 AND item_id = ?2 \
                     RETURNING started_at",
                )?
                .query_row(params![thread_id, item.id.as_str()], |row| row.get(0))
                .optional()?;
            let duration = started.map(|start| event.ts.saturating_sub(start.cast_unsigned()));
            let hour = hour_of(event.ts);
            let key = encode(&(tool.kind, &tool.name, &tool.server))?;
            let kept: Option<String> = tx
                .prepare_cached(
                    "SELECT data FROM tool_hours WHERE thread_id = ?1 AND hour = ?2 AND tool = ?3",
                )?
                .query_row(params![thread_id, hour.cast_signed(), key], |row| row.get(0))
                .optional()?;
            let mut bucket: ToolBucket = match kept {
                Some(data) => decode(&data)?,
                None => ToolBucket::new(event.thread_id.clone(), hour, tool),
            };
            bucket.count(item, duration);
            tx.prepare_cached(
                "INSERT INTO tool_hours (thread_id, hour, tool, data) VALUES (?1, ?2, ?3, ?4) \
                 ON CONFLICT (thread_id, hour, tool) DO UPDATE SET data = excluded.data",
            )?
            .execute(params![thread_id, hour.cast_signed(), key, encode(&bucket)?])?;
        }
        _ => {}
    }
    Ok(())
}

fn hour_of(ts: u64) -> u64 {
    ts - ts % USAGE_BUCKET_MS
}

impl Store {
    /// Oldest first; empty hours are left out. A thread's hours add up to its
    /// projection's numbers: both come from [`Thread::apply`].
    pub fn usage_history(&self) -> Result<Vec<UsageBucket>> {
        read(&self.lock(), "SELECT data FROM usage_hours ORDER BY hour, thread_id")
    }

    /// Bucketed by the hour each use ended; a use still running is not counted.
    pub fn tool_history(&self) -> Result<Vec<ToolBucket>> {
        let mut buckets: Vec<ToolBucket> = read(&self.lock(), "SELECT data FROM tool_hours")?;
        buckets.sort_by(|a, b| {
            (a.hour, a.thread_id.as_str(), a.kind, &a.name, &a.server).cmp(&(
                b.hour,
                b.thread_id.as_str(),
                b.kind,
                &b.name,
                &b.server,
            ))
        });
        Ok(buckets)
    }
}

fn read<T: serde::de::DeserializeOwned>(conn: &Connection, sql: &str) -> Result<Vec<T>> {
    let mut statement = conn.prepare(sql)?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
    rows.map(|data| decode(&data?)).collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use qcc_domain::{
        ContextUsage, Item, ItemId, ItemStatus, ProviderId, ThreadId, Todo, TodoStatus, TokenUsage,
        ToolKind, TurnId, TurnStatus, UsageSnapshot,
    };
    use qcc_runtime::{SequentialMint, Supervisor};

    use super::*;
    use crate::tests::new_thread;
    use crate::{MIGRATIONS, Migration, PROJECTION_VERSION, StoreError};

    const HOUR: u64 = USAGE_BUCKET_MS;

    /// The schema version of the last build that had no totals.
    const BEFORE_TOTALS: usize = 8;

    /// Writes the journals of several threads by hand: the totals must hold up
    /// against orders of events no bridge would send.
    struct Journal {
        events: Vec<ThreadEvent>,
    }

    impl Journal {
        fn new(threads: &[&str]) -> Self {
            let mut supervisor = Supervisor::new(|| Box::new(SequentialMint::default()));
            let events = threads
                .iter()
                .flat_map(|id| supervisor.create(new_thread(id), 1).unwrap())
                .collect();
            Self { events }
        }

        fn push(&mut self, thread: &str, ts: u64, payload: EventPayload) {
            let thread_id = ThreadId::new(thread);
            let last = self.events.iter().rev().find(|event| event.thread_id == thread_id);
            let seq = last.map_or(0, |event| event.seq) + 1;
            self.events.push(ThreadEvent { thread_id, seq, ts, payload });
        }

        fn since(&self, from: usize) -> &[ThreadEvent] {
            &self.events[from..]
        }
    }

    /// A xorshift generator, so that a failure can be run again from its seed.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % sides
        }

        fn pick<T: Clone>(&mut self, from: &[T]) -> T {
            from[self.roll(from.len() as u64) as usize].clone()
        }
    }

    fn command(exit_code: i32) -> ItemShape {
        ItemShape::Command {
            command: "cargo test".into(),
            cwd: None,
            output: None,
            exit_code: Some(exit_code),
        }
    }

    fn tool(mcp_server: Option<&str>, skill: Option<&str>) -> ItemShape {
        ItemShape::Tool {
            subagent: None,
            name: "search".into(),
            input: serde_json::Value::Null,
            output: None,
            mcp_server: mcp_server.map(Into::into),
            skill: skill.map(Into::into),
        }
    }

    fn item(id: &str, status: ItemStatus, shape: ItemShape) -> Item {
        Item { id: ItemId::new(id), status, parent: None, task: None, cut: None, shape }
    }

    fn started(id: &str) -> EventPayload {
        let item = item(id, ItemStatus::Pending, command(0));
        EventPayload::ItemStarted { turn_id: TurnId::new("t"), item }
    }

    fn completed(id: &str) -> EventPayload {
        let item = item(id, ItemStatus::Completed, command(0));
        EventPayload::ItemCompleted { turn_id: TurnId::new("t"), item }
    }

    fn spent(input: u64, output: u64, cached: Option<u64>) -> EventPayload {
        let total =
            TokenUsage { input_tokens: input, output_tokens: output, cached_input_tokens: cached };
        EventPayload::UsageUpdated {
            usage: UsageSnapshot {
                total,
                last: total,
                model_context_window: None,
                context_used: None,
            },
        }
    }

    fn turn_completed(status: TurnStatus) -> EventPayload {
        EventPayload::TurnCompleted { turn_id: TurnId::new("t"), status, error: None, point: None }
    }

    fn random_event(dice: &mut Dice) -> EventPayload {
        let shapes = [
            command(0),
            command(1),
            tool(None, None),
            tool(Some("docs"), None),
            tool(Some(""), None),
            tool(None, Some("tdd")),
            ItemShape::FileChange { path: "a.rs".into(), diff: None },
            ItemShape::AgentMessage { text: "done".into() },
            ItemShape::Todos {
                todos: vec![Todo {
                    text: "test".into(),
                    status: TodoStatus::Pending,
                    active_form: None,
                }],
            },
        ];
        // Few ids, so that they are reused: ended twice, or started again.
        let id = format!("i{}", dice.roll(6));
        let turn_id = TurnId::new("t");
        match dice.roll(12) {
            0 => {
                let cached = dice.pick(&[None, Some(0), Some(40), Some(90)]);
                spent(dice.roll(4) * 50, dice.roll(4) * 5, cached)
            }
            1 => EventPayload::TurnStarted { turn_id },
            2 => turn_completed(dice.pick(&[
                TurnStatus::Completed,
                TurnStatus::Failed,
                TurnStatus::Interrupted,
            ])),
            3 => EventPayload::ConversationReset,
            4 => EventPayload::AgentChanged {
                provider: ProviderId::new(dice.pick(&["echo", "other"])),
                model: None,
                effort: None,
            },
            5 => EventPayload::ContextUsageUpdated {
                context: ContextUsage {
                    used: dice.roll(100),
                    window: dice.pick(&[None, Some(1000), Some(2000)]),
                    estimated: false,
                    categories: Vec::new(),
                    entries: Vec::new(),
                },
            },
            6 | 7 => {
                let item = item(&id, ItemStatus::Pending, dice.pick(&shapes));
                EventPayload::ItemStarted { turn_id, item }
            }
            8 | 9 => {
                let status = dice.pick(&[
                    ItemStatus::Completed,
                    ItemStatus::Failed,
                    ItemStatus::Declined,
                    ItemStatus::Interrupted,
                ]);
                EventPayload::ItemCompleted { turn_id, item: item(&id, status, dice.pick(&shapes)) }
            }
            _ => EventPayload::ItemTextDelta { item_id: ItemId::new(id), text: "a".into() },
        }
    }

    fn random_journal(dice: &mut Dice) -> Vec<ThreadEvent> {
        let threads = ["a", "b", "c"];
        let mut journal = Journal::new(&threads);
        let mut ts = 10 * HOUR;
        for _ in 0..800 {
            // Mostly a little later, sometimes past the hour, rarely a clock set back.
            ts = match dice.roll(40) {
                0 => ts.saturating_sub(HOUR),
                1..4 => ts + HOUR - 500,
                _ => ts + dice.roll(1_000),
            };
            let thread = dice.pick(&threads);
            journal.push(thread, ts, random_event(dice));
        }
        journal.events
    }

    type Totals = (Vec<UsageBucket>, Vec<ToolBucket>, Vec<(String, String, i64)>);

    fn totals(store: &Store) -> Totals {
        let open = {
            let conn = store.lock();
            let mut statement = conn
                .prepare("SELECT thread_id, item_id, started_at FROM open_tool_uses ORDER BY 1, 2")
                .unwrap();
            statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        (store.usage_history().unwrap(), store.tool_history().unwrap(), open)
    }

    fn recounted(store: &Store) -> Totals {
        {
            let mut conn = store.lock();
            let tx = conn.transaction().unwrap();
            recount(&tx).unwrap();
            tx.commit().unwrap();
        }
        totals(store)
    }

    /// Append in batches split anywhere, opening the database again now and then.
    fn append_in_pieces(path: &Path, journal: &[ThreadEvent], dice: &mut Dice) -> Store {
        let mut store = Store::open(path).unwrap();
        let mut rest = journal;
        while !rest.is_empty() {
            let (batch, after) = rest.split_at(rest.len().min(1 + dice.roll(12) as usize));
            store.append(batch).unwrap();
            rest = after;
            if dice.roll(10) == 0 {
                drop(store);
                store = Store::open(path).unwrap();
            }
        }
        store
    }

    #[test]
    fn totals_added_to_by_appends_are_those_of_a_recount() {
        // Few seeds: each reopening of the database file waits for the disk.
        for seed in 1..=4_u64 {
            let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
            let journal = random_journal(&mut dice);
            let dir = tempfile::tempdir().unwrap();
            let store = append_in_pieces(&dir.path().join("qcc.db"), &journal, &mut dice);
            let kept = totals(&store);
            assert!(kept.0.len() > 3 && kept.1.len() > 3, "seed {seed} made too little");

            // The hours of a thread add up to what its projection says it spent.
            for thread in store.threads().unwrap() {
                let mut sum = UsageBucket::between(
                    thread.id.as_str(),
                    0,
                    &ThreadUsage::default(),
                    &ThreadUsage::default(),
                );
                for bucket in kept.0.iter().filter(|bucket| bucket.thread_id == thread.id) {
                    sum.add(bucket);
                }
                let usage = thread.usage;
                assert_eq!(
                    (sum.spent.input_tokens, sum.spent.output_tokens, sum.working_ms),
                    (usage.spent.input_tokens, usage.spent.output_tokens, usage.working_ms),
                    "seed {seed}"
                );
                assert_eq!(
                    (sum.turns_completed, sum.turns_failed, sum.turns_interrupted),
                    (usage.turns_completed, usage.turns_failed, usage.turns_interrupted),
                    "seed {seed}"
                );
            }

            assert_eq!(recounted(&store), kept, "seed {seed}");
        }
    }

    #[test]
    fn a_use_is_counted_when_it_ends_even_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("qcc.db");
        let mut journal = Journal::new(&["a"]);
        journal.push("a", 1_000, started("1"));
        journal.push("a", 1_000, started("never ends"));
        // A task tool that fails starts as a todo list and ends as a plain tool.
        let todos = ItemShape::Todos { todos: Vec::new() };
        let item_started = item("t", ItemStatus::Pending, todos);
        let turn_id = TurnId::new("t");
        journal.push("a", 1_000, EventPayload::ItemStarted { turn_id, item: item_started });
        let store = Store::open(&path).unwrap();
        store.append(&journal.events).unwrap();
        assert_eq!(store.tool_history().unwrap(), []);
        drop(store);

        let store = Store::open(&path).unwrap();
        let from = journal.events.len();
        journal.push("a", 1_250, completed("1"));
        // Ended again, and ended without having started: counted, of unknown length.
        journal.push("a", 1_300, completed("1"));
        journal.push("a", 1_400, completed("2"));
        let failed = item("t", ItemStatus::Failed, tool(None, None));
        let turn_id = TurnId::new("t");
        journal.push("a", 1_100, EventPayload::ItemCompleted { turn_id, item: failed });
        let mut broken = journal.since(from).to_vec();
        broken.last_mut().unwrap().seq += 1;
        assert!(matches!(store.append(&broken), Err(StoreError::OutOfOrder { .. })));
        assert_eq!(store.tool_history().unwrap(), [], "counted by a batch that was not stored");

        store.append(journal.since(from)).unwrap();
        let history = store.tool_history().unwrap();
        let counted: Vec<_> =
            history.iter().map(|b| (b.kind, b.calls, b.duration_ms, b.longest_ms)).collect();
        assert_eq!(counted, [(ToolKind::Command, 3, 250, 250), (ToolKind::Tool, 1, 100, 100)]);
        assert_eq!(totals(&store).2, [("a".into(), "never ends".into(), 1_000)]);
    }

    /// A database as the build before the totals left it.
    fn old_database(path: &Path, journal: &[ThreadEvent]) {
        let mut conn = Connection::open(path).unwrap();
        let tx = conn.transaction().unwrap();
        for migration in &MIGRATIONS[..BEFORE_TOTALS] {
            match migration {
                Migration::Sql(sql) => tx.execute_batch(sql).unwrap(),
                Migration::Data(migrate) => migrate(&tx).unwrap(),
            }
        }
        for event in journal {
            if let EventPayload::ThreadCreated { thread } = &event.payload {
                crate::insert_thread(&tx, thread).unwrap();
            }
            tx.execute(
                "INSERT INTO events (thread_id, seq, ts, payload) VALUES (?1, ?2, ?3, ?4)",
                params![
                    event.thread_id.as_str(),
                    event.seq.cast_signed(),
                    event.ts.cast_signed(),
                    encode(&event.payload).unwrap()
                ],
            )
            .unwrap();
        }
        crate::rebuild_projections(&tx).unwrap();
        set_version(&tx, "projection", PROJECTION_VERSION).unwrap();
        tx.pragma_update(None, "user_version", BEFORE_TOTALS as u32).unwrap();
        tx.commit().unwrap();
    }

    #[test]
    fn an_old_database_gets_its_totals_from_its_journal() {
        let mut dice = Dice(7);
        let mut journal = Journal { events: random_journal(&mut dice) };
        journal.push("a", 100 * HOUR, started("open at the upgrade"));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.db");
        old_database(&path, &journal.events);

        let appended = Store::open_in_memory().unwrap();
        appended.append(&journal.events).unwrap();
        let store = Store::open(&path).unwrap();
        assert_eq!(totals(&store), totals(&appended));

        let from = journal.events.len();
        journal.push("a", 100 * HOUR + 40, completed("open at the upgrade"));
        store.append(journal.since(from)).unwrap();
        let history = store.tool_history().unwrap();
        let ended = history.iter().find(|bucket| bucket.hour == 100 * HOUR).unwrap();
        assert_eq!((ended.calls, ended.duration_ms), (1, 40));
    }

    #[test]
    fn totals_left_by_an_older_fold_are_counted_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("qcc.db");
        let journal = random_journal(&mut Dice(3));
        let store = Store::open(&path).unwrap();
        store.append(&journal).unwrap();
        let counted = totals(&store);

        // Either version behind says the totals are stale.
        for stale in ["totals", "projection"] {
            {
                let conn = Store::open(&path).unwrap();
                let conn = conn.lock();
                conn.execute_batch("DELETE FROM usage_hours; DELETE FROM tool_hours").unwrap();
                conn.execute("UPDATE meta SET value = 0 WHERE key = ?1", [stale]).unwrap();
            }
            assert_eq!(totals(&Store::open(&path).unwrap()), counted, "{stale}");
        }
    }

    #[test]
    fn totals_go_with_their_thread() {
        let mut journal = Journal::new(&["a", "b"]);
        for thread in ["a", "b"] {
            journal.push(thread, 10, spent(5, 1, None));
            journal.push(thread, 20, started("1"));
            journal.push(thread, 30, completed("1"));
            journal.push(thread, 40, started("2"));
        }
        let store = Store::open_in_memory().unwrap();
        store.append(&journal.events).unwrap();

        store.lock().execute("DELETE FROM threads WHERE id = 'a'", []).unwrap();
        let (usage, tools, open) = totals(&store);
        assert_eq!(usage.iter().map(|b| b.thread_id.as_str()).collect::<Vec<_>>(), ["b"]);
        assert_eq!(tools.iter().map(|b| b.thread_id.as_str()).collect::<Vec<_>>(), ["b"]);
        assert_eq!(open, [("b".into(), "2".into(), 40)]);
    }
}

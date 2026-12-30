//! SQLite persistence.
//!
//! The journal (`events`) is append-only and is the source of truth. The `threads`
//! table is a projection maintained in the same transaction as each append by folding
//! the events with [`Thread::apply`] — the very fold the runtime uses, so the stored
//! row cannot drift from what the engine holds.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use qcc_domain::{
    Automation, AutomationId, AutomationRun, CommentId, EventPayload, Item, ItemShape,
    KeptDiscussions, LineComment, Project, ProjectId, ProviderLimits, Role, Thread, ThreadEvent,
    ThreadId, ThreadUsage, ToolBucket, ToolUse, TranscriptEntry, UsageBucket,
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("corrupt record: {0}")]
    Corrupt(serde_json::Error),
    #[error("cannot encode a record: {0}")]
    Encode(serde_json::Error),
    #[error("thread {thread}: event seq {got} does not follow {last}")]
    OutOfOrder { thread: ThreadId, last: u64, got: u64 },
    #[error("thread {0}: the first event must be thread/created")]
    MissingThread(ThreadId),
    #[error("database schema version {found} is newer than this build supports ({supported})")]
    SchemaTooNew { found: u32, supported: u32 },
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// One step of [`MIGRATIONS`]: a schema change, or a change to stored data that
/// needs more than SQL.
enum Migration {
    Sql(&'static str),
    Data(fn(&Transaction<'_>) -> Result<()>),
}

/// Ordered migrations; `PRAGMA user_version` is the count applied.
const MIGRATIONS: &[Migration] = &[
    Migration::Sql(
        "
    CREATE TABLE threads (
        id          TEXT PRIMARY KEY,
        created_at  INTEGER NOT NULL,
        data        TEXT NOT NULL
    ) STRICT;

    CREATE TABLE events (
        thread_id   TEXT NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
        seq         INTEGER NOT NULL,
        ts          INTEGER NOT NULL,
        payload     TEXT NOT NULL,
        PRIMARY KEY (thread_id, seq)
    ) STRICT, WITHOUT ROWID;
",
    ),
    Migration::Sql(
        "
    CREATE TABLE projects (
        id          TEXT PRIMARY KEY,
        created_at  INTEGER NOT NULL,
        data        TEXT NOT NULL
    ) STRICT;
",
    ),
    Migration::Sql(
        "
    CREATE TABLE meta (
        key         TEXT PRIMARY KEY,
        value       INTEGER NOT NULL
    ) STRICT;
",
    ),
    Migration::Sql(
        "
    CREATE TABLE comments (
        id          TEXT PRIMARY KEY,
        thread_id   TEXT NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
        created_at  INTEGER NOT NULL,
        data        TEXT NOT NULL
    ) STRICT;

    CREATE INDEX comments_by_thread ON comments (thread_id, created_at);
",
    ),
    Migration::Sql(
        "
    CREATE TABLE automations (
        id          TEXT PRIMARY KEY,
        created_at  INTEGER NOT NULL,
        data        TEXT NOT NULL
    ) STRICT;

    CREATE TABLE automation_runs (
        id              INTEGER PRIMARY KEY,
        automation_id   TEXT NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
        data            TEXT NOT NULL
    ) STRICT;

    CREATE INDEX automation_runs_by_automation ON automation_runs (automation_id, id);
",
    ),
    Migration::Sql(
        "
    CREATE TABLE provider_limits (
        provider    TEXT PRIMARY KEY,
        data        TEXT NOT NULL
    ) STRICT;
",
    ),
    Migration::Data(codex_input_without_cache),
    Migration::Sql(
        "
    CREATE TABLE review_discussions (
        thread_id   TEXT PRIMARY KEY REFERENCES threads(id) ON DELETE CASCADE,
        data        TEXT NOT NULL
    ) STRICT;
",
    ),
];

pub const AUTOMATION_RUNS_KEPT: usize = 100;

/// The version of what [`Thread::apply`] folds into a projection. Raise it when the
/// fold learns something new from old events: on open, every stored projection is
/// then folded again from the journal, so threads made before carry it too.
const PROJECTION_VERSION: i64 = 2;

/// The span of one bucket of [`Store::usage_history`]: an hour, so a client can
/// group them into days of its own time zone.
pub const USAGE_BUCKET_MS: u64 = 3_600_000;

pub struct Store {
    conn: Mutex<Connection>,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let version: u32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        let supported = MIGRATIONS.len() as u32;
        if version > supported {
            return Err(StoreError::SchemaTooNew { found: version, supported });
        }
        for (index, migration) in MIGRATIONS.iter().enumerate().skip(version as usize) {
            let tx = conn.transaction()?;
            match migration {
                Migration::Sql(sql) => tx.execute_batch(sql)?,
                Migration::Data(migrate) => migrate(&tx)?,
            }
            tx.pragma_update(None, "user_version", index as u32 + 1)?;
            tx.commit()?;
        }
        let projected: i64 = conn
            .query_row("SELECT value FROM meta WHERE key = 'projection'", [], |row| row.get(0))
            .optional()?
            .unwrap_or(0);
        if projected < PROJECTION_VERSION {
            let tx = conn.transaction()?;
            rebuild_projections(&tx)?;
            tx.execute(
                "INSERT OR REPLACE INTO meta (key, value) VALUES ('projection', ?1)",
                [PROJECTION_VERSION],
            )?;
            tx.commit()?;
        }
        Ok(Self { conn: Mutex::new(conn) })
    }

    /// Oldest first; empty hours are left out. Folded with the same [`ThreadUsage`] fold
    /// as the projection, so a thread's hours add up to its projection's numbers.
    pub fn usage_history(&self) -> Result<Vec<UsageBucket>> {
        let conn = self.lock();
        let mut statement = conn.prepare(
            "SELECT thread_id, ts, payload FROM events \
             WHERE json_extract(payload, '$.type') IN \
                   ('usage/updated', 'turn/started', 'turn/completed', 'thread/reset') \
             ORDER BY thread_id, seq",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, String>(2)?))
        })?;
        let mut buckets: Vec<UsageBucket> = Vec::new();
        let mut thread: Option<(String, ThreadUsage, Option<u64>)> = None;
        for row in rows {
            let (thread_id, ts, payload) = row?;
            let ts = ts.cast_unsigned();
            if thread.as_ref().is_none_or(|(id, ..)| *id != thread_id) {
                thread = Some((thread_id.clone(), ThreadUsage::default(), None));
            }
            let Some((_, usage, turn_started)) = thread.as_mut() else { continue };
            let before = *usage;
            match decode::<EventPayload>(&payload)? {
                EventPayload::UsageUpdated { usage: report } => {
                    usage.report(&report);
                }
                EventPayload::TurnStarted { .. } => *turn_started = Some(ts),
                EventPayload::TurnCompleted { status, .. } => {
                    usage.turn_ended(status, turn_started.take(), ts);
                }
                EventPayload::ConversationReset => usage.reset(),
                _ => {}
            }
            let change =
                UsageBucket::between(&thread_id, ts - ts % USAGE_BUCKET_MS, &before, usage);
            if change.is_empty() {
                continue;
            }
            match buckets.last_mut() {
                Some(last) if last.thread_id.as_str() == thread_id && last.hour == change.hour => {
                    last.add(&change);
                }
                _ => buckets.push(change),
            }
        }
        buckets.sort_by_key(|bucket| bucket.hour);
        Ok(buckets)
    }

    /// Bucketed by the hour each use ended; a use still running is not counted.
    pub fn tool_history(&self) -> Result<Vec<ToolBucket>> {
        let conn = self.lock();
        let mut statement = conn.prepare(
            "SELECT thread_id, ts, payload FROM events \
             WHERE json_extract(payload, '$.type') IN ('item/started', 'item/completed') \
               AND json_extract(payload, '$.item.type') \
                   NOT IN ('agentMessage', 'reasoning', 'plan', 'extension') \
             ORDER BY thread_id, seq",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, String>(2)?))
        })?;
        let mut buckets: HashMap<(String, u64, ToolUse), ToolBucket> = HashMap::new();
        let mut started: HashMap<String, u64> = HashMap::new();
        let mut thread = String::new();
        for row in rows {
            let (thread_id, ts, payload) = row?;
            let ts = ts.cast_unsigned();
            if thread_id != thread {
                started.clear();
                thread.clone_from(&thread_id);
            }
            match decode::<EventPayload>(&payload)? {
                EventPayload::ItemStarted { item, .. } => {
                    started.insert(item.id.as_str().to_owned(), ts);
                }
                EventPayload::ItemCompleted { item, .. } => {
                    let Some(tool) = ToolUse::of(&item) else { continue };
                    let duration =
                        started.remove(item.id.as_str()).map(|start| ts.saturating_sub(start));
                    let hour = ts - ts % USAGE_BUCKET_MS;
                    buckets
                        .entry((thread_id.clone(), hour, tool.clone()))
                        .or_insert_with(|| {
                            ToolBucket::new(ThreadId::new(thread_id.as_str()), hour, tool)
                        })
                        .count(&item, duration);
                }
                _ => {}
            }
        }
        let mut buckets: Vec<ToolBucket> = buckets.into_values().collect();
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

    /// Either the whole batch is stored or none of it.
    pub fn append(&self, events: &[ThreadEvent]) -> Result<()> {
        if events.is_empty() {
            return Ok(());
        }
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        // Events of one thread are contiguous in practice; cache the last projection.
        let mut current: Option<Thread> = None;
        for event in events {
            if current.as_ref().is_some_and(|thread| thread.id != event.thread_id)
                && let Some(thread) = current.take()
            {
                save_thread(&tx, &thread)?;
            }
            let mut thread = match current.take() {
                Some(thread) => thread,
                None => match load_thread(&tx, &event.thread_id)? {
                    Some(thread) => thread,
                    None => match &event.payload {
                        EventPayload::ThreadCreated { thread } => {
                            let mut thread = thread.as_ref().clone();
                            thread.last_seq = 0;
                            insert_thread(&tx, &thread)?;
                            thread
                        }
                        _ => return Err(StoreError::MissingThread(event.thread_id.clone())),
                    },
                },
            };
            if event.seq != thread.last_seq + 1 {
                return Err(StoreError::OutOfOrder {
                    thread: event.thread_id.clone(),
                    last: thread.last_seq,
                    got: event.seq,
                });
            }
            tx.execute(
                "INSERT INTO events (thread_id, seq, ts, payload) VALUES (?1, ?2, ?3, ?4)",
                params![
                    event.thread_id.as_str(),
                    event.seq.cast_signed(),
                    event.ts.cast_signed(),
                    encode(&event.payload)?
                ],
            )?;
            thread.apply(event);
            current = Some(thread);
        }
        if let Some(thread) = current {
            save_thread(&tx, &thread)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn thread(&self, id: &ThreadId) -> Result<Option<Thread>> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        load_thread(&tx, id)
    }

    pub fn threads(&self) -> Result<Vec<Thread>> {
        let conn = self.lock();
        let mut statement = conn.prepare("SELECT data FROM threads ORDER BY created_at, id")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        let mut threads = Vec::new();
        for data in rows {
            threads.push(decode(&data?)?);
        }
        Ok(threads)
    }

    /// Events of a thread with `seq > after`, in order.
    pub fn events(&self, id: &ThreadId, after: u64) -> Result<Vec<ThreadEvent>> {
        self.events_until(id, after, u64::MAX)
    }

    /// Events of a thread with `after < seq <= until`, in order.
    pub fn events_until(&self, id: &ThreadId, after: u64, until: u64) -> Result<Vec<ThreadEvent>> {
        let conn = self.lock();
        let mut statement = conn.prepare(
            "SELECT seq, ts, payload FROM events \
             WHERE thread_id = ?1 AND seq > ?2 AND seq <= ?3 ORDER BY seq",
        )?;
        // Past `i64::MAX` nothing can follow; wrapping would return everything.
        let bound = |seq: u64| i64::try_from(seq).unwrap_or(i64::MAX);
        let rows = statement
            .query_map(params![id.as_str(), bound(after), bound(until)], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, String>(2)?))
            })?;
        let mut events = Vec::new();
        for row in rows {
            let (seq, ts, payload) = row?;
            events.push(ThreadEvent {
                thread_id: id.clone(),
                seq: seq.cast_unsigned(),
                ts: ts.cast_unsigned(),
                payload: decode(&payload)?,
            });
        }
        Ok(events)
    }

    pub fn event(&self, id: &ThreadId, seq: u64) -> Result<Option<ThreadEvent>> {
        let Ok(row) = i64::try_from(seq) else { return Ok(None) };
        let found = self
            .lock()
            .query_row(
                "SELECT ts, payload FROM events WHERE thread_id = ?1 AND seq = ?2",
                params![id.as_str(), row],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?;
        let Some((ts, payload)) = found else { return Ok(None) };
        let (thread_id, ts) = (id.clone(), ts.cast_unsigned());
        Ok(Some(ThreadEvent { thread_id, seq, ts, payload: decode(&payload)? }))
    }

    /// The conversation of a thread since it was last started afresh: messages handed
    /// to the agent and the agent's settled replies, oldest first, without the turns
    /// rewound away. A forked thread's conversation begins with the one it was forked
    /// from, up to the fork. With
    /// `last_agent_only`, just the latest reply.
    pub fn transcript(&self, id: &ThreadId, last_agent_only: bool) -> Result<Vec<TranscriptEntry>> {
        let rewound: i64 = self.lock().query_row(
            "SELECT COUNT(*) FROM events WHERE thread_id = ?1 AND \
             json_extract(payload, '$.type') = 'thread/rewound'",
            [id.as_str()],
            |row| row.get(0),
        )?;
        // The latest reply of a rewound thread may be one rewound away.
        if !last_agent_only || rewound > 0 {
            let conversation = self.conversation(id, u64::MAX, 0)?;
            if !last_agent_only {
                return Ok(conversation);
            }
            let latest = conversation.into_iter().rev().find(|entry| entry.role == Role::Agent);
            return Ok(latest.into_iter().collect());
        }
        let sql = format!(
            "SELECT payload FROM events WHERE thread_id = ?1 AND {REPLY} ORDER BY seq DESC LIMIT 1"
        );
        let latest = {
            let conn = self.lock();
            let mut statement = conn.prepare(&sql)?;
            let rows = statement.query_map([id.as_str()], |row| row.get::<_, String>(0))?;
            rows.map(|row| Ok(transcript_entry(decode(&row?)?))).collect::<Result<Vec<_>>>()?
        };
        let latest: Vec<_> = latest.into_iter().flatten().collect();
        if !latest.is_empty() {
            return Ok(latest);
        }
        // A fork that has not replied yet: its latest reply is the one it was forked at.
        Ok(match self.thread(id)?.and_then(|thread| thread.forked_from) {
            Some(origin) => self
                .conversation(&origin.thread, origin.seq, 1)?
                .into_iter()
                .rev()
                .find(|entry| entry.role == Role::Agent)
                .into_iter()
                .collect(),
            None => Vec::new(),
        })
    }

    /// The conversation of a thread up to `until` (a sequence number), since it was
    /// last started afresh before then; `depth` counts the forks followed so far.
    fn conversation(
        &self,
        id: &ThreadId,
        until: u64,
        depth: usize,
    ) -> Result<Vec<TranscriptEntry>> {
        /// Forks of forks of forks are rare; a cycle cannot happen but must not hang.
        const MAX_FORK_DEPTH: usize = 32;
        let until = i64::try_from(until).unwrap_or(i64::MAX);
        let (entries, reset) = {
            let conn = self.lock();
            let reset: i64 = conn.query_row(
                "SELECT COALESCE(MAX(seq), 0) FROM events WHERE thread_id = ?1 AND seq <= ?2 AND \
                 json_extract(payload, '$.type') = 'thread/reset'",
                rusqlite::params![id.as_str(), until],
                |row| row.get(0),
            )?;
            let sql = format!(
                "SELECT seq, payload FROM events WHERE thread_id = ?1 AND seq > ?2 AND seq <= ?3 \
                 AND (json_extract(payload, '$.type') IN ('input/submitted', 'thread/rewound', \
                 'thread/rewind-undone') OR ({REPLY})) ORDER BY seq"
            );
            let mut statement = conn.prepare(&sql)?;
            let rows = statement
                .query_map(rusqlite::params![id.as_str(), reset, until], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
                })?;
            // What was said, each with the rewind that took it out of the conversation.
            let mut said: Vec<Said> = Vec::new();
            let mut rewinds = Vec::new();
            let mut undone = Vec::new();
            for row in rows {
                let (seq, payload) = row?;
                let seq = seq.cast_unsigned();
                match decode(&payload)? {
                    EventPayload::ThreadRewound { turn_seq, .. } => rewinds.push((turn_seq, seq)),
                    EventPayload::RewindUndone { rewind_seq, .. } => undone.push(rewind_seq),
                    payload => said.extend(transcript_entry(payload).map(|entry| Said {
                        seq,
                        entry,
                        rewound: None,
                    })),
                }
            }
            for (turn, rewind) in rewinds.into_iter().filter(|(_, at)| !undone.contains(at)) {
                qcc_domain::mark_rewound(&mut said, turn, rewind, |said| &mut said.rewound);
            }
            let entries = said
                .into_iter()
                .filter(|said| said.rewound.is_none())
                .map(|said| said.entry)
                .collect();
            (entries, reset > 0)
        };
        if reset || depth >= MAX_FORK_DEPTH {
            return Ok(entries);
        }
        let Some(origin) = self.thread(id)?.and_then(|thread| thread.forked_from) else {
            return Ok(entries);
        };
        let mut conversation = self.conversation(&origin.thread, origin.seq, depth + 1)?;
        conversation.extend(entries);
        Ok(conversation)
    }

    /// Projects are settings, not history: a row is replaced when the project changes.
    pub fn projects(&self) -> Result<Vec<Project>> {
        let conn = self.lock();
        let mut statement = conn.prepare("SELECT data FROM projects ORDER BY created_at, id")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        let mut projects = Vec::new();
        for data in rows {
            projects.push(decode(&data?)?);
        }
        Ok(projects)
    }

    pub fn save_project(&self, project: &Project) -> Result<()> {
        self.lock().execute(
            "INSERT INTO projects (id, created_at, data) VALUES (?1, ?2, ?3) \
             ON CONFLICT (id) DO UPDATE SET data = excluded.data",
            params![project.id.as_str(), project.created_at.cast_signed(), encode(project)?],
        )?;
        Ok(())
    }

    pub fn delete_project(&self, id: &ProjectId) -> Result<()> {
        self.lock().execute("DELETE FROM projects WHERE id = ?1", [id.as_str()])?;
        Ok(())
    }

    /// Not history: a row is replaced when the comment is resolved.
    pub fn comments(&self, thread: &ThreadId) -> Result<Vec<LineComment>> {
        let conn = self.lock();
        let mut statement =
            conn.prepare("SELECT data FROM comments WHERE thread_id = ?1 ORDER BY created_at, id")?;
        let rows = statement.query_map([thread.as_str()], |row| row.get::<_, String>(0))?;
        let mut comments = Vec::new();
        for data in rows {
            comments.push(decode(&data?)?);
        }
        Ok(comments)
    }

    pub fn comment(&self, id: &CommentId) -> Result<Option<LineComment>> {
        let data: Option<String> = self
            .lock()
            .query_row("SELECT data FROM comments WHERE id = ?1", [id.as_str()], |row| row.get(0))
            .optional()?;
        data.map(|data| decode(&data)).transpose()
    }

    pub fn save_comment(&self, comment: &LineComment) -> Result<()> {
        self.lock().execute(
            "INSERT INTO comments (id, thread_id, created_at, data) VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT (id) DO UPDATE SET data = excluded.data",
            params![
                comment.id.as_str(),
                comment.thread_id.as_str(),
                comment.created_at.cast_signed(),
                encode(comment)?
            ],
        )?;
        Ok(())
    }

    pub fn delete_comment(&self, id: &CommentId) -> Result<()> {
        self.lock().execute("DELETE FROM comments WHERE id = ?1", [id.as_str()])?;
        Ok(())
    }

    /// Not history: the code host has it, and the row is replaced by the next look at it.
    pub fn discussions(&self, review: &ThreadId) -> Result<Option<KeptDiscussions>> {
        let data: Option<String> = self
            .lock()
            .query_row(
                "SELECT data FROM review_discussions WHERE thread_id = ?1",
                [review.as_str()],
                |row| row.get(0),
            )
            .optional()?;
        data.map(|data| decode(&data)).transpose()
    }

    pub fn save_discussions(&self, review: &ThreadId, kept: &KeptDiscussions) -> Result<()> {
        self.lock().execute(
            "INSERT INTO review_discussions (thread_id, data) VALUES (?1, ?2) \
             ON CONFLICT (thread_id) DO UPDATE SET data = excluded.data",
            params![review.as_str(), encode(kept)?],
        )?;
        Ok(())
    }

    /// Not history: a provider's row is replaced by its next report.
    pub fn provider_limits(&self) -> Result<Vec<ProviderLimits>> {
        let conn = self.lock();
        let mut statement = conn.prepare("SELECT data FROM provider_limits ORDER BY provider")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        let mut limits = Vec::new();
        for data in rows {
            limits.push(decode(&data?)?);
        }
        Ok(limits)
    }

    pub fn save_provider_limits(&self, limits: &ProviderLimits) -> Result<()> {
        self.lock().execute(
            "INSERT INTO provider_limits (provider, data) VALUES (?1, ?2) \
             ON CONFLICT (provider) DO UPDATE SET data = excluded.data",
            params![limits.provider.as_str(), encode(limits)?],
        )?;
        Ok(())
    }

    /// Settings, not history: a row is replaced when the automation changes.
    pub fn automations(&self) -> Result<Vec<Automation>> {
        let conn = self.lock();
        let mut statement = conn.prepare("SELECT data FROM automations ORDER BY created_at, id")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        let mut automations = Vec::new();
        for data in rows {
            automations.push(decode(&data?)?);
        }
        Ok(automations)
    }

    pub fn save_automation(&self, automation: &Automation) -> Result<()> {
        self.lock().execute(
            "INSERT INTO automations (id, created_at, data) VALUES (?1, ?2, ?3) \
             ON CONFLICT (id) DO UPDATE SET data = excluded.data",
            params![
                automation.id.as_str(),
                automation.created_at.cast_signed(),
                encode(automation)?
            ],
        )?;
        Ok(())
    }

    pub fn delete_automation(&self, id: &AutomationId) -> Result<()> {
        self.lock().execute("DELETE FROM automations WHERE id = ?1", [id.as_str()])?;
        Ok(())
    }

    /// Also forgets the automation's oldest runs past [`AUTOMATION_RUNS_KEPT`].
    pub fn add_automation_run(&self, run: &AutomationRun) -> Result<()> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO automation_runs (automation_id, data) VALUES (?1, ?2)",
            params![run.automation_id.as_str(), encode(run)?],
        )?;
        tx.execute(
            "DELETE FROM automation_runs WHERE automation_id = ?1 AND id NOT IN \
             (SELECT id FROM automation_runs WHERE automation_id = ?1 ORDER BY id DESC LIMIT ?2)",
            params![run.automation_id.as_str(), AUTOMATION_RUNS_KEPT as i64],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// An automation's latest runs, newest first.
    pub fn automation_runs(&self, id: &AutomationId, limit: usize) -> Result<Vec<AutomationRun>> {
        let conn = self.lock();
        let mut statement = conn.prepare(
            "SELECT data FROM automation_runs WHERE automation_id = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = statement
            .query_map(params![id.as_str(), limit as i64], |row| row.get::<_, String>(0))?;
        let mut runs = Vec::new();
        for data in rows {
            runs.push(decode(&data?)?);
        }
        Ok(runs)
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        // A panic while holding the lock cannot leave a transaction half-applied:
        // rusqlite rolls back on drop.
        self.conn.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn encode(value: &impl serde::Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(StoreError::Encode)
}

fn decode<T: serde::de::DeserializeOwned>(text: &str) -> Result<T> {
    serde_json::from_str(text).map_err(StoreError::Corrupt)
}

/// Codex used to report its input with the cached input in it, as OpenAI counts it,
/// where every other agent counts the cache apart. Its stored reports are brought to
/// the common count, and the projections, folded from them, folded again.
///
/// The provider is followed through each thread's journal: a thread can change agents.
fn codex_input_without_cache(tx: &Transaction<'_>) -> Result<()> {
    let rows: Vec<(String, i64, String)> = {
        let mut statement = tx.prepare(
            "SELECT thread_id, seq, payload FROM events \
             WHERE json_extract(payload, '$.type') IN \
                   ('thread/created', 'thread/agent', 'usage/updated') \
             ORDER BY thread_id, seq",
        )?;
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?
    };
    let mut update =
        tx.prepare("UPDATE events SET payload = ?3 WHERE thread_id = ?1 AND seq = ?2")?;
    let mut thread = String::new();
    let mut codex = false;
    for (thread_id, seq, payload) in rows {
        if thread_id != thread {
            codex = false;
            thread.clone_from(&thread_id);
        }
        let mut payload: serde_json::Value = decode(&payload)?;
        match payload["type"].as_str() {
            Some("thread/created") => codex = payload["thread"]["provider"] == "codex",
            Some("thread/agent") => codex = payload["provider"] == "codex",
            Some("usage/updated") if codex => {
                for part in ["total", "last"] {
                    let tokens = &mut payload["usage"][part];
                    let cached = tokens["cached_input_tokens"].as_u64().unwrap_or(0);
                    if let Some(input) = tokens["input_tokens"].as_u64() {
                        tokens["input_tokens"] = input.saturating_sub(cached).into();
                    }
                }
                update.execute(params![thread_id, seq, encode(&payload)?])?;
            }
            _ => {}
        }
    }
    rebuild_projections(tx)
}

fn rebuild_projections(tx: &Transaction<'_>) -> Result<()> {
    let ids: Vec<String> = {
        let mut statement = tx.prepare("SELECT id FROM threads")?;
        statement.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?
    };
    let mut statement =
        tx.prepare("SELECT seq, ts, payload FROM events WHERE thread_id = ?1 ORDER BY seq")?;
    for id in ids {
        let thread_id = ThreadId::new(id.as_str());
        let mut thread: Option<Thread> = None;
        let rows = statement.query_map([id.as_str()], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, String>(2)?))
        })?;
        for row in rows {
            let (seq, ts, payload) = row?;
            let event = ThreadEvent {
                thread_id: thread_id.clone(),
                seq: seq.cast_unsigned(),
                ts: ts.cast_unsigned(),
                payload: decode(&payload)?,
            };
            if thread.is_none()
                && let EventPayload::ThreadCreated { thread: created } = &event.payload
            {
                let mut created = created.as_ref().clone();
                created.last_seq = 0;
                thread = Some(created);
            }
            // A journal that does not start with its creation keeps the stored projection.
            let Some(thread) = thread.as_mut() else { break };
            thread.apply(&event);
        }
        if let Some(thread) = thread {
            save_thread(tx, &thread)?;
        }
    }
    Ok(())
}

fn load_thread(tx: &Transaction<'_>, id: &ThreadId) -> Result<Option<Thread>> {
    let data: Option<String> = tx
        .query_row("SELECT data FROM threads WHERE id = ?1", [id.as_str()], |row| row.get(0))
        .optional()?;
    Ok(match data {
        Some(data) => Some(decode(&data)?),
        None => None,
    })
}

fn insert_thread(tx: &Transaction<'_>, thread: &Thread) -> Result<()> {
    tx.execute(
        "INSERT INTO threads (id, created_at, data) VALUES (?1, ?2, ?3)",
        params![thread.id.as_str(), thread.created_at.cast_signed(), encode(thread)?],
    )?;
    Ok(())
}

fn save_thread(tx: &Transaction<'_>, thread: &Thread) -> Result<()> {
    tx.execute(
        "UPDATE threads SET data = ?2 WHERE id = ?1",
        params![thread.id.as_str(), encode(thread)?],
    )?;
    Ok(())
}

/// What counts as the agent's reply in a transcript: a settled agent message.
const REPLY: &str = "json_extract(payload, '$.type') = 'item/completed' \
                     AND json_extract(payload, '$.item.type') = 'agentMessage'";

/// An entry of a transcript, and the rewind that took it out of the conversation.
struct Said {
    seq: u64,
    entry: TranscriptEntry,
    rewound: Option<u64>,
}

impl qcc_domain::HasSeq for Said {
    fn seq(&self) -> u64 {
        self.seq
    }
}

fn transcript_entry(payload: EventPayload) -> Option<TranscriptEntry> {
    match payload {
        EventPayload::InputSubmitted { text, .. } => {
            Some(TranscriptEntry { role: Role::User, text })
        }
        EventPayload::ItemCompleted {
            item: Item { shape: ItemShape::AgentMessage { text }, .. },
            ..
        } => Some(TranscriptEntry { role: Role::Agent, text }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use qcc_domain::{
        Delta, IconColor, ItemKey, ProjectIcon, TextChannel, ThreadStatus, TurnStatus,
    };
    use qcc_runtime::{ForkStart, NewThread, SequentialMint, Supervisor};

    use super::*;

    #[test]
    fn projects_are_saved_replaced_and_deleted() {
        let store = Store::open_in_memory().unwrap();
        let mut project = Project {
            id: ProjectId::new("p"),
            name: "App".into(),
            folders: vec!["/src/app".into()],
            created_at: 5,
            icon: None,
            color: None,
        };
        store.save_project(&project).unwrap();
        project.folders.push("/src/api".into());
        project.icon = Some(ProjectIcon::Emoji { emoji: "🛒".into() });
        project.color = Some(IconColor::Teal);
        store.save_project(&project).unwrap();
        assert_eq!(store.projects().unwrap(), [project.clone()]);
        store.delete_project(&project.id).unwrap();
        assert!(store.projects().unwrap().is_empty());
    }

    #[test]
    fn provider_limits_are_kept_per_provider_and_replaced() {
        use qcc_domain::{LimitWindow, RateLimits};
        let store = Store::open_in_memory().unwrap();
        let window = |used| LimitWindow {
            id: "five_hour".into(),
            label: "5-hour".into(),
            scope: None,
            used_percent: used,
            resets_at: Some(1_000),
            window_minutes: Some(300),
            status: None,
        };
        let report = |used| RateLimits { plan: None, windows: vec![window(used)], complete: true };
        let codex = ProviderLimits::new("codex".into(), report(4), 1);
        let mut claude = ProviderLimits::new("claude-code".into(), report(10), 1);
        store.save_provider_limits(&codex).unwrap();
        store.save_provider_limits(&claude).unwrap();
        claude.merge(report(42), 2);
        store.save_provider_limits(&claude).unwrap();
        assert_eq!(store.provider_limits().unwrap(), [claude, codex]);
    }

    #[test]
    fn automations_keep_their_latest_runs_and_take_them_along() {
        use qcc_domain::{
            AutomationOutcome, AutomationOverlap, AutomationSpec, AutomationThreadMode,
            AutomationTrigger, ProviderId,
        };
        let store = Store::open_in_memory().unwrap();
        let mut automation = Automation {
            id: AutomationId::new("a"),
            spec: AutomationSpec {
                name: "Nightly".into(),
                schedule: "@daily".into(),
                prompt: "check".into(),
                provider: ProviderId::new("echo"),
                cwd: "/src".into(),
                environment: None,
                model: None,
                effort: None,
                permission_mode: None,
                thread_mode: AutomationThreadMode::New,
                overlap: AutomationOverlap::Skip,
                catch_up: false,
                enabled: true,
            },
            created_at: 1,
            thread_id: None,
            anchor: 1,
        };
        store.save_automation(&automation).unwrap();
        automation.spec.enabled = false;
        store.save_automation(&automation).unwrap();
        assert_eq!(store.automations().unwrap(), [automation.clone()]);

        let run = |at: u64| AutomationRun {
            automation_id: automation.id.clone(),
            at,
            scheduled_for: Some(at),
            trigger: AutomationTrigger::Schedule,
            outcome: AutomationOutcome::Skipped,
            thread_id: None,
            reason: None,
        };
        let total = AUTOMATION_RUNS_KEPT as u64 + 5;
        for at in 0..total {
            store.add_automation_run(&run(at)).unwrap();
        }
        let runs = store.automation_runs(&automation.id, 1000).unwrap();
        assert_eq!(runs.len(), AUTOMATION_RUNS_KEPT);
        assert_eq!(runs[0].at, total - 1, "newest first");
        assert_eq!(store.automation_runs(&automation.id, 2).unwrap().len(), 2);

        store.delete_automation(&automation.id).unwrap();
        assert!(store.automations().unwrap().is_empty());
        assert!(store.automation_runs(&automation.id, 1000).unwrap().is_empty());
    }

    #[test]
    fn the_discussions_of_a_review_are_kept_as_last_read() {
        let store = Store::open_in_memory().unwrap();
        let mut supervisor = Supervisor::new(|| Box::new(SequentialMint::default()));
        store.append(&scenario(&mut supervisor)).unwrap();
        let review: ThreadId = "a".into();
        assert_eq!(store.discussions(&review).unwrap(), None);
        let mut kept = KeptDiscussions { read_at: Some(1), ..KeptDiscussions::default() };
        store.save_discussions(&review, &kept).unwrap();
        kept.read_at = Some(2);
        store.save_discussions(&review, &kept).unwrap();
        assert_eq!(store.discussions(&review).unwrap(), Some(kept));
    }

    #[test]
    fn comments_are_kept_per_thread_and_go_with_it() {
        let store = Store::open_in_memory().unwrap();
        let mut supervisor = Supervisor::new(|| Box::new(SequentialMint::default()));
        store.append(&scenario(&mut supervisor)).unwrap();
        let comment = |id: &str, thread: &str, created_at: u64| LineComment {
            id: CommentId::new(id),
            thread_id: ThreadId::new(thread),
            path: "src/lib.rs".into(),
            line: 3,
            side: qcc_domain::DiffSide::New,
            quote: Some("let x = 1;".into()),
            text: "name it".into(),
            created_at,
            resolved_at: None,
            resolution: None,
            sent_at: None,
            author: None,
        };
        let mut first = comment("c1", "a", 10);
        store.save_comment(&comment("c2", "a", 20)).unwrap();
        store.save_comment(&first).unwrap();
        store.save_comment(&comment("c3", "b", 5)).unwrap();
        first.resolved_at = Some(30);
        first.resolution = Some("renamed".into());
        store.save_comment(&first).unwrap();

        let ids = |thread: &str| -> Vec<String> {
            let comments = store.comments(&thread.into()).unwrap();
            comments.into_iter().map(|c| c.id.0).collect()
        };
        assert_eq!(ids("a"), ["c1", "c2"]);
        assert_eq!(store.comment(&"c1".into()).unwrap(), Some(first));
        store.delete_comment(&"c2".into()).unwrap();
        assert_eq!(ids("a"), ["c1"]);
        assert_eq!(store.comment(&"zzz".into()).unwrap(), None);
        // A comment cannot outlive its thread, nor be left on one that is not there.
        store.lock().execute("DELETE FROM threads WHERE id = 'b'", []).unwrap();
        assert!(ids("b").is_empty());
        assert!(store.save_comment(&comment("c4", "nope", 1)).is_err());
    }

    fn new_thread(id: &str) -> NewThread {
        NewThread {
            id: id.into(),
            provider: "echo".into(),
            cwd: "/work".into(),
            environment: None,
            model: None,
            effort: None,
            parent: None,
            project: None,
            permission_mode: None,
            skills_enabled: Vec::new(),
            skills_disabled: Vec::new(),
            started_by: None,
            hidden: false,
            automation: None,
            fork: None,
        }
    }

    fn scenario(supervisor: &mut Supervisor) -> Vec<ThreadEvent> {
        let mut journal = supervisor.create(new_thread("a"), 1).unwrap();
        journal.extend(supervisor.create(new_thread("b"), 2).unwrap());
        for (id, ts) in [("a", 10), ("b", 20)] {
            let engine = supervisor.engine(&id.into()).unwrap();
            journal.extend(engine.submit_input(format!("hello from {id}").into(), ts));
            journal.extend(engine.session_started(Some(format!("sess-{id}")), false, ts + 1));
            journal.extend(engine.apply_deltas(
                [
                    Delta::TurnOpen,
                    Delta::ItemTextDelta {
                        parent: None,
                        key: ItemKey::Stream("assistant".into()),
                        channel: TextChannel::AgentMessage,
                        text: "hi".into(),
                    },
                ],
                ts + 2,
            ));
        }
        let engine = supervisor.engine(&"a".into()).unwrap();
        journal.extend(engine.apply_deltas(
            [Delta::TurnBoundary {
                status: TurnStatus::Completed,
                error: None,
                claim_if_idle: false,
                point: None,
            }],
            30,
        ));
        journal
    }

    #[test]
    fn journal_and_projection_roundtrip() {
        let store = Store::open_in_memory().unwrap();
        let mut supervisor = Supervisor::new(|| Box::new(SequentialMint::default()));
        let journal = scenario(&mut supervisor);
        // Persist in the batches a daemon would: split anywhere.
        for batch in journal.chunks(3) {
            store.append(batch).unwrap();
        }

        let threads = store.threads().unwrap();
        assert_eq!(threads.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        for thread in &threads {
            assert_eq!(Some(thread), supervisor.thread(&thread.id), "projection drifted");
            assert_eq!(store.thread(&thread.id).unwrap().as_ref(), Some(thread));
        }
        assert_eq!(threads[0].status, ThreadStatus::Idle);
        assert_eq!(threads[1].status, ThreadStatus::Active);
        assert_eq!(threads[1].title.as_deref(), Some("hello from b"));

        let a: Vec<_> = journal.iter().filter(|e| e.thread_id.as_str() == "a").cloned().collect();
        assert_eq!(store.events(&"a".into(), 0).unwrap(), a);
        assert_eq!(store.events(&"a".into(), 4).unwrap(), a[4..]);
        assert_eq!(store.events(&"a".into(), 999).unwrap(), vec![]);
        assert_eq!(store.events_until(&"a".into(), 1, 3).unwrap(), a[1..3]);
        assert_eq!(store.events_until(&"a".into(), 3, 1).unwrap(), vec![]);
        assert_eq!(store.event(&"a".into(), 3).unwrap().as_ref(), Some(&a[2]));
        for (id, seq) in [("a", 0), ("a", 999), ("a", u64::MAX), ("zzz", 1)] {
            assert_eq!(store.event(&id.into(), seq).unwrap(), None);
        }
        assert_eq!(store.thread(&"zzz".into()).unwrap(), None);

        // `a` settled its reply; `b` is still streaming one.
        let user = |text: &str| TranscriptEntry { role: Role::User, text: text.into() };
        let agent = |text: &str| TranscriptEntry { role: Role::Agent, text: text.into() };
        assert_eq!(
            store.transcript(&"a".into(), false).unwrap(),
            [user("hello from a"), agent("hi")]
        );
        assert_eq!(store.transcript(&"a".into(), true).unwrap(), [agent("hi")]);
        assert_eq!(store.transcript(&"b".into(), false).unwrap(), [user("hello from b")]);
        assert_eq!(store.transcript(&"b".into(), true).unwrap(), []);
    }

    #[test]
    fn a_fork_s_conversation_begins_with_the_one_it_was_forked_from() {
        let store = Store::open_in_memory().unwrap();
        let mut supervisor = Supervisor::new(|| Box::new(SequentialMint::default()));
        let mut journal = scenario(&mut supervisor);
        let (turn, seq) = journal
            .iter()
            .find_map(|event| match &event.payload {
                EventPayload::TurnCompleted { turn_id, .. } if event.thread_id.as_str() == "a" => {
                    Some((turn_id.clone(), event.seq))
                }
                _ => None,
            })
            .unwrap();
        // `a` goes on after the fork; the fork does not hear of it.
        let engine = supervisor.engine(&"a".into()).unwrap();
        journal.extend(engine.submit_input("later in a".into(), 40));
        let mut fork = new_thread("f");
        fork.fork = Some(ForkStart {
            origin: qcc_domain::ForkOrigin { thread: "a".into(), turn, seq },
            provider_session: "sess-a".into(),
            point: "p1".into(),
        });
        journal.extend(supervisor.create(fork, 50).unwrap());
        store.append(&journal).unwrap();

        let user = |text: &str| TranscriptEntry { role: Role::User, text: text.into() };
        let agent = |text: &str| TranscriptEntry { role: Role::Agent, text: text.into() };
        assert_eq!(
            store.transcript(&"f".into(), false).unwrap(),
            [user("hello from a"), agent("hi")]
        );
        assert_eq!(store.transcript(&"f".into(), true).unwrap(), [agent("hi")]);
        let thread = store.thread(&"f".into()).unwrap().unwrap();
        assert_eq!(thread.provider_session.as_deref(), Some("sess-a"));
        assert_eq!(thread.fork_at.as_deref(), Some("p1"));

        let engine = supervisor.engine(&"f".into()).unwrap();
        store.append(&engine.submit_input("in the fork".into(), 60)).unwrap();
        assert_eq!(
            store.transcript(&"f".into(), false).unwrap(),
            [user("hello from a"), agent("hi"), user("in the fork")]
        );
        // Started afresh, the fork's conversation is its own.
        store.append(&engine.record(EventPayload::ConversationReset, 70)).unwrap();
        store.append(&engine.submit_input("fresh".into(), 80)).unwrap();
        assert_eq!(store.transcript(&"f".into(), false).unwrap(), [user("fresh")]);
    }

    #[test]
    fn a_rewound_conversation_leaves_out_the_turns_after_the_rewind_until_undone() {
        let store = Store::open_in_memory().unwrap();
        let mut supervisor = Supervisor::new(|| Box::new(SequentialMint::default()));
        let journal = scenario(&mut supervisor);
        store.append(&journal).unwrap();
        let id: ThreadId = "a".into();
        let before = store.transcript(&id, false).unwrap();
        let last = journal.iter().filter(|e| e.thread_id == id).map(|e| e.seq).max().unwrap();
        let engine = supervisor.engine(&id).unwrap();
        store.append(&engine.submit_input("later".into(), 60)).unwrap();
        let rewound = EventPayload::ThreadRewound {
            turn_id: qcc_domain::TurnId::new("t"),
            number: 1,
            turn_seq: last,
            provider_session: "s".into(),
            point: "1".into(),
            previous_session: None,
            previous_fork_at: None,
            files: None,
        };
        let events = engine.record(rewound, 70);
        let rewind = events[0].seq;
        store.append(&events).unwrap();
        assert_eq!(store.transcript(&id, false).unwrap(), before);
        assert_eq!(
            store.transcript(&id, true).unwrap(),
            before
                .iter()
                .rev()
                .find(|entry| entry.role == Role::Agent)
                .cloned()
                .into_iter()
                .collect::<Vec<_>>()
        );
        store.append(&engine.submit_input("instead".into(), 80)).unwrap();
        let user = |text: &str| TranscriptEntry { role: Role::User, text: text.into() };
        assert_eq!(store.transcript(&id, false).unwrap().last(), Some(&user("instead")));
        let undone = EventPayload::RewindUndone {
            rewind_seq: rewind,
            provider_session: None,
            fork_at: None,
            files: None,
        };
        store.append(&engine.record(undone, 90)).unwrap();
        let all = store.transcript(&id, false).unwrap();
        assert!(all.contains(&user("later")), "{all:?}");
    }

    #[test]
    fn rejects_gaps_and_orphans_atomically() {
        let store = Store::open_in_memory().unwrap();
        let mut supervisor = Supervisor::new(|| Box::new(SequentialMint::default()));
        let journal = scenario(&mut supervisor);
        let a: Vec<_> = journal.iter().filter(|e| e.thread_id.as_str() == "a").cloned().collect();

        assert!(matches!(store.append(&a[1..]), Err(StoreError::MissingThread(_))));

        let mut gap = a.clone();
        gap.remove(2);
        assert!(matches!(store.append(&gap), Err(StoreError::OutOfOrder { last: 2, got: 4, .. })));
        assert_eq!(store.threads().unwrap(), vec![]);

        store.append(&a).unwrap();
        assert!(matches!(store.append(&a[a.len() - 1..]), Err(StoreError::OutOfOrder { .. })));
        assert_eq!(store.events(&"a".into(), 0).unwrap().len(), a.len());
    }

    #[test]
    fn survives_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("qcc.db");
        let mut supervisor = Supervisor::new(|| Box::new(SequentialMint::default()));
        let journal = scenario(&mut supervisor);
        Store::open(&path).unwrap().append(&journal).unwrap();

        let store = Store::open(&path).unwrap();
        assert_eq!(store.threads().unwrap().len(), 2);
        assert_eq!(store.thread(&"b".into()).unwrap().as_ref(), supervisor.thread(&"b".into()));
        assert_eq!(store.events(&"b".into(), 0).unwrap().len(), 7);
        assert_eq!(store.events(&"b".into(), u64::MAX).unwrap().len(), 0);
    }

    fn spending(supervisor: &mut Supervisor, ts: u64) -> Vec<ThreadEvent> {
        let engine = supervisor.engine(&"a".into()).unwrap();
        let total = qcc_domain::TokenUsage {
            input_tokens: 100,
            output_tokens: 7,
            cached_input_tokens: None,
        };
        let mut events = engine.submit_input("more".to_owned().into(), ts);
        events.extend(engine.apply_deltas([Delta::TurnOpen], ts));
        events.extend(engine.apply_deltas(
            [
                Delta::Usage {
                    usage: qcc_domain::UsageSnapshot {
                        total,
                        last: total,
                        model_context_window: Some(1000),
                        context_used: Some(100),
                    },
                },
                Delta::TurnBoundary {
                    status: TurnStatus::Failed,
                    error: None,
                    claim_if_idle: false,
                    point: None,
                },
            ],
            ts + 500,
        ));
        events
    }

    #[test]
    fn spending_is_projected_and_kept_by_the_hour() {
        let store = Store::open_in_memory().unwrap();
        let mut supervisor = Supervisor::new(|| Box::new(SequentialMint::default()));
        store.append(&scenario(&mut supervisor)).unwrap();
        store.append(&spending(&mut supervisor, USAGE_BUCKET_MS + 40)).unwrap();

        let a = store.thread(&"a".into()).unwrap().unwrap();
        assert_eq!(Some(&a), supervisor.thread(&"a".into()), "projection drifted");
        assert_eq!(a.usage.spent.input_tokens, 100);
        assert_eq!((a.usage.context_used, a.usage.context_window), (Some(100), Some(1000)));
        assert_eq!((a.usage.turns_completed, a.usage.turns_failed), (1, 1));

        let history = store.usage_history().unwrap();
        // The scenario's turn in the first hour, the spending in the second; `b` is
        // still in its first turn.
        let hours: Vec<_> = history.iter().map(|b| (b.thread_id.as_str(), b.hour)).collect();
        assert_eq!(hours, [("a", 0), ("a", USAGE_BUCKET_MS)]);
        assert_eq!(history[1].spent.input_tokens, 100);
        assert_eq!((history[1].turns_failed, history[1].working_ms), (1, 500));
    }

    #[test]
    fn uses_of_tools_are_counted_by_the_hour_they_ended() {
        use qcc_domain::{ItemShape, ItemStatus, ToolKind};
        let store = Store::open_in_memory().unwrap();
        let mut supervisor = Supervisor::new(|| Box::new(SequentialMint::default()));
        store.append(&scenario(&mut supervisor)).unwrap();
        let engine = supervisor.engine(&"b".into()).unwrap();
        let tool = |name: &str, server: Option<&str>| ItemShape::Tool {
            subagent: None,
            name: name.into(),
            input: serde_json::Value::Null,
            output: None,
            mcp_server: server.map(Into::into),
            skill: None,
        };
        let key = |name: &str| ItemKey::Provider(name.into());
        let mut events = engine.apply_deltas(
            [
                Delta::ItemOpen {
                    parent: None,
                    key: key("1"),
                    shape: tool("search", Some("docs")),
                },
                Delta::ItemOpen {
                    parent: None,
                    key: key("2"),
                    shape: tool("search", Some("docs")),
                },
            ],
            1_000,
        );
        events.extend(engine.apply_deltas(
            [Delta::ItemClose {
                parent: None,
                key: key("1"),
                shape: tool("search", Some("docs")),
                status: ItemStatus::Completed,
            }],
            1_250,
        ));
        events.extend(engine.apply_deltas(
            [Delta::ItemClose {
                parent: None,
                key: key("2"),
                shape: tool("search", Some("docs")),
                status: ItemStatus::Failed,
            }],
            USAGE_BUCKET_MS + 1_000,
        ));
        store.append(&events).unwrap();

        let history = store.tool_history().unwrap();
        let mcp: Vec<_> = history.iter().filter(|b| b.kind == ToolKind::Mcp).collect();
        assert_eq!(mcp.len(), 2, "{history:#?}");
        assert_eq!((mcp[0].hour, mcp[0].calls, mcp[0].failed, mcp[0].duration_ms), (0, 1, 0, 250));
        assert_eq!(mcp[0].server.as_deref(), Some("docs"));
        assert_eq!((mcp[1].hour, mcp[1].calls, mcp[1].failed), (USAGE_BUCKET_MS, 1, 1));
        assert_eq!(mcp[1].duration_ms, USAGE_BUCKET_MS);
    }

    #[test]
    fn projections_made_by_an_older_fold_are_folded_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("qcc.db");
        let mut supervisor = Supervisor::new(|| Box::new(SequentialMint::default()));
        let store = Store::open(&path).unwrap();
        store.append(&scenario(&mut supervisor)).unwrap();
        store.append(&spending(&mut supervisor, 100)).unwrap();
        // As an older build left it: a projection without usage, and no version.
        {
            let mut conn = store.lock();
            let tx = conn.transaction().unwrap();
            let mut stale = load_thread(&tx, &"a".into()).unwrap().unwrap();
            stale.usage = ThreadUsage::default();
            save_thread(&tx, &stale).unwrap();
            tx.execute("DELETE FROM meta", []).unwrap();
            tx.commit().unwrap();
        }
        drop(store);

        let store = Store::open(&path).unwrap();
        for id in ["a", "b"] {
            assert_eq!(store.thread(&id.into()).unwrap().as_ref(), supervisor.thread(&id.into()));
        }
    }
    #[test]
    fn codex_input_is_counted_without_its_cache_once() {
        use qcc_domain::{TokenUsage, UsageSnapshot};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("qcc.db");
        let tokens = |input, output, cached| TokenUsage {
            input_tokens: input,
            output_tokens: output,
            cached_input_tokens: cached,
        };
        let report = |total: TokenUsage, last: TokenUsage| Delta::Usage {
            usage: UsageSnapshot { total, last, model_context_window: None, context_used: None },
        };
        let mut supervisor = Supervisor::new(|| Box::new(SequentialMint::default()));
        let mut journal = Vec::new();
        for (id, provider) in [("codex", "codex"), ("claude", "claude-code"), ("switch", "codex")] {
            let thread = NewThread { provider: provider.into(), ..new_thread(id) };
            journal.extend(supervisor.create(thread, 1).unwrap());
        }
        for id in ["codex", "claude", "switch"] {
            let engine = supervisor.engine(&id.into()).unwrap();
            journal.extend(engine.apply_deltas(
                [
                    report(tokens(100, 5, Some(60)), tokens(100, 5, Some(60))),
                    report(tokens(300, 9, Some(250)), tokens(200, 4, Some(190))),
                ],
                10,
            ));
        }
        // A thread that went on with Claude: its reports from then on are Claude's.
        let engine = supervisor.engine(&"switch".into()).unwrap();
        journal.extend(engine.set_agent("claude-code".into(), None, None, 20));
        journal.extend(
            engine.apply_deltas([report(tokens(50, 2, Some(30)), tokens(50, 2, Some(30)))], 30),
        );
        let store = Store::open(&path).unwrap();
        store.append(&journal).unwrap();
        // As a build before the migration left it.
        let counted = MIGRATIONS.iter().position(|step| matches!(step, Migration::Data(_)));
        store.lock().execute_batch("DROP TABLE review_discussions").unwrap();
        store.lock().pragma_update(None, "user_version", counted.unwrap() as u32).unwrap();
        drop(store);

        let reports = |store: &Store, id: &str| -> Vec<(TokenUsage, TokenUsage)> {
            store
                .events(&id.into(), 0)
                .unwrap()
                .into_iter()
                .filter_map(|event| match event.payload {
                    EventPayload::UsageUpdated { usage } => Some((usage.total, usage.last)),
                    _ => None,
                })
                .collect()
        };
        let check = |store: &Store| {
            assert_eq!(
                reports(store, "codex"),
                [
                    (tokens(40, 5, Some(60)), tokens(40, 5, Some(60))),
                    (tokens(50, 9, Some(250)), tokens(10, 4, Some(190))),
                ]
            );
            assert_eq!(
                reports(store, "claude"),
                [
                    (tokens(100, 5, Some(60)), tokens(100, 5, Some(60))),
                    (tokens(300, 9, Some(250)), tokens(200, 4, Some(190))),
                ]
            );
            assert_eq!(
                reports(store, "switch")[2],
                (tokens(50, 2, Some(30)), tokens(50, 2, Some(30)))
            );

            let codex = store.thread(&"codex".into()).unwrap().unwrap().usage;
            assert_eq!(
                (codex.spent, codex.session),
                (tokens(50, 9, Some(250)), tokens(50, 9, Some(250)))
            );
            let claude = store.thread(&"claude".into()).unwrap().unwrap().usage;
            assert_eq!(claude.spent, tokens(300, 9, Some(250)));
            let switch = store.thread(&"switch".into()).unwrap().unwrap().usage;
            assert_eq!(switch.spent, tokens(100, 11, Some(280)));
            let history: u64 =
                store.usage_history().unwrap().iter().map(|b| b.spent.input_tokens).sum();
            assert_eq!(history, 50 + 300 + 100);
        };

        let store = Store::open(&path).unwrap();
        check(&store);
        drop(store);
        // Opened again, the migration is not applied again.
        let store = Store::open(&path).unwrap();
        check(&store);
    }
}

//! The conversation with whoever started the process: requests on stdin, events on stdout, one
//! JSON object a line. The process ends by itself after a while without a recording, which is
//! how the model leaves the memory.

use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use transcribe_cpp::CancelToken;

use crate::engine::{Cancelled, Engine, ModelFiles, Recording};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
enum Request {
    /// A recording starts. The model is loaded if it is not yet.
    Open { session: u64, model: PathBuf, vad: PathBuf },
    /// The next sound: 16 kHz mono, 16-bit little-endian, in base64.
    Audio { session: u64, pcm: String },
    /// Nothing more follows: answer with the whole text.
    Finish { session: u64 },
    /// Drop the recording.
    Cancel { session: u64 },
}

#[derive(Serialize)]
#[serde(tag = "event", rename_all = "kebab-case")]
enum Event<'a> {
    /// The model is on its way into the memory.
    Loading {
        session: u64,
    },
    Loaded {
        session: u64,
        ms: u64,
    },
    /// What is recognized so far: frozen phrases, and the open one, which may still change.
    Live {
        session: u64,
        committed: &'a str,
        draft: &'a str,
    },
    /// The answer to `finish`.
    Text {
        session: u64,
        text: &'a str,
        ms: u64,
    },
    /// The recording cannot be recognized; nothing more follows for it.
    Failed {
        session: u64,
        message: String,
    },
}

#[derive(Default)]
struct Inbox {
    requests: VecDeque<Request>,
    closed: bool,
}

struct Mailbox {
    inbox: Mutex<Inbox>,
    arrived: Condvar,
    cancel: CancelToken,
}

impl Mailbox {
    fn lock(&self) -> MutexGuard<'_, Inbox> {
        self.inbox.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn put(&self, request: Option<Request>) {
        let mut inbox = self.lock();
        // What is being recognized is of no more use: drafts once the recording ended, and
        // everything once it is dropped. Under the lock, so that the worker never clears a
        // cancellation it has not seen the reason for.
        if matches!(request, None | Some(Request::Finish { .. } | Request::Cancel { .. })) {
            self.cancel.cancel();
        }
        match request {
            Some(request) => inbox.requests.push_back(request),
            None => inbox.closed = true,
        }
        self.arrived.notify_one();
    }

    /// Everything that arrived; waits for something up to `patience` when `idle`.
    fn take(&self, idle: bool, patience: Duration) -> (VecDeque<Request>, bool) {
        let mut inbox = self.lock();
        let since = Instant::now();
        while idle && inbox.requests.is_empty() && !inbox.closed {
            let Some(left) = patience.checked_sub(since.elapsed()) else {
                return (VecDeque::new(), true);
            };
            inbox =
                self.arrived.wait_timeout(inbox, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        self.cancel.reset();
        (std::mem::take(&mut inbox.requests), inbox.closed)
    }
}

pub fn serve(threads: usize, idle: Duration) -> Result<()> {
    let mailbox = Arc::new(Mailbox {
        inbox: Mutex::default(),
        arrived: Condvar::new(),
        cancel: CancelToken::new(),
    });
    let reader = mailbox.clone();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            match serde_json::from_str(&line) {
                Ok(request) => reader.put(Some(request)),
                // Without the line itself: it may hold the user's voice.
                Err(error) => eprintln!("a request was not understood: {:?}", error.classify()),
            }
        }
        reader.put(None);
    });
    Worker { threads, mailbox, engine: None, sessions: BTreeMap::new() }.run(idle)
}

struct Worker {
    threads: usize,
    mailbox: Arc<Mailbox>,
    engine: Option<Engine>,
    sessions: BTreeMap<u64, Recording>,
}

impl Worker {
    fn run(mut self, idle: Duration) -> Result<()> {
        loop {
            let busy = self.sessions.values().any(Recording::has_work);
            let (requests, over) = self.mailbox.take(!busy, idle);
            if over {
                return Ok(());
            }
            for request in requests {
                self.handle(request)?;
            }
            self.advance()?;
        }
    }

    fn handle(&mut self, request: Request) -> Result<()> {
        let (session, outcome) = match request {
            Request::Open { session, model, vad } => {
                (session, self.open(session, &ModelFiles { speech: model, vad }))
            }
            Request::Audio { session, pcm } => (session, self.hear(session, &pcm)),
            Request::Finish { session } => (session, self.finish(session)),
            Request::Cancel { session } => {
                self.sessions.remove(&session);
                return Ok(());
            }
        };
        self.settle(session, outcome)
    }

    /// A failure ends its recording and is told; only a closed stdout ends the process.
    fn settle(&mut self, session: u64, outcome: Result<()>) -> Result<()> {
        let Err(error) = outcome else { return Ok(()) };
        self.sessions.remove(&session);
        send(&Event::Failed { session, message: format!("{error:#}") })
    }

    fn open(&mut self, session: u64, files: &ModelFiles) -> Result<()> {
        if !self.engine.as_ref().is_some_and(|engine| engine.runs(files)) {
            // The old model goes first: two at once may not fit.
            self.engine = None;
            self.sessions.clear();
            send(&Event::Loading { session })?;
            let started = Instant::now();
            self.engine = Some(Engine::load(files, self.threads, &self.mailbox.cancel)?);
            send(&Event::Loaded { session, ms: started.elapsed().as_millis() as u64 })?;
        }
        if let Some(engine) = &self.engine {
            self.sessions.insert(session, engine.recording()?);
        }
        Ok(())
    }

    fn hear(&mut self, session: u64, pcm: &str) -> Result<()> {
        // Sound may still arrive for a recording that failed or was dropped.
        let Some(recording) = self.sessions.get_mut(&session) else { return Ok(()) };
        recording.hear(&samples(&STANDARD.decode(pcm)?))
    }

    fn finish(&mut self, session: u64) -> Result<()> {
        let started = Instant::now();
        let mut recording = self
            .sessions
            .remove(&session)
            .context("the recording was dropped for one with another model")?;
        let engine = self.engine.as_mut().context("no model is loaded")?;
        loop {
            match recording.finish(engine)? {
                Ok(text) => {
                    let ms = started.elapsed().as_millis() as u64;
                    return send(&Event::Text { session, text: &text, ms });
                }
                // Cancelled by a request that arrived meanwhile: maybe another recording's.
                Err(Cancelled) => {
                    let inbox = self.mailbox.lock();
                    let dropped = inbox.closed
                        || inbox.requests.iter().any(
                            |request| matches!(request, Request::Cancel { session: id } if *id == session),
                        );
                    if dropped {
                        return Ok(());
                    }
                    self.mailbox.cancel.reset();
                }
            }
        }
    }

    fn advance(&mut self) -> Result<()> {
        let Some(engine) = &mut self.engine else { return Ok(()) };
        let mut failed = Vec::new();
        for (&session, recording) in &mut self.sessions {
            match recording.advance(engine) {
                Ok(Some(true)) => send(&Event::Live {
                    session,
                    committed: recording.committed(),
                    draft: recording.draft(),
                })?,
                Ok(_) => {}
                Err(error) => failed.push((session, error)),
            }
        }
        for (session, error) in failed {
            self.settle(session, Err(error))?;
        }
        Ok(())
    }
}

pub fn samples(pcm: &[u8]) -> Vec<f32> {
    pcm.as_chunks::<2>().0.iter().map(|s| f32::from(i16::from_le_bytes(*s)) / 32768.0).collect()
}

fn send(event: &Event<'_>) -> Result<()> {
    let mut out = std::io::stdout().lock();
    serde_json::to_writer(&mut out, event)?;
    out.write_all(b"\n")?;
    out.flush()?;
    Ok(())
}

//! Voice input of the desktop app recognized on this computer. The work is done by
//! `qcc-speech`, a program that comes with qcc: this plugin starts it, hands it the
//! sound and passes on what it recognizes, and has it download and delete the models.
//!
//! The engine's process loads its model with the first recording and ends by itself some
//! minutes after the last one, which is how the memory is given back.

mod models;

use std::collections::HashMap;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use qcc_plugin_sdk::prelude::*;
use serde_json::{Value, json};

use crate::models::{MODELS, Model, model};

const PROGRAM: &str = "qcc-speech";
/// Ten minutes of sound. The app ends a recording long before; one that goes on past this is
/// not started again when the engine breaks off.
const MOST_KEPT: usize = 16_000 * 2 * 600;
/// Two seconds, for sound that is handed over again.
const PIECE: usize = 16_000 * 2 * 2;
const NO_PROGRAM: &str = "The speech engine that comes with qcc (qcc-speech) was not found.";
/// What the program exits with where its models cannot run.
const PROCESSOR_TOO_OLD: i32 = 3;
const OLD_PROCESSOR: &str = "Speech models need a newer processor, with AVX2.";

/// How much of a file is there.
#[derive(Clone, Copy, Default)]
struct OnDisk {
    whole: Option<u64>,
    partial: u64,
}

/// A quick run of the engine's program that looks at the files or deletes some.
struct Look {
    out: Lines,
    /// Calls to answer with the recognizers.
    asking: Vec<u64>,
    /// Calls to answer once deleting is done, which a look after it is a part of.
    deleting: Vec<u64>,
}

struct Download {
    process: u64,
    out: Lines,
    done: u64,
    /// Which of the model's files is on its way.
    file: usize,
    tokens: Vec<u64>,
}

#[derive(Default)]
struct Engine {
    process: u64,
    out: Lines,
}

struct Recording {
    model: &'static Model,
    loaded: bool,
    /// All that was said, for an engine that has to be started again.
    sound: Vec<u8>,
    /// The engine broke off once already: a second time is the last.
    restarted: bool,
    /// The text the user sees.
    shown: LiveText,
    /// The call that waits for the text.
    finishing: Option<u64>,
    /// Why no text will come any more.
    stopped: Option<String>,
}

/// Text that arrives in pieces, handed on in lines.
#[derive(Default)]
struct Lines(Vec<u8>);

impl Lines {
    fn push(&mut self, data: &[u8]) -> Vec<Value> {
        self.0.extend_from_slice(data);
        let Some(end) = self.0.iter().rposition(|byte| *byte == b'\n') else { return Vec::new() };
        let rest = self.0.split_off(end + 1);
        let whole = std::mem::replace(&mut self.0, rest);
        whole.split(|byte| *byte == b'\n').filter_map(|l| serde_json::from_slice(l).ok()).collect()
    }
}

#[derive(Default)]
struct LocalVoice {
    /// Where the models are, once asked.
    dir: Option<String>,
    /// By file name; none until looked at.
    files: Option<HashMap<String, OnDisk>>,
    looks: HashMap<u64, Look>,
    removals: HashMap<u64, u64>,
    downloads: HashMap<&'static str, Download>,
    /// Why the last download of a model ended.
    errors: HashMap<&'static str, String>,
    /// Why no model can be used, whichever it is.
    unusable: Option<&'static str>,
    engine: Option<Engine>,
    recordings: HashMap<u64, Recording>,
    next_token: u64,
}

qcc_plugin_sdk::export_plugin!(LocalVoice);

fn run(args: Vec<String>, workload: Option<String>) -> Result<u64, String> {
    process::spawn(&process::SpawnOptions {
        program: PROGRAM.into(),
        args,
        env: Vec::new(),
        cwd: None,
        workload,
    })
}

fn complete(token: u64, answer: Result<Outcome, &str>) {
    if let Err(error) = completions::complete(token, answer.as_ref().map_err(|error| *error)) {
        log::warn(format!("an answer could not be handed over: {error}"));
    }
}

fn changed() {
    if let Err(error) = transcription::changed() {
        log::warn(error);
    }
}

fn megabytes(bytes: u64) -> u64 {
    bytes / 1_000_000
}

fn why_download_ended(event: &Value, size: u64) -> String {
    let done = event["done"].as_u64().unwrap_or(0);
    match event["reason"].as_str() {
        Some("space") => {
            let needs = megabytes(size - done.min(size));
            match event["free"].as_u64() {
                Some(free) => {
                    format!("Not enough disk space: needs {needs} MB, {} MB free.", megabytes(free))
                }
                None => format!("Not enough disk space: needs {needs} MB."),
            }
        }
        Some("refused") => "Hugging Face does not give the model out.".into(),
        Some("checksum") => "What arrived was damaged and is thrown away.".into(),
        Some("disk") => "The model could not be written to the disk.".into(),
        _ if done == 0 => "Hugging Face could not be reached. Check the connection.".into(),
        _ => format!("The download broke off at {} MB. Check the connection.", megabytes(done)),
    }
}

impl LocalVoice {
    fn token(&mut self) -> u64 {
        self.next_token += 1;
        self.next_token
    }

    fn path(&mut self, name: &str) -> Result<String, String> {
        if self.dir.is_none() {
            // Writing is how a plugin learns where its folder is.
            let note = own_files::write(
                "models/README",
                "Speech models of qcc's voice input. Delete them in Settings, Voice.\n",
            )?;
            self.dir = note.strip_suffix("README").map(str::to_owned);
        }
        let dir = self.dir.as_ref().ok_or("the folder of the models is not known")?;
        Ok(format!("{dir}{name}"))
    }

    // ----- what is on the disk

    fn look(&mut self, asking: Vec<u64>, deleting: Vec<u64>) -> Result<(), String> {
        let mut args = vec!["files".to_owned()];
        for model in &MODELS {
            for file in model.files() {
                args.push(self.path(file.name)?);
            }
        }
        let process = run(args, None).inspect_err(|error| {
            log::warn(error);
            self.unusable = Some(NO_PROGRAM);
        })?;
        self.looks.insert(process, Look { out: Lines::default(), asking, deleting });
        Ok(())
    }

    fn look_again(&mut self) {
        if let Err(error) = self.look(Vec::new(), Vec::new()) {
            log::warn(error);
        }
    }

    fn looked(&mut self, look: Look) {
        for token in look.asking {
            complete(token, Ok(Outcome::Recognizers(self.list())));
        }
        for token in look.deleting {
            complete(token, Ok(Outcome::Done));
        }
        changed();
    }

    fn on_disk(&self, name: &str) -> OnDisk {
        self.files.as_ref().and_then(|files| files.get(name)).copied().unwrap_or_default()
    }

    fn installed(&self, model: &Model) -> bool {
        model.files().iter().all(|file| self.on_disk(file.name).whole == Some(file.size))
    }

    fn list(&self) -> Vec<Recognizer> {
        MODELS
            .iter()
            .map(|model| Recognizer {
                id: model.id.into(),
                name: model.name.into(),
                description: model.description.into(),
                place: RecognizerPlace::ThisComputer,
                live: true,
                size: Some(model.speech.size),
                state: self.state(model),
            })
            .collect()
    }

    fn state(&self, model: &Model) -> RecognizerState {
        if let Some(why) = self.unusable {
            RecognizerState::Unavailable(why.into())
        } else if let Some(download) = self.downloads.get(model.id) {
            RecognizerState::Installing(download.done)
        } else if self.installed(model) {
            RecognizerState::Ready
        } else {
            let there = self.on_disk(model.speech.name);
            RecognizerState::NotInstalled(UnfinishedInstall {
                done: there.whole.unwrap_or(there.partial),
                error: self.errors.get(model.id).cloned(),
            })
        }
    }

    // ----- downloads

    fn download(
        &mut self,
        model: &'static Model,
        file: usize,
        done: u64,
        tokens: Vec<u64>,
    ) -> Result<(), String> {
        let what = model.files()[file];
        let to = self.path(what.name)?;
        let size = what.size.to_string();
        let args =
            ["download", "--url", what.url, "--sha256", what.sha256, "--size", &size, "--to"];
        let args = args.iter().map(|arg| (*arg).to_owned()).chain([to]).collect();
        let process = run(args, None)?;
        let out = Lines::default();
        self.downloads.insert(model.id, Download { process, out, done, file, tokens });
        changed();
        Ok(())
    }

    fn download_said(&mut self, id: &'static str, data: &[u8]) {
        let Some(download) = self.downloads.get_mut(id) else { return };
        let Ok(model) = model(id) else { return };
        for event in download.out.push(data) {
            match event["event"].as_str() {
                Some("progress") if download.file == 0 => {
                    download.done = event["done"].as_u64().unwrap_or(download.done);
                    changed();
                }
                Some("failed") => {
                    let size = model.files()[download.file].size;
                    self.errors.insert(id, why_download_ended(&event, size));
                }
                _ => {}
            }
        }
    }

    fn download_ended(&mut self, id: &'static str, code: Option<i32>) {
        let Some(download) = self.downloads.remove(id) else { return };
        let Ok(model) = model(id) else { return };
        let mut error = None;
        if code == Some(0) {
            let next = download.file + 1;
            if next < model.files().len() {
                match self.download(model, next, download.done, download.tokens.clone()) {
                    Ok(()) => return,
                    Err(why) => error = Some(why),
                }
            } else {
                // Known without another look, so that whoever waited finds it ready.
                let files = self.files.get_or_insert_default();
                for file in model.files() {
                    files.insert(file.name.into(), OnDisk { whole: Some(file.size), partial: 0 });
                }
                self.errors.remove(id);
                for token in download.tokens {
                    complete(token, Ok(Outcome::Done));
                }
                changed();
                return;
            }
        }
        let error = error.unwrap_or_else(|| {
            let broke_off = json!({ "reason": "connection", "done": download.done });
            self.errors
                .get(id)
                .cloned()
                .unwrap_or_else(|| why_download_ended(&broke_off, model.speech.size))
        });
        self.errors.insert(id, error.clone());
        for token in download.tokens {
            complete(token, Err(&error));
        }
        self.look_again();
    }

    fn stop_download(&mut self, id: &str) {
        let Some(download) = self.downloads.remove(id) else { return };
        let _ = process::kill(download.process);
        for token in download.tokens {
            complete(token, Err("The download was stopped."));
        }
    }

    // ----- the engine

    fn tell(&mut self, request: &Value) -> Result<(), String> {
        let process = match &self.engine {
            Some(engine) => engine.process,
            None => {
                let process = run(vec!["serve".into()], Some("voice".into()))?;
                self.engine = Some(Engine { process, out: Lines::default() });
                process
            }
        };
        process::write_stdin(process, format!("{request}\n").as_bytes())
    }

    fn sound(&mut self, id: u64, pcm: &[u8]) -> Result<(), String> {
        self.tell(&json!({ "op": "audio", "session": id, "pcm": STANDARD.encode(pcm) }))
    }

    fn begin(&mut self, id: u64, model: &'static Model) -> Result<(), String> {
        let request = json!({
            "op": "open",
            "session": id,
            "model": self.path(model.speech.name)?,
            "vad": self.path(models::VAD.name)?,
        });
        let had_one = self.engine.is_some();
        self.tell(&request).or_else(|error| {
            // One left from an earlier recording may have died without its end being told yet.
            self.engine = None;
            if had_one { self.tell(&request) } else { Err(error) }
        })
    }

    fn show(&mut self, id: u64, text: LiveText) {
        let Some(recording) = self.recordings.get_mut(&id) else { return };
        if let Err(error) = transcription::live(id, &text) {
            log::warn(error);
        }
        recording.shown = text;
    }

    /// The same text as before, though the engine is doing otherwise.
    fn show_stage(&mut self, id: u64, stage: LiveStage) {
        let Some(recording) = self.recordings.get(&id) else { return };
        let LiveText { committed, draft, .. } = recording.shown.clone();
        self.show(id, LiveText { committed, draft, stage });
    }

    fn engine_said(&mut self, event: &Value) {
        let Some(id) = event["session"].as_u64() else { return };
        let Some(recording) = self.recordings.get_mut(&id) else { return };
        let name = recording.model.name;
        let text = |name: &str| event[name].as_str().unwrap_or_default().to_owned();
        match event["event"].as_str() {
            Some("loading") if !recording.restarted => self.show_stage(id, LiveStage::Starting),
            Some("loaded") => {
                log::info(format!("{name} loaded in {} ms", event["ms"]));
                recording.loaded = true;
                let nothing_to_catch_up = recording.shown.committed.is_empty();
                if nothing_to_catch_up {
                    self.show_stage(id, LiveStage::Hearing);
                }
            }
            Some("live") => {
                recording.loaded = true;
                let (committed, draft) = (text("committed"), text("draft"));
                // An engine started again goes through the recording from its start: what the
                // user has read already does not go away meanwhile. It may come out a little
                // shorter the second time.
                let behind = recording.shown.stage == LiveStage::Restarting
                    && (committed.len() + draft.len()) * 10 < recording.shown.committed.len() * 9;
                if !behind {
                    self.show(id, LiveText { committed, draft, stage: LiveStage::Hearing });
                }
            }
            Some("text") => {
                if let Some(token) = recording.finishing {
                    complete(token, Ok(Outcome::Transcript(text("text"))));
                    self.recordings.remove(&id);
                }
            }
            Some("failed") => {
                log::warn(format!("{name} failed: {}", text("message")));
                if recording.loaded {
                    self.end_engine(&format!("{name} failed"));
                } else {
                    self.give_up(id, format!("{name} could not start"));
                }
            }
            _ => {}
        }
    }

    /// The user is told at once. The recording itself goes on and is answered at its end: it
    /// is the app's to keep.
    fn give_up(&mut self, id: u64, why: String) {
        let Some(recording) = self.recordings.get_mut(&id) else { return };
        if let Some(token) = recording.finishing {
            complete(token, Err(&why));
            self.recordings.remove(&id);
            return;
        }
        recording.sound = Vec::new();
        recording.stopped = Some(why.clone());
        self.show_stage(id, LiveStage::Stopped(why));
    }

    /// Hands a new engine all it has to know to go on with the recording.
    fn restart(&mut self, id: u64) -> Result<(), String> {
        let Some(recording) = self.recordings.get_mut(&id) else { return Ok(()) };
        recording.restarted = true;
        recording.loaded = false;
        let (model, finishing) = (recording.model, recording.finishing.is_some());
        let sound = std::mem::take(&mut recording.sound);
        self.show_stage(id, LiveStage::Restarting);
        let told = self.begin(id, model).and_then(|()| {
            sound.chunks(PIECE).try_for_each(|piece| self.sound(id, piece))?;
            if finishing { self.tell(&json!({ "op": "finish", "session": id })) } else { Ok(()) }
        });
        if let Some(recording) = self.recordings.get_mut(&id) {
            recording.sound = sound;
        }
        told
    }

    /// The engine is gone: what it was needed for is started again, once.
    fn engine_ended(&mut self, why: impl Fn(&Recording) -> String) {
        self.engine = None;
        for id in self.recordings.keys().copied().collect::<Vec<_>>() {
            let recording = &self.recordings[&id];
            if recording.stopped.is_some() {
                continue;
            }
            let why = why(recording);
            if recording.restarted || recording.sound.len() >= MOST_KEPT {
                self.give_up(id, why);
                continue;
            }
            log::warn(format!("{why}: starting it again"));
            if let Err(error) = self.restart(id) {
                log::warn(error);
                self.give_up(id, why);
            }
        }
    }

    fn engine_exited(&mut self, code: Option<i32>, out_of_memory: bool) {
        if !self.recordings.is_empty() {
            log::warn(format!("the speech engine ended with {code:?} while it was needed"));
        }
        self.engine_ended(|recording| {
            let name = recording.model.name;
            if out_of_memory {
                format!("{name} ran out of memory")
            } else if recording.loaded {
                format!("{name} stopped working")
            } else {
                format!("{name} could not start")
            }
        });
    }

    fn end_engine(&mut self, why: &str) {
        if let Some(engine) = self.engine.take() {
            let _ = process::kill(engine.process);
            self.engine_ended(|_| why.to_owned());
        }
    }
}

impl Transcriber for LocalVoice {
    fn recognizers(&mut self) -> Result<Reply<Vec<Recognizer>>, String> {
        if self.files.is_some() {
            return Ok(Reply::Now(self.list()));
        }
        let token = self.token();
        Ok(match self.look(vec![token], Vec::new()) {
            Ok(()) => Reply::Later(token),
            Err(_) => Reply::Now(self.list()),
        })
    }

    fn open(&mut self, open: OpenRecording) -> Result<(), String> {
        let model = model(&open.recognizer)?;
        self.begin(open.recording, model).map_err(|error| {
            log::warn(error);
            format!("{} could not start", model.name)
        })?;
        let recording = Recording {
            model,
            loaded: false,
            sound: Vec::new(),
            restarted: false,
            shown: LiveText {
                committed: String::new(),
                draft: String::new(),
                stage: LiveStage::Hearing,
            },
            finishing: None,
            stopped: None,
        };
        self.recordings.insert(open.recording, recording);
        Ok(())
    }

    fn audio(&mut self, audio: RecordingAudio) {
        let Some(recording) = self.recordings.get_mut(&audio.recording) else { return };
        if recording.stopped.is_some() {
            return;
        }
        if recording.sound.len() < MOST_KEPT {
            recording.sound.extend_from_slice(&audio.pcm);
        }
        // An engine that is gone is told of by its exit, and the next one gets this too.
        if self.engine.is_some() {
            let _ = self.sound(audio.recording, &audio.pcm);
        }
    }

    fn finish(&mut self, id: u64) -> Result<Reply<String>, String> {
        let token = self.token();
        let recording =
            self.recordings.get_mut(&id).ok_or("The recording is not there any more.")?;
        if let Some(why) = recording.stopped.clone() {
            self.recordings.remove(&id);
            return Err(why);
        }
        recording.finishing = Some(token);
        // As with sound: should the engine be gone, its exit starts another.
        let _ = self.tell(&json!({ "op": "finish", "session": id }));
        Ok(Reply::Later(token))
    }

    fn cancel(&mut self, id: u64) {
        let Some(recording) = self.recordings.remove(&id) else { return };
        if let Some(token) = recording.finishing {
            complete(token, Err("The recording was dropped."));
        }
        if self.engine.is_some() {
            let _ = self.tell(&json!({ "op": "cancel", "session": id }));
        }
    }

    fn install(&mut self, id: String) -> Result<Reply<()>, String> {
        let model = model(&id)?;
        let token = self.token();
        if let Some(download) = self.downloads.get_mut(model.id) {
            download.tokens.push(token);
            return Ok(Reply::Later(token));
        }
        if self.installed(model) {
            return Ok(Reply::Now(()));
        }
        self.errors.remove(model.id);
        let done = self.on_disk(model.speech.name).partial;
        self.download(model, 0, done, vec![token])?;
        Ok(Reply::Later(token))
    }

    fn stop_install(&mut self, id: String) -> Result<(), String> {
        self.stop_download(&id);
        self.look_again();
        Ok(())
    }

    fn uninstall(&mut self, id: String) -> Result<Reply<()>, String> {
        let model = model(&id)?;
        self.stop_download(model.id);
        // Not to be started again: the model it would load is about to go.
        let of_model =
            self.recordings.iter().filter(|(_, recording)| recording.model.id == model.id);
        for id in of_model.map(|(id, _)| *id).collect::<Vec<_>>() {
            self.give_up(id, format!("{} was deleted", model.name));
        }
        self.end_engine("The speech engine was stopped");
        self.errors.remove(model.id);
        let path = self.path(model.speech.name)?;
        let process = run(vec!["remove".into(), path], None)?;
        let token = self.token();
        self.removals.insert(process, token);
        Ok(Reply::Later(token))
    }
}

impl Plugin for LocalVoice {
    fn transcriber(&mut self) -> Option<&mut dyn Transcriber> {
        Some(self)
    }

    fn on_process(&mut self, event: ProcessEvent) {
        let process = event.process();
        if self.engine.as_ref().is_some_and(|engine| engine.process == process) {
            match event {
                ProcessEvent::Stdout { data, .. } => {
                    let engine = self.engine.as_mut();
                    for event in engine.map(|engine| engine.out.push(&data)).unwrap_or_default() {
                        self.engine_said(&event);
                    }
                }
                ProcessEvent::Stderr { data, .. } => log::warn(String::from_utf8_lossy(&data)),
                ProcessEvent::Exit { code, out_of_memory, .. } => {
                    self.engine_exited(code, out_of_memory);
                }
            }
            return;
        }
        let download = self.downloads.iter().find(|(_, d)| d.process == process).map(|(id, _)| *id);
        if let Some(id) = download {
            match event {
                ProcessEvent::Stdout { data, .. } => self.download_said(id, &data),
                ProcessEvent::Stderr { data, .. } => log::warn(String::from_utf8_lossy(&data)),
                ProcessEvent::Exit { code, .. } => self.download_ended(id, code),
            }
            return;
        }
        if let Some(look) = self.looks.get_mut(&process) {
            match event {
                ProcessEvent::Stdout { data, .. } => {
                    for line in look.out.push(&data) {
                        let name = line["file"].as_str().and_then(|path| path.rsplit('/').next());
                        let there = OnDisk {
                            whole: line["size"].as_u64(),
                            partial: line["partial"].as_u64().unwrap_or(0),
                        };
                        if let Some(name) = name {
                            self.files.get_or_insert_default().insert(name.to_owned(), there);
                        }
                    }
                }
                ProcessEvent::Stderr { data, .. } => log::warn(String::from_utf8_lossy(&data)),
                ProcessEvent::Exit { code, .. } => {
                    self.unusable = (code == Some(PROCESSOR_TOO_OLD)).then_some(OLD_PROCESSOR);
                    self.files.get_or_insert_default();
                    if let Some(look) = self.looks.remove(&process) {
                        self.looked(look);
                    }
                }
            }
            return;
        }
        if let ProcessEvent::Exit { code, .. } = event
            && let Some(token) = self.removals.remove(&process)
        {
            if code != Some(0) {
                complete(token, Err("The model could not be deleted."));
                self.look_again();
            } else if self.look(Vec::new(), vec![token]).is_err() {
                complete(token, Err(NO_PROGRAM));
            }
        }
    }
}

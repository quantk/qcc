//! The plugin on the real wasm host, with an engine the test plays: what happens to a
//! recording when the engine breaks off.

use std::sync::{Arc, Mutex};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use qcc_plugin_host::PluginError;
use qcc_plugin_host::services::{
    ProcessBackend, ProcessHandle, ProcessOutput, ProcessSink, SpawnOptions,
};
use qcc_plugin_testkit::{
    Bench, LiveStage, LiveText, Outcome, PluginRequest, RecognizerState, ThreadsAnswer,
    ThreadsCall, TranscriptionRequest,
};
use serde_json::{Value, json};

const GIGAAM: &str = "gigaam-v4";

/// One run of the engine's program.
struct Run {
    /// How it was started: `serve`, or a quick look at the files.
    args: Vec<String>,
    sink: ProcessSink,
    asked: Vec<Value>,
    gone: bool,
}

#[derive(Clone, Default)]
struct Engines(Arc<Mutex<Vec<Run>>>);

struct Pipe {
    runs: Engines,
    run: usize,
}

impl ProcessBackend for Engines {
    fn spawn(
        &self,
        options: SpawnOptions,
        sink: ProcessSink,
    ) -> Result<Box<dyn ProcessHandle>, String> {
        assert_eq!(options.program, "qcc-speech");
        let mut runs = self.0.lock().unwrap();
        runs.push(Run { args: options.args, sink, asked: Vec::new(), gone: false });
        Ok(Box::new(Pipe { runs: self.clone(), run: runs.len() - 1 }))
    }
}

impl ProcessHandle for Pipe {
    fn write_stdin(&mut self, data: &[u8]) -> Result<(), String> {
        let run = &mut self.runs.0.lock().unwrap()[self.run];
        if run.gone {
            return Err("Broken pipe".into());
        }
        let lines = data.split(|byte| *byte == b'\n').filter(|line| !line.is_empty());
        run.asked.extend(lines.map(|line| serde_json::from_slice::<Value>(line).unwrap()));
        Ok(())
    }

    fn close_stdin(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn kill(&mut self) -> Result<(), String> {
        self.runs.0.lock().unwrap()[self.run].gone = true;
        Ok(())
    }
}

impl Engines {
    fn count(&self) -> usize {
        self.0.lock().unwrap().len()
    }

    fn says(&self, run: usize, event: &Value) {
        let sink = self.0.lock().unwrap()[run].sink.clone();
        sink(ProcessOutput::Stdout(format!("{event}\n").into_bytes()));
    }

    /// The pipe breaks at once; that the process ended is told apart from it.
    fn breaks(&self, run: usize) {
        self.0.lock().unwrap()[run].gone = true;
    }

    fn ends(&self, run: usize) {
        self.breaks(run);
        self.exit(run, None);
    }

    fn exits(&self, run: usize) {
        self.exits_with(run, 0);
    }

    fn exits_with(&self, run: usize, code: i32) {
        self.exit(run, Some(code));
    }

    fn exit(&self, run: usize, code: Option<i32>) {
        let sink = self.0.lock().unwrap()[run].sink.clone();
        sink(ProcessOutput::Exit { code, out_of_memory: false });
    }

    fn ops(&self, run: usize) -> Vec<String> {
        let runs = self.0.lock().unwrap();
        runs[run].asked.iter().map(|asked| asked["op"].as_str().unwrap().to_owned()).collect()
    }

    fn sound(&self, run: usize) -> Vec<u8> {
        let runs = self.0.lock().unwrap();
        let sound = runs[run].asked.iter().filter_map(|asked| asked["pcm"].as_str());
        sound.flat_map(|pcm| STANDARD.decode(pcm).unwrap()).collect()
    }
}

fn start() -> (Bench, Engines) {
    let engines = Engines::default();
    let bench = Bench::bundled("local-voice")
        .daemon(|call| match call {
            ThreadsCall::WriteFile { path, .. } => {
                Ok(ThreadsAnswer::File(Some(format!("/own/{path}"))))
            }
            other => Err(format!("unexpected {other:?}")),
        })
        .processes(Arc::new(engines.clone()))
        .build();
    (bench, engines)
}

fn open(bench: &Bench, recording: u64) {
    let open = TranscriptionRequest::Open { recording, recognizer: GIGAAM.into() };
    assert_eq!(bench.call(PluginRequest::Transcription(open)), Ok(Outcome::Done));
}

fn say(bench: &Bench, recording: u64, pcm: &[u8]) {
    let audio = TranscriptionRequest::Audio { recording, pcm: pcm.to_vec() };
    bench.post(PluginRequest::Transcription(audio));
}

/// The text of the recording, while `meanwhile` plays what the engine does.
fn finish(bench: &Bench, id: u64, meanwhile: impl FnOnce()) -> Result<Outcome, PluginError> {
    std::thread::scope(|scope| {
        let request = PluginRequest::Transcription(TranscriptionRequest::Finish(id));
        let answer = scope.spawn(|| bench.call(request));
        std::thread::sleep(std::time::Duration::from_millis(100));
        meanwhile();
        answer.join().unwrap()
    })
}

/// `LiveText` cannot be printed, so that nobody's words end up in a log.
type Told = (String, String, LiveStage);

fn told(bench: &Bench) -> Vec<Told> {
    bench.handle().flush_blocking();
    let news = bench.take_live().into_iter();
    news.map(|(_, LiveText { committed, draft, stage })| (committed, draft, stage)).collect()
}

fn live(committed: &str, draft: &str, stage: LiveStage) -> Told {
    (committed.into(), draft.into(), stage)
}

fn hears(engines: &Engines, run: usize, committed: &str, draft: &str) {
    let event = json!({ "event": "live", "session": 1, "committed": committed, "draft": draft });
    engines.says(run, &event);
}

fn loads(engines: &Engines, run: usize) {
    engines.says(run, &json!({ "event": "loading", "session": 1 }));
    engines.says(run, &json!({ "event": "loaded", "session": 1, "ms": 5 }));
}

#[test]
fn an_engine_that_dies_is_started_again_and_catches_up() {
    let (bench, engines) = start();
    open(&bench, 1);
    loads(&engines, 0);
    say(&bench, 1, &[1, 2]);
    hears(&engines, 0, "The first sentence.", "And the");
    told(&bench);

    engines.ends(0);
    let before = live("The first sentence.", "And the", LiveStage::Restarting);
    assert_eq!(told(&bench), [before], "what was heard stays, and the user is told");
    assert_eq!(engines.count(), 2);
    say(&bench, 1, &[3, 4]);
    assert_eq!(engines.ops(1), ["open", "audio", "audio"]);
    assert_eq!(engines.sound(1), [1, 2, 3, 4], "nothing that was said is missing");

    loads(&engines, 1);
    hears(&engines, 1, "", "The first");
    assert_eq!(told(&bench), [], "the text the user has read does not go away");
    hears(&engines, 1, "The first sentence.", "And the second");
    let after = live("The first sentence.", "And the second", LiveStage::Hearing);
    assert_eq!(told(&bench), [after]);

    let text = finish(&bench, 1, || {
        engines.says(1, &json!({ "event": "text", "session": 1, "text": "Both of them." }));
    });
    assert_eq!(text, Ok(Outcome::Transcript("Both of them.".into())));
}

#[test]
fn the_second_time_the_user_is_told_at_once_and_the_recording_ends_with_the_reason() {
    let (bench, engines) = start();
    open(&bench, 1);
    loads(&engines, 0);
    say(&bench, 1, &[1, 2]);
    hears(&engines, 0, "", "The first");
    engines.ends(0);
    told(&bench);
    loads(&engines, 1);
    told(&bench);

    engines.ends(1);
    let reason = "GigaAM v4 stopped working";
    assert_eq!(told(&bench), [live("", "The first", LiveStage::Stopped(reason.into()))]);
    say(&bench, 1, &[3, 4]);
    assert_eq!(engines.count(), 2, "it is not started a third time");
    let error = finish(&bench, 1, || {}).unwrap_err().to_string();
    assert!(error.contains(reason), "{error}");

    open(&bench, 1);
    assert_eq!(engines.count(), 3, "the next recording gets an engine again");
}

#[test]
fn an_engine_that_dies_over_the_last_words_is_asked_for_them_again() {
    let (bench, engines) = start();
    open(&bench, 1);
    loads(&engines, 0);
    say(&bench, 1, &[1, 2]);
    let text = finish(&bench, 1, || {
        engines.ends(0);
        bench.handle().flush_blocking();
        assert_eq!(engines.ops(1), ["open", "audio", "finish"]);
        engines.says(1, &json!({ "event": "text", "session": 1, "text": "All of it." }));
    });
    assert_eq!(text, Ok(Outcome::Transcript("All of it.".into())));
}

#[test]
fn a_failure_while_recognizing_starts_another_engine() {
    let (bench, engines) = start();
    open(&bench, 1);
    loads(&engines, 0);
    say(&bench, 1, &[1, 2]);
    engines.says(0, &json!({ "event": "failed", "session": 1, "message": "no" }));
    assert_eq!(told(&bench).last().unwrap().2, LiveStage::Restarting);
    assert_eq!(engines.ops(1), ["open", "audio"]);
    // The end of the one that was stopped is not the end of the new one.
    engines.ends(0);
    assert_eq!(told(&bench), []);
}

#[test]
fn a_model_that_does_not_load_is_not_tried_again() {
    let (bench, engines) = start();
    open(&bench, 1);
    engines.says(0, &json!({ "event": "loading", "session": 1 }));
    engines.says(0, &json!({ "event": "failed", "session": 1, "message": "bad file" }));
    let reason = "GigaAM v4 could not start";
    assert_eq!(told(&bench).last().unwrap().2, LiveStage::Stopped(reason.into()));
    assert_eq!(engines.count(), 1);
}

#[test]
fn an_engine_that_died_unnoticed_does_not_stop_the_next_recording() {
    let (bench, engines) = start();
    open(&bench, 1);
    bench.post(PluginRequest::Transcription(TranscriptionRequest::Cancel(1)));
    engines.breaks(0);
    open(&bench, 1);
    assert_eq!(engines.ops(1), ["open"]);
}

#[test]
fn deleting_the_model_in_use_ends_the_recording_and_starts_nothing() {
    let (bench, engines) = start();
    open(&bench, 1);
    loads(&engines, 0);
    told(&bench);
    let uninstall = PluginRequest::Transcription(TranscriptionRequest::Uninstall(GIGAAM.into()));
    std::thread::scope(|scope| {
        let answer = scope.spawn(|| bench.call(uninstall));
        while engines.count() < 2 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        engines.exits(1);
        while engines.count() < 3 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        engines.exits(2);
        assert_eq!(answer.join().unwrap(), Ok(Outcome::Done));
    });
    let reason = "GigaAM v4 was deleted";
    assert_eq!(told(&bench).last().unwrap().2, LiveStage::Stopped(reason.into()));
    let started: Vec<_> = engines.0.lock().unwrap().iter().map(|run| run.args[0].clone()).collect();
    assert_eq!(started, ["serve", "remove", "files"]);
}

#[test]
fn a_processor_the_engine_cannot_run_on_is_told_before_anything_is_downloaded() {
    let (bench, engines) = start();
    let ask = PluginRequest::Transcription(TranscriptionRequest::Recognizers);
    let answer = std::thread::scope(|scope| {
        let answer = scope.spawn(|| bench.call(ask));
        while engines.count() < 1 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        engines.exits_with(0, 3);
        answer.join().unwrap()
    });
    let Ok(Outcome::Recognizers(all)) = answer else { panic!("not the recognizers") };
    let reason = "Speech models need a newer processor, with AVX2.";
    assert!(all.iter().all(|one| one.state == RecognizerState::Unavailable(reason.into())));
}

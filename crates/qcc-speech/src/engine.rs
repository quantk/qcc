//! The model and one recording on its way through it.

use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result};
use transcribe_cpp::{
    CancelToken, Error, Model, RunOptions, Session, SessionOptions, VadSession, VadSessionOptions,
};

use crate::phrases::{Job, Phrases};

/// Which files to run: the speech model and the voice detector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelFiles {
    pub speech: PathBuf,
    pub vad: PathBuf,
}

pub struct Engine {
    files: ModelFiles,
    speech: Session,
    vad: Model,
    cancel: CancelToken,
}

/// Recognizing was given up on: the recording ended or was dropped.
#[derive(Debug)]
pub struct Cancelled;

impl Engine {
    pub fn load(files: &ModelFiles, threads: usize, cancel: &CancelToken) -> Result<Self> {
        let speech = load(&files.speech)?;
        let options = SessionOptions { n_threads: threads as i32, ..Default::default() };
        let mut speech = speech.session_with(&options)?;
        speech.set_cancel_token(cancel);
        let vad = load(&files.vad)?;
        Ok(Self { files: files.clone(), speech, vad, cancel: cancel.clone() })
    }

    pub fn runs(&self, files: &ModelFiles) -> bool {
        self.files == *files
    }

    pub fn recording(&self) -> Result<Recording> {
        // One frame is too little work to share between threads.
        let vad = self.vad.vad_session_with(&VadSessionOptions { n_threads: 1 })?;
        Ok(Recording { sound: Vec::new(), vad, phrases: Phrases::default() })
    }

    fn recognize(&mut self, sound: &[f32]) -> Result<Result<String, Cancelled>> {
        match self.speech.run(sound, &RunOptions::default()) {
            Ok(transcript) => Ok(Ok(transcript.text.trim().to_owned())),
            Err(Error::Aborted { .. }) => Ok(Err(Cancelled)),
            // The model hears less than one step of its own in it.
            Err(Error::InputTooShort(_)) => Ok(Ok(String::new())),
            Err(_) if self.cancel.is_cancelled() => Ok(Err(Cancelled)),
            Err(error) => Err(error.into()),
        }
    }
}

fn load(path: &Path) -> Result<Model> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    Model::load(path).with_context(|| format!("{name} could not be loaded"))
}

pub struct Recording {
    sound: Vec<f32>,
    vad: VadSession,
    phrases: Phrases,
}

impl Recording {
    pub fn hear(&mut self, sound: &[f32]) -> Result<()> {
        self.sound.extend_from_slice(sound);
        let voice = self.vad.stream_feed(sound)?;
        self.phrases.hear(&voice.probs, &self.sound);
        Ok(())
    }

    /// Recognizes what is worth it now. Returns whether the text shown changed; none when there
    /// was nothing to do.
    pub fn advance(&mut self, engine: &mut Engine) -> Result<Option<bool>> {
        let Some(job) = self.phrases.next_job() else { return Ok(None) };
        let started = Instant::now();
        Ok(Some(match engine.recognize(&self.sound[job.range()])? {
            Ok(text) => self.phrases.done(&job, &text, started.elapsed()),
            Err(Cancelled) => false,
        }))
    }

    pub fn has_work(&self) -> bool {
        self.phrases.next_job().is_some()
    }

    pub fn next_job(&self) -> Option<Job> {
        self.phrases.next_job()
    }

    pub fn committed(&self) -> &str {
        self.phrases.committed()
    }

    pub fn draft(&self) -> &str {
        self.phrases.draft()
    }

    /// The whole recording once more, in one piece: the text that counts.
    pub fn finish(&mut self, engine: &mut Engine) -> Result<Result<String, Cancelled>> {
        let rest = self.vad.stream_flush()?;
        self.phrases.hear(&rest.probs, &self.sound);
        let Some(voice) = self.phrases.voice() else { return Ok(Ok(String::new())) };
        engine.recognize(&self.sound[voice.start..voice.end.min(self.sound.len())])
    }
}

//! Voice input: the user's speech turned into text by plugins with the `transcription`
//! permission. Which recognizers there are and where they send recordings is the plugins'
//! business; the core keeps which one the user chose, and hands recordings to that one
//! alone: when it fails the user is told, and the recording goes nowhere else.

use std::collections::HashMap;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use qcc_plugin_host::{
    LiveStage, LiveText, Outcome, PluginHandle, PluginRequest, Recognizer, RecognizerState,
    TranscriptionNews, TranscriptionRequest,
};
use qcc_protocol::jsonrpc::{RpcError, codes};
use qcc_protocol::methods::{
    Empty, MAX_VOICE_AUDIO_BYTES, VOICE_LIVE, VOICE_UPDATED, VoiceAudioParams, VoiceChoice,
    VoiceLiveNotification, VoiceLiveStage, VoiceOpenResult, VoiceRecognizer, VoiceRecognizerState,
    VoiceRecordingParams, VoiceStatusResult, VoiceTranscribeParams, VoiceTranscribeResult,
    VoiceUpdatedNotification,
};
use tokio::sync::mpsc::UnboundedSender;

use super::{Command, Core, Responder, notify};

/// Asked each time voice input may be offered: a plugin that cannot tell at once has
/// nothing to offer.
const STATUS_TIMEOUT: Duration = Duration::from_secs(3);
/// A plugin's own request may take up to 120 s (`http.send`).
const TRANSCRIBE_TIMEOUT: Duration = Duration::from_secs(150);

const NO_RECOGNIZER: &str = "Voice input is not set up: choose what turns speech into text.";

/// Recordings that go on, by the id both the client and the plugin know them by.
#[derive(Default)]
pub(super) struct Recordings {
    open: HashMap<u64, Recording>,
    last: u64,
}

struct Recording {
    connection: u64,
    out: UnboundedSender<String>,
    plugin: String,
}

fn failed(message: impl Into<String>) -> RpcError {
    RpcError::new(codes::PLUGIN_ERROR, message.into())
}

fn recognizer_info(plugin: &str, recognizer: Recognizer) -> VoiceRecognizer {
    VoiceRecognizer {
        plugin: plugin.to_owned(),
        id: recognizer.id,
        name: recognizer.name,
        description: recognizer.description,
        local: recognizer.local,
        live: recognizer.live,
        size: recognizer.size,
        state: match recognizer.state {
            RecognizerState::Ready => VoiceRecognizerState::Ready,
            RecognizerState::Unavailable(reason) => VoiceRecognizerState::Unavailable { reason },
            RecognizerState::NotInstalled { done, error } => {
                VoiceRecognizerState::NotInstalled { done, error }
            }
            RecognizerState::Installing { done } => VoiceRecognizerState::Installing { done },
        },
    }
}

/// Every recognizer of every plugin, all asked at once.
async fn recognizers(plugins: &[PluginHandle]) -> Vec<VoiceRecognizer> {
    let asked: Vec<_> = plugins
        .iter()
        .cloned()
        .map(|plugin| {
            tokio::spawn(async move {
                let request = PluginRequest::Transcription(TranscriptionRequest::Recognizers);
                let id = plugin.id();
                match tokio::time::timeout(STATUS_TIMEOUT, plugin.call(request)).await {
                    Ok(Ok(Outcome::Recognizers(all))) => {
                        return all.into_iter().map(|one| recognizer_info(id, one)).collect();
                    }
                    Ok(Ok(other)) => tracing::warn!(id, ?other, "recognizers were asked for"),
                    Ok(Err(error)) => tracing::warn!(id, %error, "cannot tell its recognizers"),
                    Err(_) => tracing::warn!(id, "did not tell its recognizers in time"),
                }
                Vec::new()
            })
        })
        .collect();
    let mut all = Vec::new();
    for task in asked {
        all.extend(task.await.unwrap_or_default());
    }
    all
}

fn status(all: Vec<VoiceRecognizer>, choice: Option<VoiceChoice>) -> VoiceStatusResult {
    let ready = |one: &&VoiceRecognizer| one.state == VoiceRecognizerState::Ready;
    let used = match &choice {
        Some(choice) => {
            all.iter().find(|one| one.plugin == choice.plugin && one.id == choice.recognizer)
        }
        None => all.iter().find(ready),
    };
    let reason = match used.map(|one| (&one.name, &one.state)) {
        Some((_, VoiceRecognizerState::Ready)) => None,
        Some((_, VoiceRecognizerState::Unavailable { reason })) => Some(reason.clone()),
        Some((name, _)) => Some(format!("{name} is not on this computer.")),
        None => Some(NO_RECOGNIZER.into()),
    };
    let chosen = choice.or_else(|| {
        used.map(|one| VoiceChoice { plugin: one.plugin.clone(), recognizer: one.id.clone() })
    });
    VoiceStatusResult { recognizers: all, chosen, reason }
}

/// The recognizer in use and its plugin, if it can be used now.
async fn in_use(
    plugins: Vec<PluginHandle>,
    choice: Option<VoiceChoice>,
) -> Result<(PluginHandle, VoiceRecognizer), RpcError> {
    let status = status(recognizers(&plugins).await, choice);
    if let Some(reason) = status.reason {
        return Err(failed(reason));
    }
    let chosen = status.chosen.ok_or_else(|| failed(NO_RECOGNIZER))?;
    let recognizer = status
        .recognizers
        .into_iter()
        .find(|one| one.plugin == chosen.plugin && one.id == chosen.recognizer);
    let plugin = plugins.into_iter().find(|plugin| plugin.id() == chosen.plugin);
    plugin.zip(recognizer).ok_or_else(|| failed(NO_RECOGNIZER))
}

async fn transcript(
    plugin: &PluginHandle,
    request: TranscriptionRequest,
) -> Result<VoiceTranscribeResult, RpcError> {
    let request = PluginRequest::Transcription(request);
    match tokio::time::timeout(TRANSCRIBE_TIMEOUT, plugin.call(request)).await {
        Ok(Ok(Outcome::Transcript(text))) => Ok(VoiceTranscribeResult { text }),
        Ok(Ok(_)) => Err(failed(format!("{} did not answer with text.", plugin.id()))),
        Ok(Err(error)) => Err(failed(error.to_string())),
        Err(_) => Err(failed("The recording was not turned into text in time.")),
    }
}

/// The recording in bytes, or why it is not taken.
fn decode_audio(params: &VoiceTranscribeParams) -> Result<Vec<u8>, RpcError> {
    let invalid = |message: String| RpcError::new(codes::INVALID_PARAMS, message);
    let too_long = || {
        invalid(format!(
            "The recording is too long: voice input takes up to {} MiB.",
            MAX_VOICE_AUDIO_BYTES / 1024 / 1024
        ))
    };
    if params.audio.len() > MAX_VOICE_AUDIO_BYTES.div_ceil(3) * 4 {
        return Err(too_long());
    }
    let audio = STANDARD
        .decode(params.audio.as_bytes())
        .map_err(|error| invalid(format!("voice.transcribe: the audio is not base64: {error}")))?;
    if audio.len() > MAX_VOICE_AUDIO_BYTES {
        return Err(too_long());
    }
    if audio.is_empty() {
        return Err(invalid("The recording is empty.".into()));
    }
    let mime = params.mime.trim();
    if mime.is_empty() || mime.len() > 200 || !mime.is_ascii() || mime.contains(['\r', '\n']) {
        return Err(invalid(format!("voice.transcribe: {mime:?} is not a media type")));
    }
    Ok(audio)
}

impl Core {
    /// By id, so that their order does not depend on when each was turned on.
    fn transcribers(&self) -> Vec<PluginHandle> {
        let mut plugins: Vec<PluginHandle> = self
            .host
            .plugins()
            .iter()
            .filter(|plugin| plugin.permissions().transcription)
            .cloned()
            .collect();
        plugins.sort_by(|a, b| a.id().cmp(b.id()));
        plugins
    }

    fn transcriber(&self, id: &str) -> Result<PluginHandle, RpcError> {
        let plugin = self.host.plugin(id).filter(|plugin| plugin.permissions().transcription);
        plugin.cloned().ok_or_else(|| {
            RpcError::new(codes::INVALID_PARAMS, format!("no plugin {id} turns speech into text"))
        })
    }

    pub(super) fn voice_status(&self, responder: Responder) {
        let (plugins, choice) = (self.transcribers(), self.settings.voice.clone());
        tokio::spawn(async move {
            responder.reply(Ok(status(recognizers(&plugins).await, choice)));
        });
    }

    fn voice_updated(&mut self) {
        self.watchers.retain(|watcher| {
            let params = VoiceUpdatedNotification { subscription: watcher.subscription };
            notify(&watcher.out, VOICE_UPDATED, params)
        });
    }

    fn voice_use(&mut self, choice: VoiceChoice) -> Result<Empty, RpcError> {
        let mut next = self.settings.clone();
        next.voice = Some(choice);
        self.save_settings(next)?;
        self.voice_updated();
        Ok(Empty {})
    }

    pub(super) fn voice_choose(&self, choice: VoiceChoice, responder: Responder) {
        let (plugins, commands) = (self.transcribers(), self.commands.clone());
        tokio::spawn(async move {
            if let Err(error) = in_use(plugins, Some(choice.clone())).await {
                return responder.reply::<Empty>(Err(error));
            }
            let step = move |core: &mut Core| responder.reply(core.voice_use(choice));
            let _ = commands.send(Command::Continue(Box::new(step)));
        });
    }

    /// Answered at once: getting it may take long, and its state tells how it goes.
    pub(super) fn voice_install(&self, choice: VoiceChoice) -> Result<Empty, RpcError> {
        let plugin = self.transcriber(&choice.plugin)?;
        let commands = self.commands.clone();
        tokio::spawn(async move {
            let request = TranscriptionRequest::Install(choice.recognizer.clone());
            match plugin.call(PluginRequest::Transcription(request)).await {
                Ok(_) => {
                    let step = move |core: &mut Core| {
                        if let Err(error) = core.voice_use(choice) {
                            tracing::warn!(%error, "cannot use the recognizer just installed");
                        }
                    };
                    let _ = commands.send(Command::Continue(Box::new(step)));
                }
                Err(error) => {
                    tracing::info!(recognizer = choice.recognizer, %error, "not installed");
                }
            }
        });
        Ok(Empty {})
    }

    pub(super) fn voice_stop_install(&self, choice: VoiceChoice, responder: Responder) {
        let request = TranscriptionRequest::StopInstall(choice.recognizer);
        self.voice_ask(&choice.plugin, request, responder);
    }

    pub(super) fn voice_uninstall(&self, choice: VoiceChoice, responder: Responder) {
        let request = TranscriptionRequest::Uninstall(choice.recognizer);
        self.voice_ask(&choice.plugin, request, responder);
    }

    fn voice_ask(&self, plugin: &str, request: TranscriptionRequest, responder: Responder) {
        let plugin = match self.transcriber(plugin) {
            Ok(plugin) => plugin,
            Err(error) => return responder.reply::<Empty>(Err(error)),
        };
        tokio::spawn(async move {
            let answer = plugin.call(PluginRequest::Transcription(request)).await;
            responder.reply(answer.map(|_| Empty {}).map_err(|error| failed(error.to_string())));
        });
    }

    pub(super) fn voice_transcribe(&self, params: VoiceTranscribeParams, responder: Responder) {
        let audio = match decode_audio(&params) {
            Ok(audio) => audio,
            Err(error) => return responder.reply::<Empty>(Err(error)),
        };
        let (plugins, choice) = (self.transcribers(), self.settings.voice.clone());
        tokio::spawn(async move {
            let (plugin, recognizer) = match in_use(plugins, choice).await {
                Ok(used) => used,
                Err(error) => return responder.reply::<Empty>(Err(error)),
            };
            let request = TranscriptionRequest::Transcribe {
                recognizer: recognizer.id,
                audio,
                mime: params.mime.trim().to_owned(),
                hint: params.hint.filter(|hint| !hint.trim().is_empty()),
            };
            responder.reply(transcript(&plugin, request).await);
        });
    }

    // ----- recordings that go on

    pub(super) fn voice_open(&self, connection: u64, responder: Responder) {
        let (plugins, choice) = (self.transcribers(), self.settings.voice.clone());
        let commands = self.commands.clone();
        tokio::spawn(async move {
            match in_use(plugins, choice).await {
                Ok((plugin, recognizer)) => {
                    let step = move |core: &mut Core| {
                        core.voice_opened(connection, plugin, recognizer.id, responder);
                    };
                    let _ = commands.send(Command::Continue(Box::new(step)));
                }
                Err(error) => responder.reply::<Empty>(Err(error)),
            }
        });
    }

    fn voice_opened(
        &mut self,
        connection: u64,
        plugin: PluginHandle,
        recognizer: String,
        responder: Responder,
    ) {
        // The client may have left while the plugins were asked.
        let Some(out) = responder.out().filter(|out| !out.is_closed()) else { return };
        self.voice.last += 1;
        let recording = self.voice.last;
        let entry = Recording { connection, out, plugin: plugin.id().to_owned() };
        self.voice.open.insert(recording, entry);
        let commands = self.commands.clone();
        tokio::spawn(async move {
            let request = TranscriptionRequest::Open { recording, recognizer };
            let answer = plugin.call(PluginRequest::Transcription(request)).await;
            if answer.is_err() {
                let over = move |core: &mut Core| drop(core.voice.open.remove(&recording));
                let _ = commands.send(Command::Continue(Box::new(over)));
            }
            let answer = answer.map(|_| VoiceOpenResult { recording });
            responder.reply(answer.map_err(|error| failed(error.to_string())));
        });
    }

    /// The plugin of a recording that is this connection's.
    fn voice_plugin(&self, connection: u64, recording: u64) -> Option<&PluginHandle> {
        let open = self.voice.open.get(&recording).filter(|open| open.connection == connection)?;
        self.host.plugin(&open.plugin)
    }

    pub(super) fn voice_audio(
        &self,
        connection: u64,
        params: VoiceAudioParams,
    ) -> Result<Empty, RpcError> {
        let VoiceAudioParams { recording, pcm } = params;
        let pcm = STANDARD.decode(pcm.as_bytes()).map_err(|error| {
            let message = format!("voice.audio: the sound is not base64: {error}");
            RpcError::new(codes::INVALID_PARAMS, message)
        })?;
        if let Some(plugin) = self.voice_plugin(connection, recording) {
            let request = TranscriptionRequest::Audio { recording, pcm };
            // A plugin that is gone is told of when the text is asked for.
            let _ = plugin.post(PluginRequest::Transcription(request));
        }
        Ok(Empty {})
    }

    pub(super) fn voice_finish(
        &self,
        connection: u64,
        params: VoiceRecordingParams,
        responder: Responder,
    ) {
        let recording = params.recording;
        let Some(plugin) = self.voice_plugin(connection, recording).cloned() else {
            let gone = failed("What turned the recording into text is gone.");
            return responder.reply::<Empty>(Err(gone));
        };
        let commands = self.commands.clone();
        tokio::spawn(async move {
            // Still open meanwhile: it can be cancelled.
            let result = transcript(&plugin, TranscriptionRequest::Finish(recording)).await;
            let over = move |core: &mut Core| drop(core.voice.open.remove(&recording));
            let _ = commands.send(Command::Continue(Box::new(over)));
            responder.reply(result);
        });
    }

    pub(super) fn voice_cancel(&mut self, connection: u64, params: VoiceRecordingParams) -> Empty {
        if let Some(plugin) = self.voice_plugin(connection, params.recording) {
            let request = TranscriptionRequest::Cancel(params.recording);
            let _ = plugin.post(PluginRequest::Transcription(request));
            self.voice.open.remove(&params.recording);
        }
        Empty {}
    }

    pub(super) fn voice_disconnected(&mut self, connection: u64) {
        let open = self.voice.open.iter();
        let left: Vec<u64> = open
            .filter(|(_, recording)| recording.connection == connection)
            .map(|(id, _)| *id)
            .collect();
        for recording in left {
            self.voice_cancel(connection, VoiceRecordingParams { recording });
            self.voice.open.remove(&recording);
        }
    }

    pub(super) fn voice_news(&mut self, plugin: &str, news: TranscriptionNews) {
        match news {
            TranscriptionNews::Changed => self.voice_updated(),
            TranscriptionNews::Live { recording, text } => {
                // Only of its own recordings: a plugin does not speak for another.
                let open = self.voice.open.get(&recording);
                let Some(open) = open.filter(|open| open.plugin == plugin) else { return };
                let LiveText { committed, draft, stage } = text;
                let stage = match stage {
                    LiveStage::Starting => VoiceLiveStage::Starting,
                    LiveStage::Hearing => VoiceLiveStage::Hearing,
                    LiveStage::Restarting => VoiceLiveStage::Restarting,
                    LiveStage::Stopped(reason) => VoiceLiveStage::Stopped { reason },
                };
                let live = VoiceLiveNotification { recording, committed, draft, stage };
                notify(&open.out, VOICE_LIVE, live);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(audio: &str, mime: &str) -> VoiceTranscribeParams {
        VoiceTranscribeParams { audio: audio.into(), mime: mime.into(), hint: None }
    }

    fn recognizer(plugin: &str, id: &str, state: VoiceRecognizerState) -> VoiceRecognizer {
        VoiceRecognizer {
            plugin: plugin.into(),
            id: id.into(),
            name: id.to_uppercase(),
            description: String::new(),
            local: false,
            live: false,
            size: None,
            state,
        }
    }

    fn choice(plugin: &str, id: &str) -> VoiceChoice {
        VoiceChoice { plugin: plugin.into(), recognizer: id.into() }
    }

    #[test]
    fn a_choice_that_cannot_be_used_is_never_replaced_by_another() {
        let missing = VoiceRecognizerState::NotInstalled { done: 0, error: None };
        let all = vec![
            recognizer("cloud", "c", VoiceRecognizerState::Ready),
            recognizer("local", "l", missing),
        ];
        let unset = status(all.clone(), None);
        assert_eq!((unset.chosen, unset.reason), (Some(choice("cloud", "c")), None));
        let local = status(all.clone(), Some(choice("local", "l")));
        assert_eq!(local.chosen, Some(choice("local", "l")));
        assert!(local.reason.unwrap().contains("L is not on this computer"));
        let gone = status(all, Some(choice("turned-off", "x")));
        assert_eq!(gone.chosen, Some(choice("turned-off", "x")));
        assert!(gone.reason.is_some());
        let none = status(Vec::new(), None);
        assert!(none.chosen.is_none() && none.reason.is_some());
    }

    #[test]
    fn a_recording_is_taken_only_whole_and_within_the_limit() {
        assert_eq!(decode_audio(&params("T1BVUw==", "audio/webm;codecs=opus")).unwrap(), b"OPUS");
        assert!(decode_audio(&params("", "audio/webm")).is_err());
        assert!(decode_audio(&params("not base64!", "audio/webm")).is_err());
        assert!(decode_audio(&params("T1BVUw==", "")).is_err());
        assert!(decode_audio(&params("T1BVUw==", "audio/webm\r\nX: y")).is_err());
        let long = STANDARD.encode(vec![0u8; MAX_VOICE_AUDIO_BYTES + 1]);
        let error = decode_audio(&params(&long, "audio/webm")).unwrap_err();
        assert!(error.message.contains("too long"), "{}", error.message);
    }
}

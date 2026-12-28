//! Voice input of the desktop app through the user's Codex sign-in: the recording
//! goes to OpenAI's transcription with Codex's token or API key, the way Codex's own
//! voice input sends it. Apart from the Codex provider so that its permissions (the
//! sign-in file, the network) stay out of the agent bridge, and so the user can turn
//! voice input off without losing the agent.

mod auth;
mod request;

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use qcc_plugin_sdk::files::{self, Root};
use qcc_plugin_sdk::prelude::*;

use crate::auth::{AUTH_FILE, SignIn};
use crate::request::Recording;

#[derive(Default)]
struct CodexTranscribe {
    /// Requests on their way, by the id `http::send` gave: the deferred token to
    /// answer and how they were signed.
    pending: HashMap<u64, (u64, SignIn)>,
    next_token: u64,
}

qcc_plugin_sdk::export_plugin!(CodexTranscribe);

impl CodexTranscribe {
    fn sign_in(&self) -> Result<SignIn, String> {
        let text = files::read(&Root::Home, AUTH_FILE)
            .map_err(|error| format!("Codex's sign-in could not be read: {error}"))?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        auth::sign_in(text.as_deref(), now)
    }
}

impl Plugin for CodexTranscribe {
    fn transcriber(&mut self) -> Option<&mut dyn Transcriber> {
        Some(self)
    }

    fn on_http_response(&mut self, response: HttpResponse) {
        let Some((token, sign_in)) = self.pending.remove(&response.request) else {
            return;
        };
        let answer = match response.answer {
            Ok(reply) => {
                let text = request::transcript(&sign_in, &reply);
                if text.is_err() {
                    let detail = request::detail(&reply).unwrap_or_default();
                    log::warn(format!("transcription failed with {}: {detail}", reply.status));
                }
                text.map(Outcome::Transcript)
            }
            Err(error) => {
                log::warn(format!("transcription request failed: {error}"));
                Err("OpenAI could not be reached. Check the connection and try again.".into())
            }
        };
        if let Err(error) = completions::complete(token, answer.as_ref().map_err(String::as_str)) {
            log::warn(format!("the transcript could not be handed over: {error}"));
        }
    }
}

impl Transcriber for CodexTranscribe {
    fn recognizers(&mut self) -> Result<Reply<Vec<Recognizer>>, String> {
        Ok(Reply::Now(vec![Recognizer {
            id: "codex".into(),
            name: "Codex".into(),
            description: "Recordings go to OpenAI through your Codex sign-in".into(),
            place: RecognizerPlace::Cloud,
            live: false,
            size: None,
            state: match self.sign_in() {
                Ok(_) => RecognizerState::Ready,
                Err(why) => RecognizerState::Unavailable(why),
            },
        }]))
    }

    fn transcribe(&mut self, request: TranscribeRequest) -> Result<Reply<String>, String> {
        let sign_in = self.sign_in()?;
        let recording =
            Recording { audio: &request.audio, mime: &request.mime, hint: request.hint.as_deref() };
        let id = http::send(&request::request(&sign_in, &recording))?;
        self.next_token += 1;
        self.pending.insert(id, (self.next_token, sign_in));
        Ok(Reply::Later(self.next_token))
    }
}

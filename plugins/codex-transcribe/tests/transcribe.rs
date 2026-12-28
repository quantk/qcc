//! The plugin on the real wasm host: the test plays the home folder (Codex's
//! sign-in file) and OpenAI.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use qcc_plugin_testkit::{
    Bench, HttpReply, Outcome, PluginRequest, RecognizerState, TranscriptionRequest, home_folder,
};

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

fn token(exp: u64) -> String {
    format!("e30.{}.c2ln", URL_SAFE_NO_PAD.encode(format!(r#"{{"exp":{exp}}}"#)))
}

fn home(auth: Option<String>) -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    if let Some(auth) = auth {
        std::fs::create_dir_all(home.path().join(".codex")).unwrap();
        std::fs::write(home.path().join(".codex/auth.json"), auth).unwrap();
    }
    home
}

fn chatgpt(exp: u64) -> String {
    serde_json::json!({
        "auth_mode": "chatgpt",
        "OPENAI_API_KEY": null,
        "tokens": {"id_token": "x", "access_token": token(exp), "refresh_token": "r", "account_id": "acc-1"},
        "last_refresh": "2026-12-14T00:00:00Z",
    })
    .to_string()
}

fn bench(home: &Path, status: u16, body: &'static str) -> Bench {
    Bench::bundled("codex-transcribe")
        .daemon(home_folder(home.to_path_buf()))
        .network(move |_| Ok(HttpReply { status, headers: Vec::new(), body: body.into() }))
        .build()
}

fn status(bench: &Bench) -> RecognizerState {
    match bench.call(PluginRequest::Transcription(TranscriptionRequest::Recognizers)).unwrap() {
        Outcome::Recognizers(mut all) if all.len() == 1 && !all[0].local => all.remove(0).state,
        other => panic!("not a status: {other:?}"),
    }
}

fn transcribe(bench: &Bench) -> Result<String, String> {
    let request = TranscriptionRequest::Transcribe {
        recognizer: "codex".into(),
        audio: b"\x1a\x45\xdf\xa3 webm".to_vec(),
        mime: "audio/webm;codecs=opus".into(),
        hint: Some("qcc, cargo clippy".into()),
    };
    match bench.call(PluginRequest::Transcription(request)) {
        Ok(Outcome::Transcript(text)) => Ok(text),
        Ok(other) => panic!("not a transcript: {other:?}"),
        Err(error) => Err(error.to_string()),
    }
}

#[test]
fn a_chatgpt_sign_in_is_ready_and_transcribes() {
    let exp = now() + 86_400;
    let home = home(Some(chatgpt(exp)));
    let bench = bench(home.path(), 200, r#"{"text":"Rebase the task branch.","asset_ttl":"30d"}"#);
    assert_eq!(status(&bench), RecognizerState::Ready);
    assert_eq!(transcribe(&bench).unwrap(), "Rebase the task branch.");
    let requests = bench.take_requests();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.url, "https://chatgpt.com/backend-api/transcribe");
    let header = |name: &str| {
        request.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone())
    };
    assert_eq!(header("authorization"), Some(format!("Bearer {}", token(exp))));
    assert_eq!(header("chatgpt-account-id").as_deref(), Some("acc-1"));
    assert_eq!(header("originator").as_deref(), Some("qcc"));
    assert!(header("user-agent").is_some_and(|agent| agent.starts_with("qcc/")));
    let body = String::from_utf8_lossy(request.body.as_deref().unwrap()).into_owned();
    assert!(body.contains("gpt-transcribe") && body.contains("qcc, cargo clippy"), "{body}");
}

#[test]
fn an_api_key_sign_in_goes_to_the_public_api() {
    let home = home(Some(r#"{"auth_mode":"apikey","OPENAI_API_KEY":"sk-test"}"#.into()));
    let bench = bench(home.path(), 200, r#"{"text":"hello"}"#);
    assert_eq!(status(&bench), RecognizerState::Ready);
    assert_eq!(transcribe(&bench).unwrap(), "hello");
    assert_eq!(bench.requests()[0].url, "https://api.openai.com/v1/audio/transcriptions");
}

#[test]
fn without_a_sign_in_it_is_not_ready_and_sends_nothing() {
    let home = home(None);
    let bench = bench(home.path(), 200, r#"{"text":"never"}"#);
    let RecognizerState::Unavailable(why) = status(&bench) else { panic!("ready") };
    assert!(why.contains("codex login"), "{why}");
    assert!(transcribe(&bench).unwrap_err().contains("codex login"));
    assert!(bench.requests().is_empty());
}

#[test]
fn an_expired_session_asks_to_renew_it() {
    let home = home(Some(chatgpt(now() - 60)));
    let bench = bench(home.path(), 200, r#"{"text":"never"}"#);
    let RecognizerState::Unavailable(why) = status(&bench) else { panic!("ready") };
    assert!(why.contains("expired"), "{why}");
}

#[test]
fn a_rejected_token_asks_to_sign_in_again() {
    let home = home(Some(chatgpt(now() + 86_400)));
    let bench =
        bench(home.path(), 401, r#"{"detail":"Could not parse your authentication token."}"#);
    let error = transcribe(&bench).unwrap_err();
    assert!(error.contains("codex login") && !error.contains("Could not parse"), "{error}");
}

#[test]
fn silence_is_an_empty_transcript() {
    let home = home(Some(chatgpt(now() + 86_400)));
    let bench = bench(home.path(), 200, r#"{"text":""}"#);
    assert_eq!(transcribe(&bench).unwrap(), "");
}

#[test]
fn the_host_sends_no_recording_to_a_plugin_not_allowed_to_hear_it() {
    use qcc_plugin_host::{Grant, Permissions};
    let home = home(Some(chatgpt(now() + 86_400)));
    let granted = Permissions {
        files: true,
        home_files: vec![".codex/auth.json".into()],
        http: vec!["https://chatgpt.com".into()],
        ..Permissions::default()
    };
    let bench = Bench::bundled("codex-transcribe")
        .grant(Grant::Only(granted))
        .daemon(home_folder(home.path().to_path_buf()))
        .build();
    let error = transcribe(&bench).unwrap_err();
    assert!(error.contains("transcription permission"), "{error}");
}

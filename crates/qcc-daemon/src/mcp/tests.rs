//! The OAuth client and the proxy against a fake MCP server that is its own
//! authorization server.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::extract::{Query, Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{any, get, post};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use tokio::sync::Notify;

use super::*;
use crate::secrets::{SecretsBackend, Vault};

#[derive(Default)]
struct Fake {
    base: String,
    /// The only access token the MCP endpoint takes.
    valid: String,
    issued: usize,
    refresh_ok: bool,
    challenge: Option<String>,
    registrations: Vec<Value>,
    token_forms: Vec<BTreeMap<String, String>>,
    /// The `Authorization` header of each token request, in step with `token_forms`.
    token_headers: Vec<Option<String>>,
    /// A confidential client the token endpoint takes only one way, as Hydra does.
    client: Option<ConfidentialClient>,
    /// What the metadata lists as `token_endpoint_auth_methods_supported`.
    auth_methods: Vec<&'static str>,
    /// The code was traded already: it is good for one trade.
    code_used: bool,
    authorize_queries: Vec<BTreeMap<String, String>>,
    /// Headers of the requests that reached the MCP endpoint with a good token.
    seen: Vec<BTreeMap<String, String>>,
}

struct ConfidentialClient {
    id: &'static str,
    secret: &'static str,
    method: McpTokenAuthMethod,
}

impl ConfidentialClient {
    /// Whether a token request authenticates this client its one way.
    fn accepts(&self, authorization: Option<&str>, form: &BTreeMap<String, String>) -> bool {
        match self.method {
            McpTokenAuthMethod::ClientSecretBasic => {
                let credentials = base64::engine::general_purpose::STANDARD
                    .encode(format!("{}:{}", self.id, self.secret));
                authorization == Some(format!("Basic {credentials}").as_str())
                    && !form.contains_key("client_secret")
            }
            McpTokenAuthMethod::ClientSecretPost => {
                authorization.is_none()
                    && form.get("client_id").map(String::as_str) == Some(self.id)
                    && form.get("client_secret").map(String::as_str) == Some(self.secret)
            }
            McpTokenAuthMethod::None => unreachable!("a confidential client has a secret"),
        }
    }
}

type Shared = Arc<(Mutex<Fake>, Notify)>;

async fn mcp_endpoint(State(fake): State<Shared>, request: Request) -> Response {
    let lock = &fake.0;
    let authorization = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let mut state = lock.lock().unwrap();
    if authorization != format!("Bearer {}", state.valid) || state.valid.is_empty() {
        let metadata = format!("{}/.well-known/oauth-protected-resource/mcp", state.base);
        let challenge = format!(r#"Bearer resource_metadata="{metadata}", scope="tools""#);
        return (StatusCode::UNAUTHORIZED, [(header::WWW_AUTHENTICATE, challenge)]).into_response();
    }
    let headers: BTreeMap<String, String> = request
        .headers()
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_str().unwrap_or_default().to_owned()))
        .collect();
    state.seen.push(headers);
    drop(state);
    let release = fake.clone();
    // The second event waits until the test has read the first: a proxy that gathered
    // the stream first would never hand it over.
    let stream = futures_util::stream::unfold(0, move |step| {
        let release = release.clone();
        async move {
            match step {
                0 => Some((Ok::<_, std::io::Error>("data: {\"first\":true}\n\n".to_owned()), 1)),
                1 => {
                    release.1.notified().await;
                    Some((Ok("data: {\"second\":true}\n\n".to_owned()), 2))
                }
                _ => None,
            }
        }
    });
    Response::builder()
        .header(header::CONTENT_TYPE, "text/event-stream")
        .header("mcp-session-id", "session-1")
        .body(Body::from_stream(stream))
        .unwrap()
}

async fn resource_metadata(State(fake): State<Shared>) -> Response {
    let base = fake.0.lock().unwrap().base.clone();
    axum::Json(json!({
        "resource": format!("{base}/mcp"),
        "authorization_servers": [format!("{base}/tenant")],
        "scopes_supported": ["tools", "extra"],
    }))
    .into_response()
}

async fn auth_metadata(State(fake): State<Shared>) -> Response {
    let state = fake.0.lock().unwrap();
    let base = state.base.clone();
    let mut metadata = json!({
        "issuer": format!("{base}/tenant"),
        "authorization_endpoint": format!("{base}/tenant/authorize"),
        "token_endpoint": format!("{base}/tenant/token"),
        "registration_endpoint": format!("{base}/tenant/register"),
        "code_challenge_methods_supported": ["S256"],
    });
    if !state.auth_methods.is_empty() {
        metadata["token_endpoint_auth_methods_supported"] = json!(state.auth_methods);
    }
    axum::Json(metadata).into_response()
}

async fn register(State(fake): State<Shared>, axum::Json(body): axum::Json<Value>) -> Response {
    fake.0.lock().unwrap().registrations.push(body);
    (StatusCode::CREATED, axum::Json(json!({"client_id": "client-1"}))).into_response()
}

async fn authorize(
    State(fake): State<Shared>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Response {
    let mut state = fake.0.lock().unwrap();
    state.challenge = query.get("code_challenge").cloned();
    state.authorize_queries.push(query.clone());
    let target = format!("{}?code=the-code&state={}", query["redirect_uri"], query["state"]);
    Redirect::to(&target).into_response()
}

async fn token(
    State(fake): State<Shared>,
    headers: axum::http::HeaderMap,
    axum::Form(form): axum::Form<BTreeMap<String, String>>,
) -> Response {
    let mut state = fake.0.lock().unwrap();
    let authorization =
        headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).map(str::to_owned);
    state.token_forms.push(form.clone());
    state.token_headers.push(authorization.clone());
    let refused = |error: &str| {
        (StatusCode::BAD_REQUEST, axum::Json(json!({"error": error}))).into_response()
    };
    // The client first, then the grant: a refused client spends no code.
    if let Some(client) = &state.client
        && !client.accepts(authorization.as_deref(), &form)
    {
        let error = json!({
            "error": "invalid_client",
            "error_description": format!("Client authentication failed: the client supports {}", client.method),
        });
        return (StatusCode::UNAUTHORIZED, axum::Json(error)).into_response();
    }
    match form["grant_type"].as_str() {
        "authorization_code" => {
            let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD
                .encode(Sha256::digest(form["code_verifier"].as_bytes()));
            if form["code"] != "the-code"
                || state.challenge.as_ref() != Some(&challenge)
                || state.code_used
            {
                return refused("invalid_grant");
            }
            state.code_used = true;
        }
        "refresh_token" if state.refresh_ok && form["refresh_token"] == "refresh-1" => {}
        _ => return refused("invalid_grant"),
    }
    state.issued += 1;
    state.valid = format!("access-{}", state.issued);
    axum::Json(json!({
        "access_token": state.valid,
        "token_type": "Bearer",
        "expires_in": 3600,
        "refresh_token": "refresh-1",
    }))
    .into_response()
}

async fn fake_server() -> (String, Shared) {
    install_crypto();
    let fake: Shared =
        Arc::new((Mutex::new(Fake { refresh_ok: true, ..Fake::default() }), Notify::new()));
    let app = Router::new()
        .route("/mcp", any(mcp_endpoint))
        .route("/.well-known/oauth-protected-resource/mcp", get(resource_metadata))
        .route("/.well-known/oauth-authorization-server/tenant", get(auth_metadata))
        .route("/tenant/register", post(register))
        .route("/tenant/authorize", get(authorize))
        .route("/tenant/token", post(token))
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    fake.0.lock().unwrap().base = base.clone();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (base, fake)
}

struct Harness {
    mcp: Mcp,
    changes: Arc<AtomicUsize>,
    _dir: tempfile::TempDir,
    _vault: Vault,
}

fn harness(url: &str) -> Harness {
    harness_with(url, OAuthConfig::default())
}

fn harness_with(url: &str, oauth: OAuthConfig) -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let (vault, _) = Vault::open(&dir.path().join("secrets"), SecretsBackend::File, "test".into());
    let changes = Arc::new(AtomicUsize::new(0));
    let counted = changes.clone();
    let mcp = Mcp::start(dir.path().join("mcp-proxy.json"), vault.submitter(), move || {
        counted.fetch_add(1, Ordering::SeqCst);
    });
    let server = ServerConfig {
        url: url.to_owned(),
        headers: BTreeMap::from([("X-Static".into(), "yes".into())]),
        oauth: Some(oauth),
    };
    mcp.set_servers(BTreeMap::from([("docs".to_owned(), server)]));
    Harness { mcp, changes, _dir: dir, _vault: vault }
}

/// What the user's browser does: open the page and follow the redirects back.
async fn browse(url: &str) -> (StatusCode, String) {
    let response = reqwest::get(url).await.unwrap();
    (response.status(), response.text().await.unwrap())
}

async fn sign_in(mcp: &Mcp) {
    let login = mcp.login("docs", false).await.unwrap();
    let waiting = {
        let mcp = mcp.clone();
        let id = login.login_id.clone();
        tokio::spawn(async move { mcp.login_finish(&id, None).await })
    };
    let (status, page) = browse(&login.authorization_url).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert!(page.contains("signed in to the MCP server docs"), "{page}");
    waiting.await.unwrap().unwrap();
}

#[tokio::test]
async fn discovery_follows_the_401_to_the_authorization_server() {
    let (base, _) = fake_server().await;
    let http = reqwest::Client::new();
    let discovery = oauth::discover(&http, &format!("{base}/mcp"), &BTreeMap::new()).await.unwrap();
    assert_eq!(discovery.resource, format!("{base}/mcp"));
    assert_eq!(discovery.scope.as_deref(), Some("tools"), "the 401's scope wins");
    assert_eq!(discovery.server.token_endpoint, format!("{base}/tenant/token"));
    assert_eq!(discovery.server.registration_endpoint, Some(format!("{base}/tenant/register")));
    assert!(oauth::probe(&http, &format!("{base}/mcp"), &BTreeMap::new()).await.unwrap().is_some());
}

#[tokio::test]
async fn sign_in_registers_a_client_and_the_proxy_streams_with_the_token() {
    let (base, fake) = fake_server().await;
    let harness = harness(&format!("{base}/mcp"));
    let mcp = &harness.mcp;
    assert_eq!(mcp.status().servers["docs"].state, McpAuthState::SignedOut);
    assert!(mcp.signed_in().is_empty());

    sign_in(mcp).await;
    assert_eq!(mcp.status().servers["docs"].state, McpAuthState::SignedIn);
    assert!(mcp.signed_in().contains("docs"));
    assert!(harness.changes.load(Ordering::SeqCst) > 0, "the core heard of it");
    {
        let state = fake.0.lock().unwrap();
        let redirect = mcp.redirect_uri().unwrap();
        assert_eq!(state.registrations[0]["redirect_uris"], json!([redirect]));
        assert_eq!(state.authorize_queries[0]["resource"], format!("{base}/mcp"));
        assert_eq!(state.authorize_queries[0]["scope"], "tools");
        assert_eq!(state.token_forms[0]["client_id"], "client-1");
        assert_eq!(state.token_forms[0]["resource"], format!("{base}/mcp"));
    }

    let (url, authorization) = mcp.endpoint("docs", "thr_1").unwrap();
    let client = reqwest::Client::new();
    let mut response = client
        .post(format!("{url}?debug=1"))
        .header(header::AUTHORIZATION, &authorization)
        .header("MCP-Protocol-Version", "2025-06-18")
        .header("Last-Event-ID", "7")
        .header(header::ACCEPT, "application/json, text/event-stream")
        .body(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["mcp-session-id"], "session-1");
    let first = response.chunk().await.unwrap().unwrap();
    assert_eq!(&first[..], b"data: {\"first\":true}\n\n");
    fake.1.notify_one();
    let second = response.chunk().await.unwrap().unwrap();
    assert_eq!(&second[..], b"data: {\"second\":true}\n\n");

    let seen = fake.0.lock().unwrap().seen[0].clone();
    assert_eq!(seen["authorization"], "Bearer access-1", "the proxy's token is replaced");
    assert_eq!(seen["mcp-protocol-version"], "2025-06-18");
    assert_eq!(seen["last-event-id"], "7");
    assert_eq!(seen["x-static"], "yes");
}

#[tokio::test]
async fn the_proxy_lets_in_only_its_own_tokens() {
    let (base, _) = fake_server().await;
    let harness = harness(&format!("{base}/mcp"));
    let (url, authorization) = harness.mcp.endpoint("docs", "thr_1").unwrap();
    let client = reqwest::Client::new();
    let forged = authorization.replace("thr_1", "thr_2");
    for header_value in [None, Some("Bearer nonsense"), Some(forged.as_str())] {
        let mut request = client.post(&url).body("{}");
        if let Some(value) = header_value {
            request = request.header(header::AUTHORIZATION, value);
        }
        assert_eq!(request.send().await.unwrap().status(), StatusCode::UNAUTHORIZED);
    }
    // A good token for a server it has not signed in to says how to sign in.
    let response =
        client.post(&url).header(header::AUTHORIZATION, &authorization).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(response.text().await.unwrap().contains("qcc mcp login docs"));
}

#[tokio::test]
async fn a_refused_token_is_refreshed_and_the_request_sent_again() {
    let (base, fake) = fake_server().await;
    let harness = harness(&format!("{base}/mcp"));
    let mcp = &harness.mcp;
    sign_in(mcp).await;
    // The server forgets the token it gave: only a refreshed one gets in.
    fake.0.lock().unwrap().valid = "access-2".into();
    fake.0.lock().unwrap().issued = 1;
    let (url, authorization) = mcp.endpoint("docs", "thr_1").unwrap();
    fake.1.notify_one();
    let response = reqwest::Client::new()
        .post(&url)
        .header(header::AUTHORIZATION, &authorization)
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let state = fake.0.lock().unwrap();
    let refresh = state.token_forms.last().unwrap();
    assert_eq!(refresh["grant_type"], "refresh_token");
    assert_eq!(refresh["resource"], format!("{base}/mcp"));
    assert_eq!(state.seen.last().unwrap()["authorization"], "Bearer access-2");
}

#[tokio::test]
async fn a_refresh_the_server_refuses_asks_for_a_new_sign_in() {
    let (base, fake) = fake_server().await;
    let harness = harness(&format!("{base}/mcp"));
    let mcp = &harness.mcp;
    sign_in(mcp).await;
    {
        let mut state = fake.0.lock().unwrap();
        state.valid = "revoked".into();
        state.refresh_ok = false;
    }
    let (url, authorization) = mcp.endpoint("docs", "thr_1").unwrap();
    let response = reqwest::Client::new()
        .post(&url)
        .header(header::AUTHORIZATION, &authorization)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let status = &mcp.status().servers["docs"];
    assert_eq!(status.state, McpAuthState::Expired);
    assert!(status.error.as_deref().unwrap().contains("invalid_grant"));
    assert!(mcp.signed_in().is_empty());

    mcp.logout("docs").unwrap();
    assert_eq!(mcp.status().servers["docs"].state, McpAuthState::SignedOut);
}

#[tokio::test]
async fn a_pasted_redirect_finishes_the_sign_in_and_tokens_survive_a_restart() {
    let (base, fake) = fake_server().await;
    let dir = tempfile::tempdir().unwrap();
    let url = format!("{base}/mcp");
    let start = || {
        let (vault, _) =
            Vault::open(&dir.path().join("secrets"), SecretsBackend::File, "test".into());
        let mcp = Mcp::start(dir.path().join("mcp-proxy.json"), vault.submitter(), || {});
        let server = ServerConfig {
            url: url.clone(),
            headers: BTreeMap::new(),
            oauth: Some(OAuthConfig::default()),
        };
        mcp.set_servers(BTreeMap::from([("docs".to_owned(), server)]));
        (mcp, vault)
    };
    let (mcp, _vault) = start();
    let login = mcp.login("docs", false).await.unwrap();
    // The browser is elsewhere: the user copies where it was sent back to.
    let redirect = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
        .get(&login.authorization_url)
        .send()
        .await
        .unwrap();
    let pasted = redirect.headers()[header::LOCATION].to_str().unwrap().to_owned();
    let wrong_state = pasted.replace("state=", "state=x");
    assert!(mcp.login_finish(&login.login_id, Some(&wrong_state)).await.is_err());
    mcp.login_finish(&login.login_id, Some(&pasted)).await.unwrap();
    assert!(mcp.signed_in().contains("docs"));
    drop(mcp);

    let (again, _vault) = start();
    // The stored credentials are read on the secrets worker.
    _vault.submitter().settled().await.unwrap();
    assert!(again.signed_in().contains("docs"));
    assert_eq!(fake.0.lock().unwrap().registrations.len(), 1);
}

#[tokio::test]
async fn a_sign_in_is_reported_done_only_once_its_tokens_are_stored() {
    let (base, _) = fake_server().await;
    let harness = harness(&format!("{base}/mcp"));
    let mcp = harness.mcp.clone();
    let login = mcp.login("docs", true).await.unwrap();
    let pasted = visit(&login.authorization_url).await;

    // A store that is slow to answer: the worker is busy until released.
    let (release, busy) = std::sync::mpsc::channel::<()>();
    harness._vault.submit(Box::new(move |_| {
        let _ = busy.recv();
    }));
    let finishing = {
        let mcp = mcp.clone();
        tokio::spawn(async move { mcp.login_finish(&login.login_id, Some(&pasted)).await })
    };
    while !mcp.signed_in().contains("docs") {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(!finishing.is_finished(), "reported done while the tokens are not stored");

    release.send(()).unwrap();
    finishing.await.unwrap().unwrap();
    let values = std::fs::read_to_string(harness._dir.path().join("secrets/values.json")).unwrap();
    assert!(values.contains("mcp/docs"), "{values}");
}

/// A port nothing listens on right now.
fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn redirect_to(uri: &str) -> OAuthConfig {
    OAuthConfig { redirect_uri: Some(uri.to_owned()), ..OAuthConfig::default() }
}

async fn closed(port: u16) -> bool {
    for _ in 0..100 {
        if tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_err() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    false
}

#[tokio::test]
async fn a_loopback_redirect_uri_gets_a_listener_of_its_own_until_signed_in() {
    let (base, fake) = fake_server().await;
    let port = free_port();
    let redirect = format!("http://localhost:{port}/callback");
    let harness = harness_with(&format!("{base}/mcp"), redirect_to(&redirect));
    let mcp = &harness.mcp;
    let login = mcp.login("docs", false).await.unwrap();
    assert_eq!(login.redirect_uri, redirect);
    assert!(login.listening);

    let elsewhere = browse(&format!("http://127.0.0.1:{port}/oauth/callback?state=s&code=c")).await;
    assert_eq!(elsewhere.0, StatusCode::NOT_FOUND, "{}", elsewhere.1);
    let forged = browse(&format!("http://127.0.0.1:{port}/callback?state=forged&code=c")).await;
    assert_eq!(forged.0, StatusCode::BAD_REQUEST, "{}", forged.1);

    let waiting = {
        let mcp = mcp.clone();
        let id = login.login_id.clone();
        tokio::spawn(async move { mcp.login_finish(&id, None).await })
    };
    let (status, page) = browse(&login.authorization_url).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert!(page.contains("signed in to the MCP server docs"), "{page}");
    waiting.await.unwrap().unwrap();
    assert!(mcp.signed_in().contains("docs"));
    assert!(closed(port).await, "the listener closes once signed in");

    let state = fake.0.lock().unwrap();
    assert_eq!(state.registrations[0]["redirect_uris"], json!([redirect]));
    assert_eq!(state.authorize_queries[0]["redirect_uri"], redirect);
    assert_eq!(state.token_forms[0]["redirect_uri"], redirect);
}

#[tokio::test]
async fn a_new_sign_in_replaces_one_left_waiting_and_its_listener() {
    let (base, _) = fake_server().await;
    let port = free_port();
    let redirect = format!("http://127.0.0.1:{port}/cb");
    let harness = harness_with(&format!("{base}/mcp"), redirect_to(&redirect));
    let mcp = &harness.mcp;
    let first = mcp.login("docs", false).await.unwrap();
    let second = mcp.login("docs", false).await.expect("the first sign-in's port was let go");
    let replaced = mcp.login_finish(&first.login_id, None).await.unwrap_err();
    assert!(replaced.contains("no such sign-in"), "{replaced}");
    assert!(second.listening);
}

#[tokio::test]
async fn a_port_in_use_fails_the_sign_in_and_points_to_pasting() {
    let (base, fake) = fake_server().await;
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let redirect = format!("http://127.0.0.1:{port}/cb");
    let harness = harness_with(&format!("{base}/mcp"), redirect_to(&redirect));
    let mcp = &harness.mcp;
    let error = mcp.login("docs", false).await.unwrap_err();
    assert!(error.contains(&format!("port {port} is in use")), "{error}");
    assert!(error.contains("qcc mcp login docs --paste"), "{error}");

    let login = mcp.login("docs", true).await.unwrap();
    assert!(!login.listening);
    let pasted = visit(&login.authorization_url).await;
    mcp.login_finish(&login.login_id, Some(&pasted)).await.unwrap();
    assert!(mcp.signed_in().contains("docs"));
    assert_eq!(fake.0.lock().unwrap().token_forms[0]["redirect_uri"], redirect);
}

#[tokio::test]
async fn a_redirect_uri_elsewhere_is_finished_only_by_pasting() {
    let (base, fake) = fake_server().await;
    let redirect = "https://app.example.com/callback";
    let oauth = OAuthConfig {
        client_id: Some("by-hand".into()),
        redirect_uri: Some(redirect.into()),
        ..OAuthConfig::default()
    };
    let harness = harness_with(&format!("{base}/mcp"), oauth);
    let mcp = &harness.mcp;
    let login = mcp.login("docs", false).await.unwrap();
    assert!(!login.listening);
    let error = mcp.login_finish(&login.login_id, None).await.unwrap_err();
    assert!(error.contains("paste"), "{error}");

    let pasted = visit(&login.authorization_url).await;
    assert!(pasted.starts_with(redirect), "{pasted}");
    mcp.login_finish(&login.login_id, Some(&pasted)).await.unwrap();
    assert!(mcp.signed_in().contains("docs"));
    let fake = fake.0.lock().unwrap();
    assert!(fake.registrations.is_empty(), "a client registered by hand is not registered again");
    let authorize = fake.authorize_queries.last().unwrap();
    assert_eq!(authorize["client_id"], "by-hand");
    assert_eq!(authorize["redirect_uri"], redirect);
    assert_eq!(fake.token_forms.last().unwrap()["redirect_uri"], redirect);
}

/// Where the authorization page sends the browser, without going there.
async fn visit(authorization_url: &str) -> String {
    let response = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
        .get(authorization_url)
        .send()
        .await
        .unwrap();
    response.headers()[header::LOCATION].to_str().unwrap().to_owned()
}

#[test]
fn only_plain_http_to_this_machine_is_listened_for() {
    let addrs = |uri: &str| loopback(&Url::parse(uri).unwrap());
    assert_eq!(addrs("http://localhost:3000/callback").unwrap().0.len(), 2);
    assert_eq!(
        addrs("http://127.0.0.1:3000/cb").unwrap(),
        (vec![Ipv4Addr::LOCALHOST.into()], 3000)
    );
    assert_eq!(addrs("http://[::1]:8/cb").unwrap(), (vec![Ipv6Addr::LOCALHOST.into()], 8));
    assert_eq!(addrs("http://localhost/cb").unwrap().1, 80);
    assert!(addrs("https://localhost:3000/cb").is_none());
    assert!(addrs("http://example.com:3000/cb").is_none());
    assert!(addrs("http://127.0.0.2:3000/cb").is_none());
}

/// A client registered by hand with a secret, as `qcc mcp add … --client-id
/// --client-secret-from` gives it.
fn confidential(fixed: Option<McpTokenAuthMethod>) -> OAuthConfig {
    OAuthConfig {
        client_id: Some("by-hand".into()),
        client_secret: Some("s3cret".into()),
        token_auth_method: fixed,
        ..OAuthConfig::default()
    }
}

fn takes_only(method: McpTokenAuthMethod) -> Option<ConfidentialClient> {
    Some(ConfidentialClient { id: "by-hand", secret: "s3cret", method })
}

fn remembered_method(mcp: &Mcp) -> Option<String> {
    mcp.state().credentials["docs"].client.auth_method.clone()
}

/// Make the proxy refresh: the server forgets the token it gave, so only a
/// refreshed one gets in.
async fn refresh_through_the_proxy(mcp: &Mcp, fake: &Shared) {
    {
        let mut state = fake.0.lock().unwrap();
        state.valid = "access-2".into();
        state.issued = 1;
    }
    let (url, authorization) = mcp.endpoint("docs", "thr_1").unwrap();
    fake.1.notify_one();
    let response = reqwest::Client::new()
        .post(&url)
        .header(header::AUTHORIZATION, &authorization)
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_client_refused_with_basic_signs_in_with_post_and_refreshes_with_it() {
    let (base, fake) = fake_server().await;
    {
        let mut state = fake.0.lock().unwrap();
        // Hydra lists both, whatever the one client accepts.
        state.auth_methods = vec!["client_secret_post", "client_secret_basic", "none"];
        state.client = takes_only(McpTokenAuthMethod::ClientSecretPost);
    }
    let harness = harness_with(&format!("{base}/mcp"), confidential(None));
    let mcp = &harness.mcp;
    sign_in(mcp).await;
    assert!(mcp.signed_in().contains("docs"));
    assert_eq!(remembered_method(mcp).as_deref(), Some("client_secret_post"));
    {
        let state = fake.0.lock().unwrap();
        assert_eq!(state.token_forms.len(), 2, "one try each way");
        assert!(state.token_headers[0].as_deref().unwrap().starts_with("Basic "));
        assert!(!state.token_forms[0].contains_key("client_secret"));
        assert_eq!(state.token_headers[1], None);
        assert_eq!(state.token_forms[1]["client_secret"], "s3cret");
        assert_eq!(state.token_forms[1]["code"], "the-code", "the same code again");
    }

    refresh_through_the_proxy(mcp, &fake).await;
    let state = fake.0.lock().unwrap();
    assert_eq!(state.token_forms.len(), 3, "the refresh goes the remembered way at once");
    assert_eq!(state.token_forms[2]["grant_type"], "refresh_token");
    assert_eq!(state.token_forms[2]["client_secret"], "s3cret");
    assert_eq!(state.token_headers[2], None);
}

#[tokio::test]
async fn a_method_the_settings_fix_is_used_without_trying_another() {
    let (base, fake) = fake_server().await;
    fake.0.lock().unwrap().client = takes_only(McpTokenAuthMethod::ClientSecretPost);
    let fixed = Some(McpTokenAuthMethod::ClientSecretPost);
    let harness = harness_with(&format!("{base}/mcp"), confidential(fixed));
    let mcp = &harness.mcp;
    sign_in(mcp).await;
    refresh_through_the_proxy(mcp, &fake).await;
    let state = fake.0.lock().unwrap();
    assert_eq!(state.token_forms.len(), 2, "a sign-in and a refresh, one request each");
    assert!(state.token_headers.iter().all(Option::is_none));
    assert!(state.token_forms.iter().all(|form| form["client_secret"] == "s3cret"));
}

#[tokio::test]
async fn a_server_that_wants_basic_gets_it_first() {
    let (base, fake) = fake_server().await;
    fake.0.lock().unwrap().client = takes_only(McpTokenAuthMethod::ClientSecretBasic);
    let harness = harness_with(&format!("{base}/mcp"), confidential(None));
    let mcp = &harness.mcp;
    sign_in(mcp).await;
    assert_eq!(remembered_method(mcp).as_deref(), Some("client_secret_basic"));
    let state = fake.0.lock().unwrap();
    assert_eq!(state.token_forms.len(), 1);
    assert!(state.token_headers[0].is_some());
}

#[tokio::test]
async fn a_client_refused_both_ways_points_to_the_setting() {
    let (base, fake) = fake_server().await;
    fake.0.lock().unwrap().client = Some(ConfidentialClient {
        id: "by-hand",
        secret: "another secret",
        method: McpTokenAuthMethod::ClientSecretPost,
    });
    let harness = harness_with(&format!("{base}/mcp"), confidential(None));
    let mcp = &harness.mcp;
    let login = mcp.login("docs", true).await.unwrap();
    let pasted = visit(&login.authorization_url).await;
    let error = mcp.login_finish(&login.login_id, Some(&pasted)).await.unwrap_err();
    assert!(error.contains("invalid_client"), "{error}");
    assert!(error.contains("tried client_secret_basic and client_secret_post"), "{error}");
    assert!(error.contains("--token-auth-method"), "{error}");
    assert_eq!(fake.0.lock().unwrap().token_forms.len(), 2);
}

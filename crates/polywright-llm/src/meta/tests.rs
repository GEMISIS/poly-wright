//! The reasoner against a local mock of Meta's Model API: a tokio listener on
//! 127.0.0.1 that records each request and plays back a scripted reply,
//! recorded SSE bodies included, with delays, stalls, silence and dropped
//! connections.

use std::future::Future;
use std::sync::{Mutex, mpsc};
use std::time::Instant;

use leviath_core::region::Volatility;
use polywright_backend::fake::FakeCredentials;
use polywright_backend::{
    BlobSource, CredentialStatus, StopReason, TurnEvent, TurnItem, Usage, pinned_region,
};
use polywright_core::settings::{MemorySettingsStore, SettingsError, UserSettings};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

use super::*;

/// How soon a Stop must end a turn, wherever the turn is waiting.
const PROMPTLY: Duration = Duration::from_millis(100);

// ─── The mock server ─────────────────────────────────────────────────────

/// What the server does once a reply's body has been sent.
#[derive(Clone, Copy)]
enum End {
    /// Close the connection.
    Close,
    /// Keep it open and send nothing more, like a stalled upstream.
    Hold,
}

/// One scripted HTTP reply.
struct Reply {
    status: u16,
    headers: Vec<(&'static str, String)>,
    /// Body pieces, each written after its delay.
    chunks: Vec<(Duration, Vec<u8>)>,
    end: End,
}

/// A request the server received.
#[derive(Debug, Clone)]
struct Recorded {
    /// The request line and headers.
    head: String,
    /// The body.
    body: String,
}

struct Server {
    url: String,
    requests: Arc<Mutex<Vec<Recorded>>>,
}

impl Server {
    fn requests(&self) -> Vec<Recorded> {
        self.requests.lock().unwrap().clone()
    }
}

/// Serve `replies`, one connection each, in order.
async fn serve(replies: Vec<Reply>) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let url = format!("http://{}/v1", listener.local_addr().expect("address"));
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);
    tokio::spawn(async move {
        for reply in replies {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let request = read_request(&mut socket).await;
            seen.lock().unwrap().push(request);
            let mut head = format!("HTTP/1.1 {} Scripted\r\n", reply.status);
            for (name, value) in &reply.headers {
                head.push_str(&format!("{name}: {value}\r\n"));
            }
            head.push_str("connection: close\r\n\r\n");
            let _ = socket.write_all(head.as_bytes()).await;
            for (delay, bytes) in reply.chunks {
                tokio::time::sleep(delay).await;
                let _ = socket.write_all(&bytes).await;
                let _ = socket.flush().await;
            }
            match reply.end {
                End::Close => {
                    let _ = socket.shutdown().await;
                }
                End::Hold => tokio::time::sleep(Duration::from_secs(60)).await,
            }
        }
    });
    Server { url, requests }
}

/// A server that takes one request and never answers, not even with headers.
/// `heard` resolves once the whole request has arrived.
async fn silent() -> (Server, oneshot::Receiver<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let url = format!("http://{}/v1", listener.local_addr().expect("address"));
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);
    let (heard, heard_rx) = oneshot::channel();
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("accept");
        let request = read_request(&mut socket).await;
        seen.lock().unwrap().push(request);
        let _ = heard.send(());
        tokio::time::sleep(Duration::from_secs(60)).await;
        drop(socket);
    });
    (Server { url, requests }, heard_rx)
}

/// Run a turn on `reasoner` and press Stop once `when` resolves. Returns how
/// the turn ended and how long it took to end after the Stop.
async fn stopped_when(
    reasoner: &MetaReasoner,
    when: impl Future<Output = ()>,
) -> (Result<TurnOutcome, ReasonerError>, Duration) {
    let request = request();
    let cancel = request.cancel.clone();
    let (sink, _) = recorder();
    let stop = async move {
        when.await;
        cancel.cancel();
        Instant::now()
    };
    let turn = async {
        let ended = reasoner.turn(request, sink).await;
        (ended, Instant::now())
    };
    let (stopped, (ended, at)) = tokio::join!(stop, turn);
    (ended, at.duration_since(stopped))
}

/// What a turn stopped before anything arrived ends with.
fn stopped_empty() -> Result<TurnOutcome, ReasonerError> {
    Ok(TurnOutcome {
        items: Vec::new(),
        stop: StopReason::Cancelled,
        usage: Usage::default(),
    })
}

/// Read one request: its head, then as much body as its content-length says.
async fn read_request(socket: &mut TcpStream) -> Recorded {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        let n = socket.read(&mut chunk).await.expect("read");
        assert!(n > 0, "the client hung up mid-request");
        buffer.extend_from_slice(&chunk[..n]);
        if let Some(end) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            break end;
        }
    };
    let head = String::from_utf8_lossy(&buffer[..head_end]).into_owned();
    let length: usize = head
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse().ok())
        .unwrap_or(0);
    let body_start = head_end + 4;
    while buffer.len() < body_start + length {
        let n = socket.read(&mut chunk).await.expect("read the body");
        assert!(n > 0, "the client hung up mid-body");
        buffer.extend_from_slice(&chunk[..n]);
    }
    let body = String::from_utf8_lossy(&buffer[body_start..body_start + length]).into_owned();
    Recorded { head, body }
}

/// Frame `events` as server-sent events, the way the route sends them.
fn sse(events: &[Value]) -> Vec<u8> {
    events
        .iter()
        .map(|event| {
            format!(
                "event: {}\ndata: {event}\n\n",
                event["type"].as_str().unwrap_or_default()
            )
        })
        .collect::<String>()
        .into_bytes()
}

/// A 200 event stream sending `chunks`, then doing `end`.
fn stream(chunks: Vec<(Duration, Vec<u8>)>, end: End) -> Reply {
    Reply {
        status: 200,
        headers: vec![("content-type", "text/event-stream".to_string())],
        chunks,
        end,
    }
}

/// A complete reply with `body`.
fn answer(status: u16, body: &str) -> Reply {
    Reply {
        status,
        headers: vec![
            ("content-type", "application/json".to_string()),
            ("content-length", body.len().to_string()),
        ],
        chunks: vec![(Duration::ZERO, body.as_bytes().to_vec())],
        end: End::Close,
    }
}

/// One body piece, sent at once.
fn now(bytes: Vec<u8>) -> Vec<(Duration, Vec<u8>)> {
    vec![(Duration::ZERO, bytes)]
}

// ─── Fixtures ────────────────────────────────────────────────────────────

const KEY: &str = "meta-key-0123";

fn reasoner(url: &str, key: Option<&str>) -> MetaReasoner {
    MetaReasoner::new(
        Arc::new(FakeCredentials::new(
            key.map(|k| Secret::new(k.to_string())),
        )),
        Arc::new(MemorySettingsStore::default()),
        format!("{url}/"),
    )
}

fn request() -> TurnRequest {
    TurnRequest {
        instructions: "Be brief.".to_string(),
        context: vec![pinned_region(
            "project",
            Volatility::Stable,
            100,
            "todo".to_string(),
        )],
        history: vec![TurnItem::user("hi")],
        tools: Vec::new(),
        model: "muse-spark-1.3".to_string(),
        models: Vec::new(),
        input_types: Vec::new(),
        blobs: BlobSource::default(),
        effort: Some("low".to_string()),
        max_output_tokens: Some(8192),
        cancel: CancelToken::new(),
    }
}

/// A sink that records every event.
fn recorder() -> (TurnSink, Arc<Mutex<Vec<TurnEvent>>>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&events);
    let sink: TurnSink = Arc::new(move |event| seen.lock().unwrap().push(event));
    (sink, events)
}

fn reasoning_item() -> Value {
    json!({ "id": "rs_9", "type": "reasoning", "encrypted_content": "sealed", "summary": [] })
}

fn completed() -> Value {
    json!({ "type": "response.completed", "response": { "status": "completed", "output": [],
        "usage": { "input_tokens": 42, "output_tokens": 7, "total_tokens": 49 } } })
}

fn text_turn() -> Vec<Value> {
    vec![
        json!({ "type": "response.created", "sequence_number": 0, "response": {} }),
        json!({ "type": "response.output_item.done", "output_index": 0, "item": reasoning_item() }),
        json!({ "type": "response.reasoning_summary_text.delta", "output_index": 0, "delta": "Hmm" }),
        json!({ "type": "response.output_text.delta", "output_index": 1, "delta": "Hi " }),
        json!({ "type": "response.output_text.delta", "output_index": 1, "delta": "there" }),
        json!({ "type": "response.output_item.done", "output_index": 1, "item": {
            "type": "message", "role": "assistant",
            "content": [{ "type": "output_text", "text": "Hi there" }] } }),
        completed(),
    ]
}

/// A provider that answers `answer` and records the source it was asked for.
struct Scripted {
    answer: Result<Secret, CredentialError>,
    asked: Mutex<Vec<CredentialSource>>,
}

impl Scripted {
    fn new(answer: Result<Secret, CredentialError>) -> Arc<Self> {
        Arc::new(Self {
            answer,
            asked: Mutex::new(Vec::new()),
        })
    }
}

impl CredentialProvider for Scripted {
    fn status(&self, source: CredentialSource) -> CredentialStatus {
        CredentialStatus {
            source,
            found: None,
            detail: String::new(),
        }
    }
    fn key(&self, source: CredentialSource) -> Result<Secret, CredentialError> {
        self.asked.lock().unwrap().push(source);
        self.answer.clone()
    }
    fn store(&self, _: &Secret) -> Result<(), CredentialError> {
        Ok(())
    }
}

/// A provider whose lookup panics, as a broken platform store might.
struct Exploding;

impl CredentialProvider for Exploding {
    fn status(&self, source: CredentialSource) -> CredentialStatus {
        Scripted::new(Ok(Secret::new(String::new()))).status(source)
    }
    fn key(&self, _: CredentialSource) -> Result<Secret, CredentialError> {
        panic!("the keychain exploded")
    }
    fn store(&self, _: &Secret) -> Result<(), CredentialError> {
        Ok(())
    }
}

/// A provider whose lookup blocks until released, like a keychain consent
/// prompt nobody has answered yet.
struct Unanswered {
    /// Told when the lookup starts.
    entered: Mutex<Option<oneshot::Sender<()>>>,
    /// Ends the lookup.
    release: Mutex<mpsc::Receiver<()>>,
}

impl Unanswered {
    /// The provider, a receiver told when its lookup starts, and the sender
    /// that releases it.
    fn new() -> (Arc<Self>, oneshot::Receiver<()>, mpsc::Sender<()>) {
        let (entered, entered_rx) = oneshot::channel();
        let (release, release_rx) = mpsc::channel();
        let provider = Arc::new(Self {
            entered: Mutex::new(Some(entered)),
            release: Mutex::new(release_rx),
        });
        (provider, entered_rx, release)
    }
}

impl CredentialProvider for Unanswered {
    fn status(&self, source: CredentialSource) -> CredentialStatus {
        Scripted::new(Ok(Secret::new(String::new()))).status(source)
    }
    fn key(&self, _: CredentialSource) -> Result<Secret, CredentialError> {
        if let Some(entered) = self.entered.lock().unwrap().take() {
            let _ = entered.send(());
        }
        let _ = self
            .release
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(10));
        Ok(Secret::new(KEY.to_string()))
    }
    fn store(&self, _: &Secret) -> Result<(), CredentialError> {
        Ok(())
    }
}

/// Settings that cannot be read.
struct Unreadable;

impl SettingsStore for Unreadable {
    fn load(&self) -> Result<UserSettings, SettingsError> {
        Err(SettingsError::Invalid {
            path: "settings.toml".into(),
            message: "not TOML".to_string(),
        })
    }
    fn save(&self, _: &UserSettings) -> Result<(), SettingsError> {
        Ok(())
    }
}

// ─── Turns ───────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_text_turn_posts_the_body_with_the_key_and_streams_the_reply() {
    let body = sse(&text_turn());
    // Split mid-event, the way a socket hands bytes over.
    let (head, tail) = body.split_at(body.len() / 2);
    let server = serve(vec![stream(
        vec![
            (Duration::ZERO, head.to_vec()),
            (Duration::ZERO, tail.to_vec()),
        ],
        End::Close,
    )])
    .await;
    let (sink, events) = recorder();

    let outcome = reasoner(&server.url, Some(KEY))
        .turn(request(), sink)
        .await
        .expect("a finished turn");

    assert_eq!(
        outcome,
        TurnOutcome {
            items: vec![
                TurnItem::Opaque {
                    item: reasoning_item()
                },
                TurnItem::Agent {
                    text: "Hi there".to_string()
                },
            ],
            stop: StopReason::EndTurn,
            usage: Usage {
                input_tokens: 42,
                output_tokens: 7
            },
        }
    );
    assert_eq!(
        *events.lock().unwrap(),
        vec![
            TurnEvent::ThinkingDelta("Hmm".to_string()),
            TurnEvent::TextDelta("Hi ".to_string()),
            TurnEvent::TextDelta("there".to_string()),
        ]
    );
    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    let head = requests[0].head.to_ascii_lowercase();
    assert!(
        head.starts_with("post /v1/responses http/1.1\r\n"),
        "{head}"
    );
    assert!(
        head.contains(&format!("authorization: bearer {KEY}\r\n")),
        "{head}"
    );
    assert!(
        head.contains("content-type: application/json\r\n"),
        "{head}"
    );
    let sent: Value = serde_json::from_str(&requests[0].body).expect("a JSON body");
    assert_eq!(
        sent,
        json!({
            "model": "muse-spark-1.3",
            "store": false,
            "stream": true,
            "instructions": "Be brief.",
            "include": ["reasoning.encrypted_content"],
            "reasoning": { "effort": "low", "summary": "auto" },
            "max_output_tokens": 8192,
            "input": [
                { "type": "message", "role": "developer",
                  "content": [{ "type": "input_text", "text": "## project\ntodo" }] },
                { "type": "message", "role": "user",
                  "content": [{ "type": "input_text", "text": "hi" }] },
            ],
        })
    );
}

#[tokio::test]
async fn a_tool_call_turn_announces_the_call_and_returns_it() {
    let server = serve(vec![stream(
        now(sse(&[
            json!({ "type": "response.output_item.added", "output_index": 0, "item": {
                "id": "fc_1", "type": "function_call", "status": "in_progress",
                "call_id": "call_1", "name": "list_dir", "arguments": "" } }),
            json!({ "type": "response.function_call_arguments.delta", "output_index": 0,
                "item_id": "fc_1", "delta": "{\"path\":\".\"}" }),
            json!({ "type": "response.output_item.done", "output_index": 0, "item": {
                "id": "fc_1", "type": "function_call", "status": "completed",
                "call_id": "call_1", "name": "list_dir", "arguments": "{\"path\":\".\"}" } }),
            completed(),
        ])),
        End::Close,
    )])
    .await;
    let (sink, events) = recorder();
    let outcome = reasoner(&server.url, Some(KEY))
        .turn(request(), sink)
        .await
        .expect("a finished turn");
    assert_eq!(
        *events.lock().unwrap(),
        vec![TurnEvent::ToolCallStarted {
            id: "call_1".to_string(),
            name: "list_dir".to_string(),
        }]
    );
    assert_eq!(
        outcome.items,
        vec![TurnItem::ToolCall {
            id: "call_1".to_string(),
            name: "list_dir".to_string(),
            arguments: json!({ "path": "." }),
        }]
    );
    assert_eq!(outcome.stop, StopReason::ToolUse);
}

#[tokio::test]
async fn a_slow_upstream_is_waited_for() {
    // Longer than the cancel poll, so the wait loops before the reply comes.
    let server = serve(vec![stream(
        vec![(CANCEL_POLL * 6, sse(&text_turn()))],
        End::Close,
    )])
    .await;
    let (sink, _) = recorder();
    let outcome = reasoner(&server.url, Some(KEY))
        .turn(request(), sink)
        .await
        .expect("a finished turn");
    assert_eq!(outcome.stop, StopReason::EndTurn);
}

#[tokio::test]
async fn a_reply_cut_short_keeps_its_text_after_its_reasoning() {
    let server = serve(vec![stream(
        now(sse(&[
            json!({ "type": "response.output_item.done", "output_index": 0, "item": reasoning_item() }),
            json!({ "type": "response.output_text.delta", "output_index": 1,
                "delta": "Here is the start of a long answer" }),
            json!({ "type": "response.incomplete", "response": { "status": "incomplete",
                "incomplete_details": { "reason": "max_output_tokens" },
                "usage": { "input_tokens": 5, "output_tokens": 8192 } } }),
        ])),
        End::Close,
    )])
    .await;
    let (sink, _) = recorder();
    assert_eq!(
        reasoner(&server.url, Some(KEY)).turn(request(), sink).await,
        Ok(TurnOutcome {
            items: vec![
                TurnItem::Opaque {
                    item: reasoning_item()
                },
                TurnItem::Agent {
                    text: "Here is the start of a long answer".to_string()
                },
            ],
            stop: StopReason::MaxTokens,
            usage: Usage {
                input_tokens: 5,
                output_tokens: 8192
            },
        })
    );
}

// ─── Refusals and failures ───────────────────────────────────────────────

#[tokio::test]
async fn refusals_map_to_the_contract_errors_with_the_providers_message_and_never_the_key() {
    let server = serve(vec![
        answer(
            401,
            &json!({ "error": { "message": format!("Incorrect API key provided: {KEY}"),
                "type": "authentication_error", "param": null, "code": "invalid_api_key" } })
            .to_string(),
        ),
        answer(
            403,
            r#"{"error":{"message":"This key cannot use muse-spark-1.3"}}"#,
        ),
        answer(
            429,
            r#"{"error":{"message":"Rate limit exceeded","type":"rate_limit_error"}}"#,
        ),
        answer(500, "boom"),
        answer(404, ""),
    ])
    .await;
    let reasoner = reasoner(&server.url, Some(KEY));
    let mut errors = Vec::new();
    for _ in 0..5 {
        let (sink, _) = recorder();
        errors.push(reasoner.turn(request(), sink).await.unwrap_err());
    }
    assert_eq!(
        errors,
        vec![
            ReasonerError::Unauthorized(
                "HTTP 401: Incorrect API key provided: [redacted]".to_string()
            ),
            ReasonerError::Unauthorized("HTTP 403: This key cannot use muse-spark-1.3".to_string()),
            ReasonerError::RateLimited("HTTP 429: Rate limit exceeded".to_string()),
            ReasonerError::Protocol("HTTP 500: boom".to_string()),
            ReasonerError::Protocol("HTTP 404: no details".to_string()),
        ]
    );
}

#[tokio::test]
async fn a_malformed_event_is_a_protocol_error() {
    let server = serve(vec![stream(
        now(b"data: {\"type\":\"response.output_text.delta\",\n\n".to_vec()),
        End::Close,
    )])
    .await;
    let (sink, _) = recorder();
    let error = reasoner(&server.url, Some(KEY))
        .turn(request(), sink)
        .await
        .unwrap_err();
    assert!(
        format!("{error:?}").starts_with("Protocol(\"the model sent an event that is not JSON"),
        "{error:?}"
    );
}

#[tokio::test]
async fn a_dropped_connection_is_a_transport_error() {
    // Chunked framing, cut off mid-body: the client sees the body fail.
    let first = sse(&[json!({ "type": "response.output_text.delta", "delta": "Hi" })]);
    let mut chunk = format!("{:x}\r\n", first.len()).into_bytes();
    chunk.extend_from_slice(&first);
    chunk.extend_from_slice(b"\r\n5\r\nda");
    let server = serve(vec![Reply {
        status: 200,
        headers: vec![
            ("content-type", "text/event-stream".to_string()),
            ("transfer-encoding", "chunked".to_string()),
        ],
        chunks: now(chunk),
        end: End::Close,
    }])
    .await;
    let (sink, events) = recorder();
    let error = reasoner(&server.url, Some(KEY))
        .turn(request(), sink)
        .await
        .unwrap_err();
    assert!(
        format!("{error:?}").starts_with("Transport(\"the connection failed mid-reply"),
        "{error:?}"
    );
    assert_eq!(
        *events.lock().unwrap(),
        vec![TurnEvent::TextDelta("Hi".to_string())]
    );
}

#[tokio::test]
async fn a_reply_that_ends_without_finishing_is_a_transport_error() {
    let server = serve(vec![stream(
        now(sse(&[
            json!({ "type": "response.output_text.delta", "delta": "Hi" }),
        ])),
        End::Close,
    )])
    .await;
    let (sink, _) = recorder();
    assert_eq!(
        reasoner(&server.url, Some(KEY)).turn(request(), sink).await,
        Err(ReasonerError::Transport(
            "the connection closed before the reply finished".to_string()
        ))
    );
}

#[tokio::test]
async fn an_unreachable_api_is_a_transport_error() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let url = format!("http://{}", listener.local_addr().expect("address"));
    drop(listener);
    let (sink, _) = recorder();
    let error = reasoner(&url, Some(KEY))
        .turn(request(), sink)
        .await
        .unwrap_err();
    assert!(
        format!("{error:?}").starts_with("Transport(\"could not send the request: "),
        "{error:?}"
    );
}

// ─── Cancelling ──────────────────────────────────────────────────────────

#[tokio::test]
async fn cancelling_mid_stream_returns_what_arrived() {
    let server = serve(vec![stream(
        now(sse(&[
            json!({ "type": "response.output_item.done", "output_index": 0, "item": reasoning_item() }),
            json!({ "type": "response.output_text.delta", "output_index": 1, "delta": "Partial" }),
        ])),
        End::Hold,
    )])
    .await;
    let request = request();
    let cancel = request.cancel.clone();
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&events);
    // Cancel as the first text arrives, as the user pressing Stop would.
    let sink: TurnSink = Arc::new(move |event| {
        seen.lock().unwrap().push(event);
        cancel.cancel();
    });
    let outcome = reasoner(&server.url, Some(KEY))
        .turn(request, sink)
        .await
        .expect("a cancelled turn is not an error");
    assert_eq!(
        outcome,
        TurnOutcome {
            items: vec![
                TurnItem::Opaque {
                    item: reasoning_item()
                },
                TurnItem::Agent {
                    text: "Partial".to_string()
                },
            ],
            stop: StopReason::Cancelled,
            usage: Usage::default(),
        }
    );
}

#[tokio::test]
async fn a_failure_after_stop_still_returns_what_arrived() {
    let server = serve(vec![stream(
        now(sse(&[
            json!({ "type": "response.output_text.delta", "output_index": 0, "delta": "Partial" }),
            json!({ "type": "response.failed", "response": { "error": { "message": "boom" } } }),
        ])),
        End::Close,
    )])
    .await;
    let request = request();
    let cancel = request.cancel.clone();
    // Stop as the text arrives; the failure is already on its way.
    let sink: TurnSink = Arc::new(move |_| cancel.cancel());
    assert_eq!(
        reasoner(&server.url, Some(KEY)).turn(request, sink).await,
        Ok(TurnOutcome {
            items: vec![TurnItem::Agent {
                text: "Partial".to_string()
            }],
            stop: StopReason::Cancelled,
            usage: Usage::default(),
        })
    );
}

#[tokio::test]
async fn a_stop_before_the_reply_headers_ends_the_turn_promptly() {
    let (server, heard) = silent().await;
    let reasoner = reasoner(&server.url, Some(KEY));
    let (ended, took) = stopped_when(&reasoner, async {
        heard.await.expect("the request arrived");
    })
    .await;
    assert_eq!(ended, stopped_empty());
    assert!(took < PROMPTLY, "the turn took {took:?} to stop");
    assert_eq!(server.requests().len(), 1, "the request was sent first");
}

#[tokio::test]
async fn a_stop_during_the_key_lookup_ends_the_turn_without_sending() {
    let server = serve(Vec::new()).await;
    let (credentials, entered, release) = Unanswered::new();
    let reasoner = MetaReasoner::new(
        credentials,
        Arc::new(MemorySettingsStore::default()),
        server.url.clone(),
    );
    let (ended, took) = stopped_when(&reasoner, async {
        entered.await.expect("the lookup started");
    })
    .await;
    // Let the abandoned lookup finish, so the runtime can shut down.
    release.send(()).expect("the lookup is still waiting");
    assert_eq!(ended, stopped_empty());
    assert!(took < PROMPTLY, "the turn took {took:?} to stop");
    assert!(server.requests().is_empty());
    assert_eq!(
        *reasoner.kept_key(),
        None,
        "an abandoned lookup is not kept"
    );
    let unanswered = Unanswered::new().0;
    assert_eq!(unanswered.status(CredentialSource::Leviath).found, None);
    assert_eq!(unanswered.store(&Secret::new(String::new())), Ok(()));
}

#[tokio::test]
async fn a_stop_while_an_error_body_trickles_in_ends_the_turn_promptly() {
    let server = serve(vec![Reply {
        status: 500,
        headers: vec![("content-length", "1000".to_string())],
        chunks: now(b"the start of".to_vec()),
        end: End::Hold,
    }])
    .await;
    let reasoner = reasoner(&server.url, Some(KEY));
    let (ended, took) = stopped_when(&reasoner, tokio::time::sleep(CANCEL_POLL * 5)).await;
    assert_eq!(ended, stopped_empty());
    assert!(took < PROMPTLY, "the turn took {took:?} to stop");
}

#[tokio::test]
async fn cancelling_a_stalled_stream_stops_waiting() {
    let server = serve(vec![stream(Vec::new(), End::Hold)]).await;
    let reasoner = reasoner(&server.url, Some(KEY));
    let (ended, took) = stopped_when(&reasoner, tokio::time::sleep(CANCEL_POLL * 5)).await;
    assert_eq!(ended, stopped_empty());
    assert!(took < PROMPTLY, "the turn took {took:?} to stop");
}

#[tokio::test]
async fn a_turn_cancelled_before_it_starts_sends_nothing() {
    let server = serve(Vec::new()).await;
    let request = request();
    request.cancel.cancel();
    let (sink, _) = recorder();
    assert_eq!(
        reasoner(&server.url, None).turn(request, sink).await,
        Ok(TurnOutcome {
            items: Vec::new(),
            stop: StopReason::Cancelled,
            usage: Usage::default(),
        })
    );
    assert!(server.requests().is_empty());
}

// ─── The key ─────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_missing_or_unreadable_key_is_no_credentials() {
    let url = "http://127.0.0.1:9";
    let (sink, _) = recorder();
    assert_eq!(
        reasoner(url, None).turn(request(), Arc::clone(&sink)).await,
        Err(ReasonerError::NoCredentials("no fake key".to_string()))
    );
    assert_eq!(
        reasoner(url, Some("  "))
            .turn(request(), Arc::clone(&sink))
            .await,
        Err(ReasonerError::NoCredentials(
            "the configured API key is empty".to_string()
        ))
    );
    let locked = MetaReasoner::new(
        Scripted::new(Err(CredentialError::StoreUnavailable("locked".to_string()))),
        Arc::new(MemorySettingsStore::default()),
        url.to_string(),
    );
    assert_eq!(
        locked.turn(request(), sink).await,
        Err(ReasonerError::NoCredentials(
            "the OS credential store is unavailable: locked".to_string()
        ))
    );
}

#[tokio::test]
async fn the_key_comes_from_the_configured_source_or_the_default_one() {
    let url = "http://127.0.0.1:9";
    let missing = || Err(CredentialError::Missing("none".to_string()));
    let credentials = Scripted::new(missing());
    let settings = MemorySettingsStore::with(UserSettings {
        credentials: CredentialSource::PolyWright,
        ..UserSettings::default()
    });
    let (sink, _) = recorder();
    let configured = MetaReasoner::new(
        Arc::clone(&credentials) as Arc<dyn CredentialProvider>,
        Arc::new(settings),
        url.to_string(),
    );
    let _ = configured.turn(request(), Arc::clone(&sink)).await;

    let _t = polywright_testkit::tracing_guard();
    let fallback = MetaReasoner::new(
        Arc::clone(&credentials) as Arc<dyn CredentialProvider>,
        Arc::new(Unreadable),
        url.to_string(),
    );
    let _ = fallback.turn(request(), sink).await;
    assert_eq!(
        *credentials.asked.lock().unwrap(),
        vec![CredentialSource::PolyWright, CredentialSource::Leviath]
    );
}

/// `count` scripted text turns.
fn text_turns(count: usize) -> Vec<Reply> {
    (0..count)
        .map(|_| stream(now(sse(&text_turn())), End::Close))
        .collect()
}

/// A reasoner on `server` with its key from `credentials` and its source
/// from `settings`.
fn keeping(
    server: &Server,
    credentials: &Arc<Scripted>,
    settings: &Arc<MemorySettingsStore>,
) -> MetaReasoner {
    MetaReasoner::new(
        Arc::clone(credentials) as Arc<dyn CredentialProvider>,
        Arc::clone(settings) as Arc<dyn SettingsStore>,
        server.url.clone(),
    )
}

/// Run `count` turns on `reasoner`, returning how each stopped.
async fn stops(reasoner: &MetaReasoner, count: usize) -> Vec<Result<StopReason, ReasonerError>> {
    let mut stops = Vec::new();
    for _ in 0..count {
        let (sink, _) = recorder();
        let ended = reasoner.turn(request(), sink).await;
        stops.push(ended.map(|outcome| outcome.stop));
    }
    stops
}

#[tokio::test]
async fn the_key_is_read_once_and_again_only_when_the_source_changes() {
    let server = serve(text_turns(3)).await;
    let credentials = Scripted::new(Ok(Secret::new(KEY.to_string())));
    let settings = Arc::new(MemorySettingsStore::default());
    let reasoner = keeping(&server, &credentials, &settings);
    assert_eq!(stops(&reasoner, 2).await, vec![Ok(StopReason::EndTurn); 2]);
    assert_eq!(
        *credentials.asked.lock().unwrap(),
        vec![CredentialSource::Leviath],
        "the second turn reuses the key"
    );
    settings
        .save(&UserSettings {
            credentials: CredentialSource::PolyWright,
            ..UserSettings::default()
        })
        .expect("saved");
    assert_eq!(stops(&reasoner, 1).await, vec![Ok(StopReason::EndTurn)]);
    assert_eq!(
        *credentials.asked.lock().unwrap(),
        vec![CredentialSource::Leviath, CredentialSource::PolyWright]
    );
    let bearer = format!("authorization: bearer {KEY}\r\n");
    let requests = server.requests();
    assert_eq!(requests.len(), 3);
    for sent in requests {
        assert!(sent.head.to_ascii_lowercase().contains(&bearer), "{sent:?}");
    }
}

#[tokio::test]
async fn a_rejected_key_is_read_again_on_the_next_turn() {
    let server = serve(vec![
        answer(401, r#"{"error":{"message":"Incorrect API key"}}"#),
        stream(now(sse(&text_turn())), End::Close),
        answer(403, r#"{"error":{"message":"Revoked"}}"#),
        stream(now(sse(&text_turn())), End::Close),
    ])
    .await;
    let credentials = Scripted::new(Ok(Secret::new(KEY.to_string())));
    let reasoner = keeping(
        &server,
        &credentials,
        &Arc::new(MemorySettingsStore::default()),
    );
    assert_eq!(
        stops(&reasoner, 4).await,
        vec![
            Err(ReasonerError::Unauthorized(
                "HTTP 401: Incorrect API key".to_string()
            )),
            Ok(StopReason::EndTurn),
            Err(ReasonerError::Unauthorized("HTTP 403: Revoked".to_string())),
            Ok(StopReason::EndTurn),
        ]
    );
    // Read for the first turn and again after each refusal; the key that
    // worked was kept for the turn after it.
    assert_eq!(
        *credentials.asked.lock().unwrap(),
        vec![CredentialSource::Leviath; 3]
    );
}

#[tokio::test]
async fn a_forgotten_key_is_read_again() {
    let server = serve(text_turns(2)).await;
    let credentials = Scripted::new(Ok(Secret::new(KEY.to_string())));
    let reasoner = keeping(
        &server,
        &credentials,
        &Arc::new(MemorySettingsStore::default()),
    );
    assert_eq!(stops(&reasoner, 1).await, vec![Ok(StopReason::EndTurn)]);
    reasoner.forget_credentials();
    assert_eq!(stops(&reasoner, 1).await, vec![Ok(StopReason::EndTurn)]);
    assert_eq!(
        *credentials.asked.lock().unwrap(),
        vec![CredentialSource::Leviath; 2]
    );
}

#[test]
fn a_lookup_that_panics_fails_the_turn_instead_of_the_worker() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let reasoner = MetaReasoner::new(
        Arc::new(Exploding),
        Arc::new(MemorySettingsStore::default()),
        "http://127.0.0.1:9".to_string(),
    );
    let (sink, _) = recorder();
    let result = polywright_testkit::with_silenced_panics(|| {
        runtime.block_on(reasoner.turn(request(), sink))
    });
    let error = result.unwrap_err();
    assert!(
        format!("{error:?}").starts_with("NoCredentials(\"the key lookup failed: "),
        "{error:?}"
    );
    assert_eq!(Exploding.status(CredentialSource::Leviath).found, None);
    assert_eq!(Exploding.store(&Secret::new(String::new())), Ok(()));
    let scripted = Scripted::new(Ok(Secret::new(String::new())));
    assert_eq!(scripted.store(&Secret::new(String::new())), Ok(()));
    assert!(Unreadable.save(&UserSettings::default()).is_ok());
}

// ─── Pieces ──────────────────────────────────────────────────────────────

#[test]
fn every_error_is_scrubbed_of_the_key() {
    let key = Secret::new("k3y".to_string());
    let leaked = "saw k3y twice: k3y".to_string();
    let scrubbed = "saw [redacted] twice: [redacted]".to_string();
    type Variant = fn(String) -> ReasonerError;
    let variants: [Variant; 8] = [
        ReasonerError::NoCredentials,
        ReasonerError::Unauthorized,
        ReasonerError::RateLimited,
        ReasonerError::Transport,
        ReasonerError::Protocol,
        ReasonerError::Unavailable,
        ReasonerError::NoModel,
        ReasonerError::Bug,
    ];
    for variant in variants {
        assert_eq!(
            redacted(variant(leaked.clone()), &key),
            variant(scrubbed.clone())
        );
    }
}

/// A blocking job that panicked comes back as a bug in the call, never as
/// a panic of the turn's own.
#[tokio::test]
async fn a_blocking_job_that_panicked_is_a_bug_not_a_panic() {
    assert_eq!(joined(Ok::<u8, _>(1)), Ok(1));
    let panicked = tokio::task::spawn_blocking(|| -> u8 { panic!("a picture went missing") });
    let text = joined(panicked.await).unwrap_err().to_string();
    let bug = "PolyWright hit a bug: building the request failed";
    assert!(text.starts_with(bug), "{text}");
    assert!(text.contains("a picture went missing"), "{text}");
}

/// A bug while the request is built (here, in reading a picture it sends)
/// fails the turn as a bug, before anything is sent.
#[tokio::test]
async fn a_bug_building_the_request_fails_the_turn_as_a_bug() {
    use leviath_core::mime::{Blob, MimeRegistry, Part};
    let blob = Blob::new("image/png".parse().unwrap(), b"png".to_vec()).named("cat.png");
    let cat = Part::stored(blob.describe(&MimeRegistry::builtin())).named("cat.png");
    let mut asked = request();
    asked.history = vec![TurnItem::User {
        text: "What is this?".to_string(),
        parts: vec![cat],
    }];
    asked.input_types = vec!["text/*".to_string(), "image/*".to_string()];
    asked.blobs = BlobSource::new(|_| panic!("a bug in reading a picture"));
    let (sink, _) = recorder();
    let error = reasoner("http://127.0.0.1:9", Some(KEY))
        .turn(asked, sink)
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("a bug in reading a picture"), "{error}");
}

#[test]
fn the_endpoint_is_the_base_url_without_its_trailing_slash() {
    assert_eq!(
        reasoner("https://api.meta.ai/v1/", None).endpoint(),
        "https://api.meta.ai/v1/responses"
    );
}

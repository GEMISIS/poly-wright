//! The fakes the tests share: a scripted [`Host`], a scripted [`Spawner`]
//! with fake child processes, and a mock `lev serve` that answers
//! `POST /graphql` and speaks graphql-transport-ws on `/ws/graphql`.
//!
//! Test scaffolding, so it lives in a `_tests.rs` file the coverage gate does
//! not measure.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use polywright_backend::{BoxFuture, TaskEvent, TaskSink};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::Role;

use crate::Timings;
use crate::host::Host;
use crate::spawn::{ChildProcess, ProcessOutput, ProcessSpec, SpawnedChild, Spawner};

/// Lock, ignoring poison.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Timings short enough for tests.
pub fn fast() -> Timings {
    Timings {
        shell: Duration::from_secs(5),
        command: Duration::from_secs(5),
        ready: Duration::from_secs(5),
        grace: Duration::from_secs(2),
        request: Duration::from_secs(5),
        identify: Duration::from_millis(200),
        spawn: Duration::from_secs(5),
        ws: Duration::from_secs(5),
        ping: Duration::from_secs(600),
        reread: Duration::from_secs(600),
        poll: Duration::from_millis(10),
        agents: Duration::from_secs(600),
        agents_flush: Duration::ZERO,
        reconnect: Duration::from_millis(10),
        restart_base: Duration::from_millis(10),
        restart_max: Duration::from_millis(40),
        stable_after: Duration::from_secs(600),
        shutdown: Duration::from_secs(3),
        sign_in: Duration::from_secs(5),
        sign_in_poll: Duration::from_millis(10),
    }
}

// ─── Host ────────────────────────────────────────────────────────────────────

/// A scripted machine.
#[derive(Default)]
pub struct FakeHost {
    pub os: &'static str,
    pub vars: BTreeMap<String, OsString>,
    pub home: Option<PathBuf>,
    pub files: BTreeMap<PathBuf, String>,
    pub links: BTreeMap<PathBuf, PathBuf>,
    pub existing: Vec<PathBuf>,
    pub random_fails: bool,
    /// The folders `make_dir` was asked for.
    pub made: Mutex<Vec<PathBuf>>,
    /// Whether `make_dir` fails.
    pub make_dir_fails: bool,
}

impl FakeHost {
    /// A Windows-like host (no daemon lookup, no login shell) with a home.
    pub fn plain() -> Self {
        Self {
            os: "windows",
            home: Some(PathBuf::from("/home/u")),
            ..Self::default()
        }
    }
}

impl Host for FakeHost {
    fn os(&self) -> &'static str {
        self.os
    }
    fn var(&self, name: &str) -> Option<OsString> {
        self.vars.get(name).cloned()
    }
    fn home_dir(&self) -> Option<PathBuf> {
        self.home.clone()
    }
    fn read_to_string(&self, path: &Path) -> io::Result<String> {
        self.files
            .get(path)
            .cloned()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
    }
    fn read_link(&self, path: &Path) -> io::Result<PathBuf> {
        self.links
            .get(path)
            .cloned()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
    }
    fn is_file(&self, path: &Path) -> bool {
        self.existing.iter().any(|p| p == path)
    }
    fn random(&self, buf: &mut [u8]) -> Result<(), String> {
        if self.random_fails {
            return Err("no entropy".into());
        }
        for (i, b) in buf.iter_mut().enumerate() {
            *b = i as u8;
        }
        Ok(())
    }
    fn make_dir(&self, path: &Path) -> io::Result<()> {
        self.made.lock().unwrap().push(path.to_path_buf());
        match self.make_dir_fails {
            true => Err(io::Error::from(io::ErrorKind::PermissionDenied)),
            false => Ok(()),
        }
    }
}

// ─── Processes ───────────────────────────────────────────────────────────────

/// A fake child: the test decides when it exits, and sees whether it was
/// killed.
pub struct FakeChild {
    exit: watch::Sender<Option<String>>,
    killed: AtomicBool,
    /// Whether a kill leaves it running.
    stubborn: AtomicBool,
}

impl FakeChild {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            exit: watch::channel(None).0,
            killed: AtomicBool::new(false),
            stubborn: AtomicBool::new(false),
        })
    }

    /// Exit with `how`.
    pub fn exit(&self, how: &str) {
        self.exit.send_replace(Some(how.to_string()));
    }

    /// Whether it was killed.
    pub fn killed(&self) -> bool {
        self.killed.load(Ordering::SeqCst)
    }

    /// Make a kill leave it running.
    pub fn ignore_kills(&self) {
        self.stubborn.store(true, Ordering::SeqCst);
    }
}

impl ChildProcess for FakeChild {
    fn wait(&self) -> BoxFuture<'_, String> {
        let mut rx = self.exit.subscribe();
        Box::pin(async move {
            let done = rx.wait_for(Option::is_some).await.expect("open");
            done.clone().expect("set")
        })
    }
    fn kill(&self) {
        self.killed.store(true, Ordering::SeqCst);
        if !self.stubborn.load(Ordering::SeqCst) {
            self.exit.send_replace(Some("killed".into()));
        }
    }
}

/// The test's end of a fake process: write its output, end it.
pub struct ProcessHandle {
    pub stdout: Option<DuplexStream>,
    pub stderr: Option<DuplexStream>,
    pub child: Arc<FakeChild>,
}

impl ProcessHandle {
    /// Write a line to its stdout.
    pub async fn say(&mut self, line: &str) {
        let out = self.stdout.as_mut().expect("stdout open");
        out.write_all(format!("{line}\n").as_bytes())
            .await
            .expect("write");
    }
    /// Close both pipes and exit.
    pub fn exit(&mut self, how: &str) {
        self.stdout = None;
        self.stderr = None;
        self.child.exit(how);
    }
}

/// What a scripted spawn does.
pub enum SpawnScript {
    /// Fail to start.
    Fail(io::ErrorKind),
    /// Start this process.
    Run(SpawnedChild),
}

/// A fake process and the handle to drive it, with `stdout` already written.
pub fn process(stdout: &[&str], stderr: &[&str]) -> (SpawnScript, ProcessHandle) {
    let (out_child, mut out_test) = tokio::io::duplex(1 << 16);
    let (err_child, mut err_test) = tokio::io::duplex(1 << 16);
    for line in stdout {
        let line = format!("{line}\n");
        // The duplex buffer holds it until the reader comes.
        futures_util::FutureExt::now_or_never(out_test.write_all(line.as_bytes()))
            .expect("fits")
            .expect("written");
    }
    for line in stderr {
        let line = format!("{line}\n");
        futures_util::FutureExt::now_or_never(err_test.write_all(line.as_bytes()))
            .expect("fits")
            .expect("written");
    }
    let child = FakeChild::new();
    let spawned = SpawnedChild {
        child: child.clone(),
        stdout: Box::new(out_child),
        stderr: Box::new(err_child),
    };
    (
        SpawnScript::Run(spawned),
        ProcessHandle {
            stdout: Some(out_test),
            stderr: Some(err_test),
            child,
        },
    )
}

/// A scripted spawner. Outputs are keyed by the arguments joined with spaces
/// (the program is ignored); the last answer for a key repeats.
#[derive(Default)]
pub struct FakeSpawner {
    outputs: Mutex<HashMap<String, VecDeque<io::Result<ProcessOutput>>>>,
    spawns: Mutex<VecDeque<SpawnScript>>,
    pub calls: Mutex<Vec<ProcessSpec>>,
}

/// A successful output.
pub fn ok(stdout: &str) -> io::Result<ProcessOutput> {
    Ok(ProcessOutput {
        success: true,
        stdout: stdout.to_string(),
        stderr: String::new(),
    })
}

/// A failed output.
pub fn failed(stdout: &str, stderr: &str) -> io::Result<ProcessOutput> {
    Ok(ProcessOutput {
        success: false,
        stdout: stdout.to_string(),
        stderr: stderr.to_string(),
    })
}

/// An output that could not be produced.
pub fn error(kind: io::ErrorKind) -> io::Result<ProcessOutput> {
    Err(io::Error::new(kind, "scripted failure"))
}

/// What a passing `lev doctor --offline --json` prints.
pub const DOCTOR_OK: &str =
    r#"{"checks":[{"name":"config","status":"ok","detail":"fine"}],"passed":true}"#;

/// The arguments of the daemon status check.
pub const STATUS: &str = "daemon status --json";

/// The flags of a `lev serve --help` new enough for PolyWright.
pub const SERVE_HELP: &str = "Usage: lev serve [OPTIONS]\n  --daemon <MODE>\n  \
     --exit-on-stdin-eof\n  --json\n";

/// What `lev daemon status --json` prints: a daemon running or not, standing
/// as `standing` to this `lev`.
pub fn daemon_status(running: bool, standing: Option<&str>) -> String {
    json!({
        "running": running,
        "pid": running.then_some(7),
        "version": running.then_some("0.6.4"),
        "build": running.then_some("8729"),
        "runs": 0,
        "cli": { "exe": "/opt/lev", "version": "0.6.4", "build": "93ed" },
        "standing": standing,
        "spawn_would_replace": false,
    })
    .to_string()
}

fn clone_output(output: &io::Result<ProcessOutput>) -> io::Result<ProcessOutput> {
    match output {
        Ok(output) => Ok(output.clone()),
        Err(e) => Err(io::Error::new(e.kind(), e.to_string())),
    }
}

impl FakeSpawner {
    /// Answer `args` with `output` (queued after earlier answers).
    pub fn on(&self, args: &str, output: io::Result<ProcessOutput>) -> &Self {
        lock(&self.outputs)
            .entry(args.to_string())
            .or_default()
            .push_back(output);
        self
    }

    /// The next spawn does `script`.
    pub fn spawn_next(&self, script: SpawnScript) -> &Self {
        lock(&self.spawns).push_back(script);
        self
    }

    /// The preflight of a healthy machine whose daemon runs.
    pub fn healthy(&self) -> &Self {
        self.capable()
            .on(STATUS, ok(&daemon_status(true, Some("same"))))
            .on("doctor --offline --json", ok(DOCTOR_OK))
    }

    /// A `lev` new enough for PolyWright: `--version` and `serve --help`.
    pub fn capable(&self) -> &Self {
        self.on("--version", ok("lev 0.6.4\n"))
            .on("serve --help", ok(SERVE_HELP))
    }

    /// The argument lists of every call, spawns included.
    pub fn args(&self) -> Vec<String> {
        lock(&self.calls).iter().map(args_of).collect()
    }
}

/// A spec's arguments joined with spaces.
pub fn args_of(spec: &ProcessSpec) -> String {
    spec.args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

impl Spawner for FakeSpawner {
    fn output<'a>(
        &'a self,
        spec: &'a ProcessSpec,
        _timeout: Duration,
    ) -> BoxFuture<'a, io::Result<ProcessOutput>> {
        lock(&self.calls).push(spec.clone());
        let key = args_of(spec);
        let mut outputs = lock(&self.outputs);
        let queue = outputs
            .get_mut(&key)
            .unwrap_or_else(|| panic!("no scripted output for `{key}`"));
        let output = match queue.len() {
            1 => clone_output(&queue[0]),
            _ => queue.pop_front().expect("scripted"),
        };
        Box::pin(async move { output })
    }

    fn spawn(&self, spec: &ProcessSpec) -> io::Result<SpawnedChild> {
        lock(&self.calls).push(spec.clone());
        match lock(&self.spawns).pop_front() {
            Some(SpawnScript::Run(child)) => Ok(child),
            Some(SpawnScript::Fail(kind)) => Err(io::Error::new(kind, "scripted spawn failure")),
            None => panic!("no scripted spawn for `{}`", args_of(spec)),
        }
    }
}

// ─── Mock sidecar ────────────────────────────────────────────────────────────

/// One GraphQL request the mock received.
#[derive(Debug, Clone)]
pub struct Request {
    pub op: String,
    pub variables: Value,
    pub auth: Option<String>,
}

/// How the mock answers a request.
#[derive(Clone)]
pub enum Reply {
    /// 200 with this body.
    Json(Value),
    /// This status and plain-text body.
    Status(u16, String),
    /// Close the connection without answering.
    Drop,
    /// Answer with the inner reply once the gate is open.
    Held(watch::Receiver<bool>, Box<Reply>),
}

/// A reply held until the returned gate is opened with `send(true)`.
pub fn held(reply: Reply) -> (watch::Sender<bool>, Reply) {
    let (gate, rx) = watch::channel(false);
    (gate, Reply::Held(rx, Box::new(reply)))
}

/// `data` as a 200 answer.
pub fn data(value: Value) -> Reply {
    Reply::Json(json!({ "data": value }))
}

/// A GraphQL error answer.
pub fn gql_error(code: &str, message: &str) -> Reply {
    Reply::Json(json!({
        "data": null,
        "errors": [{ "message": message, "extensions": { "code": code } }],
    }))
}

/// The probe answer of a healthy sidecar.
pub fn probe_reply(subscriptions: bool) -> Reply {
    let mut caps = vec!["graphql", "spawn.idempotency"];
    if subscriptions {
        caps.push("graphql.subscriptions");
    }
    let mut probe = json!({
        "config": { "server": { "apiVersion": "0.6.4", "capabilities": caps } },
        "daemon": { "reachable": true, "version": "0.6.4", "build": "abc", "restartAdvised": null },
    });
    served_types(&mut probe);
    data(probe)
}

/// What an admin server new enough for PolyWright's provider settings
/// answers [`crate::admin::ADMIN_PROBE`].
pub fn admin_probe_reply() -> Reply {
    let mut probe = json!({});
    for need in [crate::admin::Need::SignOut, crate::admin::Need::ClearKey] {
        let (ty, field) = need.field();
        probe[ty] = json!({ "inputFields": [{ "name": "other" }, { "name": field }] });
    }
    data(probe)
}

/// [`probe_reply`] from a `lev` older than Leviath's `provider_order`
/// change: its routing still has `defaultProvider`.
pub fn probe_reply_with_default_provider() -> Reply {
    let caps = ["graphql", "spawn.idempotency"];
    let mut probe = json!({
        "config": { "server": { "apiVersion": "0.6.4", "capabilities": caps } },
        "daemon": { "reachable": true, "version": "0.6.4", "build": "abc", "restartAdvised": null },
    });
    served_types(&mut probe);
    probe["RoutingConfigOutput"]["fields"]
        .as_array_mut()
        .expect("the routing fields")
        .push(json!({ "name": "defaultProvider" }));
    data(probe)
}

/// Add to a probe answer every type the probe asks about, with the field
/// PolyWright needs of it: what a new enough Leviath serves.
pub fn served_types(probe: &mut Value) {
    let fields = crate::ops::REQUIRED_FIELDS
        .iter()
        .chain(&crate::ops::BLUEPRINT_FIELDS);
    for (ty, field) in fields.copied() {
        if probe.get(ty).is_none() {
            probe[ty] = json!({ "fields": [{ "name": "other" }] });
        }
        let fields = probe[ty]["fields"].as_array_mut().expect("a type's fields");
        fields.push(json!({ "name": field }));
    }
    probe["RoutingConfigOutput"] = json!({ "fields": [{ "name": "providerOrder" }] });
}

/// A WebSocket script: what the mock does with one `/ws/graphql` connection.
pub type WsScript = Box<dyn FnOnce(WsConn) -> BoxFuture<'static, ()> + Send>;

/// How the mock treats one WebSocket upgrade.
pub enum WsPlan {
    /// Complete the handshake and run the script.
    Accept(WsScript),
    /// Read the request and never answer.
    Hang,
    /// Answer with this HTTP status instead of upgrading.
    Refuse(u16),
}

#[derive(Default)]
struct MockState {
    replies: Mutex<HashMap<String, VecDeque<Reply>>>,
    requests: Mutex<Vec<Request>>,
    ws: Mutex<VecDeque<WsPlan>>,
    ws_auth: Mutex<Vec<(Option<String>, Option<String>)>>,
    held: Mutex<Vec<TcpStream>>,
    files: Mutex<HashMap<String, (u16, Vec<u8>)>>,
}

/// A mock `lev serve`.
#[derive(Clone)]
pub struct Mock {
    pub url: String,
    state: Arc<MockState>,
}

/// The operation name in a document: the word after `query`, `mutation` or
/// `subscription`.
fn op_name(query: &str) -> String {
    query
        .split_whitespace()
        .nth(1)
        .map(|w| w.split(['(', '{']).next().unwrap_or(w).to_string())
        .unwrap_or_default()
}

impl Mock {
    /// Start one on a free loopback port.
    pub async fn start() -> Mock {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let url = format!("http://{}", listener.local_addr().expect("addr"));
        let state = Arc::new(MockState::default());
        let serving = state.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve(stream, serving.clone()));
            }
        });
        Mock { url, state }
    }

    /// Answer `op` with `reply`, after the replies queued before it. The last
    /// one repeats.
    pub fn on(&self, op: &str, reply: Reply) -> &Self {
        lock(&self.state.replies)
            .entry(op.to_string())
            .or_default()
            .push_back(reply);
        self
    }

    /// Answer every `GET` of `path` with `status` and `body`.
    pub fn on_get(&self, path: &str, status: u16, body: &[u8]) -> &Self {
        lock(&self.state.files).insert(path.to_string(), (status, body.to_vec()));
        self
    }

    /// Treat the next WebSocket upgrade with `plan`.
    pub fn ws(&self, plan: WsPlan) -> &Self {
        lock(&self.state.ws).push_back(plan);
        self
    }

    /// Accept the next WebSocket with `script`.
    pub fn ws_script<F, Fut>(&self, script: F) -> &Self
    where
        F: FnOnce(WsConn) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        self.ws(WsPlan::Accept(Box::new(move |conn| Box::pin(script(conn)))))
    }

    /// Every request for `op`.
    pub fn requests(&self, op: &str) -> Vec<Request> {
        lock(&self.state.requests)
            .iter()
            .filter(|r| r.op == op)
            .cloned()
            .collect()
    }

    /// The `Authorization` and `Sec-WebSocket-Protocol` headers of every
    /// WebSocket upgrade.
    pub fn ws_headers(&self) -> Vec<(Option<String>, Option<String>)> {
        lock(&self.state.ws_auth).clone()
    }

    /// Wait until `op` was requested `n` times.
    pub async fn wait_for(&self, op: &str, n: usize) {
        eventually(op, &mut || self.requests(op).len() >= n).await;
    }
}

/// Read an HTTP head, byte by byte, up to the blank line.
async fn read_head(stream: &mut TcpStream) -> Option<String> {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        let n = stream.read(&mut byte).await.ok()?;
        if n == 0 {
            return None;
        }
        head.push(byte[0]);
    }
    Some(String::from_utf8_lossy(&head).into_owned())
}

/// A header's value in `head`.
fn header(head: &str, name: &str) -> Option<String> {
    head.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case(name)
            .then(|| value.trim().to_string())
    })
}

async fn serve(mut stream: TcpStream, state: Arc<MockState>) {
    let Some(head) = read_head(&mut stream).await else {
        return;
    };
    let path = head.split_whitespace().nth(1).unwrap_or("").to_string();
    if path.starts_with("/ws/graphql") {
        return upgrade(stream, head, state).await;
    }
    if head.starts_with("GET ") {
        return serve_bytes(stream, &head, path, state).await;
    }
    let length: usize = header(&head, "content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0u8; length];
    stream.read_exact(&mut body).await.expect("body");
    let body: Value = serde_json::from_slice(&body).expect("json body");
    let query = body["query"].as_str().unwrap_or("").to_string();
    let request = Request {
        op: op_name(&query),
        variables: body["variables"].clone(),
        auth: header(&head, "authorization"),
    };
    let reply = {
        let mut replies = lock(&state.replies);
        let queue = replies.get_mut(&request.op);
        match queue {
            Some(queue) if queue.len() > 1 => queue.pop_front(),
            Some(queue) => queue.front().cloned(),
            None => None,
        }
    };
    lock(&state.requests).push(request.clone());
    let mut reply =
        reply.unwrap_or_else(|| gql_error("INTERNAL", &format!("no reply for {}", request.op)));
    while let Reply::Held(mut gate, inner) = reply {
        let _ = gate.wait_for(|open| *open).await;
        reply = *inner;
    }
    let (status, body) = match reply {
        Reply::Json(value) => (200, value.to_string()),
        Reply::Status(status, text) => (status, text),
        Reply::Drop | Reply::Held(..) => return,
    };
    let response = format!(
        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}

/// Answer a `GET` of one of the byte routes with what [`Mock::on_get`]
/// queued for its path, or a 404; the request is recorded with the path as
/// its op.
async fn serve_bytes(mut stream: TcpStream, head: &str, path: String, state: Arc<MockState>) {
    let reply = lock(&state.files).get(&path).cloned();
    lock(&state.requests).push(Request {
        op: path.clone(),
        variables: Value::Null,
        auth: header(head, "authorization"),
    });
    let (status, body) = reply.unwrap_or((404, format!("no file at {path}").into_bytes()));
    let response = format!(
        "HTTP/1.1 {status} X\r\ncontent-type: application/octet-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.write_all(&body).await;
    let _ = stream.shutdown().await;
}

async fn upgrade(mut stream: TcpStream, head: String, state: Arc<MockState>) {
    lock(&state.ws_auth).push((
        header(&head, "authorization"),
        header(&head, "sec-websocket-protocol"),
    ));
    let plan = lock(&state.ws).pop_front();
    let script = match plan {
        Some(WsPlan::Accept(script)) => script,
        Some(WsPlan::Hang) => {
            lock(&state.held).push(stream);
            return;
        }
        Some(WsPlan::Refuse(status)) => {
            let response =
                format!("HTTP/1.1 {status} No\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            let _ = stream.write_all(response.as_bytes()).await;
            return;
        }
        None => return,
    };
    let key = header(&head, "sec-websocket-key").expect("key");
    let accept = derive_accept_key(key.as_bytes());
    let response = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\nSec-WebSocket-Protocol: graphql-transport-ws\r\n\r\n"
    );
    stream.write_all(response.as_bytes()).await.expect("101");
    let ws = WebSocketStream::from_raw_socket(stream, Role::Server, None).await;
    script(WsConn { ws }).await;
}

/// The mock's end of one WebSocket.
pub struct WsConn {
    pub ws: WebSocketStream<TcpStream>,
}

impl WsConn {
    /// The next text message, parsed; `None` once the socket is closed.
    pub async fn recv(&mut self) -> Option<Value> {
        loop {
            match self.ws.next().await? {
                Ok(Message::Text(text)) => return serde_json::from_str(&text).ok(),
                Ok(Message::Close(_)) | Err(_) => return None,
                Ok(_) => {}
            }
        }
    }

    /// Read until a message of type `ty`, and return it.
    pub async fn expect(&mut self, ty: &str) -> Value {
        loop {
            let message = self
                .recv()
                .await
                .unwrap_or_else(|| panic!("closed while waiting for {ty}"));
            if message["type"] == ty {
                return message;
            }
        }
    }

    /// Send a JSON message.
    pub async fn send(&mut self, value: Value) {
        let _ = self.ws.send(Message::text(value.to_string())).await;
    }

    /// Send raw text.
    pub async fn send_text(&mut self, text: &str) {
        let _ = self.ws.send(Message::text(text.to_string())).await;
    }

    /// Accept `connection_init`.
    pub async fn ack(&mut self) {
        self.expect("connection_init").await;
        self.send(json!({ "type": "connection_ack" })).await;
    }

    /// Accept the connection and the subscription, send the opening frame,
    /// and return the subscription's payload.
    pub async fn open(&mut self) -> Value {
        self.ack().await;
        let subscribe = self.expect("subscribe").await;
        self.frame(
            json!({ "__typename": "SubscriptionOpenedEvent", "seq": 1, "serverInstance": "s" }),
        )
        .await;
        subscribe["payload"].clone()
    }

    /// Send one `runEvents` frame.
    pub async fn frame(&mut self, frame: Value) {
        self.send(
            json!({ "id": "1", "type": "next", "payload": { "data": { "runEvents": frame } } }),
        )
        .await;
    }

    /// Close properly.
    pub async fn close(mut self) {
        let _ = self.ws.close(None).await;
        while self.ws.next().await.is_some() {}
    }

    /// Hold the socket open until the client goes away.
    pub async fn hold(mut self) {
        while self.recv().await.is_some() {}
    }
}

// ─── Run records and frames ──────────────────────────────────────────────────

/// A `run` record in `status`.
pub fn run(id: &str, status: &str) -> Value {
    json!({
        "id": id, "status": status, "error": null, "title": "t",
        "currentStage": { "name": "implement" }, "waitReason": null, "openInteraction": null,
    })
}

/// `{ run }` data for `PolywrightRun`.
pub fn run_reply(record: Value) -> Reply {
    data(json!({ "run": record }))
}

/// `{ run }` data for `PolywrightResult`.
pub fn result_reply(id: &str, status: &str, content: &str) -> Reply {
    data(json!({ "run": {
        "id": id, "status": status, "error": null,
        "finalOutput": { "content": content },
        "artifacts": { "results": [{ "name": "notes", "path": "notes.md", "mimeType": "text/markdown" }] },
        "cost": { "costUsd": "0.25" },
    } }))
}

/// A successful `spawnRun` answer.
pub fn spawned(id: &str) -> Reply {
    data(json!({ "spawnRun": {
        "__typename": "SpawnedOutput", "runId": id, "warnings": [], "run": { "status": "STARTING" },
    } }))
}

/// A sink that records every event.
pub fn sink() -> (TaskSink, Arc<Mutex<Vec<TaskEvent>>>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let kept = events.clone();
    let sink: TaskSink = Arc::new(move |event| lock(&kept).push(event));
    (sink, events)
}

/// Poll `ready` every 2 ms, yielding to the runtime, until it holds;
/// panic after 30 s.
pub async fn eventually(what: &str, ready: &mut (dyn FnMut() -> bool + Send)) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    while !ready() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}

/// Wait until `events` holds a `Finished`, and return everything.
pub async fn wait_finished(events: &Arc<Mutex<Vec<TaskEvent>>>) -> Vec<TaskEvent> {
    eventually("the task to finish", &mut || {
        lock(events)
            .iter()
            .any(|e| matches!(e, TaskEvent::Finished { .. }))
    })
    .await;
    recorded(events)
}

/// Everything recorded so far, but the trees of agents ([`trees`]).
pub fn recorded(events: &Arc<Mutex<Vec<TaskEvent>>>) -> Vec<TaskEvent> {
    let all = lock(events).clone();
    all.into_iter()
        .filter(|event| !matches!(event, TaskEvent::Agents { .. }))
        .collect()
}

/// Everything recorded so far, the trees of agents included.
pub fn recorded_all(events: &Arc<Mutex<Vec<TaskEvent>>>) -> Vec<TaskEvent> {
    lock(events).clone()
}

/// The trees of agents recorded so far, in order.
pub fn trees(events: &Arc<Mutex<Vec<TaskEvent>>>) -> Vec<polywright_core::agents::AgentTree> {
    let all = lock(events).clone();
    all.into_iter()
        .filter_map(|event| match event {
            TaskEvent::Agents { tree, .. } => Some(tree),
            _ => None,
        })
        .collect()
}

// ─── A whole rig: mock sidecar, scripted preflight, fake serve process ──────

/// A mock sidecar and a spawner whose `lev serve` points at it.
pub struct Rig {
    pub mock: Mock,
    pub spawner: Arc<FakeSpawner>,
}

impl Rig {
    /// A healthy machine whose sidecar does (or does not) serve
    /// subscriptions.
    pub async fn new(subscriptions: bool) -> Rig {
        let mock = Mock::start().await;
        mock.on("PolywrightProbe", probe_reply(subscriptions));
        mock.on("PolywrightAdminProbe", admin_probe_reply());
        let spawner = Arc::new(FakeSpawner::default());
        spawner.healthy();
        Rig { mock, spawner }
    }

    /// The ready line for the mock.
    pub fn ready_line(&self) -> String {
        json!({ "event": "ready", "schema": 1, "url": self.mock.url, "pid": 1 }).to_string()
    }

    /// Queue a `lev serve` that prints its ready line at once.
    pub fn serve(&self) -> ProcessHandle {
        let ready = self.ready_line();
        let (script, handle) = process(
            &["starting", &ready],
            &["leviath: loading models", "INFO lev: v0.6.4"],
        );
        self.spawner.spawn_next(script);
        handle
    }

    /// The sidecar context.
    pub fn ctx(&self, timings: Timings) -> crate::sidecar::Ctx {
        crate::sidecar::Ctx {
            workdir_root: PathBuf::from("/p"),
            lev: Some(PathBuf::from("/opt/lev")),
            window: "w 1".into(),
            host: Arc::new(FakeHost::plain()),
            spawner: self.spawner.clone(),
            timings,
        }
    }

    /// The backend's parts.
    pub fn parts(&self, timings: Timings) -> crate::LeviathParts {
        crate::LeviathParts {
            host: Arc::new(FakeHost::plain()),
            spawner: self.spawner.clone(),
            timings,
        }
    }

    /// A sidecar that is up, and its serve process.
    pub async fn up(&self, timings: Timings) -> (Arc<crate::sidecar::Sidecar>, ProcessHandle) {
        let handle = self.serve();
        let sidecar = crate::sidecar::Sidecar::new(self.ctx(timings));
        sidecar.ensure().await.map(drop).expect("the sidecar is up");
        (sidecar, handle)
    }
}

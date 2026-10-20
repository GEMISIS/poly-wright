//! The `lev serve` sidecar: one per window, started on demand, restarted
//! when it dies, killed when the window closes.
//!
//! The daemon is never stopped. Preflight runs before every start, restarts
//! included, because a `lev` of another build than the daemon's would replace
//! it. Every sidecar is written down in the [`registry`] while it runs, and
//! each start first sweeps the ones a PolyWright that has since died left
//! running.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures_util::future::{Either, select};
use polywright_backend::BoxFuture;
use polywright_core::Secret;
use polywright_core::setup::BackendStatus;
use serde_json::json;
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::Timings;
use crate::gql::{Client, Endpoint, GqlError, decode};
use crate::host::{Host, data_dir, new_token};
use crate::ops::{CAP_GRAPHQL, CAP_SUBSCRIPTIONS, PROBE, ProbeData};
use crate::preflight::{self, BUILD_REMEDY, attention, lev_command, tail};
use crate::registry::{self, Entry};
use crate::resolve;
use crate::spawn::{ChildProcess, Pipe, ProcessSpec, Spawner};

/// The ready line `lev serve` prints once it listens.
const READY: &str = "Leviath API server listening on ";

/// How many of the sidecar's last stderr lines to keep for messages.
const TAIL_LINES: usize = 20;

/// The request deadline the sidecar runs with: past a model call's own, so a
/// slow spawn is not cut off (Leviath gap G8).
const REQUEST_TIMEOUT_SECS: &str = "330";

/// Everything a sidecar needs from its window.
pub struct Ctx {
    /// The folder every task's workspace sits in, the sidecar's
    /// `--workdir-root`: agents may work nowhere else.
    pub workdir_root: std::path::PathBuf,
    /// The `lev` the user configured, if any.
    pub lev: Option<std::path::PathBuf>,
    /// The window's tag.
    pub window: String,
    /// The machine.
    pub host: Arc<dyn Host>,
    /// Starts processes.
    pub spawner: Arc<dyn Spawner>,
    /// How long things may take.
    pub timings: Timings,
}

/// A sidecar that is up.
pub struct Live {
    /// Its GraphQL client.
    pub client: Client,
    /// `lev X.Y.Z`.
    pub version: String,
}

/// Where the sidecar stands.
#[derive(Clone)]
pub enum Phase {
    /// Not started, or between a crash and its restart.
    Idle,
    /// Up.
    Up(Arc<Live>),
    /// The last start failed with this status.
    Failed(BackendStatus),
    /// The window is closing: nothing starts again.
    Shutdown,
}

/// The last lines a process wrote to stderr.
#[derive(Clone, Default)]
pub struct Tail(Arc<Mutex<VecDeque<String>>>);

impl Tail {
    /// Keep `line`, dropping the oldest past [`TAIL_LINES`].
    pub fn push(&self, line: String) {
        let mut lines = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        lines.push_back(line);
        if lines.len() > TAIL_LINES {
            lines.pop_front();
        }
    }

    /// The kept lines, shortened for a message.
    pub fn text(&self) -> String {
        let lines = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        tail(&lines.iter().cloned().collect::<Vec<_>>().join("\n"))
    }
}

/// A `lev serve` this sidecar started, and where it is written down.
#[derive(Clone)]
pub struct Child {
    /// The process.
    pub process: Arc<dyn ChildProcess>,
    /// When it started, in seconds since the Unix epoch.
    started_at: u64,
    /// Its registry entry, once written.
    entry: Option<PathBuf>,
}

impl Child {
    /// Drop its registry entry: it is seen to have exited.
    fn forget(&self) {
        if let Some(path) = &self.entry {
            registry::remove(path);
        }
    }
}

/// Kill `child` and wait at most `within` for it to exit. Its entry goes once
/// it has; one that would not stop stays written down for the next sweep.
async fn retire(child: &Child, within: Duration) {
    child.process.kill();
    match tokio::time::timeout(within, child.process.wait()).await {
        Ok(_) => child.forget(),
        Err(_) => tracing::warn!("lev serve did not stop in time; the next start stops it"),
    }
}

/// How a launch that finished came to rest.
enum Landed {
    /// What `ensure` answers.
    Done(Result<Arc<Live>, BackendStatus>),
    /// It came up after the window started closing: undo it.
    Undo(Child),
}

/// The `lev serve` sidecar of one window.
pub struct Sidecar {
    ctx: Ctx,
    registry: Option<PathBuf>,
    launching: tokio::sync::Mutex<()>,
    phase: watch::Sender<Phase>,
    child: Mutex<Option<Child>>,
    supervisor: Mutex<Option<JoinHandle<()>>>,
    tail: Tail,
}

impl Sidecar {
    /// A sidecar for `ctx`. Nothing starts until [`Sidecar::ensure`].
    pub fn new(ctx: Ctx) -> Arc<Self> {
        let registry = registry::dir(ctx.host.as_ref());
        Arc::new(Self {
            ctx,
            registry,
            launching: tokio::sync::Mutex::new(()),
            phase: watch::channel(Phase::Idle).0,
            child: Mutex::new(None),
            supervisor: Mutex::new(None),
            tail: Tail::default(),
        })
    }

    /// How long things may take.
    pub fn timings(&self) -> &Timings {
        &self.ctx.timings
    }

    /// Where it stands now.
    pub fn phase(&self) -> Phase {
        self.phase.borrow().clone()
    }

    /// A receiver that sees every change of phase.
    pub fn watch(&self) -> watch::Receiver<Phase> {
        self.phase.subscribe()
    }

    /// Resolves once the window is closing.
    async fn closing(&self) {
        let mut phases = self.watch();
        let _ = phases
            .wait_for(|phase| matches!(phase, Phase::Shutdown))
            .await;
    }

    /// The sidecar, started if it is not up.
    pub async fn ensure(self: &Arc<Self>) -> Result<Arc<Live>, BackendStatus> {
        self.ensure_after(0).await
    }

    /// [`Sidecar::ensure`], for a start that is restart number `attempt`.
    async fn ensure_after(self: &Arc<Self>, attempt: u32) -> Result<Arc<Live>, BackendStatus> {
        let _launching = self.launching.lock().await;
        match self.phase() {
            Phase::Up(live) => return Ok(live),
            Phase::Shutdown => return Err(shutting_down()),
            Phase::Idle | Phase::Failed(_) => {}
        }
        let launched = self.launch().await;
        match self.land(launched, attempt) {
            Landed::Done(result) => result,
            Landed::Undo(child) => {
                retire(&child, self.ctx.timings.grace).await;
                Err(shutting_down())
            }
        }
    }

    /// Make a finished launch the running sidecar, unless the window started
    /// closing meanwhile.
    fn land(
        self: &Arc<Self>,
        launched: Result<(Arc<Live>, Child), BackendStatus>,
        attempt: u32,
    ) -> Landed {
        // Under the child lock, which `stop` holds while it sets the phase:
        // a start that lands now either sees the shutdown, or is in place for
        // `stop` to kill.
        let mut slot = self.child.lock().unwrap_or_else(PoisonError::into_inner);
        match (launched, self.phase()) {
            (Ok((_, child)), Phase::Shutdown) => Landed::Undo(child),
            (Err(status), Phase::Shutdown) => Landed::Done(Err(status)),
            (Ok((live, child)), _) => {
                *slot = Some(child.clone());
                self.phase.send_replace(Phase::Up(Arc::clone(&live)));
                let supervisor = tokio::spawn(Arc::clone(self).supervise(child, attempt));
                *self
                    .supervisor
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = Some(supervisor);
                Landed::Done(Ok(live))
            }
            (Err(status), _) => {
                self.phase.send_replace(Phase::Failed(status.clone()));
                Landed::Done(Err(status))
            }
        }
    }

    /// Check a sidecar that is up. One whose server no longer answers as it
    /// should is killed, and starts again (through preflight). One that
    /// answers stays up, whatever it says about the daemon: an unreachable
    /// daemon, or one it advises restarting, is the user's to resolve, and
    /// comes back as the status.
    pub async fn recheck(&self, live: &Live) -> Result<(), BackendStatus> {
        let probe = match read_probe(&live.client, self.ctx.timings.request).await {
            Ok(probe) => probe,
            Err(status) => {
                self.phase.send_replace(Phase::Failed(status.clone()));
                self.kill_child();
                return Err(status);
            }
        };
        verdict(&probe).map(drop)
    }

    /// Write `child` down, listening on `port` once it does.
    fn note(&self, child: &mut Child, port: Option<u16>) {
        let (Some(dir), Some(serve_pid)) = (&self.registry, child.process.id()) else {
            return;
        };
        let entry = Entry {
            owner_pid: self.ctx.host.pid(),
            serve_pid,
            port,
            started_at: child.started_at,
        };
        match registry::save(dir, &entry) {
            Ok(path) => child.entry = Some(path),
            Err(error) => {
                tracing::warn!(%error, "could not write down lev serve's pid; a crash may leave it running");
            }
        }
    }

    /// Sweep the registry, run preflight, start `lev serve`, wait for it to
    /// listen and probe it.
    async fn launch(&self) -> Result<(Arc<Live>, Child), BackendStatus> {
        let ctx = &self.ctx;
        let host = ctx.host.as_ref();
        let spawner = ctx.spawner.as_ref();
        let timings = &ctx.timings;
        if let Some(dir) = &self.registry {
            registry::sweep(dir, host, spawner, timings.command).await;
        }
        let lev = resolve::lev_path(ctx.lev.as_deref(), host, spawner, timings.shell).await;
        let found = preflight::run(&lev, host, spawner, timings.command).await?;
        if !found.daemon_running {
            preflight::start_daemon(&lev, host, spawner, timings.ready).await?;
        }
        let token = new_token(host).map_err(no_token)?;
        // `lev serve` refuses a `--workdir-root` that is not there, and no
        // task may have made it yet.
        if let Err(error) = host.make_dir(&ctx.workdir_root) {
            let root = ctx.workdir_root.display();
            tracing::warn!(%root, %error, "could not make the workspaces folder");
        }
        let spec = serve_spec(&lev, ctx, &token);
        let spawned = spawner.spawn(&spec).map_err(could_not_start)?;
        let mut child = Child {
            process: spawned.child,
            started_at: registry::now(),
            entry: None,
        };
        self.note(&mut child, None);
        let stderr = tokio::spawn(drain_stderr(spawned.stderr, self.tail.clone()));
        let readying = Box::pin(tokio::time::timeout(timings.ready, ready(spawned.stdout)));
        let url = match select(readying, Box::pin(self.closing())).await {
            Either::Left((Ok(Ok((url, rest))), _)) => {
                tokio::spawn(drain_stdout(rest));
                url
            }
            Either::Left((Ok(Err(())), _)) => {
                retire(&child, timings.grace).await;
                let _ = tokio::time::timeout(timings.grace, stderr).await;
                return Err(self.exited_early());
            }
            Either::Left((Err(_), _)) => {
                retire(&child, timings.grace).await;
                return Err(attention(
                    format!(
                        "Leviath's API server (lev serve) did not start within {} s: {}",
                        timings.ready.as_secs(),
                        self.tail.text()
                    ),
                    &self.log_remedy(),
                ));
            }
            Either::Right(_) => {
                retire(&child, timings.grace).await;
                return Err(shutting_down());
            }
        };
        self.note(&mut child, registry::port_of(&url));
        let mut endpoint = Endpoint {
            url,
            token: Secret::new(token),
            subscriptions: false,
        };
        endpoint.subscriptions = match check(&Client::new(endpoint.clone()), timings.request).await
        {
            Ok(subscriptions) => subscriptions,
            Err(status) => {
                retire(&child, timings.grace).await;
                return Err(status);
            }
        };
        let live = Live {
            client: Client::new(endpoint),
            version: found.version,
        };
        Ok((Arc::new(live), child))
    }

    /// The status for a sidecar that exited before it was ready.
    fn exited_early(&self) -> BackendStatus {
        attention(
            format!(
                "Leviath's API server (lev serve) stopped before it was ready: {}",
                self.tail.text()
            ),
            &self.log_remedy(),
        )
    }

    /// Where to look when the sidecar will not start.
    fn log_remedy(&self) -> String {
        let log = data_dir(self.ctx.host.as_ref())
            .map(|dir| dir.join(format!("serve-{}.log", serve_name(&self.ctx.window))));
        match log {
            Some(log) => format!(
                "See its log at {}, and run `lev doctor --offline` in a terminal.",
                log.display()
            ),
            None => "Run `lev doctor --offline` in a terminal.".to_string(),
        }
    }

    /// Wait for `child` to exit, then start a new sidecar, backing off
    /// while starts keep failing.
    ///
    /// Boxed, because it starts the next sidecar and that start spawns the
    /// next supervisor.
    fn supervise(self: Arc<Self>, child: Child, attempt: u32) -> BoxFuture<'static, ()> {
        Box::pin(self.supervised(child, attempt))
    }

    /// The body of [`Sidecar::supervise`].
    async fn supervised(self: Arc<Self>, child: Child, attempt: u32) {
        let timings = self.ctx.timings.clone();
        let started = Instant::now();
        let exit = child.process.wait().await;
        child.forget();
        if matches!(self.phase(), Phase::Shutdown) {
            return;
        }
        let stderr = self.tail.text();
        tracing::warn!(%exit, %stderr, "lev serve exited; starting it again");
        self.phase.send_replace(Phase::Idle);
        let mut attempt = match started.elapsed() >= timings.stable_after {
            true => 0,
            false => attempt.saturating_add(1),
        };
        loop {
            tokio::time::sleep(backoff(&timings, attempt)).await;
            if matches!(self.phase(), Phase::Shutdown) {
                return;
            }
            match self.ensure_after(attempt).await {
                Ok(_) => return,
                Err(status) => {
                    tracing::warn!(?status, "lev serve did not start again");
                    attempt = attempt.saturating_add(1);
                }
            }
        }
    }

    /// Kill the running sidecar, if there is one. Its supervisor sees it exit.
    fn kill_child(&self) {
        let child = self
            .child
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(child) = child {
            child.process.kill();
        }
    }

    /// Kill the sidecar and stop restarting it, without waiting; the killed
    /// child, if there was one. Never touches the daemon.
    pub fn stop(&self) -> Option<Child> {
        // Under the child lock, which a finishing start holds while it reads
        // the phase: a start that lands now sees the shutdown and kills its
        // own child.
        let child = {
            let mut child = self.child.lock().unwrap_or_else(PoisonError::into_inner);
            self.phase.send_replace(Phase::Shutdown);
            child.take()
        };
        if let Some(child) = &child {
            child.process.kill();
        }
        let supervisor = self
            .supervisor
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(supervisor) = supervisor {
            supervisor.abort();
        }
        child
    }

    /// [`Sidecar::stop`], then wait, at most [`Timings::shutdown`], for the
    /// sidecar to exit and for a start that was under way to undo itself.
    pub async fn shutdown(&self) {
        let child = self.stop();
        let stopped = async {
            if let Some(child) = &child {
                child.process.wait().await;
                child.forget();
            }
            drop(self.launching.lock().await);
        };
        if tokio::time::timeout(self.ctx.timings.shutdown, stopped)
            .await
            .is_err()
        {
            tracing::warn!("lev serve did not stop in time; the next start stops it");
        }
    }
}

/// How long to wait before restart number `attempt`: doubling from
/// `restart_base`, at most `restart_max`.
pub fn backoff(timings: &Timings, attempt: u32) -> Duration {
    timings
        .restart_base
        .saturating_mul(2u32.saturating_pow(attempt))
        .min(timings.restart_max)
}

/// The status while the window closes.
fn shutting_down() -> BackendStatus {
    attention(
        "PolyWright is closing this window's connection to Leviath".to_string(),
        "Open the project again.",
    )
}

/// The status when no token could be made.
fn no_token(error: String) -> BackendStatus {
    attention(
        format!("PolyWright could not make a token for Leviath: {error}"),
        "Try again; if it keeps failing, restart PolyWright.",
    )
}

/// The status when `lev serve` could not be started at all.
fn could_not_start(error: std::io::Error) -> BackendStatus {
    attention(
        format!("PolyWright could not start `lev serve`: {error}"),
        "Check that `lev serve --help` works in a terminal.",
    )
}

/// The sidecar's `--name`: `pw-` and the window's tag, in the letters Leviath
/// allows.
pub fn serve_name(window: &str) -> String {
    let tag: String = window
        .chars()
        .map(
            |c| match c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                true => c,
                false => '-',
            },
        )
        .take(48)
        .collect();
    match tag.is_empty() {
        true => "pw-window".to_string(),
        false => format!("pw-{tag}"),
    }
}

/// The `lev serve` command for `ctx`, with `token` in its environment only.
///
/// It is never started with `--no-remote-yolo`, which would refuse every
/// spawn's `launch.allow` and `launch.unattended`, and so both the file
/// writers an unattended task may use and the user's choice to let agents
/// run commands without asking. That is safe: the sidecar listens on
/// loopback only, for this window alone, behind a bearer token that lives
/// in this process and the sidecar's environment, and PolyWright sets
/// `launch` from the user's own setting.
pub fn serve_spec(lev: &Path, ctx: &Ctx, token: &str) -> ProcessSpec {
    let name = serve_name(&ctx.window);
    let mut spec = lev_command(
        lev,
        ctx.host.as_ref(),
        &[
            "serve",
            "--host",
            "127.0.0.1",
            "--port",
            "0",
            "--name",
            &name,
            "--request-timeout-secs",
            REQUEST_TIMEOUT_SECS,
            "--workdir-root",
        ],
    );
    spec.args.push(ctx.workdir_root.clone().into_os_string());
    spec.env.push(("LEVIATH_API_TOKEN".into(), token.into()));
    spec
}

/// The URL in a ready line, if `line` is one.
pub fn parse_ready(line: &str) -> Option<String> {
    let (_, rest) = line.split_once(READY)?;
    let url = rest.split_whitespace().next()?;
    url.starts_with("http://").then(|| url.to_string())
}

/// Read stdout until the ready line. `Err` when it ends first.
pub(crate) async fn ready(stdout: Pipe) -> Result<(String, Lines<BufReader<Pipe>>), ()> {
    let mut lines = BufReader::new(stdout).lines();
    loop {
        match lines.next_line().await {
            Ok(Some(line)) => {
                if let Some(url) = parse_ready(&line) {
                    return Ok((url, lines));
                }
                tracing::debug!(%line, "lev serve");
            }
            Ok(None) | Err(_) => return Err(()),
        }
    }
}

/// Keep reading stdout after the ready line, so the sidecar never blocks on
/// a full pipe.
pub(crate) async fn drain_stdout(mut lines: Lines<BufReader<Pipe>>) {
    while let Ok(Some(line)) = lines.next_line().await {
        tracing::debug!(%line, "lev serve");
    }
}

/// Read stderr to its end: `leviath:` progress lines go to the log, and the
/// last lines are kept for messages.
pub(crate) async fn drain_stderr(stderr: Pipe, tail: Tail) {
    let mut lines = BufReader::new(stderr).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if let Some(progress) = line.strip_prefix("leviath:") {
            let progress = progress.trim();
            tracing::info!(progress, "Leviath is starting");
        }
        tail.push(line);
    }
}

/// Ask a sidecar the probe: what it is and what it hears of the daemon, or
/// the status that says it did not answer as it should.
pub async fn read_probe(client: &Client, timeout: Duration) -> Result<ProbeData, BackendStatus> {
    let data = client
        .request(PROBE, json!({}), timeout)
        .await
        .map_err(probe_failed)?;
    decode(data).map_err(probe_failed)
}

/// Probe a sidecar: `Ok` with whether it serves subscriptions, or the status
/// that says why it cannot be used.
pub async fn check(client: &Client, timeout: Duration) -> Result<bool, BackendStatus> {
    verdict(&read_probe(client, timeout).await?)
}

/// The status when the probe got no usable answer.
fn probe_failed(error: GqlError) -> BackendStatus {
    attention(
        format!("Leviath's API server did not answer PolyWright's probe: {error}"),
        "Check that `lev doctor --offline` passes, then check again.",
    )
}

/// What a probe's answer means.
pub fn verdict(probe: &ProbeData) -> Result<bool, BackendStatus> {
    let server = &probe.config.server;
    if !server.capabilities.iter().any(|c| c == CAP_GRAPHQL) {
        return Err(attention(
            format!(
                "This Leviath (API {}) has no GraphQL API, which PolyWright needs",
                server.api_version
            ),
            "Update Leviath with its installer from https://leviath.dev, then check again.",
        ));
    }
    if let Some(advice) = &probe.daemon.restart_advised {
        return Err(attention(
            format!("The Leviath daemon runs different code from `lev serve`: {advice}"),
            BUILD_REMEDY,
        ));
    }
    if !probe.daemon.reachable {
        return Err(attention(
            "Leviath's API server cannot reach the Leviath daemon".to_string(),
            "Run `lev daemon status` in a terminal; `lev daemon start` starts it.",
        ));
    }
    Ok(server.capabilities.iter().any(|c| c == CAP_SUBSCRIPTIONS))
}

#[cfg(test)]
#[path = "sidecar_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "live_tests.rs"]
mod live;

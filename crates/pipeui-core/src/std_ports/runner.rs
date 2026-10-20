//! A [`CommandRunner`] over `std::process`, through a host-supplied
//! factory.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::port_error;
use crate::engine::RunId;
use crate::host::{
    Approval, ApprovalRequest, CommandRunner, OutStream, PortError, PortErrorKind, ResolvedCommand,
    RunHandle, StreamEvent, StreamSink,
};
use crate::payload::ContentHash;
use crate::wellknown::Exit;

/// Builds the `Command` for a program. The host decides how a child starts
/// (hiding console windows, closing stdin, process groups); the runner
/// adds the arguments, folder, environment and pipes.
pub type CommandFactory = Arc<dyn Fn(&OsStr) -> Command + Send + Sync>;

/// How often a running command is checked for exit, cancel and timeout.
const POLL: Duration = Duration::from_millis(10);

/// Runs commands with `std::process`, under a simple policy: one-way
/// categories always ask; two-way ones get [`StdRunner::with_two_way`]'s
/// answer (`Ask` by default) unless "always allow" was remembered, in
/// memory. A cancel kills the process (no process group, no grace period).
pub struct StdRunner {
    /// The project root, the default working folder.
    root: PathBuf,
    /// Builds each command.
    factory: CommandFactory,
    /// The answer for two-way commands not remembered.
    two_way: Approval,
    /// Remembered approvals: panel and template.
    remembered: Mutex<BTreeSet<(String, ContentHash)>>,
}

impl StdRunner {
    /// A runner for the project at `root`, starting commands with
    /// `factory`.
    pub fn new(root: impl Into<PathBuf>, factory: CommandFactory) -> Self {
        Self {
            root: root.into(),
            factory,
            two_way: Approval::Ask,
            remembered: Mutex::new(BTreeSet::new()),
        }
    }

    /// This runner, answering `approval` for two-way commands.
    pub fn with_two_way(self, approval: Approval) -> Self {
        Self {
            two_way: approval,
            ..self
        }
    }

    /// The remembered approvals.
    fn remembered(&self) -> std::sync::MutexGuard<'_, BTreeSet<(String, ContentHash)>> {
        self.remembered.lock().expect("the runner's lock")
    }
}

/// Copy `from` to `sink` as output chunks until it ends.
fn pump(mut from: Box<dyn Read + Send>, stream: OutStream, sink: StreamSink) {
    let mut buffer = [0; 8192];
    while let Ok(read) = from.read(&mut buffer) {
        if read == 0 {
            break;
        }
        let data = Arc::from(&buffer[..read]);
        sink(StreamEvent::Output { stream, data });
    }
}

/// Wait for `child`, killing it on cancel or timeout: its status, and
/// whether it was cancelled or timed out.
fn supervise(
    mut child: Child,
    cancel: &AtomicBool,
    timeout: Option<Duration>,
) -> (Option<ExitStatus>, bool, bool) {
    let start = Instant::now();
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return (Some(status), false, false);
        }
        let cancelled = cancel.load(Ordering::SeqCst);
        let timed_out = timeout.is_some_and(|limit| start.elapsed() >= limit);
        if cancelled || timed_out {
            let _ = child.kill();
            return (child.wait().ok(), cancelled, timed_out);
        }
        thread::sleep(POLL);
    }
}

/// A [`StdRunner`] run's handle.
struct StdHandle(Arc<AtomicBool>);

impl RunHandle for StdHandle {
    fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

impl CommandRunner for StdRunner {
    fn approve(&self, request: &ApprovalRequest) -> Approval {
        if !request.can_remember() {
            return Approval::Ask;
        }
        let key = (request.command.panel.clone(), request.command.template);
        if self.remembered().contains(&key) {
            return Approval::Allow;
        }
        self.two_way.clone()
    }

    fn remember(&self, request: &ApprovalRequest) -> Result<(), PortError> {
        if !request.can_remember() {
            let message = "a one-way command always asks; it can't be always allowed";
            return Err(PortError::new(PortErrorKind::Denied, message));
        }
        let key = (request.command.panel.clone(), request.command.template);
        self.remembered().insert(key);
        Ok(())
    }

    fn spawn(
        &self,
        _: RunId,
        command: &ResolvedCommand,
        sink: StreamSink,
    ) -> Result<Box<dyn RunHandle>, PortError> {
        let (program, args) = command
            .argv
            .split_first()
            .ok_or_else(|| PortError::new(PortErrorKind::Invalid, "the command has no program"))?;
        let cwd = match &command.cwd {
            Some(cwd) => self.root.join(cwd.as_str()),
            None => self.root.clone(),
        };
        let mut process = (self.factory)(OsStr::new(program));
        process
            .args(args)
            .current_dir(cwd)
            .envs(&command.env)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = process.spawn().map_err(|e| port_error(&e))?;
        let stdout: Box<dyn Read + Send> = Box::new(child.stdout.take().expect("piped stdout"));
        let stderr: Box<dyn Read + Send> = Box::new(child.stderr.take().expect("piped stderr"));
        let readers =
            [(stdout, OutStream::Stdout), (stderr, OutStream::Stderr)].map(|(from, stream)| {
                let sink = sink.clone();
                thread::spawn(move || pump(from, stream, sink))
            });
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let timeout = command.timeout_ms.map(Duration::from_millis);
        thread::spawn(move || {
            let start = Instant::now();
            let (status, cancelled, timed_out) = supervise(child, &flag, timeout);
            for reader in readers {
                let _ = reader.join();
            }
            let exit = Exit {
                code: status.and_then(|status| status.code()),
                success: status.is_some_and(|status| status.success()) && !cancelled && !timed_out,
                cancelled,
                timed_out,
                duration_ms: start.elapsed().as_millis() as u64,
            };
            sink(StreamEvent::Exit(exit));
        });
        Ok(Box::new(StdHandle(cancel)))
    }
}

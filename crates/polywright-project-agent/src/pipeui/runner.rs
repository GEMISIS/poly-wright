//! Panels' commands: approved under the project's autonomy rules
//! ([`crate::policy::panel_command`]), each run started through
//! [`polywright_core::process`] in a process group of its own (never a
//! shell; stdin closed; the environment inherited plus the command's own
//! variables), shown as a cancellable activity, and stopped group-wide. A
//! `#!` script the command names by its path runs through the interpreter
//! it names ([`through_interpreter`]), executable or not.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use pipeui_core::engine::RunId;
use pipeui_core::host::{
    Approval, ApprovalRequest, CommandRunner, OutStream, PortError, PortErrorKind, ResolvedCommand,
    RunHandle, StreamEvent, StreamSink,
};
use pipeui_core::wellknown::Exit;
use polywright_core::{ActivityId, ActivityOutcome, process, project_file};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::runtime::Handle;

use super::approvals::Approvals;
use super::ports::port_error;
use crate::policy::{self, EffectivePreferences, Verdict};

/// How many bytes one read of a command's output takes at most.
const CHUNK: usize = 8 * 1024;

/// What a command runner needs from the service.
pub(crate) trait RunHost: Send + Sync {
    /// The decision preferences in effect.
    fn preferences(&self) -> EffectivePreferences;
    /// A run of the panel `panel` started: show it as a cancellable
    /// activity labelled `label`.
    fn started(&self, label: String, panel: &str, run: RunId) -> Option<ActivityId>;
    /// The activity of a run ended.
    fn finished(&self, activity: ActivityId, outcome: ActivityOutcome);
}

/// Which panel and command node each run belongs to, so a run can be
/// cancelled by its id.
#[derive(Debug, Default)]
pub(crate) struct RunNodes(Mutex<BTreeMap<RunId, (String, String)>>);

impl RunNodes {
    fn lock(&self) -> MutexGuard<'_, BTreeMap<RunId, (String, String)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Note that `run` is the node `node` of the panel `panel`.
    pub(crate) fn note(&self, run: RunId, panel: &str, node: &str) {
        self.lock().insert(run, (panel.to_owned(), node.to_owned()));
    }

    /// The node `run` is, in its panel, if it is still known.
    pub(crate) fn node(&self, panel: &str, run: RunId) -> Option<String> {
        let nodes = self.lock();
        let (owner, node) = nodes.get(&run)?;
        (owner == panel).then(|| node.clone())
    }

    /// Forget `run`.
    pub(crate) fn forget(&self, run: RunId) {
        self.lock().remove(&run);
    }
}

/// Told each run's process id as it starts: a live view's GPU profile
/// answers only the app launched for it.
pub(crate) type Launch = Arc<dyn Fn(RunId, u32) + Send + Sync>;

/// Runs panels' commands in the project at `root`.
pub(crate) struct PolyRunner {
    /// The project root.
    pub(crate) root: PathBuf,
    /// Where processes are awaited.
    pub(crate) jobs: super::Jobs,
    /// The service.
    pub(crate) host: Arc<dyn RunHost>,
    /// What the user always allowed.
    pub(crate) approvals: Arc<Approvals>,
    /// Which node each run is.
    pub(crate) nodes: Arc<RunNodes>,
    /// Told each run's process id.
    pub(crate) launched: Launch,
}

impl CommandRunner for PolyRunner {
    fn approve(&self, request: &ApprovalRequest) -> Approval {
        let command = &request.command;
        self.nodes.note(request.run, &command.panel, &command.node);
        let remembered =
            request.can_remember() && self.approvals.remembered(&command.panel, command.template);
        match policy::panel_command(&self.host.preferences(), command.category, remembered) {
            Verdict::Proceed => Approval::Allow,
            Verdict::Ask(_) => Approval::Ask,
        }
    }

    fn remember(&self, request: &ApprovalRequest) -> Result<(), PortError> {
        if !request.can_remember() {
            let message = format!(
                "{} commands are one-way doors and can't be always allowed",
                request.command.category.as_str()
            );
            return Err(PortError::new(PortErrorKind::Denied, message));
        }
        let command = &request.command;
        self.approvals.remember(&command.panel, command.template)
    }

    fn spawn(
        &self,
        run: RunId,
        command: &ResolvedCommand,
        sink: StreamSink,
    ) -> Result<Box<dyn RunHandle>, PortError> {
        let started = Instant::now();
        // A crashed live app's restart spawns under its first run's
        // approval, never asking: note its node here too.
        self.nodes.note(run, &command.panel, &command.node);
        let mut child = start(&self.root, command, self.jobs.runtime())?;
        let pid = child.id().expect("a child that just started has an id");
        (self.launched)(run, pid);
        let stop = Arc::new(Stop {
            cancelled: AtomicBool::new(false),
            pid,
        });
        let activity = self
            .host
            .started(command.title.clone(), &command.panel, run);
        let (host, nodes, runtime) = (
            Arc::clone(&self.host),
            Arc::clone(&self.nodes),
            self.jobs.runtime().clone(),
        );
        let timeout = command.timeout_ms.map(Duration::from_millis);
        let stopping = Arc::clone(&stop);
        self.jobs.run("running a panel's command", move || {
            let stdout = child.stdout.take().expect("stdout is piped");
            let stderr = child.stderr.take().expect("stderr is piped");
            let exit = runtime.block_on(async move {
                let out = forward(stdout, OutStream::Stdout, &sink);
                let err = forward(stderr, OutStream::Stderr, &sink);
                let waited = async {
                    let (_, _, status) = tokio::join!(out, err, child.wait());
                    status.ok()
                };
                let mut waited = std::pin::pin!(waited);
                let limit = timeout.unwrap_or(Duration::MAX);
                let (status, timed_out) = match tokio::time::timeout(limit, waited.as_mut()).await {
                    Ok(status) => (status, false),
                    Err(_) => {
                        process::kill_group(stopping.pid);
                        (waited.await, true)
                    }
                };
                let cancelled = stopping.cancelled.load(Ordering::SeqCst);
                let exit = Exit {
                    code: status.and_then(|status| status.code()),
                    success: status.is_some_and(|status| status.success())
                        && !cancelled
                        && !timed_out,
                    cancelled,
                    timed_out,
                    duration_ms: started.elapsed().as_millis() as u64,
                };
                sink(StreamEvent::Exit(exit.clone()));
                exit
            });
            nodes.forget(run);
            if let Some(activity) = activity {
                host.finished(activity, outcome(&exit));
            }
        });
        Ok(Box::new(Running(stop)))
    }
}

/// Start `command`'s process in the project at `root`.
fn start(
    root: &Path,
    command: &ResolvedCommand,
    runtime: &Handle,
) -> Result<tokio::process::Child, PortError> {
    let cwd = match &command.cwd {
        Some(cwd) => project_file::contained(root, cwd.as_str())
            .map_err(|why| PortError::new(PortErrorKind::Denied, why))?,
        None => root.to_path_buf(),
    };
    let argv = through_interpreter(&cwd, &command.argv);
    let Some((program, args)) = argv.split_first() else {
        let message = format!("the command {:?} names no program", command.node);
        return Err(PortError::new(PortErrorKind::Invalid, message));
    };
    let mut std_command = process::command(OsStr::new(program));
    std_command
        .args(args)
        .current_dir(cwd)
        .envs(&command.env)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    process::group(&mut std_command);
    let _entered = runtime.enter();
    tokio::process::Command::from(std_command)
        .spawn()
        .map_err(|error| {
            let mut port = port_error(&error);
            port.message = format!("{program} couldn't start: {}", port.message);
            port
        })
}

/// `argv` as it runs in `cwd`: a script named by its path (it has a `/`)
/// that starts with `#!` runs through the interpreter that line names, as
/// the system would run it if it were marked executable. An agent writes a
/// script with no way to mark it so, and a command that names one would
/// otherwise fail with "permission denied". Anything else runs as it is.
pub(crate) fn through_interpreter(cwd: &Path, argv: &[String]) -> Vec<String> {
    let Some(program) = argv.first().filter(|program| program.contains('/')) else {
        return argv.to_vec();
    };
    let mut head = [0; 256];
    let read = std::fs::File::open(cwd.join(program))
        .and_then(|mut file| std::io::Read::read(&mut file, &mut head))
        .unwrap_or(0);
    let line = String::from_utf8_lossy(&head[..read]);
    let Some(shebang) = line.lines().next().and_then(|line| line.strip_prefix("#!")) else {
        return argv.to_vec();
    };
    let interpreter: Vec<String> = shebang.split_whitespace().map(str::to_owned).collect();
    match interpreter.is_empty() {
        true => argv.to_vec(),
        false => interpreter
            .into_iter()
            .chain(argv.iter().cloned())
            .collect(),
    }
}

/// Send everything `reader` gives to `sink` as `stream`'s output, until it
/// ends.
async fn forward(mut reader: impl AsyncRead + Unpin, stream: OutStream, sink: &StreamSink) {
    let mut buffer = vec![0; CHUNK];
    while let Ok(read @ 1..) = reader.read(&mut buffer).await {
        let data = Arc::from(&buffer[..read]);
        sink(StreamEvent::Output { stream, data });
    }
}

/// How a run's activity ended.
fn outcome(exit: &Exit) -> ActivityOutcome {
    if exit.success {
        ActivityOutcome::Succeeded
    } else if exit.cancelled {
        ActivityOutcome::Cancelled
    } else if exit.timed_out {
        ActivityOutcome::Failed {
            message: "it ran past its time limit".to_owned(),
        }
    } else {
        let message = match exit.code {
            Some(code) => format!("it exited with code {code}"),
            None => "a signal ended it".to_owned(),
        };
        ActivityOutcome::Failed { message }
    }
}

/// What stopping a run needs.
#[derive(Debug)]
struct Stop {
    /// Whether it was cancelled.
    cancelled: AtomicBool,
    /// The process group it leads.
    pid: u32,
}

/// A running command's handle.
struct Running(Arc<Stop>);

impl RunHandle for Running {
    fn cancel(&self) {
        if !self.0.cancelled.swap(true, Ordering::SeqCst) {
            process::kill_group(self.0.pid);
        }
    }
}

#[cfg(test)]
mod tests;

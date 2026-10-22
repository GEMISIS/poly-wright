//! Starting `lev`, behind one seam.
//!
//! Every child process goes through a [`Spawner`]. The real one,
//! [`ProcessSpawner`], builds each command with
//! `polywright_core::process::command` (no console window on Windows; stdin
//! closed for a command run to its end, held open for one that keeps running)
//! and runs it on tokio; tests script a fake instead, so preflight and the
//! sidecar's start-up are tested without a `lev` on the machine.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::PathBuf;
use std::process::{ExitStatus, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::future::{Either, select};
use polywright_backend::BoxFuture;
use tokio::io::AsyncRead;
use tokio::sync::{oneshot, watch};

/// One command to run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcessSpec {
    /// The program, a path or a name looked up on `PATH`.
    pub program: OsString,
    /// Its arguments.
    pub args: Vec<OsString>,
    /// Environment variables to set on top of this process's own.
    pub env: Vec<(OsString, OsString)>,
    /// Environment variables to remove from what it inherits.
    pub env_remove: Vec<OsString>,
    /// Its working directory, when not this process's own.
    pub cwd: Option<PathBuf>,
}

impl ProcessSpec {
    /// `program` with `args`, nothing else set.
    pub fn new(program: &OsStr, args: &[&str]) -> Self {
        Self {
            program: program.to_os_string(),
            args: args.iter().map(OsString::from).collect(),
            ..Self::default()
        }
    }

    /// The command line, for messages and for matching in tests.
    pub fn display(&self) -> String {
        let mut words = vec![self.program.to_string_lossy().into_owned()];
        words.extend(self.args.iter().map(|a| a.to_string_lossy().into_owned()));
        words.join(" ")
    }
}

/// What a finished command printed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcessOutput {
    /// Whether it exited successfully.
    pub success: bool,
    /// Its standard output, decoded lossily.
    pub stdout: String,
    /// Its standard error, decoded lossily.
    pub stderr: String,
}

/// A readable pipe from a child.
pub type Pipe = Box<dyn AsyncRead + Send + Unpin>;

/// A child that keeps running: its pipes and a handle to it.
pub struct SpawnedChild {
    /// The child itself.
    pub child: Arc<dyn ChildProcess>,
    /// Its standard output.
    pub stdout: Pipe,
    /// Its standard error.
    pub stderr: Pipe,
}

/// A running child process.
pub trait ChildProcess: Send + Sync {
    /// Resolves once it has exited, with how it exited in words. Any number of
    /// callers may wait.
    fn wait(&self) -> BoxFuture<'_, String>;
    /// Stop it. Idempotent, and never waits. Dropping the last handle stops it
    /// too.
    fn kill(&self);
}

/// Starts child processes.
pub trait Spawner: Send + Sync {
    /// Run `spec` to completion, capturing what it prints, and stop it if it
    /// takes longer than `timeout`.
    fn output<'a>(
        &'a self,
        spec: &'a ProcessSpec,
        timeout: Duration,
    ) -> BoxFuture<'a, io::Result<ProcessOutput>>;
    /// Start `spec` with stdout and stderr piped, and stdin piped and held
    /// open until it exits: a `lev serve --exit-on-stdin-eof` then lives no
    /// longer than this process, however this process ends.
    fn spawn(&self, spec: &ProcessSpec) -> io::Result<SpawnedChild>;
}

/// Builds a `std::process::Command` for a program.
pub type CommandFactory = fn(&OsStr) -> std::process::Command;

/// The real [`Spawner`].
#[derive(Debug, Clone, Copy)]
pub struct ProcessSpawner {
    make: CommandFactory,
}

impl Default for ProcessSpawner {
    fn default() -> Self {
        Self::with_factory(polywright_core::process::command)
    }
}

impl ProcessSpawner {
    /// A spawner whose commands start from `make`. The default is
    /// `polywright_core::process::command`.
    pub fn with_factory(make: CommandFactory) -> Self {
        Self { make }
    }

    fn command(&self, spec: &ProcessSpec) -> tokio::process::Command {
        let mut std = (self.make)(&spec.program);
        std.args(&spec.args);
        for (key, value) in &spec.env {
            std.env(key, value);
        }
        for key in &spec.env_remove {
            std.env_remove(key);
        }
        if let Some(cwd) = &spec.cwd {
            std.current_dir(cwd);
        }
        std.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut command = tokio::process::Command::from(std);
        command.kill_on_drop(true);
        command
    }
}

impl Spawner for ProcessSpawner {
    fn output<'a>(
        &'a self,
        spec: &'a ProcessSpec,
        timeout: Duration,
    ) -> BoxFuture<'a, io::Result<ProcessOutput>> {
        let mut command = self.command(spec);
        Box::pin(async move {
            match tokio::time::timeout(timeout, command.output()).await {
                Ok(Ok(output)) => Ok(ProcessOutput {
                    success: output.status.success(),
                    stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                    stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                }),
                Ok(Err(error)) => Err(error),
                Err(_) => Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!(
                        "`{}` took longer than {} s",
                        spec.display(),
                        timeout.as_secs()
                    ),
                )),
            }
        })
    }

    fn spawn(&self, spec: &ProcessSpec) -> io::Result<SpawnedChild> {
        let mut command = self.command(spec);
        command.stdin(Stdio::piped());
        let mut child = command.spawn()?;
        // Taken out of `child`, whose `wait` would close it: it is held,
        // never written, until the child has exited.
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().map_or(empty(), |s| Box::new(s) as Pipe);
        let stderr = child.stderr.take().map_or(empty(), |s| Box::new(s) as Pipe);
        let (kill_tx, kill_rx) = oneshot::channel();
        let (exit_tx, exit_rx) = watch::channel(None);
        tokio::spawn(reap(child, stdin, kill_rx, exit_tx));
        Ok(SpawnedChild {
            child: Arc::new(RealChild {
                kill: Mutex::new(Some(kill_tx)),
                exit: exit_rx,
            }),
            stdout,
            stderr,
        })
    }
}

/// A pipe that is already at its end.
fn empty() -> Pipe {
    Box::new(tokio::io::empty())
}

/// Own `child`, and hold its `stdin` open, until it exits or is told to stop
/// (or its handle is dropped), then publish how it exited.
async fn reap(
    mut child: tokio::process::Child,
    stdin: Option<tokio::process::ChildStdin>,
    kill: oneshot::Receiver<()>,
    exit: watch::Sender<Option<String>>,
) {
    let exited = match select(Box::pin(child.wait()), kill).await {
        Either::Left((status, _)) => Some(status),
        Either::Right(_) => None,
    };
    let status = match exited {
        Some(status) => status,
        None => {
            let _ = child.start_kill();
            child.wait().await
        }
    };
    drop(stdin);
    let _ = exit.send(Some(describe(status)));
}

/// How a child exited, in words.
fn describe(status: io::Result<ExitStatus>) -> String {
    match status {
        Ok(status) => status.to_string(),
        Err(error) => format!("could not wait for it: {error}"),
    }
}

/// A child started by [`ProcessSpawner`].
struct RealChild {
    kill: Mutex<Option<oneshot::Sender<()>>>,
    exit: watch::Receiver<Option<String>>,
}

impl ChildProcess for RealChild {
    fn wait(&self) -> BoxFuture<'_, String> {
        let mut exit = self.exit.clone();
        Box::pin(async move {
            exit.wait_for(Option::is_some)
                .await
                .ok()
                .and_then(|done| done.clone())
                .unwrap_or_default()
        })
    }

    fn kill(&self) {
        let sender = self
            .kill
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(sender) = sender {
            let _ = sender.send(());
        }
    }
}

#[cfg(test)]
#[path = "spawn_tests.rs"]
mod tests;

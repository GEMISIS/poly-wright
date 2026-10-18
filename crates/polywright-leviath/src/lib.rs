//! PolyWright's Leviath backend.
//!
//! Leviath runs specialist tasks. PolyWright starts its own `lev serve`
//! sidecar for each window (loopback only, a random bearer token passed in the
//! environment, never on argv), talks GraphQL to it, and follows each run over
//! a graphql-transport-ws subscription. It never replaces or stops the user's
//! Leviath daemon: a daemon of a different build is reported for the user to
//! resolve.

use std::path::PathBuf;

use polywright_backend::{
    Backend, BackendError, BackendStatus, BoxFuture, InteractionAnswer, TaskRequest, TaskSink,
};
use polywright_core::TaskId;

/// How to reach Leviath for one project window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeviathConfig {
    /// The project root; the sidecar's `--workdir-root`.
    pub project_root: PathBuf,
    /// The `lev` binary to use. `None` resolves it from the login shell's PATH,
    /// preferring the running daemon's own executable.
    pub lev: Option<PathBuf>,
    /// A short, stable tag for this window, used in the sidecar's `--name` and
    /// in run metadata.
    pub window: String,
}

/// The [`Backend`] that runs specialists on Leviath.
pub struct LeviathBackend {
    _private: (),
}

impl LeviathBackend {
    /// A backend for `config`. Nothing starts until the first probe or task.
    pub fn new(config: LeviathConfig) -> Self {
        let _ = config;
        unimplemented!("work package L implements the Leviath backend")
    }
}

impl Backend for LeviathBackend {
    fn probe(&self) -> BoxFuture<'_, BackendStatus> {
        unimplemented!("work package L implements the Leviath backend")
    }
    fn start(
        &self,
        request: TaskRequest,
        sink: TaskSink,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        let _ = (request, sink);
        unimplemented!("work package L implements the Leviath backend")
    }
    fn cancel(&self, task: TaskId) -> BoxFuture<'_, Result<(), BackendError>> {
        let _ = task;
        unimplemented!("work package L implements the Leviath backend")
    }
    fn answer(
        &self,
        task: TaskId,
        interaction: String,
        answer: InteractionAnswer,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        let _ = (task, interaction, answer);
        unimplemented!("work package L implements the Leviath backend")
    }
    fn shutdown(&self) -> BoxFuture<'_, ()> {
        unimplemented!("work package L implements the Leviath backend")
    }
}

//! Scripted implementations of every trait, for tests.

use polywright_core::Secret;
use polywright_core::TaskId;
use polywright_core::settings::CredentialSource;
use polywright_core::setup::{BackendStatus, CredentialStatus};

use crate::{
    Backend, BackendError, BoxFuture, CredentialError, CredentialProvider, InteractionAnswer,
    Reasoner, ReasonerError, TaskEvent, TaskRequest, TaskSink, TurnEvent, TurnOutcome, TurnRequest,
    TurnSink,
};

/// What a [`FakeBackend`] does when a task starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeTaskScript {
    /// Emit these events, in order, then nothing more.
    Events(Vec<TaskEvent>),
    /// Refuse to start.
    Refuse(BackendError),
}

/// A [`Backend`] that plays scripted events and records every call.
pub struct FakeBackend {
    _private: (),
}

/// A call a [`FakeBackend`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeBackendCall {
    /// `probe`.
    Probe,
    /// `start`, with its request.
    Start(TaskRequest),
    /// `cancel`.
    Cancel(TaskId),
    /// `answer`.
    Answer {
        /// The task.
        task: TaskId,
        /// The interaction.
        interaction: String,
        /// The answer.
        answer: InteractionAnswer,
    },
    /// `shutdown`.
    Shutdown,
}

impl FakeBackend {
    /// A backend reporting `status` whose tasks follow `scripts`, one per start.
    /// A start with no script left emits nothing.
    pub fn new(status: BackendStatus, scripts: Vec<FakeTaskScript>) -> Self {
        let _ = (status, scripts);
        unimplemented!("work package A implements the fakes")
    }

    /// Every call so far.
    pub fn calls(&self) -> Vec<FakeBackendCall> {
        unimplemented!("work package A implements the fakes")
    }
}

impl Backend for FakeBackend {
    fn probe(&self) -> BoxFuture<'_, BackendStatus> {
        unimplemented!("work package A implements the fakes")
    }
    fn start(
        &self,
        request: TaskRequest,
        sink: TaskSink,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        let _ = (request, sink);
        unimplemented!("work package A implements the fakes")
    }
    fn cancel(&self, task: TaskId) -> BoxFuture<'_, Result<(), BackendError>> {
        let _ = task;
        unimplemented!("work package A implements the fakes")
    }
    fn answer(
        &self,
        task: TaskId,
        interaction: String,
        answer: InteractionAnswer,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        let _ = (task, interaction, answer);
        unimplemented!("work package A implements the fakes")
    }
    fn shutdown(&self) -> BoxFuture<'_, ()> {
        unimplemented!("work package A implements the fakes")
    }
}

/// One scripted turn of a [`ScriptedReasoner`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptedTurn {
    /// Events to stream, in order.
    pub events: Vec<TurnEvent>,
    /// How the turn ends.
    pub outcome: Result<TurnOutcome, ReasonerError>,
}

/// A [`Reasoner`] that plays scripted turns and records every request.
pub struct ScriptedReasoner {
    _private: (),
}

impl ScriptedReasoner {
    /// A reasoner that answers with `turns`, one per call. A call with no turn
    /// left fails with [`ReasonerError::Protocol`].
    pub fn new(turns: Vec<ScriptedTurn>) -> Self {
        let _ = turns;
        unimplemented!("work package A implements the fakes")
    }

    /// Every request so far.
    pub fn requests(&self) -> Vec<TurnRequest> {
        unimplemented!("work package A implements the fakes")
    }
}

impl Reasoner for ScriptedReasoner {
    fn turn(
        &self,
        request: TurnRequest,
        sink: TurnSink,
    ) -> BoxFuture<'_, Result<TurnOutcome, ReasonerError>> {
        let _ = (request, sink);
        unimplemented!("work package A implements the fakes")
    }
}

/// A [`CredentialProvider`] holding one key in memory.
pub struct FakeCredentials {
    _private: (),
}

impl FakeCredentials {
    /// Credentials that find `key`, or none.
    pub fn new(key: Option<Secret>) -> Self {
        let _ = key;
        unimplemented!("work package A implements the fakes")
    }

    /// Every `store` call so far: the key and whether it was shared.
    pub fn stored(&self) -> Vec<(Secret, bool)> {
        unimplemented!("work package A implements the fakes")
    }
}

impl CredentialProvider for FakeCredentials {
    fn status(&self, source: CredentialSource) -> CredentialStatus {
        let _ = source;
        unimplemented!("work package A implements the fakes")
    }
    fn key(&self, source: CredentialSource) -> Result<Secret, CredentialError> {
        let _ = source;
        unimplemented!("work package A implements the fakes")
    }
    fn store(&self, key: &Secret, share_with_leviath: bool) -> Result<(), CredentialError> {
        let _ = (key, share_with_leviath);
        unimplemented!("work package A implements the fakes")
    }
}

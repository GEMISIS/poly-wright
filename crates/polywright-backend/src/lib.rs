//! The interfaces PolyWright's agents run behind.
//!
//! PolyWright owns these traits; Leviath and Meta's API are their first
//! implementations, not assumptions. [`Backend`] runs specialist tasks,
//! [`Reasoner`] runs the Project Agent's turns, [`CredentialProvider`] finds the
//! API key, and [`AgentCatalog`] holds the built-in agents. Every method that
//! can take time returns a [`BoxFuture`] and streams progress to a sink, so
//! callers on the worker never block, and the UI thread never sees any of it.
//!
//! [`fake`] has scripted implementations of each, for tests.

use std::future::Future;
use std::pin::Pin;

pub mod agent;
pub mod backend;
pub mod credentials;
pub mod fake;
pub mod inputs;
pub mod reasoner;
pub mod tools;

pub use agent::{AgentCatalog, AgentDefinition, ShippedBlueprint, SpecialistDefinition, VERSION};
pub use backend::{
    AttachmentContent, Backend, BackendError, BlueprintAgent, BlueprintRef, ChildOutputs,
    InstalledBlueprint, Interaction, InteractionAnswer, InteractionKind, McpServer, MimeRows,
    Parameters, Providers, RunAnswer, RunArtifact, RunFile, RunOutputs, RunPart, RunStanding,
    StageTime, TaskAttachment, TaskEvent, TaskRequest, TaskSink, WorkerOutput, by_work_item,
    github_server,
};
pub use credentials::{
    CredentialError, CredentialProvider, ProviderSecret, ProviderSecrets, RoutingDefaults,
    SlowRead, own_only_key,
};
pub use inputs::{InputValue, Real, TaskInput, place_listed_files};
pub use polywright_core::setup::{BackendStatus, KeyOrigin, ProviderCredential};
pub use reasoner::{
    BlobSource, CancelToken, FetchBlob, NOT_CONNECTED, Reasoner, ReasonerError, StopReason,
    ToolSpec, TurnEvent, TurnFailure, TurnItem, TurnOutcome, TurnRequest, TurnSink, Usage,
    keyed_region, pinned_region, put, region_text, route,
};

/// A boxed, sendable future: what every trait method that can take time returns.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

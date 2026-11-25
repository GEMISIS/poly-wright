//! Talking to a run that is going: a message for its agents, and what its
//! current stage wrote lately.
//!
//! `sendMessage` reaches a run whose current stage takes messages. A stage
//! that declared `accepts_messages = false`, or a run that has finished,
//! refuses it with a `CONFLICT`, which does not say which of the two; the
//! run's status does, so it is read to tell the user plainly.
//!
//! `continueRun` is how a finished run is told something: it goes back to
//! the stage its blueprint continues at (its entry stage, unless it says
//! otherwise) with what its regions kept, and what it hands back from
//! there is a new segment's ([`continue_run`]).

use std::time::Duration;

use polywright_backend::{BackendError, TaskAttachment};
use polywright_core::MessageDelivery;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::gql::{Client, GqlError, backend_error, decode};
use crate::inputs::message_attachments;
use crate::ops::StatusOnly;

/// Send a message to a run that is going.
pub const SEND: &str = "mutation PolywrightMessage($request: SendMessageRequest!) {
  sendMessage(request: $request) { run { id status } }
}";

/// Continue a finished run with a new message: it goes back to work as a
/// new segment, with an answer and files of its own.
pub const CONTINUE: &str = "mutation PolywrightContinue($request: ContinueRunRequest!) {
  continueRun(request: $request) { segment run { id status } }
}";

/// A run's status, alone: what a refused message is read against.
pub const STATUS: &str = "query PolywrightRunStatus($id: ID!) {
  run(id: $id) { status }
}";

/// The end of what a run's current stage wrote.
pub const PROGRESS: &str = "query PolywrightProgress($id: ID!, $tail: Int) {
  run(id: $id) { logs(stream: OUTPUT, tailBytes: $tail) }
}";

/// How much of the end of a stage's output [`PROGRESS`] reads.
pub const PROGRESS_BYTES: u32 = 1200;

/// `{ run }` from [`STATUS`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct StatusData {
    /// The run, or `None` when there is no such run.
    pub run: Option<StatusOnly>,
}

/// A run's logs, as [`PROGRESS`] reads them.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Logs {
    /// The end of its current stage's output.
    pub logs: String,
}

/// `{ run }` from [`PROGRESS`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ProgressData {
    /// The run, or `None` when there is no such run.
    pub run: Option<Logs>,
}

/// Tell the run `run` `text`, with `attachments`, which must be files in
/// its working directory. A refusal is read for what it means: the run has
/// finished, or the stage it is on does not take messages.
pub async fn send(
    client: &Client,
    run: &str,
    text: &str,
    attachments: &[TaskAttachment],
    timeout: Duration,
) -> Result<MessageDelivery, BackendError> {
    let mut request = json!({ "runId": run, "text": text });
    if !attachments.is_empty() {
        let files = message_attachments(attachments).map_err(BackendError::Rejected)?;
        request["attachments"] = Value::Array(files);
    }
    let variables = json!({ "request": request });
    match client.request(SEND, variables, timeout).await {
        Ok(_) => Ok(MessageDelivery::Delivered),
        Err(GqlError::Graphql { code, .. }) if code == "CONFLICT" => {
            refused(client, run, timeout).await
        }
        Err(error) => Err(backend_error(error)),
    }
}

/// Continue the finished run `run` with `text`, delivered to its context
/// region `region` when one is named and as a message otherwise. Leviath
/// answers once the step that reopened the run is kept, so the run is
/// going again when this returns. A run that has not finished, a run below
/// another, and one already being continued are refused
/// ([`BackendError::Rejected`]).
pub async fn continue_run(
    client: &Client,
    run: &str,
    text: &str,
    region: Option<&str>,
    timeout: Duration,
) -> Result<(), BackendError> {
    let mut request = json!({ "runId": run, "text": text });
    if let Some(region) = region {
        request["region"] = json!({ "name": region });
    }
    let variables = json!({ "request": request });
    let continued = client.request(CONTINUE, variables, timeout).await;
    continued.map(drop).map_err(backend_error)
}

/// Why the run `run` refused a message: a run still going was refused by
/// its stage; one that has finished, or is gone, no longer takes any.
async fn refused(
    client: &Client,
    run: &str,
    timeout: Duration,
) -> Result<MessageDelivery, BackendError> {
    let read: StatusData = client
        .request(STATUS, json!({ "id": run }), timeout)
        .await
        .and_then(decode)
        .map_err(backend_error)?;
    Ok(match read.run {
        Some(run) if !run.status.is_terminal() => MessageDelivery::NotTaking,
        _ => MessageDelivery::Finished,
    })
}

/// The end of what the run `run`'s current stage wrote, trimmed.
pub async fn progress(
    client: &Client,
    run: &str,
    timeout: Duration,
) -> Result<String, BackendError> {
    let variables = json!({ "id": run, "tail": PROGRESS_BYTES });
    let read: ProgressData = client
        .request(PROGRESS, variables, timeout)
        .await
        .and_then(decode)
        .map_err(backend_error)?;
    match read.run {
        Some(run) => Ok(run.logs.trim().to_string()),
        None => Err(BackendError::NotFound(format!("no Leviath run {run}"))),
    }
}

#[cfg(test)]
#[path = "messages_tests.rs"]
mod tests;

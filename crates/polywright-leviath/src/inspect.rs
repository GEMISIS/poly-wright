//! Looking into a run: what one of its context regions holds, how long
//! each of its stages took, and which model answered a stage's last call.
//!
//! The panel planner starts while the scaffolder is still building, from the
//! plan the scaffolder wrote to its `plan` region: `context` on a run is its
//! window as it stands, region by region. A stage's time is read from its
//! record (when the run first entered it and last left it) and from the
//! run's model calls, each tagged with the stage it served, so the logs can
//! say where a run's minutes went. A run's files, what it handed back
//! and the parts its context holds, are read as bytes from the sidecar.

use std::collections::BTreeMap;
use std::time::Duration;

use polywright_backend::{BackendError, RunFile, RunPart, StageTime};
use serde::Deserialize;
use serde_json::json;

use crate::gql::{Client, GqlError, backend_error, decode, segment};

/// A run's context window, region by region.
pub const REGION: &str = "query PolywrightRegion($id: ID!) {
  run(id: $id) { context { regions { name content } } }
}";

/// A run's stages, and a page of its model calls.
pub const STAGE_TIMES: &str = "query PolywrightStageTimes($id: ID!, $after: Cursor) {
  run(id: $id) {
    stages(first: 50) { results { name startedAt endedAt } }
    inferences(first: 100, after: $after) { cursor results { stage durationMs } }
  }
}";

/// The most pages of model calls read: 2,000 calls.
pub const MAX_CALL_PAGES: usize = 20;

/// One region, as [`REGION`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Region {
    /// Its name.
    pub name: String,
    /// What it holds.
    pub content: String,
}

/// A run's window, as [`REGION`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Window {
    /// Its regions, in layout order.
    pub regions: Vec<Region>,
}

/// The run, with its window.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Windowed {
    /// Its window; `None` before it has one.
    pub context: Option<Window>,
}

/// `{ run }` from [`REGION`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RegionData {
    /// The run, or `None` when there is no such run.
    pub run: Option<Windowed>,
}

/// What `run`'s region `name` holds now: `None` when it has no such region,
/// or it is empty.
pub async fn region(
    client: &Client,
    run: &str,
    name: &str,
    timeout: Duration,
) -> Result<Option<String>, BackendError> {
    let data: RegionData = client
        .request(REGION, json!({ "id": run }), timeout)
        .await
        .and_then(decode)
        .map_err(backend_error)?;
    let found = data.run.ok_or_else(|| no_run(run))?;
    let regions = found
        .context
        .map(|window| window.regions)
        .unwrap_or_default();
    Ok(regions
        .into_iter()
        .find(|region| region.name == name)
        .map(|region| region.content)
        .filter(|content| !content.trim().is_empty()))
}

/// One stage's record, as [`STAGE_TIMES`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageRecord {
    /// The stage.
    pub name: String,
    /// When the run first entered it, in unix seconds.
    pub started_at: Option<u64>,
    /// When it last left it; `None` while it is in it.
    pub ended_at: Option<u64>,
}

/// A page of stage records.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Stages {
    /// The records.
    pub results: Vec<StageRecord>,
}

/// One model call, as [`STAGE_TIMES`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Call {
    /// The stage it served; empty for one that served none, such as the
    /// call that titles a run.
    pub stage: String,
    /// How long it took, in milliseconds.
    pub duration_ms: u64,
}

/// A page of model calls.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Calls {
    /// Where the next page starts; `None` on the last.
    pub cursor: Option<String>,
    /// The calls.
    pub results: Vec<Call>,
}

/// The run, with its stages and a page of its calls.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Timed {
    /// Its stages.
    pub stages: Stages,
    /// A page of its model calls.
    pub inferences: Calls,
}

/// `{ run }` from [`STAGE_TIMES`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TimesData {
    /// The run, or `None` when there is no such run.
    pub run: Option<Timed>,
}

/// How long each stage `run` entered took, in the order it entered them,
/// with the time and count of its model calls. Calls that served no stage
/// are left out.
pub async fn stage_times(
    client: &Client,
    run: &str,
    timeout: Duration,
) -> Result<Vec<StageTime>, BackendError> {
    let mut stages: Option<Vec<StageRecord>> = None;
    let mut calls: BTreeMap<String, (u64, u32)> = BTreeMap::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_CALL_PAGES {
        let variables = json!({ "id": run, "after": after });
        let page: TimesData = client
            .request(STAGE_TIMES, variables, timeout)
            .await
            .and_then(decode)
            .map_err(backend_error)?;
        let timed = page.run.ok_or_else(|| no_run(run))?;
        stages.get_or_insert(timed.stages.results);
        for call in timed.inferences.results {
            let spent = calls.entry(call.stage).or_default();
            spent.0 += call.duration_ms;
            spent.1 += 1;
        }
        after = timed.inferences.cursor;
        if after.is_none() {
            break;
        }
    }
    let entered = stages.unwrap_or_default().into_iter();
    Ok(entered
        .filter(|stage| stage.started_at.is_some())
        .map(|stage| {
            let (model_ms, calls) = calls.get(&stage.name).copied().unwrap_or_default();
            let wall_ms = stage
                .started_at
                .zip(stage.ended_at)
                .map(|(start, end)| end.saturating_sub(start) * 1000);
            StageTime {
                stage: stage.name,
                wall_ms,
                model_ms,
                calls,
            }
        })
        .collect())
}

/// A page of the models that answered one stage's calls of a run.
///
/// Every trip a run makes to a provider for a stage's own call is recorded
/// with that stage and the model it was asked of, a media stage's
/// generation as much as a chat turn: when a model fails, Leviath moves the
/// stage to its next and the tries after say so. Leviath keeps only the
/// stage's tries that the provider answered; nothing in the record ties a
/// file to the try that made it, so only a stage that answered on one model
/// throughout says which model made what it wrote.
pub const ANSWERED_BY: &str =
    "query PolywrightAnsweredBy($id: ID!, $stage: String!, $after: Cursor) {
  run(id: $id) {
    inferences(
      filter: { stage: { eq: $stage }, outcome: { kind: { eq: SUCCEEDED } } }
      first: 200
      after: $after
    ) { cursor results { model } }
  }
}";

/// The newest try at one stage's calls of a run, and how it ended.
pub const LAST_TRY: &str = "query PolywrightLastTry($id: ID!, $stage: String!) {
  run(id: $id) {
    inferences(
      filter: { stage: { eq: $stage } }
      orderBy: [{ field: SEQUENCE, direction: DESC }]
      first: 1
    ) { results { model outcome { kind } } }
  }
}";

/// One answered try, as [`ANSWERED_BY`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Answered {
    /// The model it was asked of, as the run's configuration names it.
    pub model: String,
}

/// A page of answered tries.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AnsweredPage {
    /// Where the next page starts; `None` on the last.
    pub cursor: Option<String>,
    /// The tries.
    pub results: Vec<Answered>,
}

/// The run, with a page of its answered tries.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AnsweredRun {
    /// A page of its answered tries at the stage's calls.
    pub inferences: AnsweredPage,
}

/// `{ run }` from [`ANSWERED_BY`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AnsweredData {
    /// The run, or `None` when there is no such run.
    pub run: Option<AnsweredRun>,
}

/// How a try ended, as [`LAST_TRY`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Outcome {
    /// `SUCCEEDED` when the provider answered, else `FAILED`.
    pub kind: String,
}

/// One try, as [`LAST_TRY`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Try {
    /// The model it was asked of, as the run's configuration names it.
    pub model: String,
    /// How it ended.
    pub outcome: Outcome,
}

/// The newest try, if any.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Tries {
    /// It, or nothing.
    pub results: Vec<Try>,
}

/// The run, with its newest try at the stage's calls.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TriedRun {
    /// Its newest try.
    pub inferences: Tries,
}

/// `{ run }` from [`LAST_TRY`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct LastTryData {
    /// The run, or `None` when there is no such run.
    pub run: Option<TriedRun>,
}

/// Every model that answered a call of `run`'s stage `stage`, each once in
/// the order first seen, read page by page to the end. Empty when none
/// answered; `None` when the record runs past [`MAX_CALL_PAGES`] pages, so
/// it can't say.
pub async fn answered_models(
    client: &Client,
    run: &str,
    stage: &str,
    timeout: Duration,
) -> Result<Option<Vec<String>>, BackendError> {
    let mut models: Vec<String> = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_CALL_PAGES {
        let variables = json!({ "id": run, "stage": stage, "after": after });
        let page: AnsweredData = client
            .request(ANSWERED_BY, variables, timeout)
            .await
            .and_then(decode)
            .map_err(backend_error)?;
        let answered = page.run.ok_or_else(|| no_run(run))?.inferences;
        for tried in answered.results {
            if !models.contains(&tried.model) {
                models.push(tried.model);
            }
        }
        after = answered.cursor;
        if after.is_none() {
            return Ok(Some(models));
        }
    }
    Ok(None)
}

/// The model of the newest try at a call of `run`'s stage `stage`, when it
/// failed; `None` when the stage made none, or its newest was answered.
pub async fn failed_on(
    client: &Client,
    run: &str,
    stage: &str,
    timeout: Duration,
) -> Result<Option<String>, BackendError> {
    let variables = json!({ "id": run, "stage": stage });
    let page: LastTryData = client
        .request(LAST_TRY, variables, timeout)
        .await
        .and_then(decode)
        .map_err(backend_error)?;
    let tries = page.run.ok_or_else(|| no_run(run))?.inferences.results;
    let newest = tries.into_iter().next();
    Ok(newest
        .filter(|tried| tried.outcome.kind == "FAILED")
        .map(|tried| tried.model))
}

/// The bytes of `file`, one of `run`'s, from the sidecar's byte routes:
/// `/api/runs/{id}/artifacts/{name}` for a file it handed back, which
/// Leviath reads from the run's part store or its working directory, and
/// `/api/runs/{id}/blobs/{sha256}` for a part its context holds. A file the
/// sidecar does not have is [`BackendError::NotFound`], with its reason.
pub async fn run_file(
    client: &Client,
    run: &str,
    file: &RunFile,
    timeout: Duration,
) -> Result<Vec<u8>, BackendError> {
    let (route, key) = match file {
        RunFile::Artifact(name) => ("artifacts", name),
        RunFile::Blob(sha256) => ("blobs", sha256),
    };
    let path = format!("/api/runs/{}/{route}/{}", segment(run), segment(key));
    client
        .get_bytes(&path, timeout)
        .await
        .map_err(|error| match error {
            GqlError::Http { status: 404, body } => BackendError::NotFound(body),
            other => backend_error(other),
        })
}

/// One entry of the sidecar's `/api/runs/{id}/blobs` listing.
#[derive(Debug, Deserialize)]
struct BlobEntry {
    /// The store's key.
    sha256: String,
    /// The type the bytes were stored as.
    mime_type: String,
    /// The name the part carries, when its context gave it one.
    #[serde(default)]
    name: Option<String>,
    /// Whether the bytes are on disk; a part named but not kept is not. An
    /// entry that doesn't say is taken as kept.
    #[serde(default = "kept")]
    stored: bool,
}

/// What a listing entry that doesn't say whether it is stored is taken as.
const fn kept() -> bool {
    true
}

/// The sidecar's `/api/runs/{id}/blobs` listing.
#[derive(Debug, Deserialize)]
struct BlobListing {
    /// The parts, first appearance first.
    items: Vec<BlobEntry>,
}

/// The parts `run` holds in store, mid-run too, from
/// `/api/runs/{id}/blobs`: unlike a run's artifacts, which are those of its
/// final answer, this lists every part its context holds now. A run the
/// sidecar does not have is [`BackendError::NotFound`].
pub async fn run_parts(
    client: &Client,
    run: &str,
    timeout: Duration,
) -> Result<Vec<RunPart>, BackendError> {
    let path = format!("/api/runs/{}/blobs", segment(run));
    let body = client
        .get_bytes(&path, timeout)
        .await
        .map_err(|error| match error {
            GqlError::Http { status: 404, body } => BackendError::NotFound(body),
            other => backend_error(other),
        })?;
    let listing: BlobListing = serde_json::from_slice(&body)
        .map_err(|error| BackendError::Unavailable(format!("the run's parts: {error}")))?;
    Ok(listing
        .items
        .into_iter()
        .filter(|entry| entry.stored)
        .map(|entry| RunPart {
            sha256: entry.sha256,
            name: entry.name,
            mime_type: entry.mime_type,
        })
        .collect())
}

/// The error for a run Leviath does not have.
fn no_run(run: &str) -> BackendError {
    BackendError::NotFound(format!("no Leviath run {run}"))
}

#[cfg(test)]
#[path = "inspect_tests.rs"]
mod tests;

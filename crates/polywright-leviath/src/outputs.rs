//! What a run handed back, and what each run below it did.
//!
//! A run's output is its answer and the files beside it: the artifacts its
//! output stage declares, by the names it declares them under. Leviath
//! keeps both on the run's own record, so they are read with one query;
//! the bytes of a file are fetched apart, by its name
//! ([`crate::inspect::run_file`]).
//!
//! A run that hands work to other blueprints (a fan-out's workers, a
//! `spawn_agent` child) has a run below it for each. Every run below one
//! is read flat, at any depth, each with the run that started it and, for
//! a fan-out worker, the id of the work item it ran
//! (`spec.placement.workItem`): the key a set job handed out, by which it
//! takes each worker's file back. The same runs are on the task's event
//! stream as they spawn (`RunSpawnedEvent`, with `parentId` and the work
//! item), which is what draws the task's agents; this read is the one that
//! carries their outputs, taken once the run that started them is done.
//!
//! A run continued after it finished starts a new segment, and a segment
//! has an answer and files of its own: the read says which segment the run
//! is in and which files that segment handed back.

use std::time::Duration;

use polywright_backend::{
    BackendError, ChildOutputs, RunAnswer, RunArtifact, RunOutputs, RunStanding,
};
use serde::Deserialize;
use serde_json::json;

use crate::gql::{Client, backend_error, decode};
use crate::inputs::below;
use crate::ops::{Artifacts, RunStatus, Specced};

/// What one run handed back.
pub const RUN_OUTPUTS: &str = "query PolywrightRunOutputs($id: ID!) {
  run(id: $id) { ...PolywrightOutputs }
}

fragment PolywrightOutputs on RunOutput {
  id status error
  finalOutput { content stage format truncated }
  artifacts(first: 100) { results { name path mimeType sha256 size } }
  segments { index current artifacts }
}";

/// A page of the runs below a run (`$below`, [`crate::inputs::below`]),
/// oldest first, each with what it handed back and where it sits.
pub const CHILD_OUTPUTS: &str = "query PolywrightChildOutputs($below: RunInput!, $after: Cursor) {
  runs(
    filter: $below
    first: 50
    after: $after
    orderBy: [{ field: STARTED_AT, direction: ASC }]
  ) {
    cursor
    results {
      ...PolywrightOutputs
      parentId blueprintName
      spec { placement { workItem } }
    }
  }
}

fragment PolywrightOutputs on RunOutput {
  id status error
  finalOutput { content stage format truncated }
  artifacts(first: 100) { results { name path mimeType sha256 size } }
  segments { index current artifacts }
}";

/// The most pages of runs below [`child_outputs`] reads: 1,000 runs.
pub const MAX_CHILD_PAGES: usize = 20;

/// A run's answer, as the queries read it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Answer {
    /// The answer itself.
    pub content: String,
    /// The stage that submitted it.
    pub stage: String,
    /// The format label the submission carried.
    #[serde(default)]
    pub format: Option<String>,
    /// Whether the stored answer was cut to fit.
    #[serde(default)]
    pub truncated: bool,
}

/// One segment of a run, as the queries read it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Segment {
    /// Its number, from 1.
    pub index: u32,
    /// Whether it is the one the run is in now.
    pub current: bool,
    /// The files it handed back, by name.
    pub artifacts: Vec<String>,
}

/// A run with what it handed back, as the queries read it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Handed {
    /// Its id.
    pub id: String,
    /// Where it stands.
    pub status: RunStatus,
    /// What went wrong, when it failed.
    pub error: Option<String>,
    /// Its answer, when it gave one.
    pub final_output: Option<Answer>,
    /// The files it handed back.
    pub artifacts: Artifacts,
    /// Its segments, oldest first; none from an answer without them.
    #[serde(default)]
    pub segments: Vec<Segment>,
}

/// `{ run }` from [`RUN_OUTPUTS`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct OutputsData {
    /// The run, or `None` when there is no such run.
    pub run: Option<Handed>,
}

/// A run below another, as [`CHILD_OUTPUTS`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Child {
    /// What it handed back.
    #[serde(flatten)]
    pub handed: Handed,
    /// The run that started it.
    pub parent_id: Option<String>,
    /// The blueprint it runs, by name.
    #[serde(default)]
    pub blueprint_name: String,
    /// What its spec says of where it sits.
    #[serde(flatten)]
    pub placed: Specced,
}

/// A page of runs below.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Children {
    /// Where the next page starts; `None` on the last.
    pub cursor: Option<String>,
    /// The runs.
    pub results: Vec<Child>,
}

/// `{ runs }` from [`CHILD_OUTPUTS`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ChildrenData {
    /// The page.
    pub runs: Children,
}

/// Where a run in `status` stands, with `error` when it failed. A status
/// this build has no name for is a run still going.
fn standing(status: RunStatus, error: Option<String>) -> RunStanding {
    match status {
        RunStatus::Complete | RunStatus::CompleteInteractive => RunStanding::Done,
        RunStatus::Error => RunStanding::Failed(error),
        RunStatus::Cancelled => RunStanding::Cancelled,
        _ => RunStanding::Running,
    }
}

impl From<Handed> for RunOutputs {
    fn from(run: Handed) -> Self {
        let current = run.segments.into_iter().find(|segment| segment.current);
        let (segment, segment_artifacts) = match current {
            Some(segment) => (segment.index, segment.artifacts),
            None => (1, Vec::new()),
        };
        Self {
            run_id: run.id,
            standing: standing(run.status, run.error),
            answer: run.final_output.map(|answer| RunAnswer {
                content: answer.content,
                stage: answer.stage,
                format: answer.format,
                truncated: answer.truncated,
            }),
            artifacts: run
                .artifacts
                .results
                .into_iter()
                .map(|file| RunArtifact {
                    name: file.name,
                    mime_type: file.mime_type,
                    path: file.path,
                    sha256: file.sha256,
                    size: file.size,
                })
                .collect(),
            segment,
            segment_artifacts,
        }
    }
}

/// What `run` handed back: its answer and its files, as they stand now.
pub async fn run_outputs(
    client: &Client,
    run: &str,
    timeout: Duration,
) -> Result<RunOutputs, BackendError> {
    let data: OutputsData = client
        .request(RUN_OUTPUTS, json!({ "id": run }), timeout)
        .await
        .and_then(decode)
        .map_err(backend_error)?;
    let found = data.run;
    found
        .map(Into::into)
        .ok_or_else(|| BackendError::NotFound(format!("no Leviath run {run}")))
}

/// What every run below `run` handed back, at any depth, oldest first,
/// page by page, each with the run that started it and the work item it
/// ran. A run below that handed back nothing is listed with nothing.
pub async fn child_outputs(
    client: &Client,
    run: &str,
    timeout: Duration,
) -> Result<Vec<ChildOutputs>, BackendError> {
    let mut children = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_CHILD_PAGES {
        let variables = json!({ "below": below(run), "after": after });
        let page: ChildrenData = client
            .request(CHILD_OUTPUTS, variables, timeout)
            .await
            .and_then(decode)
            .map_err(backend_error)?;
        children.extend(page.runs.results.into_iter().map(|child| ChildOutputs {
            work_item: child.placed.work_item().map(str::to_string),
            // A run below another always names the one that started it;
            // one that does not is read as started by `run` itself.
            parent_id: child.parent_id.unwrap_or_else(|| run.to_string()),
            blueprint: child.blueprint_name,
            outputs: child.handed.into(),
        }));
        after = page.runs.cursor;
        if after.is_none() {
            break;
        }
    }
    Ok(children)
}

#[cfg(test)]
#[path = "outputs_tests.rs"]
mod tests;

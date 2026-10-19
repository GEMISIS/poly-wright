//! The answers of the runs directly below a run: a fan-out's workers.
//!
//! A worker that runs a stage of its parent's graph is a run of its own, a
//! child of the parent's run, and its final output is what that stage
//! submitted, with the stage's name beside it. `children` on a run lists
//! exactly those runs, one level down, page by page. An answer is recorded
//! when it is submitted, so it can be read while its worker is still going:
//! each comes with whether its run has ended.

use std::time::Duration;

use polywright_backend::{BackendError, WorkerOutput};
use serde::Deserialize;
use serde_json::json;

use crate::gql::{Client, backend_error, decode};
use crate::ops::RunStatus;

/// One page of the runs directly below a run, with their answers.
pub const WORKERS: &str = "query PolywrightWorkers($id: ID!, $after: Cursor) {
  run(id: $id) {
    children(first: 50, after: $after) {
      cursor
      results { id status finalOutput { content stage } }
    }
  }
}";

/// The most pages of workers read: 1,000 runs.
pub const MAX_WORKER_PAGES: usize = 20;

/// A run's answer, as [`WORKERS`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Answer {
    /// The answer itself.
    pub content: String,
    /// The stage that submitted it.
    pub stage: String,
}

/// A run below, as [`WORKERS`] reads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Child {
    /// Its id.
    pub id: String,
    /// Where it stands.
    pub status: RunStatus,
    /// Its answer, when it gave one.
    pub final_output: Option<Answer>,
}

/// A page of runs below.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Children {
    /// Where the next page starts; `None` on the last.
    pub cursor: Option<String>,
    /// The runs.
    pub results: Vec<Child>,
}

/// The run, with a page of the runs below it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Parent {
    /// The page.
    pub children: Children,
}

/// `{ run }` from [`WORKERS`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct WorkersData {
    /// The run, or `None` when there is no such run.
    pub run: Option<Parent>,
}

/// The final outputs of the runs directly below `run`, page by page, in
/// Leviath's order. A run below that gave no answer is left out.
pub async fn worker_outputs(
    client: &Client,
    run: &str,
    timeout: Duration,
) -> Result<Vec<WorkerOutput>, BackendError> {
    let mut outputs = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_WORKER_PAGES {
        let variables = json!({ "id": run, "after": after });
        let page: WorkersData = client
            .request(WORKERS, variables, timeout)
            .await
            .and_then(decode)
            .map_err(backend_error)?;
        let Some(parent) = page.run else {
            return Err(BackendError::NotFound(format!("no Leviath run {run}")));
        };
        outputs.extend(parent.children.results.into_iter().filter_map(|child| {
            let answer = child.final_output?;
            Some(WorkerOutput {
                run_id: child.id,
                stage: answer.stage,
                content: answer.content,
                running: !child.status.is_terminal(),
            })
        }));
        after = parent.children.cursor;
        if after.is_none() {
            break;
        }
    }
    Ok(outputs)
}

#[cfg(test)]
#[path = "workers_tests.rs"]
mod tests;

//! What is read of a task's agents once, apart from the polled tree.
//!
//! Two things no tree poll should carry, because each opens a file per run:
//!
//! - **The work item a fan-out worker runs** (`spec.placement.workItem`),
//!   such as a panel's id. A spawn frame carries it; a worker the tree found
//!   without one is read here, once, and never again: a spec never changes.
//! - **The tool a run is in** after PolyWright lost frames it could not
//!   replay: on its own (re)start, or when the server that numbered them is
//!   gone. The run's last execution in its journal says, read once per live
//!   run then, never per poll. A null `endedAt` means it is running still.
//!
//! Both are read in pages of [`MAX_READS`] runs, by id.

use std::time::Duration;

use serde::Deserialize;
use serde_json::json;

use crate::gql::{Client, GqlError, decode};
use crate::inputs::ids_filter;
use crate::ops::Specced;

/// The work item each of some runs runs, by id.
pub const PLACEMENTS: &str = "query PolywrightPlacements($filter: RunInput!) {
  runs(filter: $filter, first: 100) {
    results { id spec { placement { workItem } } }
  }
}";

/// The last tool each of some runs called, by id, and whether it ended.
pub const LAST_TOOLS: &str = "query PolywrightLastTools($filter: RunInput!) {
  runs(filter: $filter, first: 100) {
    results {
      id
      executions(orderBy: [{ field: JOURNAL_POSITION, direction: DESC }], first: 1) {
        results { call { toolName } endedAt }
      }
    }
  }
}";

/// The most runs one read names: the page [`PLACEMENTS`] and [`LAST_TOOLS`]
/// read.
pub const MAX_READS: usize = 100;

/// A run, with its spec.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Placed {
    /// Its id.
    pub id: String,
    /// What its spec says.
    #[serde(flatten)]
    pub run: Specced,
}

/// The call an execution carried out, by its tool.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Call {
    /// The tool, as the model called it.
    pub tool_name: String,
}

/// One attempt at one tool call.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Execution {
    /// The call.
    pub call: Call,
    /// When it ended, in unix seconds; `None` while it runs.
    #[serde(default)]
    pub ended_at: Option<u64>,
}

/// A page of executions.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Executions {
    /// The executions, the last first.
    pub results: Vec<Execution>,
}

/// A run, with its last execution.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Journaled {
    /// Its id.
    pub id: String,
    /// Its last execution, when it made one.
    pub executions: Executions,
}

/// A page of runs, as `T`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Page<T> {
    /// The runs.
    pub results: Vec<T>,
}

/// `{ runs }` from [`PLACEMENTS`] or [`LAST_TOOLS`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RunsData<T> {
    /// The runs.
    pub runs: Page<T>,
}

/// The tool a run called last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastTool {
    /// The run.
    pub run: String,
    /// The tool.
    pub tool: String,
    /// Whether it is running still.
    pub running: bool,
}

/// Read `document` for the runs `ids`, the first [`MAX_READS`] of them.
async fn read<T: for<'de> Deserialize<'de>>(
    client: &Client,
    document: &str,
    ids: &[String],
    timeout: Duration,
) -> Result<Vec<T>, GqlError> {
    let variables = json!({ "filter": ids_filter(ids.iter().take(MAX_READS)) });
    let data: RunsData<T> = decode(client.request(document, variables, timeout).await?)?;
    Ok(data.runs.results)
}

/// The work item each of `ids` runs, `None` for a run that is no fan-out
/// worker. A run Leviath did not list is left out.
pub async fn placements(
    client: &Client,
    ids: &[String],
    timeout: Duration,
) -> Result<Vec<(String, Option<String>)>, GqlError> {
    let placed: Vec<Placed> = read(client, PLACEMENTS, ids, timeout).await?;
    let items = placed.into_iter().map(|placed| {
        let item = placed.run.work_item().map(str::to_string);
        (placed.id, item)
    });
    Ok(items.collect())
}

/// The tool each of `ids` called last, for those that called one.
pub async fn last_tools(
    client: &Client,
    ids: &[String],
    timeout: Duration,
) -> Result<Vec<LastTool>, GqlError> {
    let runs: Vec<Journaled> = read(client, LAST_TOOLS, ids, timeout).await?;
    Ok(runs.into_iter().filter_map(last_tool).collect())
}

/// The tool `run` called last, when it called one.
pub fn last_tool(run: Journaled) -> Option<LastTool> {
    let last = run.executions.results.into_iter().next()?;
    Some(LastTool {
        run: run.id,
        tool: last.call.tool_name,
        running: last.ended_at.is_none(),
    })
}

#[cfg(test)]
#[path = "agent_reads_tests.rs"]
mod tests;

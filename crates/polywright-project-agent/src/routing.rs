//! Where the agents' tool results go in a request: into named regions, so
//! the conversation stays small and what was read is not lost when older
//! results are trimmed.
//!
//! The transcript keeps every result verbatim; this decides, each time a
//! request is built, which region holds each one, with Leviath's own tool
//! routing ([`leviath_core::tool_routing`]): the region by the tool's name,
//! the cut when a result is larger than the region, and the pointer left in
//! the conversation in its place, worded as a Leviath run words it. A read
//! is stored as it was returned, under a key a later read of the same thing
//! replaces:
//!
//! | Tool | Region | Key |
//! |---|---|---|
//! | read_file | `file_reads` | the path, and the lines when the call named them |
//! | list_dir | `file_reads` | `list_dir <path>` |
//! | search_files | `file_reads` | `search_files "<query>"`, and the folder |
//! | read_panel | `panel_reads` | the panel's id |
//! | panel_versions | `panel_reads` | `<id> versions` |
//! | check_environment | `checks` | `environment` |
//! | check_capability | `checks` | `capability <needs>` |
//!
//! Two more land in regions the project's state fills, for the calls made
//! since the user last wrote: task_status puts the task's whole report in
//! `tasks` under its id, in place of its line (or, asked for every task,
//! lists more of them there), and save_item and keep_attachment bring the
//! item, as it is now, into `focus` under `kind/id`. A failed call, a call
//! routed nowhere, a result its region could not take even cut, and a
//! result whose entry the region evicted to stay within its budget stay in
//! the conversation as they were.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use leviath_core::region::Region;
use leviath_core::tool_routing::{CONVERSATION, ToolRouting};
use polywright_backend::tools::{
    CHECK_CAPABILITY, CHECK_ENVIRONMENT, KEEP_ATTACHMENT, LIST_DIR, PANEL_VERSIONS, READ_FILE,
    READ_PANEL, SAVE_ITEM, SEARCH_FILES, TASK_STATUS,
};
use polywright_backend::{TurnItem, keyed_region};
use polywright_core::item::ItemKey;
use serde_json::Value;

use crate::budget::HAND_OFF_NOW;
use crate::context_regions::{
    CHECKS, CHECKS_HOLD, CHECKS_KEPT, CHECKS_TOKENS, FILE_READS, FILE_READS_HOLD, FILE_READS_KEPT,
    FILE_READS_TOKENS, PANEL_READS, PANEL_READS_HOLD, PANEL_READS_KEPT, PANEL_READS_TOKENS, TASKS,
};
use crate::selector::FOCUS;

/// The key a task_status call for every task is routed under: the whole
/// `tasks` region.
pub(crate) const ALL: &str = "";

/// The pointer each routed result leaves in the conversation, by its
/// call's id.
pub(crate) type Pointers = BTreeMap<String, String>;

/// Which region each tool's results go to, as Leviath's tool routing holds
/// it; every other tool's stay in the conversation.
static ROUTING: LazyLock<ToolRouting> = LazyLock::new(|| ToolRouting {
    default_region: CONVERSATION.to_string(),
    tool_regions: [
        (READ_FILE, FILE_READS),
        (LIST_DIR, FILE_READS),
        (SEARCH_FILES, FILE_READS),
        (READ_PANEL, PANEL_READS),
        (PANEL_VERSIONS, PANEL_READS),
        (CHECK_ENVIRONMENT, CHECKS),
        (CHECK_CAPABILITY, CHECKS),
        (TASK_STATUS, TASKS),
        (SAVE_ITEM, FOCUS),
        (KEEP_ATTACHMENT, FOCUS),
    ]
    .map(|(tool, region)| (tool.to_string(), region.to_string()))
    .into(),
    keep_results: true,
    ..ToolRouting::default()
});

/// Where a call's result goes: a region, and its key there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Route {
    /// The region.
    pub(crate) region: &'static str,
    /// The key, or [`ALL`] for the whole region.
    pub(crate) key: String,
}

impl Route {
    fn new(region: &'static str, key: String) -> Self {
        Self { region, key }
    }

    /// Whether the region is filled from the project's state, which the
    /// result only adds to, so only a call since the user last wrote counts.
    fn live(&self) -> bool {
        [TASKS, FOCUS].contains(&self.region)
    }
}

/// Where the result of a call to `name` with `arguments` goes, or `None`
/// when it stays in the conversation.
pub(crate) fn route(name: &str, arguments: &Value) -> Option<Route> {
    let routing: &'static ToolRouting = &ROUTING;
    let region = routing.region_for(name, |name| name);
    if region == CONVERSATION {
        return None;
    }
    Some(Route::new(region, key(name, arguments)?))
}

/// The key the result of a routed call to `name` with `arguments` is kept
/// under, or `None` when the call is missing what names it.
fn key(name: &str, arguments: &Value) -> Option<String> {
    let text = |field: &str| arguments.get(field).and_then(Value::as_str);
    let number = |field: &str| arguments.get(field).and_then(Value::as_u64);
    match name {
        READ_FILE => {
            let mut key = text("path")?.to_string();
            if let Some(start) = number("start_line") {
                key.push_str(&format!(" from line {start}"));
            }
            if let Some(lines) = number("max_lines") {
                key.push_str(&format!(" ({lines} lines)"));
            }
            Some(key)
        }
        LIST_DIR => {
            let path = text("path").filter(|path| !path.is_empty()).unwrap_or(".");
            Some(format!("{LIST_DIR} {path}"))
        }
        SEARCH_FILES => {
            let mut key = format!("{SEARCH_FILES} {:?}", text("query")?);
            if let Some(path) = text("path") {
                key.push_str(&format!(" in {path}"));
            }
            Some(key)
        }
        READ_PANEL => Some(text("id")?.to_string()),
        PANEL_VERSIONS => Some(format!("{} versions", text("id")?)),
        CHECK_ENVIRONMENT => Some("environment".to_string()),
        CHECK_CAPABILITY => Some(format!("capability {}", arguments.get("needs")?)),
        TASK_STATUS => Some(text("task").unwrap_or(ALL).to_string()),
        // save_item and keep_attachment, the only others routed.
        _ => {
            let key = ItemKey::parse(&format!("{}/{}", text("kind")?, text("item")?)).ok()?;
            Some(key.to_string())
        }
    }
}

/// What task_status said of one task, to go in the `tasks` region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Report {
    /// The id of the call that asked.
    pub(crate) call: String,
    /// The task's id.
    pub(crate) task: String,
    /// The report.
    pub(crate) text: String,
}

/// What a history's tool results route to.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Routed {
    /// The routed results to store, in order: the call's id, where, and
    /// the text.
    stored: Vec<(String, Route, String)>,
    /// Each routed result's call, by id: where it went.
    calls: BTreeMap<String, Route>,
    /// What task_status said of each task the agent asked about since the
    /// user last wrote.
    pub(crate) tasks: Vec<Report>,
    /// Whether it asked about every task since the user last wrote.
    pub(crate) all_tasks: bool,
    /// The items it saved since the user last wrote.
    pub(crate) saved: Vec<ItemKey>,
}

impl Routed {
    /// Where each tool result in `history` goes. A failed call stays in the
    /// conversation, and so does a call for live state made before the
    /// user's latest message.
    pub(crate) fn of(history: &[TurnItem]) -> Self {
        let latest = history
            .iter()
            .rposition(|item| matches!(item, TurnItem::User { .. }))
            .unwrap_or(0);
        let mut calls: BTreeMap<&str, Route> = BTreeMap::new();
        let mut routed = Self::default();
        for (index, item) in history.iter().enumerate() {
            match item {
                TurnItem::ToolCall {
                    id,
                    name,
                    arguments,
                    ..
                } => {
                    calls.extend(route(name, arguments).map(|route| (id.as_str(), route)));
                }
                TurnItem::ToolResult {
                    id,
                    output,
                    is_error: false,
                } => {
                    let Some(route) = calls.get(id.as_str()).cloned() else {
                        continue;
                    };
                    if route.live() && index < latest {
                        continue;
                    }
                    routed.add(id, route, output);
                }
                _ => {}
            }
        }
        routed
    }

    /// Route the result `output` of the call `id` to `route`.
    fn add(&mut self, id: &str, route: Route, output: &str) {
        let text = output.strip_suffix(HAND_OFF_NOW).unwrap_or(output);
        match route.region {
            TASKS if route.key == ALL => self.all_tasks = true,
            TASKS => self.tasks.push(Report {
                call: id.to_string(),
                task: route.key.clone(),
                text: text.to_string(),
            }),
            FOCUS => self.saved.extend(ItemKey::parse(&route.key).ok()),
            _ => self
                .stored
                .push((id.to_string(), route.clone(), text.to_string())),
        }
        self.calls.insert(id.to_string(), route);
    }

    /// The regions the stored results fill, `file_reads`, `panel_reads`
    /// and `checks`, each read under its key, the latest kept; and the
    /// pointer each result routed there leaves.
    pub(crate) fn regions(&self) -> (Vec<Region>, Pointers) {
        use leviath_core::region::Volatility::Rewritten;
        let mut regions = [
            keyed_region(
                FILE_READS,
                FILE_READS_HOLD,
                Rewritten,
                FILE_READS_TOKENS,
                Some(FILE_READS_KEPT),
            ),
            keyed_region(
                PANEL_READS,
                PANEL_READS_HOLD,
                Rewritten,
                PANEL_READS_TOKENS,
                Some(PANEL_READS_KEPT),
            ),
            keyed_region(
                CHECKS,
                CHECKS_HOLD,
                Rewritten,
                CHECKS_TOKENS,
                Some(CHECKS_KEPT),
            ),
        ];
        let mut pointers = Pointers::new();
        for (call, route, text) in &self.stored {
            let region = regions
                .iter_mut()
                .find(|region| region.name == route.region)
                .expect("a stored result routes to one of the read regions");
            let pointer = polywright_backend::route(region, &route.key, text.clone().into());
            pointers.extend(pointer.map(|pointer| (call.clone(), pointer)));
        }
        (regions.into(), pointers)
    }

    /// `history` with each routed result that its region still holds
    /// replaced by its pointer from `pointers`; a saved item's follows what
    /// the save said, every task's says where they are, and a result's
    /// hand-off nudge stays at the end.
    pub(crate) fn pointed(
        &self,
        mut history: Vec<TurnItem>,
        context: &[Region],
        pointers: &Pointers,
    ) -> Vec<TurnItem> {
        for item in &mut history {
            let TurnItem::ToolResult { id, output, .. } = item else {
                continue;
            };
            let Some(route) = self.calls.get(id) else {
                continue;
            };
            let held = context.iter().find(|region| region.name == route.region);
            if !held.is_some_and(|region| holds(region, &route.key)) {
                continue;
            }
            let (said, nudge) = match output.strip_suffix(HAND_OFF_NOW) {
                Some(said) => (said, HAND_OFF_NOW),
                None => (output.as_str(), ""),
            };
            let Route { region, key } = route;
            let pointer = match (*region, key.as_str()) {
                (FOCUS, _) => format!(
                    "{said}\n[It is in your context under [{region}] → ### [{key}]: no call is \
                     needed to see it.]"
                ),
                (TASKS, ALL) => {
                    format!("[The tasks are in your context under [{region}], as they are now.]")
                }
                _ => match pointers.get(id) {
                    Some(pointer) => pointer.clone(),
                    None => continue,
                },
            };
            *output = format!("{pointer}{nudge}");
        }
        history
    }
}

/// Whether `region` holds `key`, or for [`ALL`], anything.
fn holds(region: &Region, key: &str) -> bool {
    match key {
        ALL => region.entry_count() > 0,
        key => region.get_by_key(key).is_some(),
    }
}

#[cfg(test)]
mod tests;

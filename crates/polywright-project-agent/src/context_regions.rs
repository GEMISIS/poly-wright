//! The conversational agents' context, region by region.
//!
//! Everything an agent sees on a turn, besides its own instructions and the
//! conversation, is one of these Leviath regions. Each is sent under its
//! name, stable ones first so a provider caches the prefix, and each holds
//! to its budget (in tokens) by Leviath's rules: a pinned region keeps the
//! start of what is too long, a keyed region evicts its least recently
//! written entries, and a temporary one rolls its oldest off.
//!
//! | Region | Kind | Key | Budget | Volatility | Filled from |
//! |---|---|---|---|---|---|
//! | `project` | pinned | | 4,000 | stable | the manifest |
//! | `kinds` | pinned | | 6,000 | stable | the kinds, and the agents that work on items |
//! | `media` | pinned | | 3,000 | stable | which model makes and reads each kind's media |
//! | `specialists` | pinned | | 4,000 | stable | the specialists an agent that dispatches can name |
//! | `preferences` | pinned | | 1,000 | stable | the user's decision preferences |
//! | `decisions` | keyed, 30 | decision id | 4,000 | grows | accepted decisions |
//! | `attachments` | keyed, 20 | `attachment/<id>` | 2,000 | grows | what the user attached |
//! | `file_refs` | keyed, 8 | path, or `path:a-b` | 8,000 | grows | files asked about from the editor |
//! | `files` | pinned | | 4,000 | rewritten | the project tree |
//! | `commands` | pinned | | 2,000 | rewritten | the command items, with the panels whose buttons run them, for an agent that dispatches |
//! | `panels` | keyed | panel id | 3,000 | rewritten | the workspace's panels |
//! | `tasks` | keyed | task id | 8,000 | rewritten | tasks still going, the latest finished, and task_status |
//! | `focus` | keyed, 12 | `kind/id` | 3,000 | rewritten | the items the latest message is about, and save_item |
//! | `file_reads` | keyed, 16 | path, listing or search | 32,000 | rewritten | read_file, list_dir, search_files |
//! | `panel_reads` | keyed, 6 | panel id | 16,000 | rewritten | read_panel, panel_versions |
//! | `checks` | keyed, 8 | what was checked | 6,000 | rewritten | check_environment, check_capability |
//! | `origin` | temporary | | 2,000 | rewritten | where the latest message was written |
//!
//! Each keyed region, and `origin`, says what it holds under its heading
//! (its description, which Leviath shows the model), so the instructions
//! need not.
//!
//! The conversation itself is the only thing that compacts: older tool
//! results are trimmed in a request ([`crate::context::trimmed`]), and the
//! results routed into a region ([`crate::routing`]) leave only a pointer
//! behind.

use std::collections::BTreeMap;

use leviath_core::region::EntryContent;
use leviath_core::region::Volatility::{Grows, Rewritten, Stable};
use leviath_core::region::{Region, RegionKind};
use polywright_backend::{SpecialistDefinition, keyed_region, pinned_region, put, route};
use polywright_core::conversation::{FileContext, FilePart};
use polywright_core::decision::{DecisionRecord, DecisionStatus};
use polywright_core::kind;
use polywright_core::panel;
use polywright_core::project_file::MediaKind;
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::store::TranscriptRecord;
use polywright_core::task::TaskRecord;
use polywright_core::workspace::WorkspaceManifest;

use crate::context::{messages, task_line};
use crate::policy::{self, EffectivePreferences};
use crate::routing::Report;
use crate::specialists::describe_needs;

/// The project's manifest.
pub(crate) const PROJECT: &str = "project";
/// The most tokens `project` holds.
pub(crate) const PROJECT_TOKENS: usize = 4_000;
/// The project's kinds, and its agents that work on items.
pub(crate) const KINDS: &str = "kinds";
/// The most tokens `kinds` holds.
pub(crate) const KINDS_TOKENS: usize = 6_000;
/// The most tokens [`crate::media::MEDIA`] holds.
pub(crate) const MEDIA_TOKENS: usize = 3_000;
/// The specialists the agent can dispatch.
pub(crate) const SPECIALISTS: &str = "specialists";
/// The most tokens `specialists` holds.
pub(crate) const SPECIALISTS_TOKENS: usize = 4_000;
/// The user's decision preferences, in words.
pub(crate) const PREFERENCES: &str = "preferences";
/// The region of the part contracts, for a creator.
pub(crate) const CONTRACTS: &str = "contracts";
/// The `contracts` region's budget.
pub(crate) const CONTRACTS_TOKENS: usize = 6_000;
/// The most tokens `preferences` holds.
pub(crate) const PREFERENCES_TOKENS: usize = 1_000;
/// Accepted decisions.
pub(crate) const DECISIONS: &str = "decisions";
/// The most tokens `decisions` holds.
pub(crate) const DECISIONS_TOKENS: usize = 4_000;
/// How many accepted decisions `decisions` keeps, the latest.
pub(crate) const RECENT_DECISIONS: usize = 30;
/// What the user attached in this conversation.
pub(crate) const ATTACHMENTS: &str = "attachments";
/// The most tokens `attachments` holds.
pub(crate) const ATTACHMENTS_TOKENS: usize = 2_000;
/// How many attachments `attachments` keeps, the latest.
pub(crate) const RECENT_ATTACHMENTS: usize = 20;
/// The parts of files the user asked about from the editor.
pub(crate) const FILE_REFS: &str = "file_refs";
/// The most tokens `file_refs` holds.
pub(crate) const FILE_REFS_TOKENS: usize = 8_000;
/// How many file references `file_refs` keeps, the latest.
pub(crate) const RECENT_FILE_REFS: usize = 8;
/// The project tree.
pub(crate) const FILES: &str = "files";
/// The most tokens `files` holds.
pub(crate) const FILES_TOKENS: usize = 4_000;
/// The project's command items, and the panels whose buttons run them.
pub(crate) const COMMANDS: &str = "commands";
/// The most tokens `commands` holds.
pub(crate) const COMMANDS_TOKENS: usize = 2_000;
/// How the project's command items last ran, and which wait or run now
/// ([`crate::command_runs`]).
pub(crate) const RUNS: &str = "runs";
/// The most tokens `runs` holds.
pub(crate) const RUNS_TOKENS: usize = 2_000;
/// The workspace's panels.
pub(crate) const PANELS: &str = "panels";
/// The most tokens `panels` holds.
pub(crate) const PANELS_TOKENS: usize = 3_000;
/// The tasks.
pub(crate) const TASKS: &str = "tasks";
/// The most tokens `tasks` holds.
pub(crate) const TASKS_TOKENS: usize = 8_000;
/// How many finished tasks `tasks` lists, the latest, besides any still
/// going.
pub(crate) const RECENT_TASKS: usize = 10;
/// What read_file, list_dir and search_files returned.
pub(crate) const FILE_READS: &str = "file_reads";
/// The most tokens `file_reads` holds.
pub(crate) const FILE_READS_TOKENS: usize = 32_000;
/// How many reads `file_reads` keeps, the latest.
pub(crate) const FILE_READS_KEPT: usize = 16;
/// What read_panel and panel_versions returned.
pub(crate) const PANEL_READS: &str = "panel_reads";
/// The most tokens `panel_reads` holds.
pub(crate) const PANEL_READS_TOKENS: usize = 16_000;
/// How many reads `panel_reads` keeps, the latest.
pub(crate) const PANEL_READS_KEPT: usize = 6;
/// What check_environment and check_capability found.
pub(crate) const CHECKS: &str = "checks";
/// The most tokens `checks` holds.
pub(crate) const CHECKS_TOKENS: usize = 6_000;
/// How many checks `checks` keeps, the latest.
pub(crate) const CHECKS_KEPT: usize = 8;
/// Where the user's latest message was written.
pub(crate) const ORIGIN: &str = "origin";
/// The most tokens `origin` holds.
pub(crate) const ORIGIN_TOKENS: usize = 2_000;

/// What `decisions` holds, shown under its heading.
const DECISIONS_HOLD: &str = "Accepted decisions, by id.";
/// What `attachments` holds, shown under its heading.
const ATTACHMENTS_HOLD: &str = "Everything the user attached in this conversation, by item \
                                (`attachment/<id>`); a picture or clip is sent with the message \
                                it came with.";
/// What `file_refs` holds, shown under its heading.
const FILE_REFS_HOLD: &str = "The parts of files the user asked about from the editor, by \
                              path, or by `<path>:<first>-<last>` for the lines they selected.";
/// What `panels` holds, shown under its heading.
const PANELS_HOLD: &str = "The workspace's panels, by id: title and version, and whether one \
                           is kept on this machine only (local), only proposed, or its file is \
                           broken.";
/// What `tasks` holds, shown under its heading.
const TASKS_HOLD: &str = "By id, every task still going, then the latest finished ones: title, \
                          id in brackets, specialist, status with its stage, what became of its \
                          changes, changed files, and a finished task's result. A task asked \
                          about since the user last wrote shows the whole report it gave, \
                          and asking about every task lists more of them.";
/// What `file_reads` holds, shown under its heading.
pub(crate) const FILE_READS_HOLD: &str = "What read_file, list_dir and search_files returned, \
                                          each under what it read. A later read of the same \
                                          thing replaces it, and the oldest go when the region \
                                          is full.";
/// What `panel_reads` holds, shown under its heading.
pub(crate) const PANEL_READS_HOLD: &str = "What read_panel and panel_versions returned, each \
                                           under the panel it read. A later read of the same \
                                           thing replaces it, and the oldest go when the region \
                                           is full.";
/// What `checks` holds, shown under its heading.
pub(crate) const CHECKS_HOLD: &str = "What check_environment and check_capability found, each \
                                      under what it checked. A later check of the same thing \
                                      replaces it, and the oldest go when the region is full.";
/// What `origin` holds, shown under its heading.
const ORIGIN_HOLDS: &str = "Where the user's latest message was written: the panel it came from \
                            (its title, description, nodes, the project files it shows, and its \
                            version), the file it is about, and the items focus left out.";

/// The `specialists` region: the built-in specialists, then the project's
/// own with what their models must handle, then those `installed` in
/// Leviath with the inputs they take, a line each; or, while what Leviath
/// has installed isn't known, a line saying it hasn't loaded yet or
/// couldn't be read.
pub(crate) fn specialists_region(
    specialists: &[SpecialistDefinition],
    mine: &[ProjectSpecialist],
    installed: &crate::leviath_agents::listing::Installed,
) -> Region {
    let built_in = specialists.iter().map(|specialist| {
        specialist_line(
            &specialist.id,
            &specialist.description,
            specialist.read_only,
        )
    });
    let own = mine.iter().map(|specialist| {
        let line = specialist_line(
            &specialist.id,
            &specialist.description,
            specialist.read_only,
        );
        let needs = match specialist.needs.is_empty() {
            true => String::new(),
            false => format!("; its model must {}", describe_needs(&specialist.needs)),
        };
        format!("{line} (designed for this project{needs})")
    });
    let installed = crate::leviath_agents::installed_lines(installed);
    let lines: Vec<String> = built_in.chain(own).chain(installed).collect();
    pinned_region(SPECIALISTS, Stable, SPECIALISTS_TOKENS, lines.join("\n"))
}

/// One specialist, such as "- investigator: ... (read-only)".
fn specialist_line(id: &str, description: &str, read_only: bool) -> String {
    let read_only = if read_only { " (read-only)" } else { "" };
    format!("- {id}: {description}{read_only}")
}

/// The `contracts` region: every part contract, with its spec's and its
/// file's JSON Schemas ([`panel_spec::contract::schemas`]), for an agent
/// designing kinds.
pub(crate) fn contracts_region() -> Region {
    pinned_region(
        CONTRACTS,
        Stable,
        CONTRACTS_TOKENS,
        panel_spec::contract::schemas().to_string(),
    )
}

/// The `preferences` region: the user's decision preferences in words.
pub(crate) fn preferences_region(preferences: &EffectivePreferences) -> Region {
    pinned_region(
        PREFERENCES,
        Stable,
        PREFERENCES_TOKENS,
        policy::describe(preferences),
    )
}

/// The `decisions` region: each accepted decision, oldest first, under its
/// id, the oldest evicted past [`RECENT_DECISIONS`] or the budget.
pub(crate) fn decisions_region(ledger: &[DecisionRecord]) -> Region {
    let mut region = keyed_region(
        DECISIONS,
        DECISIONS_HOLD,
        Grows,
        DECISIONS_TOKENS,
        Some(RECENT_DECISIONS),
    );
    let accepted = ledger
        .iter()
        .filter(|record| record.status == DecisionStatus::Accepted);
    for record in accepted {
        let text = format!("{}: {}", record.summary, record.choice);
        put(&mut region, &record.id.0, text.into());
    }
    region
}

/// The `tasks` region, one entry per task under its id: every task still
/// going, first and sticky (never evicted), then the latest `recent`
/// finished ones, oldest first, the oldest evicted first past the budget.
/// Each of `reports` (what task_status said of a task) is routed in last,
/// in place of its task's line; returned beside the region is the pointer
/// each one leaves in the conversation, by its call's id.
pub(crate) fn tasks_region(
    tasks: &[TaskRecord],
    recent: usize,
    reports: &[Report],
) -> (Region, BTreeMap<String, String>) {
    let mut region = keyed_region(TASKS, TASKS_HOLD, Rewritten, TASKS_TOKENS, None);
    let (going, finished): (Vec<&TaskRecord>, Vec<&TaskRecord>) =
        tasks.iter().partition(|task| !task.status.is_terminal());
    for task in &going {
        put(&mut region, &task.id.0, task_line(task).into());
        region.set_sticky(&task.id.0, true);
    }
    let skip = finished.len().saturating_sub(recent);
    for task in &finished[skip..] {
        put(&mut region, &task.id.0, task_line(task).into());
    }
    let mut pointers = BTreeMap::new();
    for report in reports {
        let pointer = route(&mut region, &report.task, report.text.clone().into());
        pointers.extend(pointer.map(|pointer| (report.call.clone(), pointer)));
    }
    (region, pointers)
}

/// The `panels` region: every panel in `workspace` under its id, with its
/// title, the version `version` gives it, where it is kept when that is
/// this machine only, and whether it is only proposed or its file is
/// broken.
pub(crate) fn panels_region(
    workspace: &WorkspaceManifest,
    version: impl Fn(&str) -> Option<String>,
) -> Region {
    let mut region = keyed_region(PANELS, PANELS_HOLD, Rewritten, PANELS_TOKENS, None);
    for view in &workspace.views {
        let notes = [
            version(&view.id),
            (view.storage == panel::PanelStorage::Local).then(|| "local".to_string()),
            (!view.accepted).then(|| "proposed".to_string()),
            view.error
                .as_ref()
                .map(|_| "its file is broken".to_string()),
        ];
        let mut line = view.title.clone();
        for note in notes.into_iter().flatten() {
            line.push_str(&format!(" · {note}"));
        }
        put(&mut region, &view.id, line.into());
    }
    region
}

/// The `attachments` region: what the user attached in this conversation,
/// each under its item as `attachment/<id>` with its stand-in, oldest
/// first, the oldest evicted past [`RECENT_ATTACHMENTS`]; `None` when
/// nothing was.
pub(crate) fn attachments_region(records: &[TranscriptRecord]) -> Option<Region> {
    let mut region = keyed_region(
        ATTACHMENTS,
        ATTACHMENTS_HOLD,
        Grows,
        ATTACHMENTS_TOKENS,
        Some(RECENT_ATTACHMENTS),
    );
    for message in messages(records) {
        for attachment in &message.attachments {
            let key = format!("{}/{}", kind::ATTACHMENT, attachment.item.0);
            put(&mut region, &key, attachment.blob.stand_in.clone().into());
        }
    }
    (region.entry_count() > 0).then_some(region)
}

/// The key a file reference is kept under in `file_refs`: the path, with
/// the lines selected when there are any, such as `src/app.rs:3-9`.
pub(crate) fn file_ref_key(file: &FileContext) -> String {
    match file.lines {
        Some((first, last)) => format!("{}:{first}-{last}", file.path),
        None => file.path.clone(),
    }
}

/// The `file_refs` region: the parts of files the user asked about from
/// the editor in this conversation, each under [`file_ref_key`] with the
/// lines selected, oldest first, the oldest evicted past
/// [`RECENT_FILE_REFS`] or the budget; `None` when there are none.
pub(crate) fn file_refs_region(records: &[TranscriptRecord]) -> Option<Region> {
    let mut region = keyed_region(
        FILE_REFS,
        FILE_REFS_HOLD,
        Grows,
        FILE_REFS_TOKENS,
        Some(RECENT_FILE_REFS),
    );
    for message in messages(records) {
        let Some(file) = &message.file else {
            continue;
        };
        put(&mut region, &file_ref_key(file), file_ref(file).into());
    }
    (region.entry_count() > 0).then_some(region)
}

/// What `file_refs` holds of `file`: the lines selected, fenced, or a
/// line saying the whole file was open.
fn file_ref(file: &FileContext) -> String {
    let path = &file.path;
    if let Some(media) = &file.media {
        return media_ref(path, media, file.part.as_ref());
    }
    match file.lines {
        None => format!("The whole of `{path}`, open in the editor; read_file reads it."),
        Some((first, last)) => {
            let fence = "`".repeat(longest_run(&file.selection, '`').max(2) + 1);
            let selection = file.selection.trim_end_matches('\n');
            format!(
                "Lines {first}-{last} of `{path}`, selected in the editor:\n{fence}\n{selection}\n{fence}"
            )
        }
    }
}

/// What `file_refs` holds of the picture, sound or video `path`, of the
/// media type `media`: what it is, that read_file can't read it, and the
/// item part it is. Who changes it is left to the `origin` line about it
/// ([`crate::service::Service::file_line`], which knows the ignore files,
/// moving pictures and the models set up) and the instructions' rule.
fn media_ref(path: &str, media: &str, part: Option<&FilePart>) -> String {
    let noun = MediaKind::of(path).map_or("media file", |(kind, _)| kind.noun());
    let what = format!(
        "The whole of `{path}`, open in the editor: a {noun} ({media}), which read_file can't \
         read as text."
    );
    match part {
        Some(FilePart { item, slot }) => {
            format!("{what} It is the `{slot}` part of the item `{item}`.")
        }
        None => format!(
            "{what} It is no item's part. Look at it with a tool that reads {noun}s, if yours \
             do."
        ),
    }
}

/// The longest run of `mark` in `text`.
fn longest_run(text: &str, mark: char) -> usize {
    let mut longest = 0;
    let mut run = 0;
    for char in text.chars() {
        run = if char == mark { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    longest
}

/// The `origin` region: what is said about where the user's latest message
/// was written (the panel it came from, the file it is about) and what its
/// focus left out, an entry each; `None` when there is nothing to say.
pub(crate) fn origin_region(entries: Vec<String>) -> Option<Region> {
    if entries.is_empty() {
        return None;
    }
    let mut region = Region::new(ORIGIN.to_string(), RegionKind::Temporary, ORIGIN_TOKENS);
    region.volatility = Rewritten;
    region.description = Some(ORIGIN_HOLDS.to_string());
    region.describe_in_prompt = true;
    for text in entries {
        let content = EntryContent::from(text);
        let tokens = content.tokens(None);
        // A temporary region rolls its oldest entries off to take a new one;
        // an entry larger than the whole region is left out.
        let _ = region.add_entry(content, tokens);
    }
    Some(region)
}

#[cfg(test)]
mod tests;

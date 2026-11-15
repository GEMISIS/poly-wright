//! History's timeline: the mutation log (see [`polywright_context::log`])
//! as History shows it, newest first. One timeline holds every change to
//! the model (by people through panels, by agents, by the watcher) and
//! every task landing, each with what it did in words, and whether it was
//! undone since.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use panel_spec::slice::{Mutation, Origin};
use polywright_context::log::{Entry, actor_name};

/// What a timeline entry is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimelineKind {
    /// A change to kinds or items.
    Mutation,
    /// A task's changes to the project's files landed.
    Landed {
        /// The task.
        task: String,
    },
    /// A landing was undone.
    LandingUndone {
        /// The landing's entry.
        of: u64,
    },
}

/// One entry of History's timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineEntry {
    /// Its place in the log.
    pub seq: u64,
    /// When it happened.
    pub at: DateTime<Utc>,
    /// Who did it: `user`, `external`, `system`, or an agent's id.
    pub actor: String,
    /// Where from, in words: a panel, a run, an undo.
    pub origin: String,
    /// What it is.
    pub kind: TimelineKind,
    /// What it did, in words.
    pub summary: String,
    /// The items it touched.
    pub keys: Vec<String>,
    /// Whether a later entry undid it.
    pub undone: bool,
}

impl TimelineEntry {
    /// Whether it can be undone: it has not been, and it is not itself the
    /// undoing of a landing.
    pub fn undoable(&self) -> bool {
        !self.undone && !matches!(self.kind, TimelineKind::LandingUndone { .. })
    }
}

/// The entries of `entries` (the log, oldest first) no longer in effect:
/// each an undo undid, unless that undo was undone in turn, which puts it
/// back (and its own undo out again, down the chain).
pub fn undone(entries: &[Entry]) -> HashSet<u64> {
    let mut undid: HashMap<u64, u64> = HashMap::new();
    let mut undone = HashSet::new();
    for entry in entries {
        let target = match entry {
            Entry::Mutation(entry) => match entry.origin {
                Origin::Undo { seq } => seq,
                _ => continue,
            },
            Entry::LandingUndone(entry) => entry.of,
            Entry::Landed(_) => continue,
        };
        undid.insert(entry.seq(), target);
        // The target goes out; what it undid, if it was an undo, comes
        // back; what that undid goes out again; and so on.
        let (mut seq, mut out) = (target, true);
        loop {
            match out {
                true => undone.insert(seq),
                false => undone.remove(&seq),
            };
            let Some(next) = undid.get(&seq) else {
                break;
            };
            (seq, out) = (*next, !out);
        }
    }
    undone
}

/// `entries` (the log, oldest first) as History's timeline, newest first.
pub fn timeline(entries: &[Entry]) -> Vec<TimelineEntry> {
    let undone = undone(entries);
    let mut out: Vec<TimelineEntry> = entries
        .iter()
        .map(|entry| {
            let (kind, summary, origin) = match entry {
                Entry::Mutation(entry) => (
                    TimelineKind::Mutation,
                    summary(&entry.mutation, entry.effects.len()),
                    origin_words(&entry.origin),
                ),
                Entry::Landed(entry) => (
                    TimelineKind::Landed {
                        task: entry.task.clone(),
                    },
                    format!("Landed the changes of {}", entry.task),
                    format!("task {}", entry.task),
                ),
                Entry::LandingUndone(entry) => (
                    TimelineKind::LandingUndone { of: entry.of },
                    format!("Undid landing #{}", entry.of),
                    format!("undo of #{}", entry.of),
                ),
            };
            TimelineEntry {
                seq: entry.seq(),
                at: entry.at(),
                actor: actor_name(entry.actor()),
                origin,
                kind,
                summary,
                keys: entry.keys().to_vec(),
                undone: undone.contains(&entry.seq()),
            }
        })
        .collect();
    out.reverse();
    out
}

/// Where a change came from, in words.
pub fn origin_words(origin: &Origin) -> String {
    match origin {
        Origin::Panel { id } => format!("panel {id}"),
        Origin::Run { id } => format!("run {id}"),
        Origin::Watcher => "a file changed".to_owned(),
        Origin::Placement { run } => format!("placed from run {run}"),
        Origin::Undo { seq } => format!("undo of #{seq}"),
        Origin::System => "PolyWright".to_owned(),
    }
}

/// What `mutation` did, in words; a whole record saved at once says how
/// many changes it made (`effects`).
pub fn summary(mutation: &Mutation, effects: usize) -> String {
    let said = match mutation {
        Mutation::CreateItem { kind, id, .. } => match id {
            Some(id) => format!("Created {kind}/{id}"),
            None => format!("Created a {kind}"),
        },
        // A command's newest run, which its record keeps as `last_run`.
        Mutation::SetField { item, path, value } if path == "/last_run" => {
            match value.get("status").and_then(serde_json::Value::as_str) {
                Some(status) => format!("Ran {item}: {status}"),
                None => format!("Ran {item}"),
            }
        }
        Mutation::SetField { item, path, .. } => format!("Set {path} of {item}"),
        Mutation::SetAsset { item, slot, path } => format!("Set {slot} of {item} to {path}"),
        Mutation::SetPartValue {
            item, slot, path, ..
        } => format!("Set {path} in {item}'s {slot}"),
        Mutation::StartPart { item, slot, .. } => format!("Started {item}'s {slot} empty"),
        Mutation::SetFileText { item, .. } => {
            format!("Edited {}", item.strip_prefix("file/").unwrap_or(item))
        }
        Mutation::AddLink { from, link, to } => format!("Linked {from} to {to} as {link}"),
        Mutation::RemoveLink { from, link, to } => {
            format!("Unlinked {to} from {from}'s {link}")
        }
        Mutation::DeleteItem { item } => format!("Deleted {item}"),
        Mutation::Annotate { item, .. } => format!("Noted on {item}"),
        Mutation::RegisterType { kind, .. } => format!("Registered the kind {kind}"),
        Mutation::MergeItems {
            survivor,
            duplicate,
        } => format!("Merged {duplicate} into {survivor}"),
        Mutation::MarkDuplicate { item, of } => format!("Marked {item} a duplicate of {of}"),
        Mutation::AddEditLayer { item, slot, .. } => format!("Added a layer to {item}'s {slot}"),
        Mutation::UpdateLayer { item, slot, .. } => format!("Changed a layer of {item}'s {slot}"),
        Mutation::RemoveLayer { item, slot, .. } => {
            format!("Removed a layer of {item}'s {slot}")
        }
        Mutation::SetLayerVisibility { item, slot, .. } => {
            format!("Showed or hid a layer of {item}'s {slot}")
        }
        Mutation::CommitAsset { item, slot } => format!("Saved {item}'s {slot} to its file"),
        Mutation::DiscardWorkingCopy { item, slot } => {
            format!("Discarded the edits to {item}'s {slot}")
        }
        Mutation::ExternalEdit { item, path, .. } => {
            format!("{path} of {item} changed outside PolyWright")
        }
        Mutation::RebaseWorkingCopy { item, slot } => {
            format!("Moved the edits to {item}'s {slot} onto its new file")
        }
        Mutation::ForkWorkingCopy { item, slot, .. } => {
            format!("Kept the edits to {item}'s {slot} as a variant")
        }
        Mutation::Rebind {
            item,
            field,
            name,
            path,
        } => match path {
            Some(path) => format!("{field} of {item} now follows {name} in {path}"),
            None => format!("{field} of {item} no longer follows {name}"),
        },
        Mutation::CopyItem { from, onto, .. } => match onto {
            Some(onto) => format!("Copied {from} onto {onto}"),
            None => format!("Copied {from}"),
        },
    };
    match effects {
        0 | 1 => said,
        n => format!("{said} ({n} changes)"),
    }
}

#[cfg(test)]
mod tests;

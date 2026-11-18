//! The outputs inbox: an agent run's broad or judgment placements, waiting
//! for the user to accept, retarget or reject them, kept on this machine in
//! `.polywright/local/inbox.jsonl`, one [`InboxEntry`] per line.
//!
//! A run's specific-target outputs land directly; only the ones whose
//! place needs a judgment come here (the agent loop writes them). Accepting
//! one applies its proposal through the store; rejecting one drops it.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::clock::Timestamp;
use panel_spec::slice::Mutation;
pub use polywright_context::Envelope;
use serde::{Deserialize, Serialize};

use crate::MARKER_DIR;
use crate::files::{append_line, read_if_exists, write_atomic};

/// The inbox file, relative to `.polywright/`.
pub const INBOX_FILE: &str = "local/inbox.jsonl";

/// One output waiting in the inbox.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InboxEntry {
    /// Its id, unique in the inbox.
    pub id: String,
    /// The run that made it.
    pub run: String,
    /// The change it proposes, as the store applies it.
    pub proposal: Envelope,
    /// The item it suggests it goes to (`kind/id`), when it names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// What it changes, in a line or a short diff.
    #[serde(default)]
    pub diff: String,
    /// When it arrived.
    pub created: Timestamp,
}

/// Held across every change to an inbox file, so an entry added while
/// another is taken is never lost to the rewrite, and one entry is never
/// taken twice.
static CHANGING: Mutex<()> = Mutex::new(());

/// The inbox lock.
fn changing() -> MutexGuard<'static, ()> {
    CHANGING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The inbox file of the project at `root`.
pub fn inbox_path(root: &Path) -> PathBuf {
    root.join(MARKER_DIR).join(INBOX_FILE)
}

/// Every entry in the project at `root`'s inbox, oldest first; none when
/// there is no inbox yet. A line that does not parse is skipped.
///
/// # Errors
///
/// When the file can't be read.
pub fn read(root: &Path) -> io::Result<Vec<InboxEntry>> {
    let text = read_if_exists(&inbox_path(root))?.unwrap_or_default();
    Ok(text
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect())
}

/// Add `entry` to the project at `root`'s inbox.
///
/// # Errors
///
/// When the file can't be written.
pub fn append(root: &Path, entry: &InboxEntry) -> io::Result<()> {
    let _changing = changing();
    let line = serde_json::to_string(entry).expect("an inbox entry serializes");
    append_line(&inbox_path(root), &line)
}

/// Take the entry `id` out of the project at `root`'s inbox: the entry, or
/// `None` when there is none by that id.
///
/// # Errors
///
/// When the file can't be read or written.
pub fn take(root: &Path, id: &str) -> io::Result<Option<InboxEntry>> {
    let _changing = changing();
    let mut entries = read(root)?;
    let Some(at) = entries.iter().position(|entry| entry.id == id) else {
        return Ok(None);
    };
    let taken = entries.remove(at);
    rewrite(root, &entries)?;
    Ok(Some(taken))
}

/// Take every entry `run` made out of the project at `root`'s inbox, its
/// task undone: how many there were.
///
/// # Errors
///
/// When the file can't be read or written.
pub fn forget_run(root: &Path, run: &str) -> io::Result<usize> {
    let _changing = changing();
    let mut entries = read(root)?;
    let before = entries.len();
    entries.retain(|entry| entry.run != run);
    let gone = before - entries.len();
    if gone > 0 {
        rewrite(root, &entries)?;
    }
    Ok(gone)
}

/// Point the entry `id` at `target`, at its `version` now (`None` when it
/// has none), and put `why` (the Project Agent's reason for its target,
/// when it gave one) at the head of its diff, in one write: the entry as
/// it is now, or `None` when there is none by that id. Its proposal is
/// pointed there too, guarded by that version, so accepting it changes
/// the target as it was when it was chosen, or is held.
///
/// # Errors
///
/// When the file can't be read or written.
pub fn retarget(
    root: &Path,
    id: &str,
    (target, version): (&str, Option<u64>),
    why: &str,
) -> io::Result<Option<InboxEntry>> {
    let _changing = changing();
    let mut entries = read(root)?;
    let Some(entry) = entries.iter_mut().find(|entry| entry.id == id) else {
        return Ok(None);
    };
    if let Some(subject) = subject_mut(&mut entry.proposal.mutation)
        && subject != target
    {
        target.clone_into(subject);
        entry.proposal.base_version = version;
    }
    entry.target = Some(target.to_owned());
    let why = why.trim();
    if !why.is_empty() {
        entry.diff = format!("{why}\n{}", entry.diff);
    }
    let changed = entry.clone();
    rewrite(root, &entries)?;
    Ok(Some(changed))
}

/// The item `mutation` changes, to point it elsewhere; `None` for one that
/// makes something new (a create, a kind) or names two items.
fn subject_mut(mutation: &mut Mutation) -> Option<&mut String> {
    match mutation {
        Mutation::AddLink { from, .. } | Mutation::RemoveLink { from, .. } => Some(from),
        Mutation::SetField { item, .. }
        | Mutation::SetAsset { item, .. }
        | Mutation::DeleteItem { item }
        | Mutation::Annotate { item, .. }
        | Mutation::AddEditLayer { item, .. } => Some(item),
        _ => None,
    }
}

/// Replace the inbox with `entries`.
fn rewrite(root: &Path, entries: &[InboxEntry]) -> io::Result<()> {
    let mut text = String::new();
    for entry in entries {
        text.push_str(&serde_json::to_string(entry).expect("an inbox entry serializes"));
        text.push('\n');
    }
    write_atomic(&inbox_path(root), text.as_bytes())
}

#[cfg(test)]
mod tests {
    use panel_spec::slice::{Actor, Mutation, Origin};
    use serde_json::json;

    use super::*;

    fn entry(id: &str) -> InboxEntry {
        let mutation = Mutation::SetField {
            item: "note/a".to_owned(),
            path: "/title".to_owned(),
            value: json!("A"),
        };
        let actor = Actor::Agent {
            id: "writer".to_owned(),
            run: Some("r1".to_owned()),
        };
        let origin = Origin::Placement {
            run: "r1".to_owned(),
        };
        InboxEntry {
            id: id.to_owned(),
            run: "r1".to_owned(),
            proposal: Envelope::new(mutation, actor, origin),
            target: None,
            diff: "title: A".to_owned(),
            created: Timestamp::now(),
        }
    }

    #[test]
    fn entries_come_and_go_by_id() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert_eq!(read(root).unwrap(), []);
        assert_eq!(inbox_path(root), root.join(".polywright/local/inbox.jsonl"));
        append(root, &entry("a")).unwrap();
        append(root, &entry("b")).unwrap();
        // A broken line is passed over.
        append_line(&inbox_path(root), "{").unwrap();
        let ids: Vec<String> = read(root).unwrap().into_iter().map(|e| e.id).collect();
        assert_eq!(ids, ["a", "b"]);
        let moved = retarget(root, "b", ("note/c", Some(3)), " ")
            .unwrap()
            .unwrap();
        assert_eq!(moved.target.as_deref(), Some("note/c"));
        assert_eq!(moved.diff, "title: A");
        // Its change goes there, guarded by the target's version then.
        assert_eq!(moved.proposal.mutation.subject(), "note/c");
        assert_eq!(moved.proposal.base_version, Some(3));
        assert_eq!(read(root).unwrap()[1].target.as_deref(), Some("note/c"));
        assert_eq!(retarget(root, "zz", ("note/c", None), "").unwrap(), None);
        // Pointed where it already goes, its guard stays.
        let noted = retarget(root, "b", ("note/c", None), " It is the title's. ").unwrap();
        let noted = noted.unwrap();
        assert_eq!(noted.diff, "It is the title's.\ntitle: A");
        assert_eq!(noted.proposal.base_version, Some(3));
        assert_eq!(take(root, "a").unwrap().unwrap().id, "a");
        assert_eq!(take(root, "a").unwrap(), None);
        // A run's entries go with its undone task; none is no rewrite.
        let mut other = entry("o");
        other.run = "r2".to_owned();
        append(root, &other).unwrap();
        assert_eq!(forget_run(root, "r9").unwrap(), 0);
        assert_eq!(forget_run(root, "r2").unwrap(), 1);
        let left: Vec<String> = read(root).unwrap().into_iter().map(|e| e.id).collect();
        assert_eq!(left, ["b"]);
    }

    #[test]
    fn only_a_change_to_one_item_is_pointed_elsewhere() {
        let mut link = Mutation::AddLink {
            from: "a/1".to_owned(),
            link: "l".to_owned(),
            to: "b/1".to_owned(),
        };
        *subject_mut(&mut link).unwrap() = "a/2".to_owned();
        assert_eq!(link.subject(), "a/2");
        let item = || "a/1".to_owned();
        let layer = panel_spec::slice::EditLayer {
            id: "l".to_owned(),
            kind: panel_spec::slice::LayerKind::Strokes,
            payload: json!({}),
            visible: true,
        };
        let others = [
            Mutation::RemoveLink {
                from: item(),
                link: "l".to_owned(),
                to: "b/1".to_owned(),
            },
            Mutation::SetAsset {
                item: item(),
                slot: "s".to_owned(),
                path: "p.png".to_owned(),
            },
            Mutation::DeleteItem { item: item() },
            Mutation::Annotate {
                item: item(),
                note: "n".to_owned(),
                region: None,
            },
            Mutation::AddEditLayer {
                item: item(),
                slot: "s".to_owned(),
                layer,
            },
        ];
        for mut other in others {
            *subject_mut(&mut other).unwrap() = "a/2".to_owned();
            assert_eq!(other.subject(), "a/2");
        }
        let mut create = Mutation::CreateItem {
            kind: "note".to_owned(),
            id: None,
            fields: serde_json::Map::new(),
        };
        assert_eq!(subject_mut(&mut create), None);
    }

    #[test]
    fn entries_added_and_taken_at_once_are_all_kept_or_taken_once() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        for n in 0..20 {
            append(&root, &entry(&format!("old{n}"))).unwrap();
        }
        let adding = {
            let root = root.clone();
            std::thread::spawn(move || {
                for n in 0..20 {
                    append(&root, &entry(&format!("new{n}"))).unwrap();
                }
            })
        };
        let taking: Vec<_> = (0..2)
            .map(|_| {
                let root = root.clone();
                std::thread::spawn(move || {
                    (0..20)
                        .filter(|n| take(&root, &format!("old{n}")).unwrap().is_some())
                        .count()
                })
            })
            .collect();
        adding.join().unwrap();
        let taken: usize = taking.into_iter().map(|t| t.join().unwrap()).sum();
        assert_eq!(taken, 20, "each taken once");
        let left: Vec<String> = read(&root).unwrap().into_iter().map(|e| e.id).collect();
        assert_eq!(left.len(), 20, "every new one kept: {left:?}");
        assert!(left.iter().all(|id| id.starts_with("new")));
    }

    #[test]
    fn an_unreadable_inbox_says_so() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(inbox_path(dir.path())).unwrap();
        assert!(read(dir.path()).is_err());
        assert!(take(dir.path(), "a").is_err());
        assert!(forget_run(dir.path(), "r1").is_err());
        assert!(retarget(dir.path(), "a", ("b", None), "").is_err());
        assert!(append(dir.path(), &entry("a")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn an_unwritable_inbox_keeps_what_it_has() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        append(root, &entry("a")).unwrap();
        // A folder its temporary file can't be made in fails the rewrite.
        let local = root.join(".polywright/local");
        std::fs::set_permissions(&local, std::fs::Permissions::from_mode(0o555)).unwrap();
        let taken = take(root, "a");
        let moved = retarget(root, "a", ("b", None), "");
        let forgotten = forget_run(root, "r1");
        std::fs::set_permissions(&local, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(taken.is_err());
        assert!(moved.is_err());
        assert!(forgotten.is_err());
    }
}

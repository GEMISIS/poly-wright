//! The outputs inbox: an agent run's broad or judgment placements, waiting
//! for the user to accept, retarget or reject them, kept on this machine in
//! `.polywright/local/inbox.jsonl`, one [`InboxEntry`] per line.
//!
//! A run's specific-target outputs land directly; only the ones whose
//! place needs a judgment come here (the agent loop writes them). Accepting
//! one applies its proposal through the store; rejecting one drops it.

use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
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
    pub created: DateTime<Utc>,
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
    let mut entries = read(root)?;
    let Some(at) = entries.iter().position(|entry| entry.id == id) else {
        return Ok(None);
    };
    let taken = entries.remove(at);
    rewrite(root, &entries)?;
    Ok(Some(taken))
}

/// Point the entry `id` at `target`: the entry as it is now, or `None` when
/// there is none by that id.
///
/// # Errors
///
/// When the file can't be read or written.
pub fn retarget(root: &Path, id: &str, target: &str) -> io::Result<Option<InboxEntry>> {
    let mut entries = read(root)?;
    let Some(entry) = entries.iter_mut().find(|entry| entry.id == id) else {
        return Ok(None);
    };
    entry.target = Some(target.to_owned());
    let changed = entry.clone();
    rewrite(root, &entries)?;
    Ok(Some(changed))
}

/// Put `why` (the Project Agent's reason for its target) at the head of
/// the entry `id`'s diff: the entry as it is now, or `None` when there is
/// none by that id.
///
/// # Errors
///
/// When the file can't be read or written.
pub fn annotate(root: &Path, id: &str, why: &str) -> io::Result<Option<InboxEntry>> {
    let mut entries = read(root)?;
    let Some(entry) = entries.iter_mut().find(|entry| entry.id == id) else {
        return Ok(None);
    };
    entry.diff = format!("{why}\n{}", entry.diff);
    let changed = entry.clone();
    rewrite(root, &entries)?;
    Ok(Some(changed))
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
            created: Utc::now(),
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
        let moved = retarget(root, "b", "note/c").unwrap().unwrap();
        assert_eq!(moved.target.as_deref(), Some("note/c"));
        assert_eq!(read(root).unwrap()[1].target.as_deref(), Some("note/c"));
        assert_eq!(retarget(root, "zz", "note/c").unwrap(), None);
        let noted = annotate(root, "b", "It is the title's.").unwrap().unwrap();
        assert_eq!(noted.diff, "It is the title's.\ntitle: A");
        assert_eq!(annotate(root, "zz", "x").unwrap(), None);
        assert_eq!(take(root, "a").unwrap().unwrap().id, "a");
        assert_eq!(take(root, "a").unwrap(), None);
        let left: Vec<String> = read(root).unwrap().into_iter().map(|e| e.id).collect();
        assert_eq!(left, ["b"]);
    }

    #[test]
    fn an_unreadable_inbox_says_so() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(inbox_path(dir.path())).unwrap();
        assert!(read(dir.path()).is_err());
        assert!(take(dir.path(), "a").is_err());
        assert!(retarget(dir.path(), "a", "b").is_err());
        assert!(annotate(dir.path(), "a", "b").is_err());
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
        let moved = retarget(root, "a", "b");
        let noted = annotate(root, "a", "b");
        std::fs::set_permissions(&local, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(taken.is_err());
        assert!(moved.is_err());
        assert!(noted.is_err());
    }
}

//! Agent versions: the last [`KEEP`] states of each project agent's file,
//! kept on this machine so a change made on its page can be undone, and
//! the agent put back as PolyWright designed it.
//!
//! ```text
//! .polywright/local/agent-versions/<id>/
//!   000003.json   when, who and why, and the agent file's text then
//! ```
//!
//! A version is the whole of the agent's file after a change: the file is
//! small, so each version holds it, written at once
//! ([`crate::files::write_atomic`]) so a reader never sees half of one.
//! The newest version PolyWright designed is kept however many come after
//! it, so the agent can always go back to it. `.polywright/local/` is git
//! ignored and landing never touches it.

use std::io;
use std::path::{Path, PathBuf};

use crate::clock::Timestamp;
use serde::{Deserialize, Serialize};

use crate::files::write_atomic;
use crate::project::MARKER_DIR;

/// The folder the versions live in, relative to `.polywright/`.
pub const VERSIONS_DIR: &str = "local/agent-versions";

/// How many versions of each agent are kept, besides the one PolyWright
/// designed.
pub const KEEP: usize = 20;

/// Who made an agent the way a version keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentChange {
    /// PolyWright designed it, through the agent creator.
    Designed,
    /// The user, on its page.
    You,
    /// A state no version recorded: a change by hand, or a `git pull`.
    Earlier,
}

impl AgentChange {
    /// Who, in words.
    pub fn words(self) -> &'static str {
        match self {
            Self::Designed => "PolyWright designed it",
            Self::You => "You",
            Self::Earlier => "Changed outside PolyWright",
        }
    }
}

/// One kept version of an agent, without its text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentVersion {
    /// Its number: each agent's versions count up from 1.
    pub seq: u64,
    /// When it was kept.
    pub at: Timestamp,
    /// Who made the change.
    pub by: AgentChange,
    /// What changed, in a few words.
    pub summary: String,
}

/// A version as its file holds it: the version, and the agent's file then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    /// The version.
    #[serde(flatten)]
    version: AgentVersion,
    /// The agent's file's text.
    text: String,
}

/// The folder of the agent `id`'s versions in the project at `root`.
pub fn versions_dir(root: &Path, id: &str) -> PathBuf {
    root.join(MARKER_DIR).join(VERSIONS_DIR).join(id)
}

/// A version's file name: its number, zero-padded.
fn file_name(seq: u64) -> String {
    format!("{seq:06}.json")
}

/// Every version of the agent `id` that reads, newest first.
fn kept(root: &Path, id: &str) -> Vec<Kept> {
    let mut found: Vec<Kept> = std::fs::read_dir(versions_dir(root, id))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let text = std::fs::read_to_string(entry.path()).ok()?;
            serde_json::from_str(&text).ok()
        })
        .collect();
    found.sort_by_key(|kept: &Kept| std::cmp::Reverse(kept.version.seq));
    found
}

/// The agent `id`'s versions, newest first. A version whose file can't be
/// read is passed over.
pub fn list(root: &Path, id: &str) -> Vec<AgentVersion> {
    kept(root, id)
        .into_iter()
        .map(|kept| kept.version)
        .collect()
}

/// The agent's file as version `seq` of the agent `id` kept it, or `None`
/// when there is no such version.
pub fn load(root: &Path, id: &str, seq: u64) -> Option<String> {
    let path = versions_dir(root, id).join(file_name(seq));
    let kept: Kept = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    Some(kept.text)
}

/// The newest version PolyWright designed of the agent `id`, if one is
/// kept.
pub fn designed(versions: &[AgentVersion]) -> Option<&AgentVersion> {
    versions
        .iter()
        .find(|version| version.by == AgentChange::Designed)
}

/// Keep `text`, the agent `id`'s file, as its newest version, made by `by`
/// and saying `summary`, unless the newest version holds that text
/// already: then `Ok(None)`. Only the newest [`KEEP`] versions stay, and
/// the newest one PolyWright designed.
///
/// # Errors
///
/// Any error writing the version.
pub fn record(
    root: &Path,
    id: &str,
    text: &str,
    by: AgentChange,
    summary: &str,
) -> io::Result<Option<AgentVersion>> {
    let all = kept(root, id);
    if all.first().is_some_and(|newest| newest.text == text) {
        return Ok(None);
    }
    let version = AgentVersion {
        seq: all.first().map_or(1, |newest| newest.version.seq + 1),
        at: Timestamp::now(),
        by,
        summary: summary.to_string(),
    };
    let new = Kept {
        version: version.clone(),
        text: text.to_string(),
    };
    let dir = versions_dir(root, id);
    let json = serde_json::to_string_pretty(&new).expect("a version is JSON");
    write_atomic(&dir.join(file_name(version.seq)), json.as_bytes())?;
    let mut versions: Vec<AgentVersion> = vec![version.clone()];
    versions.extend(all.into_iter().map(|kept| kept.version));
    let designed = designed(&versions).map(|kept| kept.seq);
    for old in versions.iter().skip(KEEP) {
        if Some(old.seq) != designed {
            // One left behind is passed over by the next list.
            let _ = std::fs::remove_file(dir.join(file_name(old.seq)));
        }
    }
    Ok(Some(version))
}

#[cfg(test)]
mod tests;

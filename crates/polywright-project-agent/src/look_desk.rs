//! The look desk: how a builder's own check gets its panel's screenshot
//! judged before the builder submits, so the critique never races the run.
//!
//! The check ([`crate::panel_check`]) runs in its own process, started by
//! Leviath, with no window to draw in and no Muse to ask. PolyWright's
//! service has both, and already reads the builder's workspace every few
//! seconds while it builds. So they meet there, in [`LOOK_DIR`]:
//!
//! 1. Once a submitted panel checks clean and works when used, the
//!    submission's check (never a builder's own check as it works) leaves a
//!    request, `<id>.request.json`, naming the panel file's hash
//!    ([`panel_hash`]), and waits up to [`LOOK_WAIT`] for its verdict.
//! 2. The service picks the request up ([`requests`]), draws the panel and
//!    asks Muse ([`crate::panel_look`]), within [`LOOK_BUDGET_MS`], and
//!    leaves the verdict, `<id>.verdict.json`, for that hash
//!    ([`write_verdict`]). Without a camera it says at once that the look
//!    can't be judged.
//! 3. The check answers with the verdict: a panel whose look has a blocking
//!    finding is refused, and its builder fixes it in the same turn, with
//!    its context, and submits again. Polish alone never refuses one: it is
//!    kept with the panel once it lands ([`LookVerdict::polish_notes`]).
//!    A check of the same file later says the same, without asking again
//!    ([`verdict_on`]), so what the check last said of it keeps the
//!    findings for whoever finishes it.
//!
//! Each panel is judged once per build: a check of a panel already judged
//! (under any hash) asks nothing more, so a repair costs one more check and
//! never another critique. The same file always gets the same answer, as a
//! validator tool must give. A verdict that doesn't come in time is written
//! by the check itself as [`Judged::Unjudged`], so the wait happens once.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use leviath_core::mime::sha256_hex;
use serde::{Deserialize, Serialize};

/// Where, in a panel builder's workspace, looks are asked for and answered.
pub(crate) const LOOK_DIR: &str = ".polywright/local/panel-check/look";

/// How long a check waits for its panel's verdict: within the two minutes
/// Leviath gives an MCP call, with room for the check itself.
pub const LOOK_WAIT: Duration = Duration::from_secs(95);

/// How often a waiting check looks for its verdict.
pub const LOOK_POLL: Duration = Duration::from_millis(500);

/// How long the service may spend on one look, drawing and asking Muse, in
/// milliseconds: less than [`LOOK_WAIT`], less the service's own polling
/// interval.
pub(crate) const LOOK_BUDGET_MS: u64 = 80_000;

/// A check's request for a look at a panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LookRequest {
    /// The hash of the panel file it checked ([`panel_hash`]).
    pub(crate) hash: String,
    /// The title the builder will submit.
    pub(crate) title: String,
    /// The description the builder will submit.
    #[serde(default)]
    pub(crate) description: String,
}

/// What came of a look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Judged {
    /// It looks right.
    Good,
    /// It needs work: its problems say what.
    Repair,
    /// It couldn't be judged: no camera, no answer, or no time.
    Unjudged,
}

/// The verdict on one panel file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LookVerdict {
    /// The hash of the panel file it judged.
    pub(crate) hash: String,
    /// What came of it.
    pub(crate) judged: Judged,
    /// What blocks it, each in a sentence with what to change: a verdict
    /// with any is a repair.
    #[serde(default)]
    pub(crate) problems: Vec<String>,
    /// What would only polish it, each in a sentence with what to change:
    /// never a reason to refuse it, kept with it for a later pass.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) polish: Vec<String>,
    /// In a sentence.
    #[serde(default)]
    pub(crate) summary: String,
}

impl LookVerdict {
    /// A verdict on `hash` that couldn't be judged, saying `why`.
    pub(crate) fn unjudged(hash: &str, why: &str) -> Self {
        Self {
            hash: hash.to_string(),
            judged: Judged::Unjudged,
            problems: Vec::new(),
            polish: Vec::new(),
            summary: why.to_string(),
        }
    }

    /// What the check tells the builder about a panel `id` whose look
    /// needs work: what blocks it, then what would polish it, which is
    /// never required. `None` when nothing blocks it.
    pub(crate) fn repair_text(&self, id: &str) -> Option<String> {
        if self.judged != Judged::Repair {
            return None;
        }
        let problems: Vec<String> = self.problems.iter().map(|p| format!("- {p}")).collect();
        let polish = match self.polish.is_empty() {
            true => String::new(),
            false => format!("\n{POLISH_TOO}\n{}", listed(&self.polish)),
        };
        Some(format!(
            "{id}: Not clean yet: it works, but PolyWright drew it and its screenshot needs \
             work: {}\n{}{polish}\nFix what blocks it, keeping what works, then check it \
             again. Its screenshots are .polywright/local/panel-previews/{id}.png (with \
             items) and {id}-empty.png (empty), in the project.",
            self.summary.trim(),
            problems.join("\n")
        ))
    }

    /// What would polish the panel it judged, when nothing blocks it: what
    /// is kept with the panel once it is accepted.
    pub(crate) fn polish_notes(&self) -> &[String] {
        match self.judged {
            Judged::Good => &self.polish,
            Judged::Repair | Judged::Unjudged => &[],
        }
    }
}

/// What a repair says before the polish it may also do.
pub(crate) const POLISH_TOO: &str = "Polish, which doesn't hold it back (do it only if it \
    costs nothing more):";

/// `notes`, one per line, each after "- ".
fn listed(notes: &[String]) -> String {
    let lines: Vec<String> = notes.iter().map(|note| format!("- {note}")).collect();
    lines.join("\n")
}

/// The verdict left on the panel `id` in the workspace at `work` for the
/// file whose text is `text`, if one was: what the check says again of
/// that very file, without asking for another look.
pub(crate) fn verdict_on(work: &Path, id: &str, text: &str) -> Option<LookVerdict> {
    let hash = panel_hash(text);
    read_verdict(work, id).filter(|known| known.hash == hash)
}

/// What a waiting check learned about its panel's look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Looked {
    /// No look was asked for: none is wanted, or the panel was judged once
    /// already in this build.
    Skipped,
    /// The verdict on this file.
    Verdict(LookVerdict),
}

/// The hash a panel file's `text` is known by.
pub(crate) fn panel_hash(text: &str) -> String {
    sha256_hex(text.as_bytes())
}

/// The file in the workspace at `work` for panel `id`, ending `suffix`.
fn desk_file(work: &Path, id: &str, suffix: &str) -> PathBuf {
    work.join(LOOK_DIR).join(format!("{id}.{suffix}.json"))
}

/// The verdict left for panel `id` in the workspace at `work`, if any.
pub(crate) fn read_verdict(work: &Path, id: &str) -> Option<LookVerdict> {
    let text = std::fs::read_to_string(desk_file(work, id, "verdict")).ok()?;
    serde_json::from_str(&text).ok()
}

/// Leave `verdict` on panel `id` in the workspace at `work`, and take its
/// request away. One that can't be written is only logged: the check then
/// stops waiting at [`LOOK_WAIT`].
pub(crate) fn write_verdict(work: &Path, id: &str, verdict: &LookVerdict) {
    let file = desk_file(work, id, "verdict");
    let text = serde_json::to_string_pretty(verdict).expect("a verdict is JSON");
    let written =
        std::fs::create_dir_all(work.join(LOOK_DIR)).and_then(|()| std::fs::write(&file, text));
    if let Err(error) = written {
        tracing::warn!(panel = %id, %error, "a panel's look verdict could not be written");
    }
    let _ = std::fs::remove_file(desk_file(work, id, "request"));
}

/// The looks asked for in the workspace at `work`, by panel id, that no
/// verdict answers yet.
pub(crate) fn requests(work: &Path) -> Vec<(String, LookRequest)> {
    let entries = std::fs::read_dir(work.join(LOOK_DIR)).into_iter().flatten();
    let mut asked: Vec<(String, LookRequest)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let id = name.strip_suffix(".request.json")?.to_string();
            let text = std::fs::read_to_string(entry.path()).ok()?;
            let request: LookRequest = serde_json::from_str(&text).ok()?;
            let answered = read_verdict(work, &id).is_some_and(|known| known.hash == request.hash);
            (!answered).then_some((id, request))
        })
        .collect();
    asked.sort_by(|a, b| a.0.cmp(&b.0));
    asked
}

/// Have the service look at panel `id`, whose file in the workspace at
/// `work` hashes to `request.hash`, and wait up to `wait` for the verdict,
/// reading every `poll`. A `wait` of zero asks for no look. A panel judged
/// once already in this build, under another hash, is not looked at again.
pub(crate) fn ask(
    work: &Path,
    id: &str,
    request: &LookRequest,
    wait: Duration,
    poll: Duration,
) -> Looked {
    if wait.is_zero() {
        return Looked::Skipped;
    }
    match read_verdict(work, id) {
        Some(known) if known.hash == request.hash => return Looked::Verdict(known),
        Some(_) => return Looked::Skipped,
        None => {}
    }
    let file = desk_file(work, id, "request");
    let text = serde_json::to_string_pretty(request).expect("a request is JSON");
    let asked =
        std::fs::create_dir_all(work.join(LOOK_DIR)).and_then(|()| std::fs::write(&file, text));
    if asked.is_err() {
        return Looked::Skipped;
    }
    let started = Instant::now();
    loop {
        if let Some(known) = read_verdict(work, id).filter(|known| known.hash == request.hash) {
            return Looked::Verdict(known);
        }
        if started.elapsed() >= wait {
            let late = LookVerdict::unjudged(&request.hash, "its look wasn't judged in time");
            write_verdict(work, id, &late);
            return Looked::Verdict(late);
        }
        std::thread::sleep(poll);
    }
}

#[cfg(test)]
mod tests;

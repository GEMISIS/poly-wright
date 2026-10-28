//! The look desk: how a panel designer's writer gets its panel's
//! screenshot judged before it submits, so the critique never races the run.
//!
//! The writer's `look_panel` runs in the context tools' own process
//! ([`crate::context_mcp`]), started by Leviath, with no window to draw in
//! and no Muse to ask. PolyWright's service has both, and reads the run's
//! copy of the project every few seconds while it runs
//! ([`crate::designer`]). So they meet there, in [`LOOK_DIR`]:
//!
//! 1. `look_panel` leaves a request, `<id>.request.json`, naming the panel
//!    file's hash ([`panel_hash`]), and waits up to [`LOOK_WAIT`] for its
//!    verdict.
//! 2. The service picks the request up ([`requests`]), draws the panel and
//!    asks Muse ([`crate::panel_look`]), within [`LOOK_BUDGET_MS`], and
//!    leaves the verdict, `<id>.verdict.json`, for that hash
//!    ([`write_verdict`]). Without a camera it says at once that the look
//!    can't be judged.
//! 3. The tool answers with the verdict: what blocks the panel, which its
//!    writer fixes once, and what would only polish it, which is kept with
//!    the panel once it lands ([`LookVerdict::polish_notes`]).
//!
//! Each panel is judged once per run: a look at a panel already judged
//! (under any hash) asks nothing more, so a fix costs one more write and
//! never another critique. A verdict that doesn't come in time is written
//! by the tool itself as [`Judged::Unjudged`], so the wait happens once.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use leviath_core::mime::sha256_hex;
use serde::{Deserialize, Serialize};

/// Where, in a panel designer's copy of the project, looks are asked for
/// and answered.
pub(crate) const LOOK_DIR: &str = ".polywright/local/panel-check/look";

/// How long `look_panel` waits for its panel's verdict: within the two
/// minutes Leviath gives an MCP call.
pub const LOOK_WAIT: Duration = Duration::from_secs(95);

/// How often a waiting look reads for its verdict.
pub const LOOK_POLL: Duration = Duration::from_millis(500);

/// How long the service may spend on one look, drawing and asking Muse, in
/// milliseconds: less than [`LOOK_WAIT`], less the service's own polling
/// interval.
pub(crate) const LOOK_BUDGET_MS: u64 = 80_000;

/// A writer's request for a look at a panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LookRequest {
    /// The hash of the panel file to judge ([`panel_hash`]).
    pub(crate) hash: String,
    /// The panel's title.
    pub(crate) title: String,
    /// The panel's description.
    #[serde(default)]
    pub(crate) description: String,
    /// What the panel is for, from the writer's brief.
    #[serde(default)]
    pub(crate) brief: String,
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

/// How a verdict that couldn't be judged starts, before why.
pub(crate) const UNJUDGED: &str = "couldn't judge: ";

impl LookVerdict {
    /// A verdict on `hash` that couldn't be judged, saying `why`:
    /// `couldn't judge: <why>`.
    pub(crate) fn unjudged(hash: &str, why: &str) -> Self {
        Self {
            hash: hash.to_string(),
            judged: Judged::Unjudged,
            problems: Vec::new(),
            polish: Vec::new(),
            summary: format!("{UNJUDGED}{why}"),
        }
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

/// What blocks the panel `id` in the workspace at `work` that its writer
/// has not repaired: the problems of a [repair](Judged::Repair) verdict on
/// the very file the panel is now, `text`. `None` when its look found
/// nothing blocking, or the panel was written again since.
pub(crate) fn unrepaired(work: &Path, id: &str, text: &str) -> Option<Vec<String>> {
    let verdict = read_verdict(work, id)?;
    (verdict.judged == Judged::Repair && verdict.hash == panel_hash(text))
        .then_some(verdict.problems)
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

/// The file in the workspace at `work` for panel `id`, ending `suffix`;
/// `None` for an id that is no panel's, which could name a file outside
/// the look desk.
fn desk_file(work: &Path, id: &str, suffix: &str) -> Option<PathBuf> {
    polywright_core::panel::valid_panel_id(id)
        .then(|| work.join(LOOK_DIR).join(format!("{id}.{suffix}.json")))
}

/// The verdict left for panel `id` in the workspace at `work`, if any.
pub(crate) fn read_verdict(work: &Path, id: &str) -> Option<LookVerdict> {
    let text = std::fs::read_to_string(desk_file(work, id, "verdict")?).ok()?;
    serde_json::from_str(&text).ok()
}

/// Leave `verdict` on panel `id` in the workspace at `work`, and take its
/// request away. One that can't be written is only logged: the check then
/// stops waiting at [`LOOK_WAIT`].
pub(crate) fn write_verdict(work: &Path, id: &str, verdict: &LookVerdict) {
    let (Some(file), Some(request)) = (
        desk_file(work, id, "verdict"),
        desk_file(work, id, "request"),
    ) else {
        return tracing::warn!(panel = %id, "a look verdict for no panel's id was not written");
    };
    let text = serde_json::to_string_pretty(verdict).expect("a verdict is JSON");
    let written =
        std::fs::create_dir_all(work.join(LOOK_DIR)).and_then(|()| std::fs::write(&file, text));
    if let Err(error) = written {
        tracing::warn!(panel = %id, %error, "a panel's look verdict could not be written");
    }
    let _ = std::fs::remove_file(request);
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
    let Some(file) = desk_file(work, id, "request") else {
        return Looked::Skipped;
    };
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

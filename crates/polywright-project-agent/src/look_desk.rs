//! The look desk: how a panel designer's writer gets its panel's
//! screenshot judged before it submits, so the critique never races the run.
//!
//! The writer's `look_panel` runs in the context tools' own process
//! ([`crate::context_mcp`]), started by Leviath, with no window to draw in
//! and no vision model to ask. PolyWright's service has both, and reads the run's
//! copy of the project every few seconds while it runs
//! ([`crate::designer`]). So they meet there, in [`LOOK_DIR`]:
//!
//! 1. `look_panel` leaves a request, `<id>.request.json`, naming the panel
//!    file's hash ([`panel_hash`]), and waits up to [`LOOK_WAIT`] for its
//!    verdict.
//! 2. The service picks the request up ([`requests`]), draws the panel and
//!    asks the vision model ([`crate::panel_look`]), within [`LOOK_BUDGET_MS`], and
//!    leaves the verdict, `<id>.verdict.json`, for that hash
//!    ([`write_verdict`]). Without a camera it says at once that the look
//!    can't be judged.
//! 3. The tool answers with the verdict: what blocks the panel, which its
//!    writer fixes, and what would only polish it, which is kept with
//!    the panel once it lands ([`LookVerdict::polish_notes`]).
//!
//! Each panel is looked at most [`MOST_LOOKS`] times a run: once, and,
//! while a look found something blocking, once more after the writer
//! rewrote it, told what it was to fix ([`LookRequest::repairing`]). A
//! panel counts as repaired only when a later look finds nothing
//! blocking ([`unrepaired`]): written again is not repaired. Live run 12's
//! writers had one repair round: two panels' second looks still found
//! problems their writers then fixed, and nothing looked again. Any other look
//! at a panel already judged asks nothing more. A verdict that doesn't come
//! in time is written by the tool itself as [`Judged::Unjudged`], so the
//! wait happens once.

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

/// How long the service may spend on one look, drawing and asking the vision model, in
/// milliseconds: less than [`LOOK_WAIT`], less the service's own polling
/// interval.
pub(crate) const LOOK_BUDGET_MS: u64 = 80_000;

/// How long a look past its budget waits for the vision model's call it
/// stopped to end, in milliseconds, so what the call cost is counted; past
/// it the look gives up on the call, counted as made at an unknown cost.
/// The budget and this, and the service's polling, stay within
/// [`LOOK_WAIT`].
pub(crate) const LOOK_GRACE_MS: u64 = 5_000;

/// The most looks one panel gets in a run: its look, and up to two more,
/// each after its writer repaired what the look before found blocking.
pub(crate) const MOST_LOOKS: u32 = 3;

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
    /// Which look this is: 1, or 2 for the one after a repair.
    #[serde(default)]
    pub(crate) round: u32,
    /// What the look before found blocking, which this panel was written
    /// again to fix: empty on a first look.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) repairing: Vec<LookFinding>,
}

/// What a finding asks the panel's writer to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Action {
    /// Bind the component to other items, or another item.
    BindItem,
    /// Bind the component to a file.
    BindFile,
    /// Set or change one of its props.
    SetProp,
    /// Put a controller pack on it.
    AddPack,
    /// Add a component the panel lacks.
    AddComponent,
    /// Move, regroup or resize what is there.
    Rearrange,
    /// Change words: a title, a label.
    Reword,
}

impl Action {
    /// Every action, as a critique spells it.
    pub(crate) const NAMES: [&'static str; 7] = [
        "bind_item",
        "bind_file",
        "set_prop",
        "add_pack",
        "add_component",
        "rearrange",
        "reword",
    ];
}

/// One thing a look found, in the fields its writer acts on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LookFinding {
    /// The component it is about, by its slot (`header` for the header's),
    /// or `panel` for the whole panel.
    pub(crate) component: String,
    /// What it asks for.
    pub(crate) action: Action,
    /// The pack it asks for, when it asks to add one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) pack: Option<String>,
    /// What is wrong, as a user would notice it.
    pub(crate) problem: String,
    /// What to change, and to what.
    pub(crate) fix: String,
    /// Why it can't be done as asked, when PolyWright knows it can't: then
    /// it is kept as polish, never a reason to send the panel back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) not_doable: Option<String>,
}

impl LookFinding {
    /// It in a line: the component, the problem and the fix, and why it
    /// can't be done when it can't.
    pub(crate) fn said(&self) -> String {
        let fix = format!(
            "`{}`: {} Fix: {}",
            self.component,
            self.problem.trim(),
            self.fix.trim()
        );
        match &self.not_doable {
            Some(why) => format!("{fix} (not doable as asked: {why})"),
            None => fix,
        }
    }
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
    /// What blocks it, each with what to change: a verdict with any is a
    /// repair.
    #[serde(default)]
    pub(crate) problems: Vec<LookFinding>,
    /// What would only polish it, each with what to change: never a reason
    /// to refuse it, kept with it for a later pass.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) polish: Vec<LookFinding>,
    /// In a sentence.
    #[serde(default)]
    pub(crate) summary: String,
    /// Which look it is ([`LookRequest::round`]).
    #[serde(default)]
    pub(crate) round: u32,
    /// What the look before found blocking, which this one checked again
    /// ([`LookRequest::repairing`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) repairing: Vec<LookFinding>,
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
            round: 0,
            repairing: Vec::new(),
        }
    }

    /// It as the answer to `request`: its round, and what that look was
    /// to check again.
    pub(crate) fn answering(mut self, request: &LookRequest) -> Self {
        self.round = request.round;
        self.repairing.clone_from(&request.repairing);
        self
    }

    /// What would polish the panel it judged, when nothing blocks it: what
    /// is kept with the panel once it is accepted.
    pub(crate) fn polish_notes(&self) -> &[LookFinding] {
        match self.judged {
            Judged::Good => &self.polish,
            Judged::Repair | Judged::Unjudged => &[],
        }
    }
}

/// What blocks the panel `id` in the workspace at `work` that is not
/// known to be repaired: the problems of its last look when that found
/// any, whatever was written since (a rewrite no look checked is not known
/// to fix them); what its first look found when the look after its repair
/// couldn't judge it. `None` when its last look found nothing blocking, or
/// it had none.
pub(crate) fn unrepaired(work: &Path, id: &str) -> Option<Vec<LookFinding>> {
    read_verdict(work, id).and_then(|verdict| verdict.left())
}

impl LookVerdict {
    /// What it leaves blocking, not known to be repaired
    /// ([`unrepaired`]).
    pub(crate) fn left(&self) -> Option<Vec<LookFinding>> {
        match self.judged {
            Judged::Repair => Some(self.problems.clone()),
            Judged::Unjudged if !self.repairing.is_empty() => Some(self.repairing.clone()),
            Judged::Good | Judged::Unjudged => None,
        }
    }
}

/// How the looks leave a panel as it was finally written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Standing {
    /// Nothing they found blocking is left, or none looked.
    Clear,
    /// A look at it as it was finally written found these blocking.
    Unrepaired(Vec<LookFinding>),
    /// Written again after its last look found these blocking, or the look
    /// after its repair couldn't judge it: not looked at again after its
    /// last change, so not known either way (live run 9's designer fixed
    /// its panels in a last write, after its looks ran out).
    Unlooked(Vec<LookFinding>),
}

/// How the looks at panel `id` in the workspace at `work` leave it as
/// finally written, known by `key` (its spec and the documents it binds,
/// [`crate::run_docs::RunDocs::look_key`]): unrepaired only when a look at
/// that very panel found it blocked.
pub(crate) fn standing(work: &Path, id: &str, key: &str) -> Standing {
    let Some(verdict) = read_verdict(work, id) else {
        return Standing::Clear;
    };
    match verdict.left() {
        None => Standing::Clear,
        Some(left) if verdict.judged == Judged::Repair && verdict.hash == key => {
            Standing::Unrepaired(left)
        }
        Some(left) => Standing::Unlooked(left),
    }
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

/// Leave `verdict` on panel `id` in the workspace at `work`, its request
/// taken away first: a look asked again once the verdict is seen is never
/// the one taken away. One that can't be written is only logged: the
/// check then stops waiting at [`LOOK_WAIT`].
pub(crate) fn write_verdict(work: &Path, id: &str, verdict: &LookVerdict) {
    let (Some(file), Some(request)) = (
        desk_file(work, id, "verdict"),
        desk_file(work, id, "request"),
    ) else {
        return tracing::warn!(panel = %id, "a look verdict for no panel's id was not written");
    };
    let _ = std::fs::remove_file(request);
    let text = serde_json::to_string_pretty(verdict).expect("a verdict is JSON");
    let written =
        std::fs::create_dir_all(work.join(LOOK_DIR)).and_then(|()| std::fs::write(&file, text));
    if let Err(error) = written {
        tracing::warn!(panel = %id, %error, "a panel's look verdict could not be written");
    }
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
/// already in this build, under another hash, is looked at once more when
/// that look found it blocked (told what to check again), and never after.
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
    let mut request = request.clone();
    match read_verdict(work, id) {
        Some(known) if known.hash == request.hash => return Looked::Verdict(known),
        Some(known) if known.judged == Judged::Repair && known.round.max(1) < MOST_LOOKS => {
            request.round = known.round.max(1) + 1;
            request.repairing = known.problems;
        }
        Some(_) => return Looked::Skipped,
        None => request.round = 1,
    }
    let request = &request;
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
            let late = LookVerdict::unjudged(&request.hash, "its look wasn't judged in time")
                .answering(request);
            write_verdict(work, id, &late);
            return Looked::Verdict(late);
        }
        std::thread::sleep(poll);
    }
}

#[cfg(test)]
pub(crate) mod tests;

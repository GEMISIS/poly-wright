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
//! blocking ([`LookVerdict::left`]): written again is not repaired. Live run 12's
//! writers had one repair round: two panels' second looks still found
//! problems their writers then fixed, and nothing looked again. Any other look
//! at a panel already judged asks nothing more. A verdict that doesn't come
//! in time is written by the tool itself as [`Judged::Unjudged`], so the
//! wait happens once.
//!
//! A panel written again after a look that found something blocking,
//! while looks remain, is owed one more ([`owed`]). When its writer submits
//! without it, PolyWright takes it as the panel lands, through the same
//! desk ([`place`], [`wait_for`]), so the look never rests on the writer asking
//! (live run 10's writer submitted instead).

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

impl LookRequest {
    /// A look, for `brief`, at the panel whose file in the workspace at
    /// `work` reads `text`: known by its look key (its spec and the
    /// documents it binds, [`crate::run_docs::RunDocs::look_key`]), with
    /// its title and description, its round and what it is to check again
    /// left for [`place`] to say. Why not, when `text` is no panel.
    pub(crate) fn for_file(work: &Path, text: &str, brief: String) -> Result<Self, String> {
        let file = polywright_core::panel::from_text(text).map_err(|error| error.to_string())?;
        Ok(Self {
            hash: crate::run_docs::RunDocs::new(work).look_key(text),
            title: file.title,
            description: file.description,
            brief,
            round: 0,
            repairing: Vec::new(),
        })
    }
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
    /// What the panel is for, as the look was told it
    /// ([`LookRequest::brief`]): the look owed when the panel lands is told
    /// it again ([`owed`]).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) brief: String,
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
            brief: String::new(),
        }
    }

    /// It as the answer to `request`: its round, what that look was to
    /// check again, and what the panel is for.
    pub(crate) fn answering(mut self, request: &LookRequest) -> Self {
        self.round = request.round;
        self.repairing.clone_from(&request.repairing);
        self.brief.clone_from(&request.brief);
        self
    }

    /// Whether the panel it judged may be looked at once more when it is
    /// written again: the look judged it, and looks remain ([`MOST_LOOKS`]).
    /// One that found it good is looked at again too: a file changed after
    /// its look passed is not known to be the panel that passed.
    pub(crate) fn looks_left(&self) -> bool {
        self.judged != Judged::Unjudged && self.round.max(1) < MOST_LOOKS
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

impl LookVerdict {
    /// What it leaves blocking that is not known to be repaired: its
    /// problems when it found any, whatever was written since (a rewrite no
    /// look checked is not known to fix them); what the look before it
    /// found when it was the look after a repair and couldn't judge it.
    /// `None` when it found nothing blocking.
    pub(crate) fn left(&self) -> Option<Vec<LookFinding>> {
        match self.judged {
            Judged::Repair => Some(self.problems.clone()),
            Judged::Unjudged if !self.repairing.is_empty() => Some(self.repairing.clone()),
            Judged::Good | Judged::Unjudged => None,
        }
    }

    /// Why it couldn't judge its panel, as its summary says after
    /// [`UNJUDGED`], with no closing stop.
    pub(crate) fn unjudged_why(&self) -> &str {
        let said = self.summary.trim();
        let why = said.strip_prefix(UNJUDGED).unwrap_or(said);
        why.trim_end_matches('.')
    }
}

/// How the looks leave a panel as it was finally written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Standing {
    /// A look at it as it was finally written found nothing blocking: the
    /// only standing that is ready to use.
    Passed,
    /// A look at it as it was finally written found these blocking.
    Unrepaired(Vec<LookFinding>),
    /// No look judged it as it was finally written, so it is not known
    /// either way: none was taken, it was written again after its last
    /// look (live run 9's designer fixed its panels in a last write, after
    /// its looks ran out), or its last look couldn't judge it (the
    /// magic-demo Gameplay panel, whose summary called it ready to use).
    /// `why` says why no look judged it, in a sentence.
    Unlooked {
        /// What its last look found blocking, or was to check again.
        found: Vec<LookFinding>,
        /// Why no look judged it as finally written.
        why: String,
    },
}

/// Why a panel was not looked at again: its looks were spent.
pub(crate) const LOOKS_SPENT: &str = "It was looked at as often as a panel is.";

/// Why a panel was not looked at again: no look could be asked for.
pub(crate) const LOOK_UNASKED: &str = "Its look couldn't be asked for.";

/// Why a panel was not looked at: no look of it was ever taken.
pub(crate) const NEVER_LOOKED: &str = "No look of it was taken.";

/// How the looks at panel `id` in the workspace at `work` leave it as
/// finally written, known by `key` (its spec and the documents it binds,
/// [`crate::run_docs::RunDocs::look_key`]): passed or unrepaired only when
/// a look at that very panel said so.
pub(crate) fn standing(work: &Path, id: &str, key: &str) -> Standing {
    let Some(verdict) = read_verdict(work, id) else {
        return Standing::Unlooked {
            found: Vec::new(),
            why: NEVER_LOOKED.to_string(),
        };
    };
    match verdict.judged {
        Judged::Good if verdict.hash == key => Standing::Passed,
        Judged::Repair if verdict.hash == key => Standing::Unrepaired(verdict.problems),
        _ => Standing::Unlooked {
            why: unlooked_why(&verdict),
            found: verdict.left().unwrap_or_default(),
        },
    }
}

/// Why `verdict`, the last look at a panel written again since or one
/// that couldn't judge it, is the last: the look couldn't judge it, and
/// why; its looks were spent; or no look could be asked for.
fn unlooked_why(verdict: &LookVerdict) -> String {
    match verdict.judged {
        Judged::Unjudged => format!(
            "Its last look couldn't judge it: {}.",
            verdict.unjudged_why()
        ),
        _ if !verdict.looks_left() => LOOKS_SPENT.to_string(),
        _ => LOOK_UNASKED.to_string(),
    }
}

/// What the look panel `id` in the workspace at `work` is owed, as finally
/// written (known by `key`), is told the panel is for, as its last look
/// was: no look judged that file, and one can still be had (none was taken
/// yet, or the last one judged another file and looks remain). `None` when
/// none is owed.
pub(crate) fn owed(work: &Path, id: &str, key: &str) -> Option<String> {
    match read_verdict(work, id) {
        None => Some(String::new()),
        Some(last) => (last.looks_left() && last.hash != key).then_some(last.brief),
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
/// check then stops waiting at [`LOOK_WAIT`]. A workspace that is gone
/// gets none: a look that ended after its task's copy was closed (one
/// taken as the task landed, past its wait) never makes the copy again.
pub(crate) fn write_verdict(work: &Path, id: &str, verdict: &LookVerdict) {
    let (Some(file), Some(request)) = (
        desk_file(work, id, "verdict"),
        desk_file(work, id, "request"),
    ) else {
        return tracing::warn!(panel = %id, "a look verdict for no panel's id was not written");
    };
    if !work.is_dir() {
        return tracing::info!(panel = %id, "a look ended after its workspace was closed");
    }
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
/// already in this build, under another hash, is looked at once more while
/// looks remain (told what the look before found blocking, to check
/// again), and never after a look that couldn't judge it.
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
    match place(work, id, request) {
        Placed::Answered(known) => Looked::Verdict(known),
        Placed::Skipped => Looked::Skipped,
        Placed::Asked(request) => {
            Looked::Verdict(wait_for(work, id, &request, Instant::now() + wait, poll))
        }
    }
}

/// What leaving a request for a look on the desk came to ([`place`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Placed {
    /// The file it names is judged already: its verdict.
    Answered(LookVerdict),
    /// No look is asked: the panel was judged under another hash, and is
    /// not looked at again, or the request couldn't be left.
    Skipped,
    /// It was left, as its round and what it is to check again say.
    Asked(LookRequest),
}

impl Placed {
    /// The request left, when one was.
    pub(crate) fn asked(self) -> Option<LookRequest> {
        match self {
            Placed::Asked(request) => Some(request),
            Placed::Answered(_) | Placed::Skipped => None,
        }
    }
}

/// Leave `request` for a look at panel `id` in the workspace at `work`,
/// with its round and what the look before found blocking, as [`ask`]
/// does before it waits. PolyWright's own looks as a task's panels land
/// leave every request first and wait after, so they are judged together
/// ([`crate::panels`]).
pub(crate) fn place(work: &Path, id: &str, request: &LookRequest) -> Placed {
    let mut request = request.clone();
    match read_verdict(work, id) {
        Some(known) if known.hash == request.hash => return Placed::Answered(known),
        Some(known) if known.looks_left() => {
            request.round = known.round.max(1) + 1;
            request.repairing = known.problems;
        }
        Some(_) => return Placed::Skipped,
        None => request.round = 1,
    }
    let Some(file) = desk_file(work, id, "request") else {
        return Placed::Skipped;
    };
    let text = serde_json::to_string_pretty(&request).expect("a request is JSON");
    let asked =
        std::fs::create_dir_all(work.join(LOOK_DIR)).and_then(|()| std::fs::write(&file, text));
    match asked {
        Ok(()) => Placed::Asked(request),
        Err(_) => Placed::Skipped,
    }
}

/// The verdict on the file `request` names, for panel `id` in the
/// workspace at `work`, read every `poll` until `deadline`; past it, one
/// that says the look wasn't judged in time, left on the desk so the wait
/// happens once.
pub(crate) fn wait_for(
    work: &Path,
    id: &str,
    request: &LookRequest,
    deadline: Instant,
    poll: Duration,
) -> LookVerdict {
    loop {
        if let Some(known) = read_verdict(work, id).filter(|known| known.hash == request.hash) {
            return known;
        }
        if Instant::now() >= deadline {
            let late = LookVerdict::unjudged(&request.hash, LATE).answering(request);
            write_verdict(work, id, &late);
            return late;
        }
        std::thread::sleep(poll);
    }
}

/// Why a look whose verdict didn't come within its wait wasn't judged.
pub(crate) const LATE: &str = "its look wasn't judged in time";

#[cfg(test)]
pub(crate) mod tests;

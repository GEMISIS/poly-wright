//! The panel designer's panels: from the specs its writers wrote in its
//! task's copy of the project to what lands, and what the task's summary
//! says about them.
//!
//! A writer writes its panel's spec with the context tools'
//! `write_panel_spec`, which checks it first and writes only a clean spec
//! of a panel the run may write ([`crate::designer`]). When the task ends,
//! PolyWright reads every panel file the copy changed and holds each to the
//! run's scope ([`crate::fence::Scope`]) and to the catalog and the model
//! once more, as the project is now: a spec that no longer checks (a kind
//! it binds was removed meanwhile, say) is refused and put back. A panel
//! that checks and is owed a look its writer didn't take is looked at then
//! ([`owed`]). The copy
//! is then fenced ([`crate::fence`]): only the panels added (and docs) land.
//! The jobs each panel covers come from the designer's answer
//! ([`PanelsDesigned`]), and are kept with the project's jobs for the gap
//! review ([`crate::gaps`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use panel_spec::catalog::Catalog;
use polywright_backend::tools::{LeftOut, PanelsDesigned};
use polywright_core::landing::FileChange;
use polywright_core::panel::{self, PanelStorage};
use polywright_core::task::{TaskLanding, TaskRecord, TaskResult, TaskStatus};

use crate::fence::PANEL_DIRS;
use crate::service::Service;

/// The panel designer's id.
pub(crate) const PANEL_DESIGNER: &str = "panel_designer";

/// What the summary says about panels outside a run's scope.
pub(crate) const OUTSIDE: &str = "Outside this run's scope, so not added:";

/// What the summary says before the panel files it put back.
pub(crate) const REVERTED: &str = "Put back panel files outside this run's scope, or that \
    don't check:";

/// What the summary says after the files it kept out.
pub(crate) const KEPT_OUT: &str = "Panel designers only write docs/ and panel files.";

/// The note on a panel designer task whose run failed after it added
/// panels, before why.
pub(crate) const RUN_ENDED_EARLY: &str =
    "The panels above were added; the designer's run ended early, after them: ";

/// The note when a designer task's workspace could not be checked.
pub(crate) const UNFENCED: &str = "PolyWright couldn't check what the panel designer wrote: ";

/// What the summary says about panels that could not be added.
pub(crate) const FIX_THEM: &str = "Not added (ask the panel designer again for each):";

/// What a writer that ended without its answer did, in place of Leviath's
/// words.
pub(crate) const RAN_OUT: &str = "its writer ran out of replies before submitting";

/// Why a panel the designer reported as written is not there: no write
/// of it went through.
pub(crate) const NEVER_WRITTEN: &str = "the designer reported it, but no spec of it was ever \
    written: items__write_panel_spec refused every version its writer sent";

/// How a panel designer task that added none of the panels it planned
/// ends, before what is missing.
pub(crate) const NONE_ADDED: &str = "None of the planned panels was added:";

/// What the summary says before the panels written as they already were.
pub(crate) const UNCHANGED: &str = "Written as they already were, so nothing changed:";

/// What the summary says before what the request asked for that no panel
/// includes, each with why, as the designer said.
pub(crate) const LEFT_OUT: &str = "Not included, though the request asked for it:";

/// What the summary says before the documents put back: no panel that
/// lands or stands shows them.
pub(crate) const DOCS_BACK: &str = "Put back documents no panel added or kept shows:";

/// The note on what the plan stage recorded for panels the plan does not
/// hold, before their ids.
pub(crate) const STRAY_MAINS: &str = "The plan recorded what these panels are for, but planned \
    no panel by that id, so it was set aside:";

/// What the summary says when the plan stage found nothing to add, before
/// why.
pub(crate) const NOTHING_TO_ADD: &str = "Nothing to add:";

/// How a panel designer task whose plan needed kinds the project lacks
/// ends, before them.
pub(crate) const NEEDS_KINDS: &str = "No panels were planned: the model designer must first add";

/// Why a panel the designer reported is not there, when the task's changes
/// could not be read, before the error.
pub(crate) const CHANGES_UNREAD: &str = "PolyWright couldn't read what the task changed: ";

/// What the summary says before what would polish the panels added: each
/// works, and these are left for a later pass or the user.
pub(crate) const POLISH: &str = "Worth polishing later (each panel works; PolyWright's look of \
    its screenshot noted these, and they didn't hold it back):";

/// What the summary says before what a panel's look found blocking it that
/// its writer submitted without repairing.
pub(crate) const UNREPAIRED: &str = "Added unrepaired (its look found these blocking, and no \
    look after a repair found them gone; ask the panel designer to make them):";

/// What the summary says before each panel that no look judged as it was
/// finally written: why, then what an earlier look found blocking it.
pub(crate) const UNLOOKED: &str = "Not looked at after their last change, so not known to be \
    ready, each with why and what an earlier look found (the panels check, and may have fixed \
    them):";

/// A panel added that no look judged as it was finally written
/// ([`crate::look_desk::Standing::Unlooked`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Unlooked {
    /// Why no look judged it, in a sentence.
    pub(crate) why: String,
    /// What an earlier look found blocking it, a line each.
    pub(crate) found: Vec<String>,
}

/// How a designer task's run ended, as its panels are gathered
/// ([`Service::gather_panels`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Ending {
    /// Whether it was stopped: nothing it did lands, so no look is taken.
    pub(crate) stopped: bool,
    /// Its activity, which says while a look is taken as its panels land.
    pub(crate) activity: Option<polywright_core::ActivityId>,
}

/// What a designer task's run came to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Gathered {
    /// The panels added, as their id and title, in id order.
    pub(crate) added: Vec<(String, String)>,
    /// The jobs each panel it planned covers, by its id, as the designer
    /// said.
    pub(crate) covers: BTreeMap<String, Vec<String>>,
    /// What the look found would only polish each panel added, by id
    /// ([`crate::panel_look`]): said in the summary, for a later pass.
    pub(crate) polish: BTreeMap<String, Vec<String>>,
    /// What the look found blocking each panel added that its writer
    /// submitted unrepaired, by id: the panel works, and is flagged in the
    /// summary with what is still to fix.
    pub(crate) unrepaired: BTreeMap<String, Vec<String>>,
    /// Each panel added that no look judged as it was finally written, by
    /// id: not known either way, so never counted as ready. A look it was
    /// owed is taken as it lands ([`owed`]), so it is here only when that
    /// look couldn't be had.
    pub(crate) unlooked: BTreeMap<String, Unlooked>,
    /// Where the run's panels are kept.
    pub(crate) storage: PanelStorage,
    /// The panels written that could not be used: their id, and why.
    pub(crate) refused: Vec<(String, String)>,
    /// The panels written outside the run's scope: their id, and why.
    pub(crate) outside: Vec<(String, String)>,
    /// The panels the designer reported (written or failed) that were not
    /// written at all: their id, and why, in its words or PolyWright's.
    pub(crate) unlanded: Vec<(String, String)>,
    /// The panels a write of this run went through for that changed
    /// nothing (the spec was the file as it was), by id.
    pub(crate) unchanged: Vec<String>,
    /// Why the plan stage planned no panel, when it said so.
    pub(crate) no_plan: Option<crate::context_mcp::NoPlan>,
    /// Whether its request goes on to the model designer for the kinds it
    /// found missing ([`Service::hands_on`]): what its summary says it
    /// left out is then the hand-off itself, and is not said.
    pub(crate) handed_on: bool,
    /// What the request asked for that the panels leave out, each with
    /// why, as their writers said it on the run's desk.
    pub(crate) left_out: Vec<LeftOut>,
    /// The panels that did not deliver what their plan recorded the
    /// request is for ([`delivered`]): the task is then not delivered.
    pub(crate) undelivered: Vec<delivered::Undelivered>,
    /// The panels the plan stage recorded a main component for that the
    /// plan does not hold, by id, whose component a panel that lands or
    /// stands shows: said in a note, never held against it.
    pub(crate) stray_mains: Vec<String>,
    /// The documents under `docs/` a panel that lands or stands binds in
    /// the run's copy, by project path: the only ones that land.
    pub(crate) shown_docs: BTreeSet<String>,
    /// The documents put back, since no panel that lands or stands binds
    /// them.
    pub(crate) docs_back: Vec<String>,
    /// The panels the run may own: those in its scope, and the new ones it
    /// had room for.
    pub(crate) owned: BTreeSet<String>,
    /// Panel files put back as they were: outside the scope, or not
    /// added.
    pub(crate) reverted: Vec<String>,
    /// Other files put back: a panel designer writes only docs and panel
    /// files.
    pub(crate) kept_out: Vec<String>,
    /// Why the workspace could not be checked, when it could not.
    pub(crate) unfenced: Option<String>,
    /// The paths that alone may land, when what the run may not keep could
    /// not be put back; `None` with [`Gathered::unfenced`] set when even
    /// they could not be told, and then nothing lands.
    pub(crate) allowed: Option<Vec<String>>,
}

/// The panel whose file `change` is, when it is one written or changed
/// (not removed), by id.
fn written_panel(change: &FileChange) -> Option<String> {
    let (FileChange::Added(path) | FileChange::Modified(path)) = change else {
        return None;
    };
    let rest = PANEL_DIRS.iter().find_map(|dir| path.strip_prefix(dir))?;
    let id = rest.strip_suffix(&format!(".{}", panel::PANEL_EXTENSION))?;
    (!id.contains('/')).then(|| id.to_string())
}

impl Service {
    /// For a panel designer task that ended with `result`, as `ending`
    /// says: the panels its writers wrote that it may keep and that check,
    /// each looked at once more when it is owed a look ([`owed`]), with its
    /// workspace fenced and the jobs they cover kept. `None` for any other
    /// task.
    pub(crate) fn gather_panels(
        self: &Arc<Self>,
        record: &TaskRecord,
        result: Option<&TaskResult>,
        ending: &Ending,
    ) -> Option<Gathered> {
        if record.specialist != PANEL_DESIGNER {
            return None;
        }
        let known = self.state().panel_tasks.remove(&record.id);
        let (storage, scope, looking) = match known {
            Some(known) => (known.storage, known.scope, known.looking),
            None => (self.panel_storage(), self.scope_of(record), BTreeSet::new()),
        };
        let mut gathered = Gathered {
            storage,
            ..Gathered::default()
        };
        let workspace = self.workspace_of(record);
        let (changes, unread) = match self.lander.changes(&workspace) {
            Ok(changes) => (changes, None),
            Err(error) => (Vec::new(), Some(format!("{CHANGES_UNREAD}{error}"))),
        };
        let mut written: Vec<String> = changes.iter().filter_map(written_panel).collect();
        written.sort();
        written.dedup();
        for id in written {
            if let Some(why) = scope.refuses(&id, &mut gathered.owned) {
                gathered.outside.push((id, why));
                continue;
            }
            match self.checked_panel(&workspace.dir, &id) {
                Ok(title) => gathered.added.push((id, title)),
                Err(why) => gathered.refused.push((id, why)),
            }
        }
        // A panel planned for a job but not added still covers it as
        // planned: the gap review reports it, never plans it again.
        let said = designed(result);
        let designed = said.clone().unwrap_or_default();
        let (root, run) = (&self.project.root, record.id.0.as_str());
        let wrote = |id: &str| crate::context_mcp::was_written(root, run, id);
        (gathered.unlanded, gathered.unchanged) = unlanded(&gathered, &designed, &wrote, unread);
        gathered.no_plan = crate::context_mcp::no_plan_of(root, run);
        gathered.handed_on = self.hands_on(record, &gathered);
        gathered.left_out = crate::context_mcp::left_out_of(root, run);
        let spec_of = |id: &str| {
            // Read just now: gone since, it reads as no spec, so not delivered.
            let text = std::fs::read_to_string(self.panel_file(&workspace.dir, id));
            panel_spec::yaml::parse_panel(&text.unwrap_or_default()).ok()
        };
        let mains = crate::context_mcp::mains_of(root, run);
        delivered::hold_mains(&mut gathered, said.as_ref(), mains, &scope.panels, &spec_of);
        // What their looks came to, for the panels that land, once each has
        // had the look it is owed.
        let work = workspace.dir.as_path();
        self.take_owed_looks((&record.id, work), &gathered.added, ending, &looking);
        self.read_looks(work, &mut gathered);
        for panel in designed
            .panels
            .into_iter()
            .filter(|panel| !panel.jobs.is_empty())
        {
            gathered.covers.insert(panel.id, panel.jobs);
        }
        self.fence(record, &mut gathered);
        self.note_covers(&gathered.covers);
        self.designer_gathered(record, &gathered);
        Some(gathered)
    }

    /// How the looks at the panel `id` written in the workspace at `work`
    /// leave it as finally written ([`crate::look_desk::standing`]): its
    /// spec has just checked, so only a look at that very file can call it
    /// unrepaired.
    fn standing(&self, work: &Path, id: &str) -> crate::look_desk::Standing {
        let text = std::fs::read_to_string(self.panel_file(work, id)).unwrap_or_default();
        let key = crate::run_docs::RunDocs::new(work).look_key(&text);
        crate::look_desk::standing(work, id, &key)
    }

    /// The file of the panel `id` written in the workspace at `work`:
    /// committed, else kept on this machine; committed when it is neither.
    fn panel_file(&self, work: &Path, id: &str) -> std::path::PathBuf {
        panel::panel_path(work, self.storage_in(work, id), id)
    }

    /// Where the panel `id` written in the workspace at `work` is kept, as
    /// [`Service::panel_file`] finds it.
    fn storage_in(&self, work: &Path, id: &str) -> PanelStorage {
        [PanelStorage::Committed, PanelStorage::Local]
            .into_iter()
            .find(|storage| panel::panel_path(work, *storage, id).is_file())
            .unwrap_or_default()
    }

    /// The title of the panel `id` written in the workspace at `work`, when
    /// it reads as a panel named after its file and its spec checks against
    /// the catalog and the project's model; why not otherwise.
    pub(crate) fn checked_panel(&self, work: &Path, id: &str) -> Result<String, String> {
        let path = self.panel_file(work, id);
        let file = panel::read_panel(&path, id).map_err(|error| error.to_string())?;
        // Read just now: gone since, it reads as an empty spec, refused below.
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let spec = panel_spec::yaml::parse_panel(&text).map_err(|error| error.message)?;
        // A document the run wrote under docs/ lands with the panel, and a
        // diagram bound to one must draw.
        let docs = crate::run_docs::RunDocs::new(work);
        let model = crate::known_agents::KnownAgents::new(self.model(), self.button_agents());
        let catalog = Catalog::builtin();
        let mut errors = panel_spec::validate::validate(&spec, &catalog, &docs.model(model));
        errors.extend(docs.diagram_errors(&spec));
        // A page it shows is one the project has: in the copy or the project.
        let places = [work, self.project.root.as_path()];
        errors.extend(crate::run_docs::page_errors(&spec, &catalog, &places));
        match errors.as_slice() {
            [] => Ok(file.title),
            errors => {
                let lines: Vec<String> = errors.iter().map(|error| error.to_string()).collect();
                Err(format!("its spec doesn't check: {}", lines.join("; ")))
            }
        }
    }
}

/// The designer's answer in `result`, when it is a `PanelsDesigned`.
fn designed(result: Option<&TaskResult>) -> Option<PanelsDesigned> {
    serde_json::from_str(result?.summary.trim()).ok()
}

impl Gathered {
    /// Hold `record`'s landing to what the fence lets through, when the
    /// fence could not put back what the run may not keep: only
    /// [`Gathered::allowed`] lands, or, when even that could not be told,
    /// nothing does.
    pub(crate) fn hold(&self, record: &mut TaskRecord) {
        let Some(why) = &self.unfenced else {
            return;
        };
        let landing = record.landing.get_or_insert_with(TaskLanding::default);
        match &self.allowed {
            Some(allowed) => landing.fence = Some(allowed.clone()),
            None => landing.unfenced = Some(why.clone()),
        }
    }

    /// How a panel designer task whose run ended `status` ended: one that
    /// failed after its writers added panels succeeded with them, since
    /// each was checked as it was written and again here; why the run
    /// failed becomes a note on `result`. One whose run succeeded but that
    /// added none of the panels it planned or reported failed, saying what
    /// is missing and why (its summary, [`Gathered::report`], says it in
    /// full): never a success with nothing in it. A stopped task stays
    /// stopped.
    ///
    /// A panel written outside the run's scope was not added either. A
    /// plan stage that planned nothing for want of kinds failed too, saying
    /// which; one that found nothing to add succeeded. A panel that leaves
    /// out what the plan recorded the request is for is not among those
    /// added ([`delivered`]): when no panel is, the task fails saying it,
    /// after why the run failed when it did; otherwise it succeeds with the
    /// others, and its summary says what was not delivered.
    pub(crate) fn outcome(&self, status: TaskStatus, result: &mut TaskResult) -> TaskStatus {
        let undelivered = delivered::not_delivered(&self.undelivered);
        let gone: BTreeSet<&str> = self
            .undelivered
            .iter()
            .map(|one| one.panel.as_str())
            .collect();
        let missing = self.refused.iter().chain(&self.unlanded);
        let missing = missing.filter(|(id, _)| !gone.contains(id.as_str()));
        let mut missing: Vec<String> = missing.map(|(id, why)| format!("{id} ({why})")).collect();
        let outside = self
            .outside
            .iter()
            .filter(|(id, _)| !gone.contains(id.as_str()));
        missing.extend(outside.map(|(id, why)| format!("{id} (outside this run's scope: {why})")));
        let none_added =
            (!missing.is_empty()).then(|| format!("{NONE_ADDED} {}.", missing.join("; ")));
        let kinds = self.no_plan.as_ref().map(needs_kinds);
        let none = self.added.is_empty();
        match (status, kinds.flatten()) {
            (TaskStatus::Failed { message }, _) if !none => {
                result.notes.push(format!("{RUN_ENDED_EARLY}{message}"));
                TaskStatus::Succeeded
            }
            (TaskStatus::Failed { message }, _) => TaskStatus::Failed {
                message: [Some(message), undelivered]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" "),
            },
            (TaskStatus::Succeeded, _)
                if none && (undelivered.is_some() || none_added.is_some()) =>
            {
                TaskStatus::Failed {
                    message: [undelivered, none_added]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(" "),
                }
            }
            (TaskStatus::Succeeded, Some(kinds)) if none => TaskStatus::Failed { message: kinds },
            (status, _) => status,
        }
    }

    /// Say in the task's summary what was added and what was not, after
    /// what the designer said: its answer, when it is a `PanelsDesigned`,
    /// becomes readable text.
    pub(crate) fn report(&self, result: &mut TaskResult) {
        let summary = result.summary.trim();
        let designed = serde_json::from_str::<PanelsDesigned>(summary).ok();
        let mut parts = Vec::new();
        if designed.is_none() && !summary.is_empty() {
            parts.push(summary.to_string());
        }
        let titles: Vec<&str> = self.added.iter().map(|(_, title)| title.as_str()).collect();
        let planned_none = self.no_plan.as_ref().map(|said| {
            needs_kinds(said).unwrap_or_else(|| format!("{NOTHING_TO_ADD} {}", said.why.trim()))
        });
        parts.push(match (titles.as_slice(), planned_none) {
            ([], Some(said)) => said,
            ([], None) => "No panels were added.".to_string(),
            (titles, _) => format!("Added {}.", join(titles)),
        });
        if !self.unchanged.is_empty() {
            parts.push(format!("{UNCHANGED} {}.", self.unchanged.join(", ")));
        }
        // What the writers kept on the desk, then whatever else the summary
        // adds, each once. A request handed on for kinds (the model designer
        // designs them, then it runs again) leaves nothing out: what the
        // summary adds would be about the hand-off itself (live run B2's
        // "the model-designer approval flow was not started"). What writers
        // kept is said.
        let summary_said: Vec<LeftOut> = match self.handed_on {
            true => Vec::new(),
            false => designed
                .iter()
                .flat_map(|designed| designed.left_out.iter().cloned())
                .collect(),
        };
        // A panel's title, as added or as the summary named it, finds its
        // id when an entry names the panel by its title.
        let titles: Vec<(&str, &str)> = self
            .added
            .iter()
            .map(|(id, title)| (id.as_str(), title.as_str()))
            .chain(designed.iter().flat_map(|designed| {
                designed
                    .panels
                    .iter()
                    .map(|panel| (panel.id.as_str(), panel.title.as_str()))
            }))
            .collect();
        let said = left_out::merge(&self.left_out, &summary_said, &titles);
        if !said.is_empty() {
            let lines: Vec<String> = said.iter().map(|line| format!("- {line}")).collect();
            parts.push(format!("{LEFT_OUT}\n{}", lines.join("\n")));
        }
        let polish: Vec<String> = self
            .polish
            .iter()
            .flat_map(|(id, notes)| notes.iter().map(move |note| format!("- {id}: {note}")))
            .collect();
        if !polish.is_empty() {
            parts.push(format!("{POLISH}\n{}", polish.join("\n")));
        }
        let unrepaired: Vec<String> = self
            .unrepaired
            .iter()
            .flat_map(|(id, notes)| notes.iter().map(move |note| format!("- {id}: {note}")))
            .collect();
        if !unrepaired.is_empty() {
            parts.push(format!("{UNREPAIRED}\n{}", unrepaired.join("\n")));
        }
        let unlooked: Vec<String> = self
            .unlooked
            .iter()
            .map(|(id, left)| {
                let found: String = left
                    .found
                    .iter()
                    .map(|note| format!("\n  - {note}"))
                    .collect();
                format!("- {id}: {}{found}", left.why)
            })
            .collect();
        if !unlooked.is_empty() {
            parts.push(format!("{UNLOOKED}\n{}", unlooked.join("\n")));
        }
        let mut missing: Vec<String> = self
            .refused
            .iter()
            .map(|(id, why)| format!("- {id}: refused: {why}"))
            .collect();
        missing.extend(
            self.unlanded
                .iter()
                .map(|(id, why)| format!("- {id}: {why}")),
        );
        if !missing.is_empty() {
            parts.push(format!("{FIX_THEM}\n{}", missing.join("\n")));
        }
        if !self.outside.is_empty() {
            let outside: Vec<String> = self
                .outside
                .iter()
                .map(|(id, why)| format!("- {id}: {why}"))
                .collect();
            parts.push(format!("{OUTSIDE}\n{}", outside.join("\n")));
        }
        if !self.reverted.is_empty() {
            parts.push(format!("{REVERTED} {}.", self.reverted.join(", ")));
        }
        if !self.docs_back.is_empty() {
            parts.push(format!("{DOCS_BACK} {}.", self.docs_back.join(", ")));
        }
        if !self.kept_out.is_empty() {
            parts.push(format!(
                "Kept out: {}. {KEPT_OUT}",
                self.kept_out.join(", ")
            ));
        }
        if let Some(error) = &self.unfenced {
            result.notes.push(format!("{UNFENCED}{error}"));
        }
        // How it went is worked out from what landed, never taken from the
        // designer's own words: a run that left a panel unrepaired said all
        // were ready to use.
        parts.extend(self.status(missing.len()));
        parts.extend(delivered::not_delivered(&self.undelivered));
        if !self.stray_mains.is_empty() {
            result
                .notes
                .push(format!("{STRAY_MAINS} {}.", self.stray_mains.join(", ")));
        }
        result.summary = parts.join("\n\n");
    }

    /// The line that says how the panels added stand, from what landed:
    /// how many are ready to use (a look at each as it was finally written
    /// found nothing blocking), which still need their look's changes,
    /// which no look judged and so are not known to be ready, and how many
    /// planned panels were not added (`missing`). `None` when none was
    /// added: the summary says so already.
    fn status(&self, missing: usize) -> Option<String> {
        let added = self.added.len();
        let flagged: Vec<&str> = self.unrepaired.keys().map(String::as_str).collect();
        let unknown: Vec<&str> = self.unlooked.keys().map(String::as_str).collect();
        let ready = added.saturating_sub(flagged.len() + unknown.len());
        let needs = |ids: &[&str]| {
            format!(
                "{} still {} the changes {} look asked for",
                join(ids),
                if ids.len() == 1 { "needs" } else { "need" },
                if ids.len() == 1 { "its" } else { "their" },
            )
        };
        let unjudged = |ids: &[&str]| {
            let one = ids.len() == 1;
            format!(
                "{} {} known to be ready, not looked at after {} last change",
                join(ids),
                if one { "isn't" } else { "aren't" },
                if one { "its" } else { "their" },
            )
        };
        let mut line = match (added, ready) {
            (0, _) => return None,
            (1, 1) => "The panel added is ready to use.".to_string(),
            (added, ready) if added == ready => {
                format!("All {added} panels added are ready to use.")
            }
            (added, ready) => {
                let mut said: Vec<String> = Vec::new();
                said.extend((!flagged.is_empty()).then(|| needs(&flagged)));
                said.extend((!unknown.is_empty()).then(|| unjudged(&unknown)));
                let said = said.join("; ");
                match added {
                    1 => format!("The panel added isn't ready to use: {said}."),
                    _ => format!(
                        "{ready} of the {added} panels added {} ready to use; {said}.",
                        if ready == 1 { "is" } else { "are" },
                    ),
                }
            }
        };
        match missing {
            0 => {}
            1 => line.push_str(" 1 planned panel was not added."),
            missing => line.push_str(&format!(" {missing} planned panels were not added.")),
        }
        Some(line)
    }
}

/// What the plan stage's `said` ends the task with when it planned nothing
/// for want of kinds; `None` when it found nothing to add.
fn needs_kinds(said: &crate::context_mcp::NoPlan) -> Option<String> {
    let quoted: Vec<String> = said
        .unread
        .iter()
        .map(|words| format!("{words:?}"))
        .collect();
    let ids = said.missing_kinds.iter().map(String::as_str);
    let kinds: Vec<&str> = ids.chain(quoted.iter().map(String::as_str)).collect();
    (!kinds.is_empty()).then(|| {
        let what = if kinds.len() == 1 { "kind" } else { "kinds" };
        format!(
            "{NEEDS_KINDS} the {} {what}. {}",
            join(&kinds),
            said.why.trim()
        )
    })
}

/// The panels `designed` names that `gathered` did not find changed, each
/// with why: what the designer said of one it reported failed, and for one
/// it reported written, [`NEVER_WRITTEN`], or `unread` when the task's
/// changes could not be read. One a write of this run went through for
/// (`wrote`) changed nothing, and is unchanged, the second list. What
/// PolyWright read wins over what the designer says: a panel it says
/// failed but that was added (or refused, or outside the scope) is not
/// missing.
fn unlanded(
    gathered: &Gathered,
    designed: &PanelsDesigned,
    wrote: &dyn Fn(&str) -> bool,
    unread: Option<String>,
) -> (Vec<(String, String)>, Vec<String>) {
    let found = gathered.added.iter().chain(&gathered.refused);
    let found: BTreeSet<&str> = found
        .chain(&gathered.outside)
        .map(|(id, _)| id.as_str())
        .collect();
    let failed = designed.failed.iter().map(|failed| {
        let why = crate::refusals::reword(&failed.why, RAN_OUT);
        (failed.id.clone(), why)
    });
    let never = unread.unwrap_or_else(|| NEVER_WRITTEN.to_string());
    let claimed = designed.panels.iter();
    let claimed = claimed.map(|panel| (panel.id.clone(), never.clone()));
    let (mut unlanded, mut unchanged) = (Vec::<(String, String)>::new(), Vec::<String>::new());
    for (id, why) in failed.chain(claimed) {
        let known = unlanded.iter().any(|(known, _)| *known == id) || unchanged.contains(&id);
        match (found.contains(id.as_str()) || known, wrote(&id)) {
            (true, _) => {}
            (false, true) => unchanged.push(id),
            (false, false) => unlanded.push((id, why)),
        }
    }
    (unlanded, unchanged)
}

/// `items` in a sentence: "A", "A and B", "A, B and C".
pub(crate) fn join(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

pub(crate) mod delivered;
mod left_out;
mod owed;

#[cfg(test)]
pub(crate) mod tests;

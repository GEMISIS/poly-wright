//! The panel designer's panels: from its builders' answers to panel files in
//! its task's workspace, and what the task's summary says about them.
//!
//! The panel builder fans out, one builder per panel, and each builder
//! writes its panel's document to the panel's file in the task's workspace
//! ([`PanelAt`]), then answers with the panel's id, title and description
//! alone: a large panel sent as JSON inside a JSON answer slips a brace too
//! easily. PolyWright reads those answers through the backend (the runs
//! directly below the builder's run) while it works ([`crate::pipeline`]),
//! reads each panel's file, checks its pipeui document against the assets
//! its builder wrote into its folder, as the project will hold them once it
//! lands (running the inline transform tests), and writes the valid ones
//! back with [`polywright_core::panel::write_panel`]. When the task
//! finishes, its summary says what was added. A panel that cannot be used is
//! reported there, for the Project Agent to dispatch the panel designer
//! again.
//!
//! Each run is boxed in ([`crate::fence`]): a panel outside its scope is not
//! added, and its workspace keeps only docs and the panel files it may
//! write.
//!
//! A panel that edits the project's items is also held to the project's
//! kinds ([`kind_problems`]): what its `edits` name, and the kind of each
//! `items` source and item sink, must be kinds the project has. Its editors
//! must be bound to the item they edit ([`crate::panel_bindings`]).

use std::collections::BTreeSet;
use std::path::Path;

use pipeui_core::diag::did_you_mean;
use pipeui_core::host::AssetReader;
use pipeui_core::{Code, Diagnostic, Report};
use polywright_backend::tools::{PanelsDesigned, PanelsPlanned};
use polywright_core::kind::KindCatalog;
use polywright_core::panel::{self, PanelFile, PanelStorage};
use polywright_core::task::{TaskLanding, TaskRecord, TaskResult, TaskStatus};
use serde_json::Value;

use crate::PanelValidator;
use crate::json_error;
use crate::panel_bindings::binding_problems;
use crate::panel_check::{by_id, structure, told, types};
use crate::pipeline::{Phase, panel_file};
use crate::service::Service;

/// The panel designer's id.
pub(crate) const PANEL_DESIGNER: &str = "panel_designer";

/// What a panel is called in a report before PolyWright can tell its id.
pub(crate) const UNNAMED: &str = "a panel";

/// What the summary says about panels outside a run's scope.
pub(crate) const OUTSIDE: &str = "Outside this run's scope, so not added:";

/// What the summary says before the panel files it put back.
pub(crate) const REVERTED: &str = "Put back panel files outside this run's scope, or not \
    written from a builder's panel:";

/// What the summary says after the files it kept out.
pub(crate) const KEPT_OUT: &str = "Panel designers only write docs/ and panel files.";

/// What the summary says of a panel built but not added after all.
pub(crate) const REJECTED: &str = "built, but not added";

/// The note on a panel designer task whose run failed after it added
/// panels, before why.
pub(crate) const RUN_ENDED_EARLY: &str =
    "The panels above were added; the builder's run ended early, after them: ";

/// The note when a designer task's workspace could not be checked.
pub(crate) const UNFENCED: &str = "PolyWright couldn't check what the panel designer wrote: ";

/// What the summary says about panels that could not be added.
pub(crate) const FIX_THEM: &str = "Not added (ask the panel designer again for each):";

/// What the summary says before the panels PolyWright finished from what
/// their builder left.
pub(crate) const RECOVERED: &str = "Finished from what their builder left when it ran out of \
    turns:";

/// What the summary says before what would polish the panels added: each
/// works, and these are left for a later pass or the user.
pub(crate) const POLISH: &str = "Worth polishing later (each panel works; PolyWright's look of \
    its screenshot noted these, and they didn't hold it back):";

/// What the summary says of a panel no builder finished.
pub(crate) const UNFINISHED: &str = "not finished";

/// What a designer task's builders came to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Gathered {
    /// The panels written into the worktree, as their id and title, in the
    /// order the builders answered.
    pub(crate) added: Vec<(String, String)>,
    /// Those of them that landed while their siblings were built: new
    /// panels, which pop in.
    pub(crate) landed: Vec<(String, String)>,
    /// The panels PolyWright finished from what their builder left when it
    /// ended without an accepted submission ([`crate::recover`]).
    pub(crate) recovered: BTreeSet<String>,
    /// The planned panels no builder finished, nor PolyWright from what
    /// they left, each with why.
    pub(crate) unfinished: Vec<(String, String)>,
    /// What the look found would only polish each panel accepted, by id
    /// ([`crate::panel_look`]): said in the summary, for a later pass.
    pub(crate) polish: std::collections::BTreeMap<String, Vec<String>>,
    /// The version each existing panel it rebuilt was at when it started.
    pub(crate) bases: std::collections::BTreeMap<String, String>,
    /// Where the run's panels are kept.
    pub(crate) storage: PanelStorage,
    /// The panels built that may not land after all, and why: a rebuild of
    /// a panel that changed while it was rebuilt ([`Service::moved_on`]).
    pub(crate) rejected: Vec<(String, String)>,
    /// Those of them that had landed already, and were taken out again.
    pub(crate) taken_out: Vec<String>,
    /// The panels that could not be used: their id (or [`UNNAMED`]), and why.
    pub(crate) refused: Vec<(String, String)>,
    /// Why the builders' answers could not be read, when they could not.
    pub(crate) unread: Option<String>,
    /// The builders' panels outside the run's scope: their id, and why.
    pub(crate) outside: Vec<(String, String)>,
    /// The panels the run may own: those in its scope, and the new ones it
    /// had room for, built or not.
    pub(crate) owned: BTreeSet<String>,
    /// Panel files put back as they were: outside the scope, or not written
    /// by PolyWright.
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
    /// What the planner said the user should know about its plan, such as a
    /// step a panel needs before it shows anything.
    pub(crate) plan_notes: String,
    /// What the builder of each panel that ended without an accepted
    /// submission did, after "its builder", by the panel's id
    /// ([`crate::refusals::explain`]): it stands in for Leviath's words
    /// for a worker that ended without its output.
    pub(crate) explained: std::collections::BTreeMap<String, String>,
}

impl Service {
    /// For a panel designer task that ended with `result`: what its builder
    /// built, read as it worked ([`crate::pipeline`]), less a rebuild of a
    /// panel that changed meanwhile ([`Service::moved_on`]), taken out
    /// again if it had landed, with its workspace fenced. `None` for any
    /// other task.
    ///
    /// Every panel PolyWright accepted lands: it passed PolyWright's whole
    /// check, its look included, and the builder's check stage only routes
    /// what PolyWright refused to the repair round ([`crate::verdict`]). A
    /// line of that stage naming an accepted panel is from before it was
    /// accepted (a repair builder finished it, or PolyWright read its
    /// answer just after the stage read what was refused), never a verdict
    /// on it: taking it out for that once removed two panels the repair
    /// round had just finished.
    pub(crate) fn gather_panels(
        &self,
        record: &TaskRecord,
        result: Option<&TaskResult>,
    ) -> Option<Gathered> {
        if record.specialist != PANEL_DESIGNER {
            return None;
        }
        let (known, plan_notes) = {
            let mut state = self.state();
            let notes = state.plans.get(&record.id).map(|plan| plan.notes.clone());
            (state.panel_tasks.remove(&record.id), notes)
        };
        self.end_plan(&record.id);
        let mut gathered = match known.map(|known| known.phase) {
            Some(Phase::Building(building)) => building.gathered(),
            _ => Gathered::default(),
        };
        gathered.plan_notes = plan_notes.unwrap_or_default();
        gathered.explain(&record.workdir, result);
        let rejected = self.moved_on(&gathered);
        gathered.reject(rejected);
        let landed: Vec<String> = gathered
            .rejected
            .iter()
            .filter(|(id, _)| gathered.landed.iter().any(|(landed, _)| landed == id))
            .map(|(id, _)| id.clone())
            .collect();
        gathered.taken_out = self.take_out(record, gathered.storage, &landed);
        if !gathered.taken_out.is_empty() {
            self.load_workspace();
        }
        self.fence(record, &mut gathered);
        self.designer_gathered(record, &gathered);
        Some(gathered)
    }
}

/// A builder's answer: the panel's id, title and description, and its
/// pipeui document under `pipeui` when the answer carries it, as an answer
/// from before builders wrote their panel files does; otherwise the
/// document is in its panel file, which the builder wrote in its workspace.
#[derive(Debug, serde::Deserialize)]
struct Built {
    /// The panel's id.
    id: String,
    /// Its title.
    title: String,
    /// What it is for.
    #[serde(default)]
    description: String,
    /// Its pipeui document, when the answer carries it.
    #[serde(default)]
    pipeui: Option<Value>,
}

/// Where a builder wrote its panel file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PanelAt<'a> {
    /// The task's workspace.
    pub(crate) work: &'a Path,
    /// Where the run keeps its panels.
    pub(crate) storage: PanelStorage,
    /// The file, by path in the workspace, when it is not the panel's own
    /// file there.
    pub(crate) path: Option<&'a str>,
}

impl PanelAt<'_> {
    /// The panel's file in the workspace at `work`, kept in `storage`.
    pub(crate) fn own(work: &Path, storage: PanelStorage) -> PanelAt<'_> {
        PanelAt {
            work,
            storage,
            path: None,
        }
    }

    /// The panel `id`'s file, by path in the workspace.
    pub(crate) fn file(&self, id: &str) -> String {
        self.path
            .map_or_else(|| panel_file(self.storage, id), str::to_string)
    }

    /// The text of the panel `id`'s file, when it can be read.
    pub(crate) fn text(&self, id: &str) -> Option<String> {
        std::fs::read_to_string(self.work.join(self.file(id))).ok()
    }

    /// The panel document in the panel `id`'s file, or why it can't be had,
    /// saying where its JSON goes wrong. A file that holds a whole answer
    /// (`{id, title, pipeui: {...}}`) gives the document under `pipeui`.
    pub(crate) fn document(&self, id: &str) -> Result<Value, String> {
        let file = self.file(id);
        let read = std::fs::read_to_string(self.work.join(&file));
        let text = read.map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => format!(
                "its panel file, {file}, isn't there: write the panel document to it, check it \
                 with polywright__check_panel, then submit"
            ),
            _ => format!("its panel file, {file}, can't be read: {error}"),
        })?;
        let document: Value = json_error::parse(&text)
            .map_err(|error| format!("its panel file, {file}, isn't JSON: {error}"))?;
        Ok(match document.get(panel::PIPEUI_KEY) {
            Some(inner @ Value::Object(_)) => inner.clone(),
            _ => document,
        })
    }
}

/// The panel in a builder's answer `content`, `{id, title, description}`
/// with its document in its file `at` (or under `pipeui` in the answer),
/// when the document checks with `validate` against its assets, read
/// through what `assets` makes of its id; otherwise its id and why not.
pub(crate) fn checked<R: AssetReader>(
    validate: &PanelValidator,
    content: &str,
    at: PanelAt<'_>,
    assets: impl FnOnce(&str) -> R,
) -> Result<PanelFile, (String, String)> {
    checked_with_report(validate, content, at, assets).map(|(panel, _, _)| panel)
}

/// [`checked`], with the whole report on a panel that checks (its warnings
/// and hints) and the notes on what was repaired on the way
/// ([`crate::panel_check::structure`], [`crate::panel_check::types`]).
pub(crate) fn checked_with_report<R: AssetReader>(
    validate: &PanelValidator,
    content: &str,
    at: PanelAt<'_>,
    assets: impl FnOnce(&str) -> R,
) -> Result<(PanelFile, pipeui_core::Report, Vec<String>), (String, String)> {
    let named = |why: String| (answer_id(content), why);
    let built: Built = json_error::parse(content.trim())
        .map_err(|error| named(format!("not a panel: {error}")))?;
    if !panel::valid_panel_id(&built.id) {
        return Err(named(panel::PanelError::Id(built.id).to_string()));
    }
    let document = match built.pipeui.clone() {
        Some(document) => document,
        None => at
            .document(&built.id)
            .map_err(|why| (built.id.clone(), why))?,
    };
    let reader = assets(&built.id);
    settled(validate, built, document, &reader)
}

/// The panel `built` says, with `document` for its document, repaired and
/// checked against `assets` (not generic, so every caller is the same code).
fn settled(
    validate: &PanelValidator,
    built: Built,
    document: Value,
    assets: &dyn AssetReader,
) -> Result<(PanelFile, pipeui_core::Report, Vec<String>), (String, String)> {
    let document = panel_document(document, &built.id, &built.title, &built.description);
    let (document, mut report, notes) = mended(validate, document, assets);
    by_id(&mut report, &document);
    if !report.is_ok() {
        let mut why = format!("its panel doesn't check:\n{}", report.grouped());
        if !notes.is_empty() {
            why.push_str(&format!("\n{}", told(&notes, false)));
        }
        return Err((built.id, why));
    }
    let panel = PanelFile {
        id: built.id,
        title: built.title,
        description: built.description,
        doc: document,
    };
    Ok((panel, report, notes))
}

/// `document` repaired, checked with `validate` against `assets`, and
/// repaired where the check's report shows what to do: the document as
/// it will land, its report and the notes on what was repaired. A repair
/// that does not make the panel check is still kept: each one is exact.
fn mended(
    validate: &PanelValidator,
    mut document: Value,
    assets: &dyn AssetReader,
) -> (Value, Report, Vec<String>) {
    let mut notes = structure(&mut document);
    let (mut document, mut report) = validated(validate, document, assets);
    // The report names every pipe whose types fail, so one round of fixes
    // covers them all; the document is then checked again as it stands.
    let more = types(&mut document, &report, &|doc| validate(doc, assets));
    if !more.is_empty() {
        notes.extend(more);
        (document, report) = validated(validate, document, assets);
    }
    (document, report, notes)
}

/// `document` checked with `validate` against `assets`, and its report. A
/// panel whose only fault is a test of its own that fails (a status line
/// worded otherwise than the test says) lands without that test, which the
/// report warns of: the smoke test still uses it as built.
fn validated(
    validate: &PanelValidator,
    document: Value,
    assets: &dyn AssetReader,
) -> (Value, Report) {
    let report = validate(&document, assets);
    let Some(dropped) = failing_tests(&report) else {
        return (document, report);
    };
    let mut trimmed = document.clone();
    drop_tests(&mut trimmed, &dropped);
    let mut again = validate(&trimmed, assets);
    if !again.is_ok() {
        return (document, report);
    }
    for (transform, test) in dropped.iter().rev() {
        again.warning(Diagnostic::new(
            Code::TransformTest,
            &format!("/transforms/{transform}/tests/{test}"),
            "this test failed and was left out; the transform landed as built",
        ));
    }
    (trimmed, again)
}

/// The tests `report` says failed, as (transform, index), when every error
/// it holds is one: `None` when it holds another error, or none.
fn failing_tests(report: &pipeui_core::Report) -> Option<Vec<(String, usize)>> {
    let failed: Option<Vec<(String, usize)>> = report
        .errors
        .iter()
        .map(|error| {
            let rest = error.pointer.strip_prefix("/transforms/")?;
            let (transform, test) = rest.split_once("/tests/")?;
            let test = test.parse().ok()?;
            (error.code == Code::TransformTest).then(|| (transform.to_owned(), test))
        })
        .collect();
    failed.filter(|failed| !failed.is_empty())
}

/// `document` without the tests `dropped` names.
fn drop_tests(document: &mut Value, dropped: &[(String, usize)]) {
    let mut sorted = dropped.to_vec();
    sorted.sort_by_key(|(transform, test)| (std::cmp::Reverse(*test), transform.clone()));
    sorted.dedup();
    for (transform, test) in sorted {
        let tests = document
            .pointer_mut(&format!("/transforms/{transform}/tests"))
            .and_then(Value::as_array_mut);
        if let Some(tests) = tests.filter(|tests| test < tests.len()) {
            tests.remove(test);
        }
    }
}

/// `document` with the panel's `id`, `title` and `description` as its own,
/// as its file will hold it.
pub(crate) fn panel_document(
    mut document: Value,
    id: &str,
    title: &str,
    description: &str,
) -> Value {
    if let Value::Object(map) = &mut document {
        map.insert("id".to_string(), id.into());
        map.insert("title".to_string(), title.into());
        map.insert("description".to_string(), description.into());
    }
    document
}

/// The project files a panel document reads or writes as whole files, by
/// path relative to the project root: its `file` sources and sinks.
pub(crate) fn bound_files(document: &Value) -> BTreeSet<String> {
    file_nodes(document)
        .filter_map(|node| node.get("path")?.as_str().map(str::to_string))
        .collect()
}

/// The `file` sources and sinks of a panel document.
fn file_nodes(document: &Value) -> impl Iterator<Item = &Value> {
    ["sources", "sinks"]
        .into_iter()
        .filter_map(|key| document.get(key)?.as_object())
        .flat_map(|nodes| nodes.values())
        .filter(|node| node.get("kind").and_then(Value::as_str) == Some("file"))
}

/// Point every `file` source and sink of the panel document `document`
/// that reads or writes `from` at `to` instead.
pub(crate) fn rebind(document: &mut Value, from: &str, to: &str) {
    for key in ["sources", "sinks"] {
        let Some(nodes) = document.get_mut(key).and_then(Value::as_object_mut) else {
            continue;
        };
        for node in nodes.values_mut() {
            let file = node.get("kind").and_then(Value::as_str) == Some("file");
            if file && node.get("path").and_then(Value::as_str) == Some(from) {
                node["path"] = Value::String(to.to_string());
            }
        }
    }
}

/// Every kind `document` names that `kinds` doesn't have: in its `edits`,
/// and the `of` of its `items` sources and item sinks, each pointing at
/// where it is named.
pub(crate) fn kind_problems(document: &Value, kinds: &KindCatalog) -> Vec<Diagnostic> {
    let known: Vec<&str> = kinds.kinds().iter().map(|kind| kind.id.as_str()).collect();
    let mut named: Vec<(String, &str)> = Vec::new();
    let edits = document.get("edits").and_then(Value::as_array);
    for (at, kind) in edits.into_iter().flatten().enumerate() {
        named.extend(kind.as_str().map(|kind| (format!("/edits/{at}"), kind)));
    }
    for section in ["sources", "sinks"] {
        let nodes = document.get(section).and_then(Value::as_object);
        for (id, node) in nodes.into_iter().flatten() {
            let of = node.get("of").and_then(Value::as_str);
            named.extend(of.map(|kind| (format!("/{section}/{id}/of"), kind)));
        }
    }
    named
        .into_iter()
        .filter(|(_, kind)| kinds.get(kind).is_none())
        .map(|(at, kind)| {
            let message = format!(
                "the project has no kind {kind:?}; its kinds are {}",
                known.join(", ")
            );
            let diagnostic = Diagnostic::new(Code::BadValue, &at, message);
            match did_you_mean(kind, &known) {
                Some(hint) => diagnostic.with_hint(hint),
                None => diagnostic,
            }
        })
        .collect()
}

impl Service {
    /// Add to `report` the kinds `document` names that the project doesn't
    /// have; only the core kinds count when the project's can't be read.
    pub(crate) fn check_kinds(&self, document: &Value, report: &mut Report) {
        let kinds = self.kinds().map(|(kinds, _)| kinds).unwrap_or_default();
        for problem in kind_problems(document, &kinds) {
            report.error(problem);
        }
    }

    /// `panel`, when every kind it names is the project's and its editors
    /// are bound to the items they edit; its id and why not otherwise.
    pub(crate) fn kinds_fit(&self, panel: PanelFile) -> Result<PanelFile, (String, String)> {
        let mut report = Report::new();
        self.check_kinds(&panel.doc, &mut report);
        fails(panel, report)
    }
}

/// `panel`, when its editors are bound to the items they edit
/// ([`binding_problems`]); its id and why not otherwise.
pub(crate) fn bindings_fit(panel: PanelFile) -> Result<PanelFile, (String, String)> {
    fails(panel, Report::new())
}

/// `panel`, when `report` and its bindings hold no error; its id and why
/// not otherwise.
fn fails(panel: PanelFile, mut report: Report) -> Result<PanelFile, (String, String)> {
    for problem in binding_problems(&panel.doc) {
        report.error(problem);
    }
    // A panel keeps its own files in its folder; PolyWright's configuration
    // (its agents, kinds, items, panels and project file) and git's are
    // never a panel's to read or write.
    for path in bound_files(&panel.doc) {
        if crate::focus::below_floor(&path) && !crate::focus::panel_asset(&path) {
            let message = format!(
                "{path} is PolyWright's or git's own state, which a panel never binds: keep the \
                 panel's files in its own folder, .polywright/panels/{}/",
                panel.id
            );
            report.error(Diagnostic::new(Code::BadValue, "sources", message));
        }
    }
    match report.is_ok() {
        true => Ok(panel),
        false => {
            by_id(&mut report, &panel.doc);
            Err((
                panel.id,
                format!("its panel doesn't check:\n{}", report.grouped()),
            ))
        }
    }
}

/// The id an answer gives, when it is JSON with one; [`UNNAMED`] otherwise.
pub(crate) fn answer_id(content: &str) -> String {
    serde_json::from_str::<Value>(content.trim())
        .ok()
        .and_then(|answer| answer.get("id")?.as_str().map(str::to_string))
        .unwrap_or_else(|| UNNAMED.to_string())
}

/// Write `panel`'s file under `root`, or say why it could not be.
pub(crate) fn write(
    root: &Path,
    storage: PanelStorage,
    panel: PanelFile,
) -> Result<PanelFile, (String, String)> {
    match panel::write_panel(root, storage, &panel) {
        Ok(_) => Ok(panel),
        Err(error) => Err((
            panel.id,
            format!("PolyWright couldn't write its file: {error}"),
        )),
    }
}

impl Gathered {
    /// Take the `rejected` panels, each with why, out of those added, and
    /// keep only the added panels' folders: nothing a panel that is not
    /// added wrote in its folder lands.
    pub(crate) fn reject(&mut self, rejected: Vec<(String, String)>) {
        let out: BTreeSet<&str> = rejected.iter().map(|(id, _)| id.as_str()).collect();
        self.added.retain(|(id, _)| !out.contains(id.as_str()));
        let added: BTreeSet<&str> = self.added.iter().map(|(id, _)| id.as_str()).collect();
        self.owned.retain(|id| added.contains(id.as_str()));
        self.rejected = rejected;
    }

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
    /// failed after its builders added panels succeeded with them, since
    /// PolyWright checked and kept each as it came in and its run's later
    /// stages only check and report; why the run failed becomes a note on
    /// `result`. A stopped task stays stopped.
    pub(crate) fn outcome(&self, status: TaskStatus, result: &mut TaskResult) -> TaskStatus {
        match status {
            TaskStatus::Failed { message } if !self.added.is_empty() => {
                result.notes.push(format!("{RUN_ENDED_EARLY}{message}"));
                TaskStatus::Succeeded
            }
            status => status,
        }
    }

    /// Keep what the builder of each panel that may have ended without an
    /// accepted submission did, from the workspace at `work`: those
    /// unfinished, and those the designer's answer, `result`, says failed.
    pub(crate) fn explain(&mut self, work: &Path, result: Option<&TaskResult>) {
        let designed = result
            .and_then(|result| serde_json::from_str::<PanelsDesigned>(result.summary.trim()).ok())
            .unwrap_or_default();
        let unfinished = self.unfinished.iter().map(|(id, _)| id.clone());
        let failed = designed.failed.into_iter().map(|failed| failed.id);
        for id in unfinished.chain(failed) {
            let did = crate::refusals::explain(work, &id);
            self.explained.insert(id, did);
        }
    }

    /// Why the designer says `failed` failed, with Leviath's words for a
    /// builder that ended without its output replaced by what it did.
    fn why_failed(&self, failed: &polywright_backend::tools::PanelFailed) -> String {
        let did = self
            .explained
            .get(&failed.id)
            .map_or(crate::refusals::NEVER_SUBMITTED, String::as_str);
        crate::refusals::reword(&failed.why, &format!("its builder {did}"))
    }

    /// Say in the task's summary what was added and what was not, after
    /// what the designer said: its answer, when it is a `PanelsDesigned`
    /// (or a plan, for a task that ended before it built), becomes readable
    /// text.
    pub(crate) fn report(&self, result: &mut TaskResult) {
        let summary = result.summary.trim();
        let designed = serde_json::from_str::<PanelsDesigned>(summary).ok();
        let planned = serde_json::from_str::<PanelsPlanned>(summary).ok();
        let mut parts = Vec::new();
        if designed.is_none() && planned.is_none() && !summary.is_empty() {
            parts.push(summary.to_string());
        }
        let titles: Vec<&str> = self.added.iter().map(|(_, title)| title.as_str()).collect();
        parts.push(match titles.as_slice() {
            [] => "No panels were added.".to_string(),
            titles => format!("Added {}.", join(titles)),
        });
        let recovered: Vec<&str> = self
            .added
            .iter()
            .filter(|(id, _)| self.recovered.contains(id))
            .map(|(_, title)| title.as_str())
            .collect();
        if !recovered.is_empty() {
            parts.push(format!("{RECOVERED} {}.", join(&recovered)));
        }
        let polish: Vec<String> = self
            .added
            .iter()
            .filter_map(|(id, _)| Some((id, self.polish.get(id)?)))
            .flat_map(|(id, notes)| notes.iter().map(move |note| format!("- {id}: {note}")))
            .collect();
        if !polish.is_empty() {
            parts.push(format!("{POLISH}\n{}", polish.join("\n")));
        }
        let mut missing: Vec<String> = self
            .refused
            .iter()
            .map(|(id, why)| format!("- {id}: refused: {why}"))
            .collect();
        missing.extend(
            self.rejected
                .iter()
                .map(|(id, why)| match self.taken_out.contains(id) {
                    true => format!("- {id}: {REJECTED}, so it was taken out again: {why}"),
                    false => format!("- {id}: {REJECTED}: {why}"),
                }),
        );
        missing.extend(
            self.unfinished
                .iter()
                .map(|(id, why)| match self.explained.get(id) {
                    Some(did) => format!("- {id}: {UNFINISHED}: {why}; its builder {did}"),
                    None => format!("- {id}: {UNFINISHED}: {why}"),
                }),
        );
        // Each panel is said once: what PolyWright found comes first.
        let said: BTreeSet<&str> = self
            .refused
            .iter()
            .chain(&self.rejected)
            .chain(&self.unfinished)
            .map(|(id, _)| id.as_str())
            .collect();
        // What PolyWright accepted wins over what the designer says: a
        // panel it says failed but that was added is not missing, and its
        // notes, which were written from the same wrong picture, are left
        // out.
        let mut contradicted = false;
        if let Some(designed) = &designed {
            let built: BTreeSet<&str> = self.added.iter().map(|(id, _)| id.as_str()).collect();
            let (wrong, failed): (Vec<_>, Vec<_>) = designed
                .failed
                .iter()
                .partition(|failed| built.contains(failed.id.as_str()));
            contradicted = !wrong.is_empty() || (designed.panels.is_empty() && !built.is_empty());
            missing.extend(
                failed
                    .into_iter()
                    .filter(|failed| !said.contains(failed.id.as_str()))
                    .map(|failed| format!("- {}: {}", failed.id, self.why_failed(failed))),
            );
        }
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
        if !self.kept_out.is_empty() {
            parts.push(format!(
                "Kept out: {}. {KEPT_OUT}",
                self.kept_out.join(", ")
            ));
        }
        if let Some(error) = &self.unread {
            parts.push(format!(
                "PolyWright couldn't read the builders' panels: {error}"
            ));
        }
        if let Some(error) = &self.unfenced {
            result.notes.push(format!("{UNFENCED}{error}"));
        }
        let notes = designed
            .map(|designed| designed.notes)
            .or(planned.map(|planned| planned.notes));
        let notes = notes.filter(|notes| !contradicted && !notes.trim().is_empty());
        // The planner's notes are about the plan, made before any panel was
        // built, so a builder's wrong picture never takes them out; said
        // once.
        let plan_notes = self.plan_notes.trim();
        let said = notes
            .as_deref()
            .is_some_and(|notes| notes.trim() == plan_notes);
        if !plan_notes.is_empty() && !said {
            parts.push(plan_notes.to_string());
        }
        parts.extend(notes);
        result.summary = parts.join("\n\n");
    }
}

/// `items` in a sentence: "A", "A and B", "A, B and C".
pub(crate) fn join(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests;

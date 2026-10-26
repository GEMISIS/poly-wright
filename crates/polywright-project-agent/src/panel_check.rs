//! `check_panel`: the panel builders' own check, the one PolyWright runs on
//! their panels as they land, for them to run before they submit.
//!
//! Leviath runs a run's tools itself, and has no tool a host answers, so the
//! check reaches the builders as an MCP server their graph declares
//! ([`with_check_tool`]): PolyWright's own program, started by Leviath as
//! `polywright panel-check-mcp --work <workspace> --project <root> --storage
//! <committed|local>`, speaking MCP over stdio ([`serve`]). Its one tool,
//! [`TOOL`], takes the panel's id (with the title and description the
//! builder will submit), reads the panel file the builder wrote in its
//! workspace, checks it with PolyWright's own panel check against its
//! assets as the project will hold them once it lands, and answers with
//! where its JSON goes wrong, or the whole report: every error, warning and
//! hint, each at its JSON pointer. A panel drastically smaller than its
//! brief asked for is warned about as a likely placeholder
//! ([`placeholder`]). It only reads.
//!
//! Which assets land is told here from the files alone, the way the write
//! fence tells them: the server has no landing engine.
//! PolyWright checks the panel again when it lands, against what the
//! engine says lands, so this check is the builder's help, never the gate.

use std::collections::BTreeSet;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use pipeui_core::host::TransformRunner;
use polywright_backend::tools::PanelBrief;
use polywright_core::kind::KindCatalog;
use polywright_core::panel::{PanelFile, PanelStorage, valid_panel_id};
use polywright_core::store::{FsStateStore, ItemStore};
use serde_json::{Value, json};

use crate::PanelValidator;
use crate::fence::asset_allowed;
use crate::generate::storage_word;
use crate::look_desk::{self, LOOK_POLL, LookRequest, Looked, panel_hash};
use crate::panel_assets::panel_folder;
use crate::panel_smoke::{World, read_agents, reader, refusal, smoke_document};
use crate::panels::{PanelAt, bindings_fit, checked_with_report, panel_document};

use crate::pipeline::{LandingAssets, panel_file};
pub(crate) use explain::by_id;
pub(crate) use repair::{rename_id, structure, told, types};

/// The server's name, which Leviath puts before its tool's.
pub const SERVER: &str = "polywright";

/// The check's tool, as the server names it.
pub const TOOL: &str = "check_panel";

/// PolyWright's subcommand that serves the check.
pub const COMMAND: &str = "panel-check-mcp";

/// The MCP version answered when a client offers none.
pub const PROTOCOL: &str = "2024-11-05";

/// What the tool answers for a panel that checks.
pub const CLEAN: &str = "Clean: it checks as PolyWright will check it when it lands. Submit it \
    exactly as you checked it.";

/// What the tool answers before the report of a panel that does not check.
pub const NOT_CLEAN: &str = "Not clean yet: fix every error below (each pointer says where), \
    then check it again before you submit.";

/// The program Leviath starts the check from: this one, or the AppImage it
/// came in; `polywright` on the `PATH` when neither can be told.
pub fn own_program() -> PathBuf {
    let image = std::env::var_os("APPIMAGE").map(PathBuf::from);
    let program = image.or_else(|| std::env::current_exe().ok());
    program.unwrap_or(PathBuf::from(PROGRAM))
}

/// PolyWright's program, by name.
pub const PROGRAM: &str = "polywright";

/// Where panels are kept, by the word [`CheckSite::args`] gives it.
pub fn storage_of(word: &str) -> Option<PanelStorage> {
    match word {
        "committed" => Some(PanelStorage::Committed),
        "local" => Some(PanelStorage::Local),
        _ => None,
    }
}

/// The tool's name as a builder's stage lists it: `<server>__<tool>`.
pub fn tool_name(server: &str) -> String {
    format!("{server}__{TOOL}")
}

/// The recipe tool, as the server names it: a recipe's whole panel and
/// assets, read when a builder needs it rather than given to every one.
pub const RECIPE_TOOL: &str = "read_recipe";

/// The recipe tool's name as a builder's stage lists it.
pub fn recipe_tool_name(server: &str) -> String {
    format!("{server}__{RECIPE_TOOL}")
}

/// The recipe tool as `tools/list` describes it.
pub fn recipe_tool_spec() -> Value {
    json!({
        "name": RECIPE_TOOL,
        "description": "Read a recipe whole: what it is for, its complete, checked panel \
            document and its assets. Recipes are starting points to adapt; the `recipes` \
            index names them.",
        "inputSchema": {
            "type": "object",
            "properties": {"id": {"type": "string", "description": "The recipe's id, as the index names it."}},
            "required": ["id"]
        }
    })
}

/// The recipe `args` names, whole, and whether it is an error: one that
/// isn't there says which there are.
pub fn read_recipe(args: &Value) -> (String, bool) {
    let id = args["id"].as_str().unwrap_or_default();
    let guide = crate::builder_briefs::recipe_guide(id);
    if !guide.is_empty() {
        return (guide, false);
    }
    let names: Vec<&str> = polywright_core::pipe_recipes::recipes()
        .iter()
        .map(|recipe| recipe.name)
        .collect();
    let known = names.join(", ");
    (
        format!("There is no recipe {id:?}. The recipes are: {known}."),
        true,
    )
}

/// The guide tool, as the server names it: one topic of the panel format
/// (an element's props and ports, the sinks, the commands), read when a
/// builder needs it rather than carried on every turn.
pub const GUIDE_TOOL: &str = "read_guide";

/// The guide tool's name as a builder's stage lists it.
pub fn guide_tool_name(server: &str) -> String {
    format!("{server}__{GUIDE_TOOL}")
}

/// The guide tool as `tools/list` describes it.
pub fn guide_tool_spec() -> Value {
    json!({
        "name": GUIDE_TOOL,
        "description": "Read one topic of the panel format whole: an element by its name \
            (button, table, form, ...) for its props and ports, or sources, sinks, transforms, \
            commands, editors, items, open-targets, well-known-types, webviews, live-views, \
            approvals, opening, recipes, example. The guide you carry names the topics.",
        "inputSchema": {
            "type": "object",
            "properties": {"topic": {"type": "string", "description": "The topic, or an element's name."}},
            "required": ["topic"]
        }
    })
}

/// The topic `args` names, whole, and whether it is an error: a topic that
/// isn't there says which there are.
pub fn read_guide(args: &Value) -> (String, bool) {
    let topic = args["topic"].as_str().unwrap_or_default();
    match polywright_agents::read_guide(topic) {
        Ok(text) => (text, false),
        Err(why) => (why, true),
    }
}

/// Where a check reads a panel's assets from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckSite {
    /// The task's workspace, where the builder writes.
    pub work: PathBuf,
    /// The project, which holds what the workspace does not change.
    pub project: PathBuf,
    /// Where the run keeps its panels.
    pub storage: PanelStorage,
    /// How long the check of a submitted panel that works waits for PolyWright to
    /// judge its screenshot (up to [`crate::LOOK_WAIT`]); zero asks for no look.
    pub look_wait: Duration,
}

impl CheckSite {
    /// The server's arguments for this site, after [`COMMAND`].
    pub fn args(&self) -> Vec<String> {
        vec![
            COMMAND.to_string(),
            "--work".to_string(),
            self.work.display().to_string(),
            "--project".to_string(),
            self.project.display().to_string(),
            "--storage".to_string(),
            storage_word(self.storage).to_string(),
        ]
    }
}

impl CheckSite {
    /// The project as a smoke run's world: its kinds and items as its store
    /// holds them, the agents PolyWright left in the workspace (none called
    /// missing when it left none), and files from the workspace first.
    pub(crate) fn world(&self) -> World {
        let store = FsStateStore::new(&self.project);
        let kinds = store.load_kinds().unwrap_or_default();
        let kinds = KindCatalog::with_project(kinds).0;
        let read = reader(Some(self.work.clone()), self.project.clone());
        World::of_project(&store, &self.project, &kinds, read_agents(&self.work), read)
            .with_docs(&[&self.work, &self.project])
    }
}

/// What a check is asked: the panel's id, its title and description when
/// the builder gives them, and the file to check when it is not the
/// panel's own.
#[derive(Debug, serde::Deserialize)]
struct Asked {
    /// The panel's id; by default the name of `path`'s file.
    #[serde(default)]
    id: Option<String>,
    /// Its title; by default its file's own, else its id.
    #[serde(default)]
    title: Option<String>,
    /// What it is for; by default its file's own.
    #[serde(default)]
    description: Option<String>,
    /// The file, by path in the workspace.
    #[serde(default)]
    path: Option<String>,
}

/// The report on the panel `args` names (`{id}` or `{path}`, with its title
/// and description when given) in its file at `site`, and whether it is an
/// error: as PolyWright will check it when it lands, with a warning when it
/// looks like a placeholder for what its brief asked for ([`placeholder`]).
/// With `runner`, a panel that checks is also used, headless, as
/// PolyWright's smoke test uses it when it lands,
/// with the project's items and agents, and what doesn't work is an error.
///
/// Its screenshot is not judged here: only a submission's is ([`validate`]),
/// so a builder checking as it works never waits for a look. A file whose
/// submission was refused for its look is told so again, with what blocks
/// it, so what the check last said of it keeps the findings.
pub fn check(
    validate: &PanelValidator,
    runner: Option<&dyn TransformRunner>,
    site: &CheckSite,
    args: &Value,
) -> (String, bool) {
    checked(validate, runner, site, args, false)
}

/// The report [`check`] gives on the panel `args` names; with `look`, a
/// panel that works has its screenshot judged too ([`looked_wrong`]).
fn checked(
    validate: &PanelValidator,
    runner: Option<&dyn TransformRunner>,
    site: &CheckSite,
    args: &Value,
    look: bool,
) -> (String, bool) {
    let asked: Asked = match serde_json::from_value(args.clone()) {
        Ok(asked) => asked,
        Err(error) => return (format!("{ASK_BY_ID} ({error})"), true),
    };
    let path = asked.path.as_deref();
    if let Some(path) = path.filter(|path| !inside(path)) {
        return (
            format!("{path} is not a path inside the workspace. {ASK_BY_ID}"),
            true,
        );
    }
    let from_path = path
        .and_then(|path| Path::new(path).file_stem())
        .map(|stem| stem.to_string_lossy().into_owned());
    let Some(id) = asked.id.clone().or(from_path) else {
        return (ASK_BY_ID.to_string(), true);
    };
    let at = PanelAt {
        work: &site.work,
        storage: site.storage,
        path,
    };
    let judged = judge(validate, runner, site, (at, look), id.clone(), &asked);
    if path.is_none() {
        remember(&site.work, &id, &judged.0);
    }
    judged
}

/// The report on the panel `id` in its file `at` in `site`, as [`check`]
/// gives it, with the title and description `asked` gives; its look judged
/// too with `look`.
fn judge(
    validate: &PanelValidator,
    runner: Option<&dyn TransformRunner>,
    site: &CheckSite,
    (at, look): (PanelAt<'_>, bool),
    id: String,
    asked: &Asked,
) -> (String, bool) {
    let own = at.document(&id).unwrap_or_default();
    let said = |key: &str| own.get(key).and_then(Value::as_str).map(str::to_string);
    let title = asked
        .title
        .clone()
        .or_else(|| said("title"))
        .unwrap_or(id.clone());
    let description = asked.description.clone().or_else(|| said("description"));
    let content = json!({"id": id, "title": title, "description": description.unwrap_or_default()});
    let assets = |id: &str| {
        let landing = landing(&site.work, site.storage, id);
        LandingAssets::new(&site.work, &site.project, site.storage, id, Some(&landing))
    };
    // What has one fix is fixed in the builder's own file first, so its next
    // edit and check see the names as they are now.
    let fixed = mend_file(validate, site, at, &id, &content, &assets);
    // Structure first, then use, then look: each is told only once the one
    // before it is clean, so a builder fixes things in the order they depend.
    let checked = checked_with_report(validate, &content.to_string(), at, assets).and_then(
        |(panel, report, notes)| {
            let panel = bindings_fit(panel)?;
            let Some(runner) = runner else {
                return Ok((panel, report, notes));
            };
            let smoke = smoke_document(&panel.doc, &assets(&panel.id), runner, &site.world());
            match smoke.report.is_ok() {
                true => Ok((panel, report, notes)),
                false => Err((panel.id, refusal(&smoke.report))),
            }
        },
    );
    match checked {
        Ok((panel, report, notes)) => {
            // A submitted panel that works has its screenshot judged before
            // it is accepted, so its builder fixes the look in the same turn;
            // a check of a file already judged says the verdict again.
            let judged = runner.and_then(|_| match look {
                true => looked_wrong(site, at, &panel),
                false => look_desk::verdict_on(&site.work, &panel.id, &at.text(&panel.id)?)
                    .and_then(|verdict| verdict.repair_text(&panel.id)),
            });
            if let Some(wrong) = judged {
                return (
                    with_notes(with_notes(wrong, &notes, false), &fixed, true),
                    true,
                );
            }
            let brief = std::fs::read_to_string(site.work.join(brief_file(&panel.id)));
            let stub = brief.ok().and_then(|brief| placeholder(&panel.doc, &brief));
            let mut text = format!("{}: {CLEAN}", panel.id);
            if let Some(stub) = stub {
                text = format!("{}: {stub}\n{CLEAN}", panel.id);
            }
            if !report.warnings.is_empty() {
                text.push_str(&format!(" Worth fixing first:\n{}", report.grouped()));
            }
            (
                with_notes(with_notes(text, &notes, false), &fixed, true),
                false,
            )
        }
        Err((id, why)) => (
            with_notes(format!("{id}: {NOT_CLEAN}\n{why}"), &fixed, true),
            true,
        ),
    }
}

/// Make the repairs that need no judgment ([`repair::repaired`]) in the
/// panel's own file in the workspace, and say what was done. A file named
/// by `path`, or one that can't be read or written, is left alone: the
/// check then repairs it only in what it checks.
fn mend_file(
    validate: &PanelValidator,
    site: &CheckSite,
    at: PanelAt<'_>,
    id: &str,
    content: &Value,
    assets: &dyn Fn(&str) -> LandingAssets,
) -> Vec<String> {
    let document = at.document(id).ok().filter(|_| at.path.is_none());
    let field = |key: &str| content[key].as_str().unwrap_or_default();
    let document = document.map(|document| {
        let document = panel_document(document, id, field("title"), field("description"));
        repair::repaired(validate, document, &assets(id))
    });
    let Some((document, notes)) = document.filter(|(_, notes)| !notes.is_empty()) else {
        return Vec::new();
    };
    let text = serde_json::to_string_pretty(&document).unwrap_or_default();
    match std::fs::write(site.work.join(at.file(id)), text) {
        Ok(()) => notes,
        Err(error) => {
            tracing::warn!(%error, panel = %id, "the repairs were not written to the panel's file");
            Vec::new()
        }
    }
}

/// `text`, then what was repaired on the way, when something was.
fn with_notes(text: String, notes: &[String], in_file: bool) -> String {
    match notes.is_empty() {
        true => text,
        false => format!("{text}\n{}", told(notes, in_file)),
    }
}

/// What to fix in `panel`'s look, from its file `at` in `site`'s
/// workspace, when PolyWright judged its screenshot and it needs work.
fn looked_wrong(site: &CheckSite, at: PanelAt<'_>, panel: &PanelFile) -> Option<String> {
    let text = at.text(&panel.id).unwrap_or_default();
    let request = LookRequest {
        hash: panel_hash(&text),
        title: panel.title.clone(),
        description: panel.description.clone(),
    };
    match look_desk::ask(&site.work, &panel.id, &request, site.look_wait, LOOK_POLL) {
        Looked::Verdict(verdict) => verdict.repair_text(&panel.id),
        Looked::Skipped => None,
    }
}

/// The verdict on a builder's submission `args` (its [`SUBMISSION`], the
/// answer as text) for Leviath's validator tool: `{"ok": true}` when its
/// panel checks clean as [`check`] checks it, and otherwise `{"ok": false,
/// "reason"}` with the check's report, which goes back to the builder as
/// the submission's refusal. Nothing is recorded until it passes.
pub fn validate(
    validate: &PanelValidator,
    runner: Option<&dyn TransformRunner>,
    site: &CheckSite,
    args: &Value,
) -> Value {
    let submission = args[SUBMISSION].as_str().unwrap_or_default();
    let answer = serde_json::from_str::<Value>(submission)
        .ok()
        .filter(Value::is_object);
    let Some(answer) = answer else {
        return json!({"ok": false, "reason": NOT_AN_ANSWER});
    };
    let asked = json!({
        "id": answer["id"],
        "title": answer["title"],
        "description": answer["description"],
    });
    // Each refusal is counted, so a builder refused every time is told
    // plainly when it ends ([`crate::refusals`]).
    let id = answer["id"].as_str().unwrap_or_default();
    match checked(validate, runner, site, &asked, true) {
        (_, false) => {
            crate::refusals::clear(&site.work, id, None);
            json!({"ok": true})
        }
        (report, true) => {
            crate::refusals::record(&site.work, id, None, &report);
            json!({"ok": false, "reason": report})
        }
    }
}

/// Why a submission that isn't an object is refused.
pub const NOT_AN_ANSWER: &str = "Submit one JSON object: {\"id\", \"title\", \"description\"}.";

/// The argument the validator tool takes the submission in.
pub const SUBMISSION: &str = "submission";

/// The validator tool, as the server names it.
pub const VALIDATE_TOOL: &str = "validate_panel";

/// The validator tool's name as a builder's stage lists it.
pub fn validate_tool_name(server: &str) -> String {
    format!("{server}__{VALIDATE_TOOL}")
}

/// The validator tool as `tools/list` describes it.
pub fn validate_tool_spec() -> Value {
    json!({
        "name": VALIDATE_TOOL,
        "description": "PolyWright's check of a submitted panel, which Leviath runs on each \
            submission before it is recorded: never call it yourself; use check_panel.",
        "inputSchema": {
            "type": "object",
            "properties": {SUBMISSION: {"type": "string", "description": "The submission, as JSON text."}},
            "required": [SUBMISSION]
        }
    })
}

/// Where, in the task's workspace, the check leaves what it last said of
/// each panel, as `<id>.md`: a builder that ends before its panel checks
/// clean leaves its file and this, for whoever finishes it.
pub const LAST_DIR: &str = ".polywright/local/panel-check/last";

/// What the check last said of the panel `id`, by path in the workspace.
pub fn last_file(id: &str) -> String {
    format!("{LAST_DIR}/{id}.md")
}

/// What the check last said of the panel `id` in the workspace at `work`,
/// when it checked it.
pub(crate) fn last_check(work: &Path, id: &str) -> Option<String> {
    std::fs::read_to_string(work.join(last_file(id))).ok()
}

/// Leave `text`, what the check just said of the panel `id`, in the
/// workspace at `work` ([`LAST_DIR`]); one that can't be left is only
/// logged.
fn remember(work: &Path, id: &str, text: &str) {
    if !valid_panel_id(id) {
        return;
    }
    let dir = work.join(LAST_DIR);
    let written = std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(dir.join(format!("{id}.md")), text));
    if let Err(error) = written {
        tracing::warn!(%error, panel = %id, "what the check said was not kept");
    }
}

/// What a check asked for no panel is told.
pub const ASK_BY_ID: &str = "Pass the panel's id (its file is .polywright/panels/<id>.json, or \
    .polywright/local/panels/<id>.json when panels are kept locally), or `path`, the file's path \
    in the workspace.";

/// Whether `path` is a relative path that stays inside the workspace.
fn inside(path: &str) -> bool {
    let path = Path::new(path);
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
}

/// Where, in the task's workspace, the check finds each panel's brief, as
/// `<id>.md`: PolyWright leaves them there when the builder starts.
pub const BRIEFS_DIR: &str = ".polywright/local/panel-check/briefs";

/// The brief of the panel `id`, by path in the workspace.
fn brief_file(id: &str) -> String {
    format!("{BRIEFS_DIR}/{id}.md")
}

/// Leave each of `briefs` in the workspace at `work` ([`BRIEFS_DIR`]), for
/// the check to weigh a panel against what its brief asked for. A brief
/// that cannot be written is only logged: the check then has no brief to
/// weigh that panel against.
pub(crate) fn write_briefs(work: &Path, briefs: &[PanelBrief]) {
    let dir = work.join(BRIEFS_DIR);
    let valid = briefs.iter().filter(|brief| valid_panel_id(&brief.id));
    for brief in valid {
        let file = dir.join(format!("{}.md", brief.id));
        let written =
            std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(file, &brief.brief));
        if let Err(error) = written {
            tracing::warn!(%error, panel = %brief.id, "the panel check has no brief");
        }
    }
}

/// Element kinds that are everyday words as well, so a brief naming them
/// may not mean the element.
const EVERYDAY: [&str; 6] = ["text", "number", "select", "split", "code", "log"];

/// A warning when the panel document `doc` is drastically smaller than its
/// `brief` asked for: the brief names at least two element kinds, and the
/// panel has no more than half as many elements. A heuristic, never an
/// error: a builder that gave up and submitted a stub hears so before it
/// submits.
pub fn placeholder(doc: &Value, brief: &str) -> Option<String> {
    let catalog = polywright_core::pipe_catalog::catalog();
    let kinds = catalog.kinds();
    let named = |word: &str| {
        let word = word.to_lowercase();
        let single = word.strip_suffix('s').unwrap_or(&word).to_string();
        let found = kinds
            .iter()
            .find(|kind| **kind == word || **kind == single)?;
        (!EVERYDAY.contains(found)).then_some(*found)
    };
    let mut asked: Vec<&str> = Vec::new();
    let words = brief.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
    for kind in words.filter_map(named) {
        if !asked.contains(&kind) {
            asked.push(kind);
        }
    }
    let mut has: Vec<&str> = Vec::new();
    elements(&doc["ui"], &kinds, &mut has);
    if asked.len() < 2 || has.len() * 2 > asked.len() {
        return None;
    }
    let quoted =
        |kinds: &[&str]| -> Vec<String> { kinds.iter().map(|kind| format!("`{kind}`")).collect() };
    let asked = quoted(&asked);
    let asked: Vec<&str> = asked.iter().map(String::as_str).collect();
    let shown = quoted(&has).join(", ");
    let count = match has.len() {
        0 => "no elements".to_string(),
        1 => format!("1 element ({shown})"),
        many => format!("{many} elements ({shown})"),
    };
    Some(format!(
        "This looks like a placeholder; the brief asked for {}, but the panel has {count}. \
         Build what the brief describes before you submit.",
        crate::panels::join(&asked)
    ))
}

/// The element kinds in `ui`, one per element, among `kinds`, into `found`.
fn elements<'a>(ui: &Value, kinds: &[&'a str], found: &mut Vec<&'a str>) {
    match ui {
        Value::Object(fields) => {
            let kind = fields.get("kind").and_then(Value::as_str);
            if let Some(kind) = kind.and_then(|kind| kinds.iter().find(|known| **known == kind)) {
                found.push(kind);
            }
            fields
                .values()
                .for_each(|value| elements(value, kinds, found));
        }
        Value::Array(items) => items.iter().for_each(|item| elements(item, kinds, found)),
        _ => {}
    }
}

/// The files in the panel `id`'s folder, kept in `storage`, in the
/// workspace at `work` that would land, by path in the project: regular
/// files of an allowed type within their caps.
fn landing(work: &Path, storage: PanelStorage, id: &str) -> BTreeSet<String> {
    let folder = panel_folder(work, storage, id);
    let prefix = panel_file(storage, id);
    let prefix = prefix.trim_end_matches(".json");
    let mut found = BTreeSet::new();
    let mut dirs = vec![folder.clone()];
    while let Some(dir) = dirs.pop() {
        let entries = std::fs::read_dir(&dir).into_iter().flatten().flatten();
        for path in entries.map(|entry| entry.path()) {
            if path.is_dir() && !path.is_symlink() {
                dirs.push(path);
            } else if asset_allowed(&path)
                && let Ok(rest) = path.strip_prefix(&folder)
            {
                let parts: Vec<String> = rest
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect();
                found.insert(format!("{prefix}/{}", parts.join("/")));
            }
        }
    }
    found
}

/// The tool as `tools/list` describes it.
pub fn tool_spec() -> Value {
    json!({
        "name": TOOL,
        "description": "Check your panel's file as PolyWright will check it when it lands: \
            the document you wrote to .polywright/panels/<id>.json (or \
            .polywright/local/panels/<id>.json) against the panel format and the assets you \
            wrote, running each transform's inline tests, and using it as a user would. Its \
            screenshot is judged when you submit. Pass the panel's id, and the title \
            and description you will submit. Answers that it is clean, or where its JSON goes \
            wrong, or every error, warning and hint at its JSON pointer.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "id": {"type": "string", "description": "The panel's id, as your brief gives it: it names the panel's file."},
                "title": {"type": "string", "description": "Its title, as you will submit it."},
                "description": {"type": "string", "description": "What it is for, in a line, as you will submit it."},
                "path": {"type": "string", "description": "Only to check another file than the panel's own: its path in the workspace."}
            }
        }
    })
}

/// Serve the check over MCP: one JSON-RPC message per line from `input`,
/// each answer one line to `output`, until `input` ends.
///
/// # Errors
///
/// Reading `input` or writing `output` failed.
pub fn serve(
    validate: &PanelValidator,
    runner: Option<&dyn TransformRunner>,
    site: &CheckSite,
    input: impl BufRead,
    output: &mut dyn Write,
) -> io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(answer) = answer(validate, runner, site, &line) {
            writeln!(output, "{answer}")?;
            output.flush()?;
        }
    }
    Ok(())
}

/// The answer to the JSON-RPC message `line`; `None` for a notification.
fn answer(
    checker: &PanelValidator,
    runner: Option<&dyn TransformRunner>,
    site: &CheckSite,
    line: &str,
) -> Option<Value> {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Some(failure(Value::Null, -32700, "not JSON"));
    };
    let id = message.get("id")?.clone();
    let params = &message["params"];
    let result = match message["method"].as_str().unwrap_or_default() {
        "initialize" => Ok(json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or(PROTOCOL),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": SERVER, "version": env!("CARGO_PKG_VERSION")}
        })),
        "ping" => Ok(json!({})),
        "tools/list" => {
            let mut tools = vec![
                tool_spec(),
                recipe_tool_spec(),
                guide_tool_spec(),
                validate_tool_spec(),
            ];
            tools.extend(crate::panel_tools::specs());
            Ok(json!({"tools": tools}))
        }
        "tools/call" if crate::panel_tools::serves(params["name"].as_str().unwrap_or_default()) => {
            let name = params["name"].as_str().unwrap_or_default();
            let arguments = &params["arguments"];
            let called = crate::panel_tools::call(checker, site, runner, name, arguments);
            let (text, error) = called.unwrap_or_default();
            Ok(json!({"content": [{"type": "text", "text": text}], "isError": error}))
        }
        "tools/call" if params["name"] == VALIDATE_TOOL => {
            let verdict = validate(checker, runner, site, &params["arguments"]);
            let text = verdict.to_string();
            Ok(json!({"content": [{"type": "text", "text": text}], "isError": false}))
        }
        "tools/call" if params["name"] == RECIPE_TOOL => {
            let (text, error) = read_recipe(&params["arguments"]);
            Ok(json!({"content": [{"type": "text", "text": text}], "isError": error}))
        }
        "tools/call" if params["name"] == GUIDE_TOOL => {
            let (text, error) = read_guide(&params["arguments"]);
            Ok(json!({"content": [{"type": "text", "text": text}], "isError": error}))
        }
        "tools/call" if params["name"] == TOOL => {
            let (text, error) = check(checker, runner, site, &params["arguments"]);
            Ok(json!({"content": [{"type": "text", "text": text}], "isError": error}))
        }
        "tools/call" => Err((-32602, format!("there is no tool {}", params["name"]))),
        method => Err((-32601, format!("there is no method {method:?}"))),
    };
    Some(match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err((code, message)) => failure(id, code, &message),
    })
}

/// A JSON-RPC error answer to `id`.
fn failure(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// `graph`, a panel builder's, with the check: its server, started from
/// the program `program` for `site`, its tool on the stage that finishes
/// panels, and allowed there without asking. A builder's every
/// submission is judged by the same check before Leviath records it
/// ([`VALIDATE_TOOL`] as its output's `validator_tool`), so a panel that
/// doesn't check, or whose look needs work, is never accepted: its builder
/// hears why and fixes it in the same turn.
///
/// The server is always called [`SERVER`], whatever the site: Leviath keys
/// a connection by the server's whole launch spec (command and arguments,
/// which carry the workspace), so runs that name their servers alike
/// still each reach their own. (Leviath #1034 changed no schema, flag or
/// capability a startup probe could detect, so an older `lev` is not told
/// to update: its runs of one name would share a client.)
pub fn with_check_tool(graph: &mut Value, program: &Path, site: &CheckSite) {
    let server = SERVER;
    graph["mcp_servers"] = json!([{
        "name": server,
        "command": program.display().to_string(),
        "args": site.args(),
    }]);
    let names = [
        tool_name(server),
        recipe_tool_name(server),
        guide_tool_name(server),
    ];
    let validator = validate_tool_name(server);
    for name in names.iter().chain([&validator]) {
        graph["tool_permissions"][name] = json!("allow");
    }
    // Only the builders check panels: the check stage after them routes
    // what PolyWright already judged, and has no use for the check.
    let builder = polywright_backend::tools::PANEL_BUILDER_STAGE;
    let stages = graph["stages"].as_array_mut().into_iter().flatten();
    for stage in stages.filter(|stage| stage["name"] == builder) {
        if let Some(tools) = stage.get_mut("tools").and_then(Value::as_array_mut) {
            tools.extend(names.iter().map(|name| json!(name)));
            // Leviath calls only a tool the stage is given.
            tools.push(json!(validator));
        }
        // Their answers land in regions of their own, not the conversation.
        let routed = [
            (&names[0], CHECKS_REGION),
            (&names[1], RECIPES_REGION),
            (&names[2], GUIDES_REGION),
            (&validator, CHECKS_REGION),
        ];
        for (tool, region) in routed {
            stage["tool_routing"]["tool_regions"][tool] = json!(region);
        }
        stage["output"]["validator_tool"] = json!({
            "tool": validator,
            "content_arg": SUBMISSION,
        });
    }
    crate::panel_tools::with_panel_tools(graph, server);
}

/// Every tool the check's server serves, as a stage lists it: allowed
/// without asking, since they only read.
pub fn check_tools(server: &str) -> Vec<String> {
    let mut tools = vec![
        tool_name(server),
        recipe_tool_name(server),
        guide_tool_name(server),
        validate_tool_name(server),
    ];
    tools.extend(crate::panel_tools::tool_names(server));
    tools
}

/// The region the check's and the validator's answers go to.
const CHECKS_REGION: &str = "checks";

/// The region a recipe read whole goes to.
const RECIPES_REGION: &str = "recipes_read";

/// The region a guide topic read whole goes to: its own, so reading recipes
/// never evicts it and it is never evicted with them.
pub(crate) const GUIDES_REGION: &str = "guides_read";

mod explain;
#[cfg(test)]
mod explain_tests;
mod repair;
#[cfg(test)]
mod repair_tests;
#[cfg(test)]
mod tests;

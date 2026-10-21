//! The panel designer's guardrails (contract 16.7), held by PolyWright since
//! Leviath cannot limit what a stage writes.
//!
//! - **Scope lock.** Every run is told, in its `scope` input, the existing
//!   panels it may change and how many new ones it may create: up to
//!   [`STARTING_PANELS`] new ones and no existing one for a new project's
//!   starting panels, otherwise as many new panels as its dispatch names
//!   (one when it names none, at most [`MAX_NEW_PANELS`]) plus the existing
//!   panels its task names by id. Collection holds it to that: a builder's panel
//!   outside the scope is not added, and a panel file outside it is put
//!   back.
//! - **Write fence.** Before the task lands, every path its workspace
//!   changed outside `docs/` and the panel folders is put back, through
//!   [`Lander::revert`](polywright_core::landing::Lander::revert), and the
//!   task's summary says so. The fence fails closed: when those paths
//!   cannot be put back, only the paths it allows land, and when what the
//!   task changed cannot be told, nothing lands and the task says why. A
//!   panel landed while its siblings were still being built only ever took
//!   its own files through the fence. A panel's own data and assets live in
//!   `.polywright/panels/<id>/`, which only a panel the run may own may
//!   change, and only with files of the types [`ASSET_EXTENSIONS`] lists,
//!   within [`TEXT_ASSET_CAP`] ([`WASM_ASSET_CAP`] for a wasm component),
//!   and never a symbolic link. Its file, `.polywright/panels/<id>.json`,
//!   its builder writes, and PolyWright reads, checks and writes again as
//!   it keeps panels: one PolyWright never accepted is put back. Panel state,
//!   `.polywright/pipeui/` and everything else in `.polywright/local/`
//!   besides its panels, is never a builder's to write.
//! - **Recipes first.** Every run gets pipeui's recipes in its `recipes`
//!   input, and starts each panel from one.

use std::collections::BTreeSet;
use std::path::Path;

use polywright_core::panel;
use polywright_core::task::TaskRecord;

use crate::generate::{DESIGN_TASK, storage_word};
use crate::panels::{Gathered, PANEL_DESIGNER};
use crate::service::Service;
use crate::tasks::{Launch, changed_file};

/// The most panels a new project starts with. A project's panels are
/// editors of its workflow's stages, one per stage that edits a kind, and a
/// workflow that makes things takes several (writing, then drawing, then
/// drafting, then finishing, then putting the pieces together): five is
/// common. Six is as many as the builder fans out to at once
/// ([`MAX_NEW_PANELS`]), so every starting panel is built in one round.
pub(crate) const STARTING_PANELS: usize = MAX_NEW_PANELS;

/// The panels a run may create later when its task names none to create,
/// beside the existing ones it names.
pub(crate) const NEW_PANELS: usize = 1;

/// The most new panels a later run may create, however many its task asks
/// for: as many as the builder fans out to at once.
pub(crate) const MAX_NEW_PANELS: usize = 6;

/// What starts the constraint that names the new panels a designer task
/// asks for ([`DispatchArgs::new_panels`]), kept with its record so its
/// scope is the same after a restart.
///
/// [`DispatchArgs::new_panels`]: polywright_backend::tools::DispatchArgs::new_panels
pub(crate) const NEW_PANELS_LINE: &str = "New panels this task asks for, one per tool: ";

/// Where panel files live, committed and local.
pub(crate) const PANEL_DIRS: [&str; 2] = [".polywright/panels/", ".polywright/local/panels/"];

/// The folder a panel designer may write any file in.
pub(crate) const DOCS: &str = "docs/";

/// The file types a panel's folder may hold.
pub(crate) const ASSET_EXTENSIONS: [&str; 14] = [
    "js", "mjs", "wasm", "html", "css", "json", "md", "svg", "png", "jpg", "jpeg", "webp", "gif",
    "txt",
];

/// The most bytes an asset other than a wasm component may have.
pub(crate) const TEXT_ASSET_CAP: u64 = pipeui_core::compile::TEXT_CAP as u64;

/// The most bytes a wasm component may have.
pub(crate) const WASM_ASSET_CAP: u64 = pipeui_core::compile::WASM_CAP as u64;

/// What a panel designer run may change.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Scope {
    /// The existing panels it may change, by id.
    pub(crate) panels: BTreeSet<String>,
    /// How many new panels it may create.
    pub(crate) new: usize,
    /// The panels that exist already, by id: every one outside `panels` is
    /// read-only context.
    pub(crate) existing: BTreeSet<String>,
}

impl Scope {
    /// The scope as the designer's `scope` input says it.
    pub(crate) fn words(&self) -> String {
        let changeable = match self.panels.is_empty() {
            true => "none".to_string(),
            false => self.panels.iter().cloned().collect::<Vec<_>>().join(", "),
        };
        let others: Vec<&str> = self
            .existing
            .difference(&self.panels)
            .map(String::as_str)
            .collect();
        let others = match others.as_slice() {
            [] => "No other panel exists.".to_string(),
            others => format!(
                "These panels are read-only context: don't change their files: {}.",
                others.join(", ")
            ),
        };
        format!(
            "Existing panels you may change: {changeable}.\nNew panels you may create: at most \
             {}.\n{others}",
            self.new
        )
    }

    /// Why a builder's panel `id` is outside the scope, or `None` when it
    /// may be built: then it is in `owned`, which holds the panels the run
    /// may own so far.
    pub(crate) fn refuses(&self, id: &str, owned: &mut BTreeSet<String>) -> Option<String> {
        if !panel::valid_panel_id(id) || owned.contains(id) {
            return None;
        }
        if self.existing.contains(id) {
            return Some(format!(
                "it is an existing panel this run may not change; name {id} in the task to \
                 change it"
            ));
        }
        let created = owned.difference(&self.panels).count();
        match created < self.new {
            true => {
                owned.insert(id.to_string());
                None
            }
            false => Some(format!(
                "this run may create at most {} new {}",
                self.new,
                match self.new {
                    1 => "panel",
                    _ => "panels",
                }
            )),
        }
    }
}

/// Where a path a panel designer changed falls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fenced {
    /// It may stay.
    Kept,
    /// A panel file it may not change: put it back, as out of scope.
    Panel,
    /// Anywhere else: put it back, as outside the fence.
    Out,
}

/// Where `path` falls, for a run that wrote the panels `written` and may
/// own the panels `owned`.
pub(crate) fn fenced(path: &str, written: &BTreeSet<&str>, owned: &BTreeSet<String>) -> Fenced {
    let Some(rest) = PANEL_DIRS.iter().find_map(|dir| path.strip_prefix(dir)) else {
        return match path.starts_with(DOCS) {
            true => Fenced::Kept,
            false => Fenced::Out,
        };
    };
    let kept = match rest.split_once('/') {
        // The panel's own folder: its data and assets.
        Some((id, _)) => owned.contains(id),
        // The panel's file, which only PolyWright writes.
        None => rest
            .strip_suffix(".json")
            .is_some_and(|id| written.contains(id)),
    };
    match kept {
        true => Fenced::Kept,
        false => Fenced::Panel,
    }
}

/// Where `path`, as the workspace in `dir` holds it, falls: as [`fenced`]
/// says, except that a file in a panel's folder that isn't an allowed
/// asset ([`asset_allowed`]) is put back as outside the fence.
pub(crate) fn fenced_in(
    dir: &Path,
    path: &str,
    written: &BTreeSet<&str>,
    owned: &BTreeSet<String>,
) -> Fenced {
    let in_folder = PANEL_DIRS
        .iter()
        .find_map(|panels| path.strip_prefix(panels))
        .is_some_and(|rest| rest.contains('/'));
    match fenced(path, written, owned) {
        Fenced::Kept if in_folder && !asset_allowed(&dir.join(path)) => Fenced::Out,
        other => other,
    }
}

/// Whether the file at `file`, in a panel's folder, may stay: gone (a
/// removal), or a regular file (never a link) of an allowed type within its
/// size cap.
pub(crate) fn asset_allowed(file: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(file) else {
        return true;
    };
    let extension = file
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let cap = match extension.as_str() {
        "wasm" => WASM_ASSET_CAP,
        _ => TEXT_ASSET_CAP,
    };
    meta.is_file() && ASSET_EXTENSIONS.contains(&extension.as_str()) && meta.len() <= cap
}

impl Service {
    /// The scope of the panel designer task `record`.
    pub(crate) fn scope_of(&self, record: &TaskRecord) -> Scope {
        let mut texts = vec![record.title.as_str(), record.instructions.as_str()];
        texts.extend(record.constraints.iter().map(String::as_str));
        self.designer_scope(&texts)
    }

    /// The scope of a panel designer task asked for in `texts`, its title,
    /// task and constraints: a new project's starting panels when its task
    /// is PolyWright's own [`DESIGN_TASK`], even after a restart, otherwise
    /// the existing panels `texts` name by id, and as many new panels as
    /// its [`NEW_PANELS_LINE`] names ([`NEW_PANELS`] when it names none, at
    /// most [`MAX_NEW_PANELS`]).
    pub(crate) fn designer_scope(&self, texts: &[&str]) -> Scope {
        let existing = self.existing_panels();
        if texts.contains(&DESIGN_TASK) {
            return Scope {
                panels: BTreeSet::new(),
                new: STARTING_PANELS,
                existing,
            };
        }
        let words: BTreeSet<String> = texts
            .iter()
            .flat_map(|text| {
                text.to_lowercase()
                    .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .collect();
        let asked = new_panels_in(texts);
        let new = asked.difference(&existing).count();
        Scope {
            panels: existing.intersection(&words).cloned().collect(),
            new: new.clamp(NEW_PANELS, MAX_NEW_PANELS),
            existing,
        }
    }

    /// Every panel the project has, by id: its panel files, committed or
    /// local, and the panels its workspace lists.
    pub(crate) fn existing_panels(&self) -> BTreeSet<String> {
        let files = panel::read_panels(&self.project.root)
            .into_iter()
            .filter_map(|(_, panel)| panel.ok().map(|panel| panel.id));
        let listed = self.store.load_workspace().ok().into_iter();
        let listed = listed.flat_map(|workspace| workspace.views.into_iter().map(|view| view.id));
        files.chain(listed).collect()
    }

    /// Put back every path the designer task `record`'s workspace changed
    /// that it may not keep, noting each in `gathered`. The fence fails
    /// closed: when what it may not keep cannot be put back, `gathered`
    /// says why and which paths alone may land; when the workspace cannot
    /// be checked at all, it says why, and nothing lands.
    pub(crate) fn fence(&self, record: &TaskRecord, gathered: &mut Gathered) {
        let workspace = self.workspace_of(record);
        let changes = match self.lander.changes(&workspace) {
            Ok(changes) => changes,
            Err(error) => {
                gathered.unfenced = Some(error.to_string());
                return;
            }
        };
        let written: BTreeSet<&str> = gathered.added.iter().map(|(id, _)| id.as_str()).collect();
        let (mut kept, mut reverted, mut kept_out) = (Vec::new(), Vec::new(), Vec::new());
        for path in changes.iter().map(|change| changed_file(change).path) {
            match fenced_in(&workspace.dir, &path, &written, &gathered.owned) {
                Fenced::Kept => kept.push(path),
                Fenced::Panel => reverted.push(path),
                Fenced::Out => kept_out.push(path),
            }
        }
        let back: Vec<String> = reverted.iter().chain(&kept_out).cloned().collect();
        if back.is_empty() {
            return;
        }
        match self.lander.revert(&workspace, &back) {
            Ok(()) => {
                gathered.reverted = reverted;
                gathered.kept_out = kept_out;
            }
            Err(error) => {
                gathered.unfenced = Some(error.to_string());
                gathered.allowed = Some(kept);
            }
        }
    }

    /// Give a panel designer `launch` its scope, the recipes, where its
    /// panels are kept, and the project's kinds, agents and workflow, which
    /// its panels edit and start.
    pub(crate) fn designer_inputs(&self, launch: &mut Launch) {
        if launch.args.specialist != PANEL_DESIGNER {
            return;
        }
        // The new panels it asks for go with its constraints, which its
        // record keeps, and which the planner reads.
        let asked = std::mem::take(&mut launch.args.new_panels);
        launch.args.constraints.extend(new_panels_line(&asked));
        let args = &launch.args;
        let mut texts = vec![args.title.as_str(), args.task.as_str()];
        texts.extend(args.constraints.iter().map(String::as_str));
        let scope = self.designer_scope(&texts);
        // The recipes that suit what the project is come first.
        let project = crate::context::project_block(self.manifest().as_ref(), &self.project.name);
        let about = format!("{}\n{project}\n{}", texts.join("\n"), self.kinds_input());
        launch.context.extend([
            ("scope".to_string(), scope.words()),
            ("recipes".to_string(), recipe_index(&about)),
            (
                "storage".to_string(),
                storage_word(self.panel_storage()).to_string(),
            ),
            ("kinds".to_string(), self.kinds_input()),
            ("workflow".to_string(), self.workflow_input()),
            ("capabilities".to_string(), self.capabilities_text()),
        ]);
    }

    /// The panel designer's `capabilities` input: for each of the
    /// project's kinds, which agent makes it (and the model it makes its
    /// files with, when it is routed to one), or that none does, so a
    /// panel's New and Make again start the agent that really makes that
    /// kind, and the media in its parts is never written as text.
    ///
    /// A seam: the models-and-media summary the Project Agent and every
    /// specialist are given takes its place once it is in.
    pub(crate) fn capabilities_text(&self) -> String {
        let kinds = self.kinds().map(|(kinds, _)| kinds).unwrap_or_default();
        let mut makers: Vec<(String, String, String)> = self
            .project_specialists()
            .into_iter()
            .flat_map(|agent| {
                let model = agent
                    .route
                    .as_ref()
                    .map(|route| format!(", with {}/{}", route.provider, route.model))
                    .unwrap_or_default();
                let made: Vec<String> = agent.produces.iter().map(|k| k.kind.to_string()).collect();
                made.into_iter()
                    .map(move |kind| (kind, agent.id.clone(), model.clone()))
            })
            .collect();
        let starting = self.state().starting_agents.clone();
        for agent in starting.values() {
            for kind in &agent.produces {
                let note = format!(" ({})", crate::starting::BEING_SET_UP);
                makers.push((kind.kind.to_string(), agent.id.clone(), note));
            }
        }
        let own = self.store.load_kinds().unwrap_or_default();
        let mut lines = vec![CAPABILITIES_HEAD.to_string()];
        for kind in own.iter().filter_map(|def| kinds.get(def.id.as_str())) {
            let media: Vec<String> = kind
                .parts
                .iter()
                .map(|slot| format!("{} ({})", slot.name, slot.accepts.join(", ")))
                .collect();
            let files = match media.is_empty() {
                true => String::new(),
                false => format!("; its files: {}", media.join(", ")),
            };
            let by: Vec<String> = makers
                .iter()
                .filter(|(made, _, _)| made == kind.id.as_str())
                .map(|(_, agent, note)| format!("the agent {agent}{note}"))
                .collect();
            let who = match by.is_empty() {
                true => NO_MAKER.to_string(),
                false => format!("made by {}", by.join(" or ")),
            };
            lines.push(format!("- {}: {who}{files}", kind.id));
        }
        lines.join("\n")
    }
}

/// What the `capabilities` input starts with.
pub(crate) const CAPABILITIES_HEAD: &str = "Who makes each kind, and its files. A panel's New and \
    Make again for a kind dispatch the agent that makes it, named here; its media files are made \
    by that agent's model, never written as text. A panel's native editors are for the \
    user's own touch-ups.";

/// What the `capabilities` input says of a kind no agent makes.
pub(crate) const NO_MAKER: &str = "no agent makes it: the user makes it in the panel (a form or a \
    native editor), or a command does";

/// The constraint that names the new panels `asked`, each a valid id, once
/// and at most [`MAX_NEW_PANELS`] of them; `None` when none is.
pub(crate) fn new_panels_line(asked: &[String]) -> Option<String> {
    let mut ids: Vec<&str> = Vec::new();
    let valid = asked
        .iter()
        .map(|id| id.trim())
        .filter(|id| panel::valid_panel_id(id));
    for id in valid {
        if !ids.contains(&id) && ids.len() < MAX_NEW_PANELS {
            ids.push(id);
        }
    }
    (!ids.is_empty()).then(|| format!("{NEW_PANELS_LINE}{}.", ids.join(", ")))
}

/// The new panels a [`new_panels_line`] among `texts` names.
pub(crate) fn new_panels_in(texts: &[&str]) -> BTreeSet<String> {
    texts
        .iter()
        .flat_map(|text| text.lines())
        .filter_map(|line| line.trim().strip_prefix(NEW_PANELS_LINE))
        .flat_map(|ids| ids.trim_end_matches('.').split(','))
        .map(str::trim)
        .filter(|id| panel::valid_panel_id(id))
        .map(str::to_string)
        .collect()
}

/// The recipes, as a compact index for the designer's `recipes` input,
/// those suiting what the project is (`about`) first; a builder reads its
/// recipe whole with the read_recipe tool.
pub(crate) fn recipe_index(about: &str) -> String {
    polywright_core::pipe_recipes::recipe_index(about)
}

#[cfg(test)]
mod tests;

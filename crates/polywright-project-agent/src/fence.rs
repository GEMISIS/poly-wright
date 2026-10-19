//! The panel designer's guardrails (contract 16.7), held by PolyWright since
//! Leviath cannot limit what a stage writes.
//!
//! - **Scope lock.** Every run is told, in its `scope` input, the existing
//!   panels it may change and how many new ones it may create: up to
//!   [`STARTING_PANELS`] new ones and no existing one for a new project's
//!   starting panels, otherwise one new panel plus the existing panels its
//!   task names by id. Collection holds it to that: a builder's panel
//!   outside the scope is not added, and a panel file outside it is put
//!   back.
//! - **Write fence.** Before the task lands, every path its workspace
//!   changed outside `docs/` and the panel folders is put back, and the
//!   task's summary says so. A panel landed while its siblings were still
//!   being built only ever took its own files through the fence. A panel's own data lives in
//!   `.polywright/panels/<id>/`, which only a panel the run may own may
//!   change; its file, `.polywright/panels/<id>.json`, only PolyWright
//!   writes, from a builder's checked panel.
//! - **Recipes first.** Every run gets the recipes in its `recipes` input,
//!   and starts each panel from one.

use std::collections::BTreeSet;

use polywright_core::panel;
use polywright_core::task::TaskRecord;

use crate::generate::{DESIGN_TASK, storage_word};
use crate::panels::{Gathered, PANEL_DESIGNER};
use crate::pipeline::changed_path;
use crate::service::Service;
use crate::tasks::Launch;

/// The most panels a new project starts with.
pub(crate) const STARTING_PANELS: usize = 4;

/// The panels a run may create later, beside the ones its task names.
pub(crate) const NEW_PANELS: usize = 1;

/// Where panel files live, committed and local.
pub(crate) const PANEL_DIRS: [&str; 2] = [".polywright/panels/", ".polywright/local/panels/"];

/// The folder a panel designer may write any file in.
pub(crate) const DOCS: &str = "docs/";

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
    /// [`NEW_PANELS`] new panels and the existing panels `texts` name by id.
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
        Scope {
            panels: existing.intersection(&words).cloned().collect(),
            new: NEW_PANELS,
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
    /// that it may not keep, noting each in `gathered`. When the workspace
    /// cannot be checked, `gathered` says why. A task with a workspace in
    /// the landing engine is checked there, any other in its git worktree.
    pub(crate) fn fence(&self, record: &TaskRecord, gathered: &mut Gathered) {
        let workspace = self.workspace_of(record);
        let changes = match &workspace {
            Some((lander, workspace)) => lander
                .changes(workspace)
                .map(|changes| {
                    changes
                        .iter()
                        .map(changed_path)
                        .map(str::to_string)
                        .collect()
                })
                .map_err(|error| error.to_string()),
            None => self
                .vcs
                .worktree_changes(&record.workdir)
                .map_err(|error| error.to_string()),
        };
        let changes: Vec<String> = match changes {
            Ok(changes) => changes,
            Err(error) => {
                gathered.unfenced = Some(error);
                return;
            }
        };
        let written: BTreeSet<&str> = gathered.added.iter().map(|(id, _)| id.as_str()).collect();
        let (mut reverted, mut kept_out) = (Vec::new(), Vec::new());
        for path in changes {
            match fenced(&path, &written, &gathered.owned) {
                Fenced::Kept => {}
                Fenced::Panel => reverted.push(path),
                Fenced::Out => kept_out.push(path),
            }
        }
        let back: Vec<String> = reverted.iter().chain(&kept_out).cloned().collect();
        if back.is_empty() {
            return;
        }
        let put_back = match &workspace {
            Some((lander, workspace)) => lander
                .revert(workspace, &back)
                .map_err(|error| error.to_string()),
            None => self
                .vcs
                .revert_paths(&record.workdir, &back)
                .map_err(|error| error.to_string()),
        };
        match put_back {
            Ok(()) => {
                gathered.reverted = reverted;
                gathered.kept_out = kept_out;
            }
            Err(error) => gathered.unfenced = Some(error),
        }
    }

    /// Give a panel designer `launch` its scope, the recipes, and where its
    /// panels are kept.
    pub(crate) fn designer_inputs(&self, launch: &mut Launch) {
        if launch.args.specialist != PANEL_DESIGNER {
            return;
        }
        let args = &launch.args;
        let mut texts = vec![args.title.as_str(), args.task.as_str()];
        texts.extend(args.constraints.iter().map(String::as_str));
        let scope = self.designer_scope(&texts);
        launch.context.extend([
            ("scope".to_string(), scope.words()),
            ("recipes".to_string(), recipe_brief()),
            (
                "storage".to_string(),
                storage_word(self.panel_storage()).to_string(),
            ),
        ]);
    }
}

/// The recipes, in brief, for the designer's `recipes` input: each with
/// when to use it and its guide, which a builder is handed with its panel.
pub(crate) fn recipe_brief() -> String {
    polywright_a2ui::recipe_brief()
}

#[cfg(test)]
mod tests;

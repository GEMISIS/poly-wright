//! What each panel builder is handed: its whole brief, written as a file in
//! the builder's workspace, and the short fan-out item that points at it.
//!
//! A builder has a few tens of turns, and every turn it spends finding
//! things out is one it can't spend fixing its panel: builders that had to
//! list folders, read the project's kinds and read their recipes ran out of
//! turns before their panel checked clean. So the brief holds everything a
//! builder needs to start: what to build, the project's facts, its kinds
//! and agents, and the recipes it starts from, whole.

use std::collections::BTreeMap;
use std::path::Path;

use polywright_backend::tools::PanelBrief;
use polywright_core::panel;
use polywright_core::panel_versions::PanelState;
use serde_json::{Value, json};

use crate::version_tools::panel_body;

/// What a builder rebuilding a panel the project has is told, before the
/// panel as it is now.
pub(crate) const BUILD_ON: &str = "This panel exists already: build on it as it is now, below. \
    Keep everything your brief doesn't ask you to change (its elements and their ids, its \
    sources, pipes, commands, transforms and their files), and change what it asks for. Never \
    start it over from memory or from the recipe.";

/// The most bytes of a panel's assets a builder rebuilding it is shown.
pub(crate) const CURRENT_BYTES: usize = 24 * 1024;

/// The most recipes a brief carries whole.
pub(crate) const MAX_RECIPES: usize = 3;

/// Where, in the builder's workspace, each builder's whole brief is kept, as
/// `<id>.md`: its task, the project facts its panel needs and its recipes.
pub(crate) const BUILDER_BRIEFS_DIR: &str = ".polywright/local/panel-build";

/// What a brief file ends with: that nothing more needs finding out.
pub(crate) const ALL_HERE: &str = "Everything you need to start is above: don't list folders, \
    and don't read other panels, the project's kinds or another recipe. Make your panel now \
    with the polywright__panel_* tools, never by writing its file.";

/// What a builder's `task` says, after the panel's title and id, when its
/// whole brief is in the file `path`.
pub(crate) fn brief_pointer(path: &str) -> String {
    format!(
        "Your whole brief is in {path}: read it first, with read_file. It holds what to build, \
         the facts about the project and its kinds your panel needs, and the recipes it starts \
         from, whole: everything you need to start."
    )
}

/// The builder's `briefs` input: its fan-out's items, one per planned
/// panel. A brief for a panel the project has, in `current`, carries that
/// panel as it is now, to build on; `kinds` is the project's kinds and
/// agents in words, for every builder.
///
/// The build stage copies these items into its `fan_out` call, and a model
/// copying tens of kilobytes of escaped JSON (a recipe's whole panel, a
/// panel as it is now) gets it wrong. So each builder's whole brief is
/// written to [`BUILDER_BRIEFS_DIR`] in the workspace at `work`, which every
/// builder shares, and its item only says where to read it. A brief that
/// can't be written goes in its item whole, as the builder's own inputs,
/// with its recipes named to read, not copied.
pub(crate) fn briefs_input(
    work: &Path,
    briefs: &[PanelBrief],
    current: &BTreeMap<String, PanelState>,
    kinds: &str,
) -> String {
    let items: Vec<Value> = briefs
        .iter()
        .map(|brief| {
            // A new build of a panel starts with no sections' plan.
            crate::panel_sections::forget(work, &brief.id);
            let heading = format!("{} ({})", brief.title, brief.id);
            let mut task = format!("{heading}\n\n{}", brief.brief);
            if let Some(state) = current.get(&brief.id) {
                let now = panel_body(&brief.id, state, CURRENT_BYTES);
                task.push_str(&format!("\n\n{BUILD_ON}\n\n{now}"));
            }
            let whole = Whole {
                task: &task,
                facts: &brief.facts,
                kinds,
                recipes: &recipe_ids(&brief.recipe),
            };
            match write_builder_brief(work, &brief.id, &whole) {
                Some(path) => json!({
                    "id": brief.id,
                    "inputs": {"task": format!("{heading}\n\n{}", brief_pointer(&path))}
                }),
                None => json!({
                    "id": brief.id,
                    "inputs": {
                        "task": task,
                        "project": brief.facts,
                        "recipes": recipe_pointer(&brief.recipe)
                    }
                }),
            }
        })
        .collect();
    serde_json::to_string_pretty(&items).expect("JSON values always serialize")
}

/// A builder's whole brief.
struct Whole<'a> {
    /// What to build.
    task: &'a str,
    /// The project's facts its panel needs.
    facts: &'a str,
    /// The project's kinds and agents, in words.
    kinds: &'a str,
    /// The recipes it starts from, by id.
    recipes: &'a [&'static str],
}

impl Whole<'_> {
    /// The brief as its file holds it.
    fn text(&self) -> String {
        let mut text = format!("# Your brief\n\n{}\n", self.task);
        if !self.facts.trim().is_empty() {
            text.push_str(&format!("\n# The project\n\n{}\n", self.facts));
        }
        if !self.kinds.trim().is_empty() {
            text.push_str(&format!(
                "\n# The project's kinds and agents\n\n{}\n",
                self.kinds
            ));
        }
        for id in self.recipes {
            text.push_str(&format!(
                "\n# The recipe {id}\n\nA starting point, not a template: change, drop and add \
                 what your brief needs.\n\n{}\n",
                recipe_brief(id)
            ));
        }
        text.push_str(&format!("\n{ALL_HERE}\n"));
        text
    }
}

/// Write the whole brief of the panel `id`'s builder into the workspace at
/// `work`, and say where, relative to it: `None`, logged, when it can't be
/// written or `id` can't name a file.
fn write_builder_brief(work: &Path, id: &str, whole: &Whole<'_>) -> Option<String> {
    if !panel::valid_panel_id(id) {
        return None;
    }
    let path = format!("{BUILDER_BRIEFS_DIR}/{id}.md");
    let written = std::fs::create_dir_all(work.join(BUILDER_BRIEFS_DIR))
        .and_then(|()| std::fs::write(work.join(&path), whole.text()));
    match written {
        Ok(()) => Some(path),
        Err(error) => {
            tracing::warn!(%error, panel = %id, "a panel builder's brief goes in its item whole");
            None
        }
    }
}

/// The recipes a brief's `recipe` names, by id: one, or a few separated by
/// commas or spaces, each once, those PolyWright has, at most
/// [`MAX_RECIPES`].
pub(crate) fn recipe_ids(recipe: &str) -> Vec<&'static str> {
    let mut ids: Vec<&'static str> = Vec::new();
    let named = recipe.split(|c: char| c == ',' || c.is_whitespace());
    for found in named.filter_map(polywright_core::pipe_recipes::get) {
        if !ids.contains(&found.name) && ids.len() < MAX_RECIPES {
            ids.push(found.name);
        }
    }
    ids
}

/// Where a builder whose brief names the recipes `recipe` starts, when its
/// brief goes in its item: a pointer to read each whole, on demand; empty
/// when there is no such recipe.
pub(crate) fn recipe_pointer(recipe: &str) -> String {
    let ids = recipe_ids(recipe);
    if ids.is_empty() {
        return String::new();
    }
    let named: Vec<String> = ids.iter().map(|id| format!("`{id}`")).collect();
    format!(
        "Your panel starts from {}: make it with polywright__panel_from_recipe (its params are \
         in the tool's answer when they don't fit), then change what your brief needs with the \
         polywright__panel_* tools. A recipe is a starting point, not a template.",
        crate::panels::join(&named.iter().map(String::as_str).collect::<Vec<_>>()),
    )
}

/// The recipe `id` as a builder's brief carries it: what it is for, how
/// to make it with polywright__panel_from_recipe, the params it takes
/// (as JSON Schema) and its outline; never its whole document, which
/// PolyWright writes. Empty when there is no such recipe.
pub(crate) fn recipe_brief(id: &str) -> String {
    let Some(recipe) = polywright_core::pipe_recipes::get(id) else {
        return String::new();
    };
    let params = crate::panel_recipe::takes(id).unwrap_or_default();
    let outline = crate::panel_doc::outline(&recipe.document(), &|_| true);
    format!(
        "{}: {}\n\nMake it with polywright__panel_from_recipe {{\"panel\": <your panel's id>, \
         \"recipe\": \"{id}\", \"params\": {{...}}}}, or as one section of your panel with \
         \"section\". PolyWright writes it, wired and checked, with its assets; then change \
         what your brief needs with the polywright__panel_* tools.\n\nIts params (JSON \
         Schema): {params}\n\nWhat it makes:\n{outline}",
        recipe.name, recipe.summary
    )
}

/// The recipe `id`, whole, for one builder: what it is for, its panel
/// document and its assets; empty when there is no such recipe.
pub(crate) fn recipe_guide(id: &str) -> String {
    polywright_core::pipe_recipes::get(id)
        .map(|recipe| {
            let assets: String = recipe
                .assets
                .iter()
                .map(|(path, text)| format!("\n\nIts asset {path}:\n{text}"))
                .collect();
            format!(
                "{}: {}\n\nA complete panel in this recipe:\n{}{assets}",
                recipe.name, recipe.summary, recipe.panel
            )
        })
        .unwrap_or_default()
}

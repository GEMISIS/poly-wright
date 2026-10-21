//! What each panel builder is handed: its whole brief, written as a file in
//! the builder's workspace, and the short fan-out item that points at it.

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

/// Where, in the builder's workspace, each builder's whole brief is kept, as
/// `<id>.md`: its task, the project facts its panel needs and its recipe's
/// guide.
pub(crate) const BUILDER_BRIEFS_DIR: &str = ".polywright/local/panel-build";

/// What a builder's `task` says, after the panel's title and id, when its
/// whole brief is in the file `path`.
pub(crate) fn brief_pointer(path: &str) -> String {
    format!(
        "Your whole brief is in {path}: read it first, with read_file. It holds what to build, \
         the facts about the project your panel needs, and the guide of the recipe it starts \
         from."
    )
}

/// The builder's `briefs` input: its fan-out's items, one per planned
/// panel. A brief for a panel the project has, in `current`, carries that
/// panel as it is now, to build on.
///
/// The build stage copies these items into its `fan_out` call, and a model
/// copying tens of kilobytes of escaped JSON (a recipe's whole panel, a
/// panel as it is now) gets it wrong. So each builder's whole brief is
/// written to [`BUILDER_BRIEFS_DIR`] in the workspace at `work`, which every
/// builder shares, and its item only says where to read it. A brief that
/// can't be written goes in its item whole, as the builder's own inputs.
pub(crate) fn briefs_input(
    work: &Path,
    briefs: &[PanelBrief],
    current: &BTreeMap<String, PanelState>,
) -> String {
    let items: Vec<Value> = briefs
        .iter()
        .map(|brief| {
            let heading = format!("{} ({})", brief.title, brief.id);
            let mut task = format!("{heading}\n\n{}", brief.brief);
            if let Some(state) = current.get(&brief.id) {
                let now = panel_body(&brief.id, state, CURRENT_BYTES);
                task.push_str(&format!("\n\n{BUILD_ON}\n\n{now}"));
            }
            let recipes = recipe_pointer(&brief.recipe);
            match write_builder_brief(work, &brief.id, &task, &brief.facts, &recipes) {
                Some(path) => json!({
                    "id": brief.id,
                    "inputs": {"task": format!("{heading}\n\n{}", brief_pointer(&path))}
                }),
                None => json!({
                    "id": brief.id,
                    "inputs": {"task": task, "project": brief.facts, "recipes": recipes}
                }),
            }
        })
        .collect();
    serde_json::to_string_pretty(&items).expect("JSON values always serialize")
}

/// Write the whole brief of the panel `id`'s builder into the workspace at
/// `work`, and say where, relative to it: `None`, logged, when it can't be
/// written or `id` can't name a file.
fn write_builder_brief(
    work: &Path,
    id: &str,
    task: &str,
    facts: &str,
    recipes: &str,
) -> Option<String> {
    if !panel::valid_panel_id(id) {
        return None;
    }
    let path = format!("{BUILDER_BRIEFS_DIR}/{id}.md");
    let mut text = format!("# Your brief\n\n{task}\n");
    if !facts.trim().is_empty() {
        text.push_str(&format!("\n# The project\n\n{facts}\n"));
    }
    if !recipes.trim().is_empty() {
        text.push_str(&format!("\n# Where to start\n\n{recipes}\n"));
    }
    let written = std::fs::create_dir_all(work.join(BUILDER_BRIEFS_DIR))
        .and_then(|()| std::fs::write(work.join(&path), text));
    match written {
        Ok(()) => Some(path),
        Err(error) => {
            tracing::warn!(%error, panel = %id, "a panel builder's brief goes in its item whole");
            None
        }
    }
}

/// Where a builder whose brief names the recipe `id` starts: a pointer to
/// read it whole, on demand; empty when there is no such recipe.
pub(crate) fn recipe_pointer(id: &str) -> String {
    match polywright_core::pipe_recipes::get(id) {
        Some(recipe) => format!(
            "Your panel starts from the recipe `{}`: read it whole with \
             polywright__read_recipe {{\"id\": \"{}\"}}, then adapt it to your brief. It is \
             a starting point, not a template: change, drop and add what your brief needs.",
            recipe.name, recipe.name
        ),
        None => String::new(),
    }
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

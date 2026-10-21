//! PolyWright's recipes: pipeui's own ([`pipeui_core::recipes`]), and the
//! ones built on the project's items ([`crate::pipe_catalog`]'s `items`
//! source and item sinks), which only PolyWright's catalog checks. Each is
//! generic: an agent sets the kind (`of`, `edits`) and the agent a
//! `dispatch` starts, and adapts the rest.

use pipeui_core::recipes::{self, Recipe};

/// The recipes on the project's items, in brief order.
pub const ITEM_RECIPES: &[Recipe] = &[
    Recipe {
        name: "item-board",
        summary: "Every item of one kind in a table beside a preview of the picked one's first picture and clip; New and Make again start the project's agent (dispatch) on nothing or on the picked item, with the agent's live state (agent_status) on a badge and the buttons busy while it works.",
        panel: include_str!("pipe_recipes/item-board/panel.json"),
        assets: &[
            (
                "transforms/rows.js",
                include_str!("pipe_recipes/item-board/transforms/rows.js"),
            ),
            (
                "transforms/picked.js",
                include_str!("pipe_recipes/item-board/transforms/picked.js"),
            ),
            (
                "transforms/again.js",
                include_str!("pipe_recipes/item-board/transforms/again.js"),
            ),
        ],
    },
    Recipe {
        name: "item-editor",
        summary: "One item at a time, chosen from a dropdown: its fields in a form saved back to its record (item_update), its first picture, clip and sound beside a table of its files, a New that makes an empty one to fill in (item_create), and a Delete that always asks (item_delete).",
        panel: include_str!("pipe_recipes/item-editor/panel.json"),
        assets: &[
            (
                "transforms/choices.js",
                include_str!("pipe_recipes/item-editor/transforms/choices.js"),
            ),
            (
                "transforms/current.js",
                include_str!("pipe_recipes/item-editor/transforms/current.js"),
            ),
            (
                "transforms/save.js",
                include_str!("pipe_recipes/item-editor/transforms/save.js"),
            ),
            (
                "transforms/forget.js",
                include_str!("pipe_recipes/item-editor/transforms/forget.js"),
            ),
            (
                "transforms/blank.js",
                include_str!("pipe_recipes/item-editor/transforms/blank.js"),
            ),
        ],
    },
    Recipe {
        name: "timeline",
        summary: "A kind's items in order with their clips and sounds: play the current one, play through to the next when it ends, pick one from the list, move one earlier or later (its order field, through item_update), and add one at the end (item_create).",
        panel: include_str!("pipe_recipes/timeline/panel.json"),
        assets: &[
            (
                "transforms/sequence.js",
                include_str!("pipe_recipes/timeline/transforms/sequence.js"),
            ),
            (
                "transforms/pick-row.js",
                include_str!("pipe_recipes/timeline/transforms/pick-row.js"),
            ),
            (
                "transforms/playing.js",
                include_str!("pipe_recipes/timeline/transforms/playing.js"),
            ),
            (
                "transforms/next.js",
                include_str!("pipe_recipes/timeline/transforms/next.js"),
            ),
            (
                "transforms/move.js",
                include_str!("pipe_recipes/timeline/transforms/move.js"),
            ),
            (
                "transforms/append.js",
                include_str!("pipe_recipes/timeline/transforms/append.js"),
            ),
        ],
    },
];

/// Every recipe PolyWright offers: pipeui's, then the item recipes.
pub fn recipes() -> Vec<&'static Recipe> {
    recipes::recipes().iter().chain(ITEM_RECIPES).collect()
}

/// The recipe called `name`.
pub fn get(name: &str) -> Option<&'static Recipe> {
    recipes().into_iter().find(|recipe| recipe.name == name)
}

/// One line per recipe, for an agent choosing where to start.
pub fn recipe_brief() -> String {
    recipes()
        .iter()
        .map(|recipe| format!("- {}: {}\n", recipe.name, recipe.summary))
        .collect()
}

#[cfg(test)]
mod tests;

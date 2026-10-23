//! PolyWright's recipes: pipeui's own ([`pipeui_core::recipes`]), and the
//! ones built on the project's items ([`crate::pipe_catalog`]'s `items`
//! source and item sinks), which only PolyWright's catalog checks. Each is
//! generic: an agent sets the kind (`of`, `edits`) and the agent a
//! `dispatch` starts, and adapts the rest.

use pipeui_core::recipes::{self, Recipe};

mod declared;

/// The recipes on the project's items, in brief order.
pub const ITEM_RECIPES: &[Recipe] = &[
    Recipe {
        name: "item-board",
        categories: &["items"],
        summary: "Every item of one kind in a table beside a preview of the picked one's first picture and clip; New and Make again start the project's agent (dispatch) on nothing or on the picked item, with the agent's live state (agent_status) on a badge and the buttons busy while it works.",
        panel: include_str!("pipe_recipes/item-board/panel.json"),
        params: declared::ITEM_BOARD,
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
            ("transforms/ready.js", SHARED_READY),
            ("transforms/finished.js", SHARED_FINISHED),
        ],
    },
    Recipe {
        name: "item-editor",
        categories: &["items"],
        summary: "One item at a time, chosen from a dropdown: its fields in a form saved back to its record (item_update), its first picture, clip and sound beside a table of its files, a New that makes an empty one to fill in (item_create), and a Delete that always asks (item_delete).",
        panel: include_str!("pipe_recipes/item-editor/panel.json"),
        params: declared::ITEM_EDITOR,
        assets: &[
            (
                "transforms/current.js",
                include_str!("pipe_recipes/item-editor/transforms/current.js"),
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
        categories: &["items", "media"],
        summary: "A kind's items in order with their clips and sounds: play the current one, play through to the next when it ends, pick one from the list, move one earlier or later (its order field, through item_update), and add one at the end (item_create).",
        panel: include_str!("pipe_recipes/timeline/panel.json"),
        params: declared::TIMELINE,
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
    Recipe {
        name: "item-sprite-editor",
        categories: &["items", "art", "game"],
        summary: "A kind's pictures edited in place: pick an item in a table and paint its picture in a raster (tools, colors, undo, Save through item_part, which records it); Generate new and Regenerate (the whole picture or the selected area) start the agent that makes them (dispatch), bound to its live state (agent_status).",
        panel: include_str!("pipe_recipes/item-sprite-editor/panel.json"),
        params: declared::ITEM_SPRITE_EDITOR,
        assets: &[
            (
                "transforms/current.js",
                include_str!("pipe_recipes/item-sprite-editor/transforms/current.js"),
            ),
            ("transforms/again.js", SHARED_AGAIN),
            ("transforms/fresh.js", SHARED_FRESH),
            ("transforms/finished.js", SHARED_FINISHED),
            ("transforms/ready.js", SHARED_READY),
            ("transforms/saved.js", SHARED_SAVED),
        ],
    },
    Recipe {
        name: "item-map-editor",
        categories: &["items", "game"],
        summary: "A kind's maps (a JSON tile document part) edited in place: pick an item and paint its map in a tile_grid whose tiles are another kind's pictures (one item's picture per tile, or one linked picture cut into cells, chosen in a dropdown), with a tile palette, layers and an object form; Save through item_part; Generate new and Regenerate start the agent (dispatch), bound to its live state (agent_status).",
        panel: include_str!("pipe_recipes/item-map-editor/panel.json"),
        params: declared::ITEM_MAP_EDITOR,
        assets: &[
            (
                "transforms/current.js",
                include_str!("pipe_recipes/item-map-editor/transforms/current.js"),
            ),
            (
                "transforms/link.js",
                include_str!("pipe_recipes/item-map-editor/transforms/link.js"),
            ),
            (
                "transforms/cells.js",
                include_str!("pipe_recipes/item-map-editor/transforms/cells.js"),
            ),
            (
                "transforms/palette.js",
                include_str!("pipe_recipes/item-map-editor/transforms/palette.js"),
            ),
            (
                "transforms/seal.js",
                include_str!("pipe_recipes/item-map-editor/transforms/seal.js"),
            ),
            ("transforms/again.js", SHARED_AGAIN),
            ("transforms/fresh.js", SHARED_FRESH),
            ("transforms/finished.js", SHARED_FINISHED),
            ("transforms/ready.js", SHARED_READY),
            ("transforms/saved.js", SHARED_SAVED),
        ],
    },
    Recipe {
        name: "item-clip-timeline",
        categories: &["items", "media"],
        summary: "A kind's edit lists (a JSON lanes document part) cut in place: choose or make an item, add other items' clips, pictures and sounds from a media tree as spans on lanes, preview them under the playhead (cue), Save through item_part, and Export through the agent (dispatch) or, with ffmpeg in the evidence, a make command.",
        panel: include_str!("pipe_recipes/item-clip-timeline/panel.json"),
        params: declared::ITEM_CLIP_TIMELINE,
        assets: &[
            (
                "transforms/current.js",
                include_str!("pipe_recipes/item-clip-timeline/transforms/current.js"),
            ),
            (
                "transforms/library.js",
                include_str!("pipe_recipes/item-clip-timeline/transforms/library.js"),
            ),
            (
                "transforms/span.js",
                include_str!("pipe_recipes/item-clip-timeline/transforms/span.js"),
            ),
            (
                "transforms/add.js",
                include_str!("pipe_recipes/item-clip-timeline/transforms/add.js"),
            ),
            (
                "transforms/opened.js",
                include_str!("pipe_recipes/item-clip-timeline/transforms/opened.js"),
            ),
            (
                "transforms/preview.js",
                include_str!("pipe_recipes/item-clip-timeline/transforms/preview.js"),
            ),
            (
                "transforms/export.js",
                include_str!("pipe_recipes/item-clip-timeline/transforms/export.js"),
            ),
            (
                "transforms/blank.js",
                include_str!("pipe_recipes/item-clip-timeline/transforms/blank.js"),
            ),
            ("transforms/finished.js", SHARED_FINISHED),
            ("transforms/ready.js", SHARED_READY),
            ("transforms/saved.js", SHARED_SAVED),
        ],
    },
];

/// The recipes on an agent's tasks rather than the project's items, for a
/// project whose agents work on code or documents by focus: they need
/// PolyWright's `agent_status` source and `open` targets, so only its
/// catalog checks them.
pub const CODE_RECIPES: &[Recipe] = &[Recipe {
    name: "task-board",
    categories: &["software", "any"],
    summary: "One agent's tasks, going and ended: status, what changed (counted from the files) and in which top-level areas, and anything noted such as work beyond the agent's focus; pick one to read it in full, Open task, or Review and undo (the History page on that task's changes).",
    panel: include_str!("pipe_recipes/task-board/panel.json"),
    params: declared::TASK_BOARD,
    assets: &[
        (
            "transforms/records.js",
            include_str!("pipe_recipes/task-board/transforms/records.js"),
        ),
        (
            "transforms/picked.js",
            include_str!("pipe_recipes/task-board/transforms/picked.js"),
        ),
        (
            "transforms/go.js",
            include_str!("pipe_recipes/task-board/transforms/go.js"),
        ),
    ],
}];

/// Regenerate: the open item (or its selected area) asked for again.
const SHARED_AGAIN: &str = include_str!("pipe_recipes/item-sprite-editor/transforms/again.js");

/// Generate new: a new item asked for, from what the user typed.
const SHARED_FRESH: &str = include_str!("pipe_recipes/item-sprite-editor/transforms/fresh.js");

/// The status line once the agent's run ends.
const SHARED_FINISHED: &str =
    include_str!("pipe_recipes/item-sprite-editor/transforms/finished.js");

/// A button on the open item: disabled until one is open and its agent is
/// ready.
const SHARED_READY: &str = include_str!("pipe_recipes/item-sprite-editor/transforms/ready.js");

/// An editor's dirty flag as a badge.
const SHARED_SAVED: &str = include_str!("pipe_recipes/item-sprite-editor/transforms/saved.js");

/// Every recipe PolyWright offers: pipeui's, then the item recipes, then
/// the task recipes.
pub fn recipes() -> Vec<&'static Recipe> {
    recipes::recipes()
        .iter()
        .chain(ITEM_RECIPES)
        .chain(CODE_RECIPES)
        .collect()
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

/// The words that say a project is of each category.
const SIGNS: &[(&str, &[&str])] = &[
    ("game", &["game", "level", "sprite", "player"]),
    (
        "art",
        &[
            "image",
            "picture",
            "art",
            "sprite",
            "illustration",
            "drawing",
        ],
    ),
    (
        "media",
        &[
            "video", "audio", "clip", "film", "episode", "podcast", "music",
        ],
    ),
    (
        "writing",
        &[
            "book", "chapter", "post", "article", "blog", "writing", "story",
        ],
    ),
    ("research", &["research", "paper", "study", "reading"]),
    ("data", &["data", "metric", "csv", "analytics", "numbers"]),
    (
        "software",
        &[
            "software", "code", "app", "api", "library", "service", "cli",
        ],
    ),
    ("web", &["site", "website", "web"]),
    ("items", &["kind", "item", "agent"]),
    ("any", &[]),
];

/// The categories recipe `name` suits (its own, [`Recipe::categories`]);
/// none for one there isn't.
pub fn categories(name: &str) -> &'static [&'static str] {
    get(name).map_or(&[], |recipe| recipe.categories)
}

/// The recipes as a compact index for an agent choosing where to start:
/// one line each, its name, the kinds of project it suits and the first
/// part of its summary; those whose categories `about` (what the project
/// is) speaks of come first. A recipe's whole panel is read when it is
/// needed, never listed here.
pub fn recipe_index(about: &str) -> String {
    let about = about.to_lowercase();
    let words: Vec<&str> = about
        .split(|c: char| !c.is_ascii_alphanumeric())
        .map(|word| word.strip_suffix('s').unwrap_or(word))
        .collect();
    let fits = |category: &&str| {
        *category == "any"
            || SIGNS
                .iter()
                .find(|(sign, _)| sign == category)
                .is_some_and(|(_, signs)| signs.iter().any(|sign| words.contains(sign)))
    };
    let mut all: Vec<(bool, &Recipe)> = recipes()
        .into_iter()
        .map(|recipe| (categories(recipe.name).iter().any(fits), recipe))
        .collect();
    all.sort_by_key(|(fit, _)| !fit);
    all.iter()
        .map(|(_, recipe)| {
            let summary = recipe.summary;
            let short = [". ", "; ", ": "]
                .iter()
                .filter_map(|stop| summary.find(stop))
                .min()
                .map_or(summary, |end| summary.get(..end).unwrap_or(summary));
            let short = short.trim_end_matches('.');
            let kinds = categories(recipe.name).join(", ");
            format!("- {} ({kinds}): {short}.\n", recipe.name)
        })
        .collect()
}

#[cfg(test)]
mod tests;

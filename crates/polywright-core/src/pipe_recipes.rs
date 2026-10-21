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

/// The kinds of project each recipe suits, by its name. A seam: pipeui's
/// recipes are to carry their own categories, which take its place.
pub const CATEGORIES: &[(&str, &[&str])] = &[
    ("check-runner", &["software"]),
    ("config-editor", &["software"]),
    ("publish-runner", &["writing", "media", "web"]),
    ("content-pipeline", &["writing", "media"]),
    ("checklist", &["any"]),
    ("reading-list", &["writing", "research"]),
    ("metrics", &["data"]),
    ("media-gallery", &["media", "art"]),
    ("live-site-preview", &["web"]),
    ("log-tail", &["software"]),
    ("docs-viewer", &["writing", "any"]),
    ("json-table", &["data"]),
    ("roadmap", &["any"]),
    ("architecture-graph", &["software"]),
    ("file-explorer", &["any"]),
    ("app-mock", &["software"]),
    ("live-preview", &["game", "software"]),
    ("level-editor", &["game"]),
    ("sprite-editor", &["art", "game"]),
    ("tile-map", &["game"]),
    ("clip-timeline", &["media"]),
    ("item-board", &["items"]),
    ("item-editor", &["items"]),
    ("timeline", &["items", "media"]),
];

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

/// The categories recipe `name` suits; none for one not listed.
pub fn categories(name: &str) -> &'static [&'static str] {
    CATEGORIES
        .iter()
        .find(|(recipe, _)| *recipe == name)
        .map_or(&[], |(_, categories)| categories)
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

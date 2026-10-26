//! Recipes: complete, checked panels an agent starts from and adapts,
//! each a document plus the assets (JS transforms) it names. They are
//! starting points, not templates: a host shows the compact [`index`]
//! (name, categories, summary) and hands over a recipe's body ([`get`])
//! only when one fits, so recipes stay out of an agent's context until
//! needed.
//!
//! Every recipe compiles cleanly against the baseline catalog with its own
//! assets (a test holds them to it), uses only what the guide documents,
//! and shows one way to do a common job well: buttons that run declared
//! commands, forms bound to real files, state that persists, and a
//! webview only where nothing native fits.

use std::sync::Arc;

use serde_json::Value;

use crate::host::{AssetReader, PortError};

mod declared;
pub mod params;
pub mod shapes;

pub use params::Param;
pub use shapes::Shape;

/// The kinds of project recipes are sorted into, each with what it
/// covers.
pub const CATEGORIES: &[(&str, &str)] = &[
    ("game", "levels, sprites, live play"),
    ("art", "pictures, sprites, design"),
    ("media", "video, audio, clips"),
    ("writing", "docs, articles, books"),
    ("research", "sources, papers, notes"),
    ("data", "tables, series, records"),
    ("software", "code, checks, tools"),
    ("web", "sites and publishing"),
    ("any", "any project"),
];

/// One recipe in the index: no body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    /// Its name.
    pub name: &'static str,
    /// The kinds of project it suits.
    pub categories: &'static [&'static str],
    /// What it is a starting point for.
    pub summary: &'static str,
}

/// One recipe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recipe {
    /// Its name: `check-runner`.
    pub name: &'static str,
    /// The kinds of project it suits ([`CATEGORIES`]).
    pub categories: &'static [&'static str],
    /// What it is a starting point for, one sentence.
    pub summary: &'static str,
    /// The panel document, as JSON text.
    pub panel: &'static str,
    /// Its assets: (path in the panel folder, content).
    pub assets: &'static [(&'static str, &'static str)],
    /// What an agent fills in to make it its own panel, beside the title
    /// and description every recipe takes ([`params::instantiate`]).
    pub params: &'static [Param],
}

impl Recipe {
    /// The panel document.
    pub fn document(&self) -> Value {
        serde_json::from_str(self.panel).unwrap_or(Value::Null)
    }

    /// Its assets as an [`AssetReader`], for checking or proposing it.
    pub fn reader(&self) -> RecipeAssets {
        RecipeAssets {
            assets: self.assets,
        }
    }
}

/// A recipe's assets, read from memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecipeAssets {
    /// (path, content) pairs.
    assets: &'static [(&'static str, &'static str)],
}

impl AssetReader for RecipeAssets {
    fn read(&self, _panel: &str, path: &str) -> Result<Option<Arc<[u8]>>, PortError> {
        Ok(self
            .assets
            .iter()
            .find(|(name, _)| *name == path)
            .map(|(_, content)| Arc::from(content.as_bytes())))
    }
}

/// Every recipe, in brief order.
pub const RECIPES: &[Recipe] = &[
    Recipe {
        name: "check-runner",
        categories: &["software"],
        summary: "A starting point for running the project's own check (tests, a linter, a link or schema check) from a button or on save: a status badge, a problems table, a trend from persisted history, the log.",
        panel: include_str!("check-runner/panel.json"),
        params: declared::CHECK_RUNNER,
        assets: &[
            (
                "transforms/summarize.js",
                include_str!("check-runner/transforms/summarize.js"),
            ),
            (
                "transforms/when-watching.js",
                include_str!("check-runner/transforms/when-watching.js"),
            ),
        ],
    },
    Recipe {
        name: "test-results",
        categories: &["software"],
        summary: "A starting point for running the project's tests and keeping the latest results: a status, the counts, the failing tests with their messages (a JSON summary or the lines of a Rust test run), kept between sessions, and the log.",
        panel: include_str!("test-results/panel.json"),
        params: declared::TEST_RESULTS,
        assets: &[
            (
                "transforms/parse.js",
                include_str!("test-results/transforms/parse.js"),
            ),
            (
                "transforms/show.js",
                include_str!("test-results/transforms/show.js"),
            ),
        ],
    },
    Recipe {
        name: "config-editor",
        categories: &["software"],
        summary: "A starting point for editing a JSON settings file in a schema-checked form: outside edits re-render it, a save never overwrites a newer file, the file is created on first save.",
        panel: include_str!("config-editor/panel.json"),
        params: declared::CONFIG_EDITOR,
        assets: &[],
    },
    Recipe {
        name: "publish-runner",
        categories: &["writing", "media", "web"],
        summary: "A starting point for publishing off the machine (a site, a release, a newsletter): a config form, a local preview, a publish command that always asks, its state, steps and log.",
        panel: include_str!("publish-runner/panel.json"),
        params: declared::PUBLISH_RUNNER,
        assets: &[(
            "transforms/steps.js",
            include_str!("publish-runner/transforms/steps.js"),
        )],
    },
    Recipe {
        name: "content-pipeline",
        categories: &["writing", "media"],
        summary: "A starting point for items moving through stages (articles, episodes, artwork) in a JSON file: a count per stage, a table in stage order, a form that edits the picked item or adds one.",
        panel: include_str!("content-pipeline/panel.json"),
        params: declared::CONTENT_PIPELINE,
        assets: &[(
            "transforms/pipeline.js",
            include_str!("content-pipeline/transforms/pipeline.js"),
        )],
    },
    Recipe {
        name: "checklist",
        categories: &["any"],
        summary: "A starting point for a checklist kept in shared state: add, tick a row, clear the done ones, a done count.",
        panel: include_str!("checklist/panel.json"),
        params: &[],
        assets: &[(
            "transforms/checklist.js",
            include_str!("checklist/transforms/checklist.js"),
        )],
    },
    Recipe {
        name: "reading-list",
        categories: &["writing", "research"],
        summary: "A starting point for sources from a JSON file: a Markdown list whose links open notes, and a sortable table whose picked row opens its file (to-open builtin).",
        panel: include_str!("reading-list/panel.json"),
        params: declared::READING_LIST,
        assets: &[(
            "transforms/picked-row.js",
            include_str!("reading-list/transforms/picked-row.js"),
        )],
    },
    Recipe {
        name: "metrics",
        categories: &["data"],
        summary: "A starting point for charting a CSV file's columns over its rows (csv and to-series builtins, no script), redrawn when the file changes.",
        panel: include_str!("metrics/panel.json"),
        params: declared::METRICS,
        assets: &[],
    },
    Recipe {
        name: "media-gallery",
        categories: &["media", "art"],
        summary: "A starting point for browsing the project's pictures and clips: a table of files, the picked one as an image or a video, and Open.",
        panel: include_str!("media-gallery/panel.json"),
        params: &[],
        assets: &[(
            "transforms/show.js",
            include_str!("media-gallery/transforms/show.js"),
        )],
    },
    Recipe {
        name: "live-site-preview",
        categories: &["web"],
        summary: "A starting point for previewing the project's site folder in a webview that reloads as files change (serve mode).",
        panel: include_str!("live-site-preview/panel.json"),
        params: &[],
        assets: &[],
    },
    Recipe {
        name: "log-tail",
        categories: &["software"],
        summary: "A starting point for following a log file as it grows, filtered as you type, with an error count badge.",
        panel: include_str!("log-tail/panel.json"),
        params: declared::LOG_TAIL,
        assets: &[(
            "transforms/tail.js",
            include_str!("log-tail/transforms/tail.js"),
        )],
    },
    Recipe {
        name: "docs-viewer",
        categories: &["writing", "any"],
        summary: "A starting point for reading the project's Markdown docs in tabs, a tab per doc (its docs param: each doc the project has, by label and path), with a table of every doc file; a link or a row opens the file.",
        panel: include_str!("docs-viewer/panel.json"),
        params: declared::DOCS_VIEWER,
        assets: &[(
            "transforms/open-row.js",
            include_str!("docs-viewer/transforms/open-row.js"),
        )],
    },
    Recipe {
        name: "json-table",
        categories: &["data"],
        summary: "A starting point for an array in a JSON file as a sortable table (pick builtin, no script), with the picked row in full.",
        panel: include_str!("json-table/panel.json"),
        params: declared::JSON_TABLE,
        assets: &[],
    },
    Recipe {
        name: "roadmap",
        categories: &["any"],
        summary: "A starting point for milestones from a JSON file: a done badge, work per quarter by status, the full table.",
        panel: include_str!("roadmap/panel.json"),
        params: declared::ROADMAP,
        assets: &[(
            "transforms/roadmap.js",
            include_str!("roadmap/transforms/roadmap.js"),
        )],
    },
    Recipe {
        name: "architecture-graph",
        categories: &["software"],
        summary: "A starting point for a Mermaid flowchart file drawn as a graph, kept current; nodes linked to files open them.",
        panel: include_str!("architecture-graph/panel.json"),
        params: declared::ARCHITECTURE_GRAPH,
        assets: &[],
    },
    Recipe {
        name: "file-explorer",
        categories: &["any"],
        summary: "A starting point for project files in a tree, folders first, kept current; Enter or a double-click opens one.",
        panel: include_str!("file-explorer/panel.json"),
        params: &[],
        assets: &[],
    },
    Recipe {
        name: "app-mock",
        categories: &["software"],
        summary: "A starting point for a faithful mock of a visual interface with no web UI (worked example: a Qt calculator) drawn from its source in a webview, with an edits form and Apply to project (an agent sink with mode change).",
        panel: include_str!("app-mock/panel.json"),
        params: declared::APP_MOCK,
        assets: &[
            ("web/mock.html", include_str!("app-mock/web/mock.html")),
            ("web/mock.js", include_str!("app-mock/web/mock.js")),
            (
                "transforms/change-request.js",
                include_str!("app-mock/transforms/change-request.js"),
            ),
        ],
    },
    Recipe {
        name: "live-preview",
        categories: &["game", "software"],
        summary: "A starting point for running something the project draws (a game, a simulation, a renderer) and watching or driving it live, with Run, Stop and its log; it needs a live view client, so ask first.",
        panel: include_str!("live-preview/panel.json"),
        params: declared::LIVE_PREVIEW,
        assets: &[],
    },
    Recipe {
        name: "level-editor",
        categories: &["game"],
        summary: "A starting point for editing levels in the project's own running program (a live view) beside a tree of level files and an entity form, saved through its patch port and a file sink.",
        panel: include_str!("level-editor/panel.json"),
        params: declared::LEVEL_EDITOR,
        assets: &[],
    },
    Recipe {
        name: "sprite-editor",
        categories: &["art", "game"],
        summary: "A starting point for a pixel editor composed from primitives: raster with a tool row (segmented), colors (swatches), frames, undo, redo and Save to PNG, and asking the agent to redraw the selection.",
        panel: include_str!("sprite-editor/panel.json"),
        params: declared::SPRITE_EDITOR,
        assets: &[
            (
                "transforms/saved.js",
                include_str!("sprite-editor/transforms/saved.js"),
            ),
            (
                "transforms/selected.js",
                include_str!("sprite-editor/transforms/selected.js"),
            ),
            (
                "transforms/regenerate.js",
                include_str!("sprite-editor/transforms/regenerate.js"),
            ),
        ],
    },
    Recipe {
        name: "tile-map",
        categories: &["game"],
        summary: "A starting point for a grid map editor (a level, a board, a floor plan) composed from primitives: tile_grid with tools, a tile palette, a layer_list, an object form, saved as JSON.",
        panel: include_str!("tile-map/panel.json"),
        params: declared::TILE_MAP,
        assets: &[(
            "transforms/saved.js",
            include_str!("sprite-editor/transforms/saved.js"),
        )],
    },
    Recipe {
        name: "clip-timeline",
        categories: &["media"],
        summary: "A starting point for assembling clips in time composed from primitives: lanes with transport buttons, a media tree that adds clips, and video, audio and picture previews driven by its cue.",
        panel: include_str!("clip-timeline/panel.json"),
        params: declared::CLIP_TIMELINE,
        assets: &[
            (
                "transforms/saved.js",
                include_str!("sprite-editor/transforms/saved.js"),
            ),
            (
                "transforms/to-span.js",
                include_str!("clip-timeline/transforms/to-span.js"),
            ),
            (
                "transforms/preview.js",
                include_str!("clip-timeline/transforms/preview.js"),
            ),
        ],
    },
];

/// Every recipe.
pub fn recipes() -> &'static [Recipe] {
    RECIPES
}

/// The recipe called `name`.
pub fn get(name: &str) -> Option<&'static Recipe> {
    RECIPES.iter().find(|recipe| recipe.name == name)
}

/// Every recipe's name, categories and summary, without its body.
pub fn index() -> Vec<Entry> {
    RECIPES
        .iter()
        .map(|recipe| Entry {
            name: recipe.name,
            categories: recipe.categories,
            summary: recipe.summary,
        })
        .collect()
}

/// The recipes in `category`, without their bodies.
pub fn in_category(category: &str) -> Vec<Entry> {
    index()
        .into_iter()
        .filter(|entry| entry.categories.contains(&category))
        .collect()
}

/// One line per recipe, for an agent choosing where to start:
/// `- name [categories]: summary`.
pub fn recipe_brief() -> String {
    index()
        .iter()
        .map(|entry| {
            let categories = entry.categories.join(", ");
            format!("- {} [{categories}]: {}\n", entry.name, entry.summary)
        })
        .collect()
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "params_tests.rs"]
mod params_tests;

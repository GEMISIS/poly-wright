//! Recipes: complete, checked panels an agent starts from and adapts,
//! each a document plus the assets (JS transforms) it names.
//!
//! Every recipe compiles cleanly against the baseline catalog with its own
//! assets (a test holds them to it), uses only what the guide documents,
//! and shows one way to do a common job well: buttons that run declared
//! commands, forms bound to real files, state that persists, and a
//! webview only where nothing native fits.

use std::sync::Arc;

use serde_json::Value;

use crate::host::{AssetReader, PortError};

/// One recipe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recipe {
    /// Its name: `check-runner`.
    pub name: &'static str,
    /// What it is for, one sentence.
    pub summary: &'static str,
    /// The panel document, as JSON text.
    pub panel: &'static str,
    /// Its assets: (path in the panel folder, content).
    pub assets: &'static [(&'static str, &'static str)],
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
        summary: "Run the project's own check (tests, a linter, a spelling, link or schema check) from a button or on save: a status badge, a problems table from its JSON status, table or list, a trend from persisted history, streaming log.",
        panel: include_str!("check-runner/panel.json"),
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
        name: "config-editor",
        summary: "A schema-validated form bound to a JSON settings file: outside edits re-render it, saves never overwrite a newer file, the file is created on first save.",
        panel: include_str!("config-editor/panel.json"),
        assets: &[],
    },
    Recipe {
        name: "publish-runner",
        summary: "Publish something off the machine (a site, a release, a newsletter, a submission): a form bound to publish.config.json, a local preview (check) and a publish command (external, so it always asks) with params read from the config, its run state on a badge, step progress and a log.",
        panel: include_str!("publish-runner/panel.json"),
        assets: &[(
            "transforms/steps.js",
            include_str!("publish-runner/transforms/steps.js"),
        )],
    },
    Recipe {
        name: "content-pipeline",
        summary: "Items moving through stages (articles, episodes, chapters, artwork) from a JSON file: a count per stage, a table in stage order, a form that edits the picked item or adds one, saved back through a file sink.",
        panel: include_str!("content-pipeline/panel.json"),
        assets: &[(
            "transforms/pipeline.js",
            include_str!("content-pipeline/transforms/pipeline.js"),
        )],
    },
    Recipe {
        name: "checklist",
        summary: "A checklist kept in shared state: add an item, pick a row to tick it, clear the done ones, and a badge counting what is done.",
        panel: include_str!("checklist/panel.json"),
        assets: &[(
            "transforms/checklist.js",
            include_str!("checklist/transforms/checklist.js"),
        )],
    },
    Recipe {
        name: "reading-list",
        summary: "Sources and references from a JSON file: a Markdown list whose links open each one's notes, and a sortable table whose picked row opens its file (through the to-open builtin).",
        panel: include_str!("reading-list/panel.json"),
        assets: &[(
            "transforms/picked-row.js",
            include_str!("reading-list/transforms/picked-row.js"),
        )],
    },
    Recipe {
        name: "metrics",
        summary: "A series from a CSV file (csv then to-series builtins, no script) as a line chart over its rows, redrawn when the file changes.",
        panel: include_str!("metrics/panel.json"),
        assets: &[],
    },
    Recipe {
        name: "media-gallery",
        summary: "The project's pictures and clips from a files source: a table of every file, the picked one shown as an image or a video, and Open (to-open builtin into an open sink).",
        panel: include_str!("media-gallery/panel.json"),
        assets: &[(
            "transforms/show.js",
            include_str!("media-gallery/transforms/show.js"),
        )],
    },
    Recipe {
        name: "live-site-preview",
        summary: "Preview the project's site folder in a webview that reloads as files change (serve mode; no agent-written page, no polling).",
        panel: include_str!("live-site-preview/panel.json"),
        assets: &[],
    },
    Recipe {
        name: "log-tail",
        summary: "The end of a log file as it grows, filtered as you type, with an error count badge.",
        panel: include_str!("log-tail/panel.json"),
        assets: &[(
            "transforms/tail.js",
            include_str!("log-tail/transforms/tail.js"),
        )],
    },
    Recipe {
        name: "docs-viewer",
        summary: "Project Markdown docs in tabs, kept current, with a table of every doc file; a link or a picked row opens the file (open sink).",
        panel: include_str!("docs-viewer/panel.json"),
        assets: &[(
            "transforms/open-row.js",
            include_str!("docs-viewer/transforms/open-row.js"),
        )],
    },
    Recipe {
        name: "json-table",
        summary: "An array in a JSON file as a sortable table (pick builtin, no script), with the picked row shown in full.",
        panel: include_str!("json-table/panel.json"),
        assets: &[],
    },
    Recipe {
        name: "roadmap",
        summary: "Milestones from roadmap.json: a done badge, a stacked chart of work per quarter by status, and the full table.",
        panel: include_str!("roadmap/panel.json"),
        assets: &[(
            "transforms/roadmap.js",
            include_str!("roadmap/transforms/roadmap.js"),
        )],
    },
    Recipe {
        name: "architecture-graph",
        summary: "A Mermaid flowchart file drawn as a graph, kept current; nodes linked to files open them from their menu (graph open piped to an open sink).",
        panel: include_str!("architecture-graph/panel.json"),
        assets: &[],
    },
    Recipe {
        name: "file-explorer",
        summary: "Project files in a tree, folders first, kept current; double-click or Enter opens a file (tree open piped to an open sink).",
        panel: include_str!("file-explorer/panel.json"),
        assets: &[],
    },
    Recipe {
        name: "app-mock",
        summary: "A faithful hand-made mock of something with a visual interface and no web UI, drawn from its source in a webview (worked example: a Qt calculator's window, its layout, widgets, sizes, labels, colours and behaviour), with ports both ways, an edits form, Apply to project (an agent sink with mode change: the agent changes the source and the mock is redrawn from it) and a note when the source changes.",
        panel: include_str!("app-mock/panel.json"),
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
        summary: "Run something the project draws (a game, a simulation, a renderer, a visualiser) and watch or drive it live (a live_view on a command with surface, category run), with Run and Stop buttons and its log; it needs a live view client, so ask before adding one.",
        panel: include_str!("live-preview/panel.json"),
        assets: &[],
    },
    Recipe {
        name: "level-editor",
        summary: "A live view wired to the panel's data, here a level editor beside a tree of levels/*.json and an entity form: the picked level goes to the program's level port, its selection fills the form, and a save goes to its patch port and a file sink; it restarts when its code changes.",
        panel: include_str!("level-editor/panel.json"),
        assets: &[],
    },
    Recipe {
        name: "sprite-editor",
        summary: "Draw a picture or sprite in place with the native pixel_canvas (a strip of animation frames here): a file sink saves its PNG, a badge follows its unsaved edits, and a button asks the agent (an agent sink with mode change) to regenerate only the selected area.",
        panel: include_str!("sprite-editor/panel.json"),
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
        summary: "Edit a level, board or floor plan as JSON in the native tile_map over a tileset picture: a file source and sink bind it to the file, and the picked object's fields are edited in a form beside it and sent back to the map.",
        panel: include_str!("tile-map/panel.json"),
        assets: &[(
            "transforms/saved.js",
            include_str!("sprite-editor/transforms/saved.js"),
        )],
    },
    Recipe {
        name: "clip-timeline",
        summary: "Assemble a sequence of clips (video, sound, pictures) as a JSON edit list in the native timeline, bound to its file; files opened in a media tree are added as clips.",
        panel: include_str!("clip-timeline/panel.json"),
        assets: &[
            (
                "transforms/saved.js",
                include_str!("sprite-editor/transforms/saved.js"),
            ),
            (
                "transforms/to-clip.js",
                include_str!("clip-timeline/transforms/to-clip.js"),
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

/// One line per recipe, for an agent choosing where to start.
pub fn recipe_brief() -> String {
    RECIPES
        .iter()
        .map(|recipe| format!("- {}: {}\n", recipe.name, recipe.summary))
        .collect()
}

#[cfg(test)]
mod tests;

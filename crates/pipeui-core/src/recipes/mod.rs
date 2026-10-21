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
    /// Its name: `test-runner`.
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
        name: "test-runner",
        summary: "Run the test suite (Jest JSON) from a button or on save: status badge, failures table, pass/fail trend from persisted history, streaming log.",
        panel: include_str!("test-runner/panel.json"),
        assets: &[
            (
                "transforms/summarize.js",
                include_str!("test-runner/transforms/summarize.js"),
            ),
            (
                "transforms/when-watching.js",
                include_str!("test-runner/transforms/when-watching.js"),
            ),
        ],
    },
    Recipe {
        name: "config-editor",
        summary: "A schema-validated form bound to a JSON config file: outside edits re-render it, saves never overwrite a newer file, the file is created on first save.",
        panel: include_str!("config-editor/panel.json"),
        assets: &[],
    },
    Recipe {
        name: "deploy-runner",
        summary: "Deploy with the CDK: a form bound to deploy.config.json, bootstrap/deploy/describe commands (external, so they always ask) with params read from the config, a progress bar, outputs table, health badge, and the last description kept with the config file.",
        panel: include_str!("deploy-runner/panel.json"),
        assets: &[
            (
                "transforms/cfn-progress.js",
                include_str!("deploy-runner/transforms/cfn-progress.js"),
            ),
            (
                "transforms/stack-view.js",
                include_str!("deploy-runner/transforms/stack-view.js"),
            ),
        ],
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
        summary: "Preview a desktop app with no web UI (here a Qt calculator built in C++): a faithful hand-made mock of its window from its UI code (layout, widgets, sizes, labels, its own colours and fonts) in a webview, its simple behaviour mirrored in JS, with ports both ways (widget and state out, state and appearance in) and a note when the UI code changes so the agent redraws it.",
        panel: include_str!("app-mock/panel.json"),
        assets: &[
            ("web/mock.html", include_str!("app-mock/web/mock.html")),
            ("web/mock.js", include_str!("app-mock/web/mock.js")),
        ],
    },
    Recipe {
        name: "game-preview",
        summary: "Run a game the project builds and play it live in the panel (app_view on a command with surface), with Run and Stop buttons and its log; the game needs an app view client, so ask before adding one.",
        panel: include_str!("game-preview/panel.json"),
        assets: &[],
    },
    Recipe {
        name: "level-editor",
        summary: "A level editor running live beside a tree of levels/*.json and an entity form: the picked level goes to the app's level port, its selection fills the form, and a save goes to its patch port and a file sink; it restarts when its code changes.",
        panel: include_str!("level-editor/panel.json"),
        assets: &[],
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

//! The project's pipeui panels as the driver runs them: each panel file
//! in the workspace with a `"pipeui"` document is compiled, opened live
//! when the user accepted it and in preview when it is a proposal, reloaded
//! when its document or its folder changes, and closed when it goes or
//! stops compiling.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pipeui_core::compile::{Compiled, compile};
use pipeui_core::engine::EngineMode;
use pipeui_core::host::AssetReader;
use polywright_core::panel::is_pipeui;
use polywright_core::worker::PipePanel;
use polywright_core::workspace::WorkspaceManifest;
use serde_json::Value;

use super::assets::PanelAssets;
use super::ports::Declared;
use super::web_files::WebFiles;

/// One panel as the driver last saw it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Known {
    /// Its document.
    doc: Value,
    /// Whether it runs live.
    accepted: bool,
    /// Its graph, while its engine is open.
    compiled: Option<Arc<Compiled>>,
}

/// What a sync asks of the driver.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Step {
    /// Start a panel's engine.
    Open(String, Arc<Compiled>, EngineMode),
    /// Replace a running panel's graph.
    Reload(String, Arc<Compiled>),
    /// Stop a panel's engine.
    Close(String),
}

/// What a sync worked out.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Synced {
    /// What the driver is to do, in order.
    pub(crate) steps: Vec<Step>,
    /// Every pipeui panel, for the UI.
    pub(crate) panels: Vec<PipePanel>,
    /// The files the running panels declare.
    pub(crate) declared: Declared,
    /// What the running panels' web surfaces watch.
    pub(crate) web: WebFiles,
}

/// The engine mode of a panel the user did (`accepted`) or didn't accept.
fn mode(accepted: bool) -> EngineMode {
    match accepted {
        true => EngineMode::Live,
        false => EngineMode::Preview,
    }
}

/// Bring `known` up to `workspace`: compile each pipeui panel (reading its
/// assets through `assets`), and work out what the driver must open,
/// reload and close. A running panel in `touched` (its folder changed) is
/// reloaded even when its document is the same. `ui` reads a panel's
/// UI-only state.
pub(crate) fn sync(
    known: &mut BTreeMap<String, Known>,
    workspace: &WorkspaceManifest,
    touched: &BTreeSet<String>,
    assets: &PanelAssets,
    ui: &dyn Fn(&str) -> Option<Value>,
) -> Synced {
    let views: Vec<_> = workspace
        .views
        .iter()
        .filter(|view| view.error.is_none() && is_pipeui(&view.doc))
        .collect();
    assets.set(
        views
            .iter()
            .map(|view| (view.id.clone(), view.storage))
            .collect(),
    );
    let catalog = polywright_core::pipe_catalog::catalog();
    let mut steps = Vec::new();
    let mut panels = Vec::new();
    let mut declared = Declared::default();
    let mut next = BTreeMap::new();
    for view in views {
        let id = view.id.clone();
        let (compiled, report) = match compile(&view.doc, &catalog, assets as &dyn AssetReader) {
            Ok(compiled) => {
                let report = compiled.warnings.clone();
                (Some(Arc::new(compiled)), report)
            }
            Err(report) => (None, report),
        };
        let open = known.remove(&id).filter(|before| before.compiled.is_some());
        match (open, &compiled) {
            (Some(_), None) => steps.push(Step::Close(id.clone())),
            (None, Some(compiled)) => {
                steps.push(Step::Open(
                    id.clone(),
                    Arc::clone(compiled),
                    mode(view.accepted),
                ));
            }
            (Some(before), Some(compiled)) if before.accepted != view.accepted => {
                steps.push(Step::Close(id.clone()));
                steps.push(Step::Open(
                    id.clone(),
                    Arc::clone(compiled),
                    mode(view.accepted),
                ));
            }
            (Some(before), Some(compiled)) if before.doc != view.doc || touched.contains(&id) => {
                steps.push(Step::Reload(id.clone(), Arc::clone(compiled)));
            }
            (Some(_), Some(_)) | (None, None) => {}
        }
        if let Some(compiled) = &compiled {
            declared.add(compiled, view.accepted);
        }
        next.insert(
            id.clone(),
            Known {
                doc: view.doc.clone(),
                accepted: view.accepted,
                compiled: compiled.clone(),
            },
        );
        panels.push(PipePanel {
            ui_state: ui(&id),
            id,
            title: view.title.clone(),
            description: view.description.clone(),
            storage: view.storage,
            accepted: view.accepted,
            compiled,
            report,
        });
    }
    for (id, gone) in std::mem::take(known) {
        if gone.compiled.is_some() {
            steps.push(Step::Close(id));
        }
    }
    *known = next;
    let running = known.values().filter(|panel| panel.compiled.is_some());
    Synced {
        steps,
        panels,
        declared,
        web: WebFiles::of(running.map(|panel| &panel.doc)),
    }
}

#[cfg(test)]
mod tests;

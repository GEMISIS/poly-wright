//! What every panel scene does first: list the panels in the workspace,
//! hand the shell the model's snapshot and the checked panels, open one,
//! and answer what it asks for.

use std::sync::Arc;

use polywright_core::Event;
use polywright_core::worker::PanelEvent;
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use serde_json::Value;

use super::common::{self, Startup};
use crate::model::Model;
use crate::stage::Stage;

/// The workspace's row for the panel `yaml`.
pub fn view(yaml: &str) -> ViewSpec {
    let doc: Value = panel_spec::from_yaml(yaml).expect("a panel spec");
    let id = doc["panel_id"].as_str().unwrap_or("panel").to_owned();
    let title = doc["title"].as_str().unwrap_or("Panel").to_owned();
    ViewSpec {
        id,
        title,
        description: String::new(),
        doc,
        accepted: true,
        storage: Default::default(),
        error: None,
    }
}

/// Northstar over `model` with the panels `yamls` listed and checked, the
/// drawer closed, the first panel open and its slices answered.
pub fn open(stage: &mut Stage, model: Model, yamls: &[&str]) {
    let views: Vec<ViewSpec> = yamls.iter().map(|yaml| view(yaml)).collect();
    let first = views.first().map(|one| one.title.clone());
    stage.use_model(model);
    common::answer(
        stage,
        Startup {
            workspace: WorkspaceManifest { views },
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    if let Some(title) = first {
        stage.click_tab(&title);
    }
    stage.serve();
}

/// Send the stage's model's snapshot and the workspace's panels `views`,
/// each checked against it as the worker checks them.
pub fn list(stage: &mut Stage, views: &[ViewSpec]) {
    let Some(model) = stage.model() else {
        return;
    };
    let snapshot = Arc::new(model.snapshot());
    let hosted = views.iter().map(|view| model.hosted_view(view)).collect();
    stage.emit(Event::Panel(PanelEvent::Model(snapshot)));
    stage.emit(Event::Panel(PanelEvent::Listed(hosted)));
}

/// A one-component panel `id` titled `title`: `component` bound by
/// `bind`, then `rest` (its props and controllers, as YAML lines).
pub fn single(id: &str, title: &str, component: &str, bind: &str, rest: &str) -> String {
    format!(
        "panel_id: {id}\ntitle: \"{title}\"\nlayout: {{ single: main }}\ncomponents:\n  - slot: main\n    component: {component}\n    bind: {bind}\n{rest}"
    )
}

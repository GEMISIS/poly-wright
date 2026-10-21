//! pipeui end to end: the service's driver over PolyWright's ports, driven
//! through the UI's channel, with real files and processes in a temporary
//! project and fake transforms.

// Its commands are Unix shell commands.
#[cfg(unix)]
mod commands;
mod files;
mod items;
mod lifecycle;
mod surfaces;

use pipeui_core::driver::DriverEvent;
use pipeui_core::engine::{ElementEvent, Update};
use pipeui_core::mime::Mime;
use pipeui_core::payload::Payload;
use pipeui_core::wellknown::EVENT;
use polywright_core::Command;
use polywright_core::decision::AutonomyLevel;
use polywright_core::panel::{PanelFile, PanelStorage};
use polywright_core::settings::UserSettings;
use polywright_core::worker::{Event, PipeCommand, PipePanel};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use serde_json::{Value, json};

use crate::tests::support::{Harness, Rig, Step};

/// `doc` as the workspace's panel, accepted or proposed.
pub(super) fn view(doc: Value, accepted: bool) -> ViewSpec {
    let id = doc["id"].as_str().unwrap().to_owned();
    let panel = PanelFile {
        title: format!("Title {id}"),
        description: String::new(),
        id,
        doc,
    };
    ViewSpec::from_panel(panel, PanelStorage::Committed, accepted)
}

/// A rig whose user chose `autonomy`, with `views` in its workspace.
pub(super) fn rig(steps: Vec<Step>, autonomy: AutonomyLevel, views: Vec<ViewSpec>) -> Rig {
    let rig = Rig::new(steps).settings(UserSettings {
        autonomy,
        ..UserSettings::default()
    });
    save(&rig, views);
    rig
}

/// Make `views` the rig's workspace.
pub(super) fn save(rig: &Rig, views: Vec<ViewSpec>) {
    let workspace = WorkspaceManifest { views };
    polywright_core::store::StateStore::save_workspace(&rig.store.inner, &workspace).unwrap();
}

/// A panel with a button that runs `argv` (of `category`) and logs its
/// output.
pub(super) fn runner_doc(argv: &[&str], category: &str) -> Value {
    json!({
        "pipeui": 1, "id": "runner", "title": "Runner",
        "ui": {"kind": "column", "children": [
            {"kind": "button", "id": "go", "label": "Go"},
            {"kind": "log", "id": "log"}
        ]},
        "commands": {"work": {"title": "Work", "argv": argv, "category": category}},
        "pipes": [
            {"from": "go.click", "to": "work.run"},
            {"from": "work.stdout", "to": "log.append"}
        ]
    })
}

/// A click on the button `node`.
pub(super) fn click(node: &str) -> ElementEvent {
    let mime = Mime::parse(EVENT).unwrap();
    ElementEvent {
        node: node.to_owned(),
        port: "click".to_owned(),
        signal: Payload::json_as(mime, &json!({"type": "click"})),
    }
}

/// Send `event` to the panel `panel`.
pub(super) fn element(harness: &Harness, panel: &str, event: ElementEvent) {
    harness.send(Command::Pipe(PipeCommand::Element {
        panel: panel.to_owned(),
        event,
    }));
}

/// Load the workspace and wait for the panels, which must all compile.
pub(super) fn panels(harness: &mut Harness) -> Vec<PipePanel> {
    harness.send(Command::LoadWorkspace);
    let event = harness.next(
        "the pipeui panels",
        &|event| matches!(event, Event::PipePanels(panels) if !panels.is_empty()),
    );
    let Event::PipePanels(panels) = event else {
        unreachable!("waited for it")
    };
    for panel in &panels {
        assert!(panel.compiled.is_some(), "{:?}", panel.report);
    }
    panels
}

/// Whether `seen` holds an update to the port `port` of the node `node`
/// of the panel `panel`.
pub(super) fn updated(seen: &[Event], panel: &str, node: &str, port: &str) -> bool {
    seen.iter().any(|event| match event {
        Event::Pipe(DriverEvent::Updates { panel: at, updates }) => {
            at == panel
                && updates.iter().any(|update| {
                    matches!(update, Update::Port { node: n, port: p, .. } if n == node && p == port)
                })
        }
        _ => false,
    })
}

/// An approval request's run, once one comes.
#[cfg(unix)]
pub(super) fn approval(harness: &mut Harness) -> pipeui_core::host::ApprovalRequest {
    let event = harness.next("an approval", &|event| {
        matches!(event, Event::Pipe(DriverEvent::Approval { .. }))
    });
    let Event::Pipe(DriverEvent::Approval { request, .. }) = event else {
        unreachable!("waited for it")
    };
    request
}

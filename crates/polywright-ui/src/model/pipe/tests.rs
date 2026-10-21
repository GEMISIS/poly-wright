//! The pipeui reducer's tests, and fixtures the screen's tests share.

use std::collections::BTreeMap;
use std::sync::Arc;

use pipeui_core::compile::Compiled;
use pipeui_core::diag::{Code, Diagnostic};
use pipeui_core::host::{CommandCategory, ResolvedCommand};
use pipeui_core::payload::ContentHash;
use polywright_core::panel::PanelStorage;
use polywright_core::worker::PipeVerdict;
use serde_json::{Value, json};

use super::*;

/// A command waiting for approval as run `run`, of `category`.
pub(crate) fn request(run: u64, category: CommandCategory) -> ApprovalRequest {
    ApprovalRequest {
        run: RunId(run),
        command: ResolvedCommand {
            panel: "tests".to_owned(),
            node: "jest".to_owned(),
            title: "Tests".to_owned(),
            argv: vec!["npm".to_owned(), "test".to_owned()],
            cwd: None,
            env: BTreeMap::new(),
            category,
            timeout_ms: None,
            template: ContentHash(7),
        },
    }
}

/// The document whose element tree is `ui`, compiled with no graph.
pub(crate) fn compiled(ui: Value) -> Arc<Compiled> {
    let doc = json!({"pipeui": 1, "id": "tests", "title": "Tests", "ui": ui});
    Arc::new(Compiled {
        doc: pipeui_core::doc::parse_value(&doc).expect("a document"),
        nodes: BTreeMap::new(),
        edges: Vec::new(),
        order: Vec::new(),
        open_targets: Vec::new(),
        warnings: Report::new(),
    })
}

/// The panel `id`, accepted, drawn from `compiled` (or broken without).
pub(crate) fn panel(id: &str, compiled: Option<Arc<Compiled>>) -> PipePanel {
    PipePanel {
        id: id.to_owned(),
        title: format!("Panel {id}"),
        description: String::new(),
        storage: PanelStorage::Committed,
        accepted: true,
        compiled,
        report: Report::new(),
        ui_state: None,
    }
}

/// A problem at `pointer`.
pub(crate) fn problem(pointer: &str, message: &str) -> Diagnostic {
    Diagnostic::new(Code::UnknownKind, pointer, message)
}

#[test]
fn the_list_replaces_the_last_and_forgets_what_went() {
    let mut pipes = Pipes::default();
    assert!(!pipes.take_listed());
    let mut alerts = Vec::new();
    for id in ["a", "b"] {
        let request = request(1, CommandCategory::Check);
        let panel = id.to_owned();
        pipes.driver(DriverEvent::Approval { panel, request }, &mut alerts);
        let report = Report::new();
        let panel = id.to_owned();
        pipes.driver(DriverEvent::Diagnostics { panel, report }, &mut alerts);
        pipes.sent(&PipeCommand::Approve {
            panel: id.to_owned(),
            run: RunId(1),
            verdict: PipeVerdict::Once,
        });
    }
    pipes.listed(vec![panel("a", None)]);
    assert!(pipes.take_listed());
    assert!(!pipes.take_listed(), "taken");
    assert_eq!(pipes.get("a").map(|panel| panel.id.as_str()), Some("a"));
    assert_eq!(pipes.get("b"), None);
    assert_eq!(pipes.approvals.keys().collect::<Vec<_>>(), ["a"]);
    assert_eq!(pipes.reports.keys().collect::<Vec<_>>(), ["a"]);
    assert_eq!(
        pipes.answering.iter().collect::<Vec<_>>(),
        [&("a".to_owned(), RunId(1))]
    );
}

#[test]
fn approvals_wait_until_the_worker_closes_them() {
    let mut pipes = Pipes::default();
    let mut alerts = Vec::new();
    let ask = |run| DriverEvent::Approval {
        panel: "p".to_owned(),
        request: request(run, CommandCategory::Check),
    };
    pipes.driver(ask(1), &mut alerts);
    pipes.driver(ask(2), &mut alerts);
    pipes.driver(ask(1), &mut alerts);
    let runs: Vec<RunId> = pipes.approvals["p"].iter().map(|r| r.run).collect();
    assert_eq!(runs, [RunId(2), RunId(1)], "asked again, once, last");
    pipes.sent(&PipeCommand::Cancel {
        panel: "p".to_owned(),
        run: RunId(2),
    });
    assert!(pipes.answering.is_empty(), "only an answer is pending");
    pipes.sent(&PipeCommand::Approve {
        panel: "p".to_owned(),
        run: RunId(2),
        verdict: PipeVerdict::Deny,
    });
    let close = |panel: &str, run| DriverEvent::ApprovalClosed {
        panel: panel.to_owned(),
        run: RunId(run),
    };
    pipes.driver(close("p", 2), &mut alerts);
    assert!(pipes.answering.is_empty());
    assert_eq!(pipes.approvals["p"].len(), 1);
    pipes.driver(close("elsewhere", 1), &mut alerts);
    pipes.driver(close("p", 1), &mut alerts);
    assert!(pipes.approvals.is_empty());
    assert!(alerts.is_empty());
}

#[test]
fn updates_images_and_files_wait_for_the_screen() {
    let mut pipes = Pipes::default();
    let mut alerts = Vec::new();
    let updates = vec![Update::State {
        node: "n".to_owned(),
        state: pipeui_core::engine::NodeState::Ok,
    }];
    let event = DriverEvent::Updates {
        panel: "p".to_owned(),
        updates: updates.clone(),
    };
    pipes.driver(event, &mut alerts);
    assert_eq!(pipes.take_updates(), [("p".to_owned(), updates)]);
    assert!(pipes.take_updates().is_empty());
    pipes.image(("p".to_owned(), "k".to_owned(), Err("no".to_owned())));
    assert_eq!(pipes.take_images().len(), 1);
    assert!(pipes.take_images().is_empty());
    pipes.files_changed(vec!["a.css".to_owned()]);
    assert_eq!(pipes.take_files(), ["a.css"]);
    assert!(pipes.take_files().is_empty());
}

#[test]
fn a_notify_sink_is_an_alert_and_an_agent_sink_is_the_worker_s() {
    let mut pipes = Pipes::default();
    let mut alerts = Vec::new();
    pipes.driver(
        DriverEvent::Notify {
            panel: "p".to_owned(),
            node: "n".to_owned(),
            title: "Deployed".to_owned(),
            body: "All green".to_owned(),
        },
        &mut alerts,
    );
    pipes.driver(
        DriverEvent::Agent {
            panel: "p".to_owned(),
            node: "n".to_owned(),
            mode: pipeui_core::doc::AgentMode::Ask,
            message: pipeui_core::payload::Payload::text("hi"),
        },
        &mut alerts,
    );
    assert_eq!(
        alerts,
        [Alert::PanelNotify {
            title: "Deployed".to_owned(),
            body: "All green".to_owned(),
        }]
    );
    let note = crate::notify::notification(&alerts[0], "Northstar", std::path::Path::new("/p"));
    assert_eq!(
        (note.title.as_str(), note.body.as_str()),
        ("Deployed", "All green")
    );
}

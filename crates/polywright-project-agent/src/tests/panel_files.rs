//! Panels as files, end to end: the panel host a project's window starts,
//! moving a panel, and the panel block for a broken panel or one that
//! shows files.

use polywright_core::panel::PanelStorage;
use polywright_core::settings::SettingsStore;
use polywright_core::store::StateStore;
use polywright_core::worker::PanelEvent;
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_core::{Command, Event};
use serde_json::{Value, json};

use super::support::*;

fn bound(files: &[&str]) -> Value {
    let sources: serde_json::Map<String, Value> = files
        .iter()
        .enumerate()
        .map(|(n, file)| (format!("f{n}"), json!({"kind": "file", "path": file})))
        .collect();
    json!({"pipeui": 1, "sources": sources})
}

fn panel(id: &str, files: &[&str]) -> ViewSpec {
    ViewSpec {
        id: id.to_string(),
        title: "Architecture".to_string(),
        description: "How the parts fit".to_string(),
        doc: bound(files),
        accepted: true,
        storage: PanelStorage::Committed,
        error: None,
    }
}

fn with_panels(rig: Rig, views: Vec<ViewSpec>) -> Rig {
    rig.store
        .inner
        .save_workspace(&WorkspaceManifest { views })
        .unwrap();
    rig
}

#[test]
fn reading_the_workspace_starts_no_panel_host() {
    let rig = with_panels(Rig::new(Vec::new()), vec![panel("arch", &[])]);
    let unit = rig.unit();
    unit.service.handle(Command::ReadWorkspace);
    let events = unit.events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Workspace(w) if w.views[0].id == "arch")),
        "{events:?}"
    );
    assert!(
        !unit.service.panels.started(),
        "polywright chat's read starts nothing"
    );
    unit.service.handle(Command::LoadWorkspace);
    assert!(unit.service.panels.started(), "the window's opening does");
}

#[test]
fn opening_the_workspace_lists_its_panels_checked() {
    let rig = with_panels(Rig::new(Vec::new()), vec![panel("arch", &["docs/a.md"])]);
    let mut h = rig.start();
    h.send(Command::LoadWorkspace);
    let listed = h.next("the panels", &|e| {
        matches!(e, Event::Panel(PanelEvent::Listed(_)))
    });
    let Event::Panel(PanelEvent::Listed(panels)) = listed else {
        unreachable!()
    };
    assert_eq!(panels[0].id, "arch");
    assert!(panels[0].failed(), "a pipeui document is no spec");
    h.stop();
}

#[test]
fn a_panel_moves_on_command_and_the_default_place_is_a_setting() {
    let rig = with_panels(Rig::new(Vec::new()), vec![panel("arch", &[])]);
    let mut h = rig.start();
    h.send(Command::MovePanel {
        view: "arch".to_string(),
        storage: PanelStorage::Local,
    });
    let moved = h.next("the workspace", &|e| matches!(e, Event::Workspace(_)));
    assert!(matches!(moved, Event::Workspace(w) if w.views[0].storage == PanelStorage::Local));
    h.send(Command::SetPanelStorage(PanelStorage::Local));
    let report = h.setup();
    assert_eq!(report.panel_storage, PanelStorage::Local);
    let rig = h.stop();
    assert_eq!(
        rig.settings.inner.load().unwrap().panel_storage,
        PanelStorage::Local
    );
}

#[test]
fn the_panel_block_says_a_panel_s_version_and_what_is_wrong_with_a_broken_one() {
    let broken = ViewSpec {
        error: Some("not a panel file: EOF".to_string()),
        storage: PanelStorage::Local,
        ..panel("broken", &[])
    };
    let rig = with_panels(
        Rig::new(vec![reply("One."), reply("Two.")]),
        vec![panel("arch", &["docs/a.md", "docs/b.md"]), broken],
    );
    let mut h = rig.start();
    let conversation = h.open();
    h.say_from(&conversation, "Explain", "arch");
    h.turn_finished();
    h.say_from(&conversation, "Fix it", "broken");
    h.turn_finished();
    let requests = h.requests(2);
    assert!(
        block(&requests[0], "origin").ends_with(&version_line_of(&panel(
            "arch",
            &["docs/a.md", "docs/b.md"]
        ))),
        "{}",
        block(&requests[0], "origin")
    );
    assert_eq!(
        block(&requests[1], "origin"),
        "The user is asking from the panel \"broken\", whose file, \
         .polywright/local/panels/broken.yaml, has an error: not a panel file: EOF\nTo fix it, call set_panel with `panel` \"broken\" and a `request` saying what it should show: the panel builder arranges it anew."
    );
    h.stop();
}

#[cfg(unix)]
#[test]
fn history_inbox_and_a_panel_s_run_go_through_the_service() {
    use polywright_core::decision::AutonomyLevel;
    use polywright_core::settings::UserSettings;
    use polywright_core::worker::PanelCommand;
    let autonomous = UserSettings {
        autonomy: AutonomyLevel::Autonomous,
        ..UserSettings::default()
    };
    let mut h = Rig::new(Vec::new()).settings(autonomous).start();
    h.send(Command::LoadTimeline);
    h.next("the timeline", &|e| matches!(e, Event::Timeline(_)));
    h.send(Command::UndoEntry {
        seq: 99,
        force: false,
    });
    h.next("the undo refusal", &|e| matches!(e, Event::Notice { .. }));
    h.send(Command::LoadInbox);
    h.next("the inbox", &|e| matches!(e, Event::Inbox(_)));
    for command in [
        Command::InboxAccept("a".to_string()),
        Command::InboxReject("a".to_string()),
        Command::InboxRetarget {
            id: "a".to_string(),
            target: "note/b".to_string(),
        },
    ] {
        h.send(command);
        h.next("the inbox again", &|e| matches!(e, Event::Inbox(_)));
    }
    // A panel's long run shows as an activity, and cancelling it stops it.
    let fields = json!({"title": "Wait", "argv": ["sleep", "30"], "category": "check"});
    h.send(Command::Panel(PanelCommand::Submit {
        panel: "checks".to_string(),
        component: "main".to_string(),
        pack: "ctl.create".to_string(),
        mutations: vec![panel_spec::slice::Mutation::CreateItem {
            kind: "command".to_string(),
            id: Some("wait".to_string()),
            fields: fields.as_object().cloned().unwrap(),
        }],
    }));
    h.next("the command made", &|e| {
        matches!(e, Event::Panel(PanelEvent::Created { .. }))
    });
    h.send(Command::Panel(PanelCommand::Run {
        panel: "checks".to_string(),
        command: "command/wait".to_string(),
    }));
    let started = h.next(
        "the run's activity",
        &|e| matches!(e, Event::ActivityStarted { label, .. } if label == "Wait"),
    );
    let Event::ActivityStarted { id, .. } = started else {
        unreachable!()
    };
    // The run is cancellable once its process is going.
    let ended = |e: &Event| matches!(e, Event::Panel(PanelEvent::Running { going: false, .. }));
    for _ in 0..100 {
        h.send(Command::Cancel(id));
        std::thread::sleep(std::time::Duration::from_millis(100));
        if h.all().iter().any(ended) {
            break;
        }
    }
    assert!(h.all().iter().any(ended), "the run ended");
    h.stop();
}

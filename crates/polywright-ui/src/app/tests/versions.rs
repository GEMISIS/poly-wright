//! A panel's versions, from its "…" menu: the list, a preview of what
//! restoring one would change, and Restore with its confirm step.

use eframe::egui::Key;
use egui_kittest::kittest::NodeT;
use polywright_core::clock::{Duration, Timestamp};
use polywright_core::panel::PanelStorage;
use polywright_core::panel_versions::{ChangedBy, PanelVersion};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_core::{Command, Event};
use polywright_testkit::tracing_guard;

use super::Rig;
use crate::tests::fixtures::{TODO_VIEW, view};
use crate::views::versions::{
    BACK, CHOOSE, CLOSE, CONFIRM, DONE, GONE, NO_VERSIONS, RESTORE, RESTORE_NOW, SAME, VERSIONS,
};

fn todos() -> ViewSpec {
    view("todos", "Todos", TODO_VIEW, true)
}

/// A loaded rig showing the panel Todos, its versions dialog open.
fn versions_open() -> Rig {
    let mut rig = Rig::new().loaded();
    rig.emit(Event::Workspace(WorkspaceManifest {
        views: vec![todos()],
    }));
    rig.harness.run();
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.show("Todos");
    rig.commands();
    rig.click("Todos actions");
    rig.click(VERSIONS);
    rig
}

fn version(seq: u64, by: ChangedBy, summary: &str) -> PanelVersion {
    PanelVersion {
        seq,
        at: Timestamp::now() - Duration::minutes(5 * seq as i64),
        by,
        summary: summary.to_string(),
        hash: format!("{seq:08x}"),
        storage: PanelStorage::Committed,
        files: 2,
        bytes: 2048,
    }
}

fn listed(rig: &mut Rig) {
    let task = ChangedBy::Task {
        title: "Add charts".to_string(),
    };
    rig.emit(Event::PanelVersions {
        panel: "todos".to_string(),
        versions: vec![
            version(2, ChangedBy::Agent, "1 file changed"),
            version(1, task, "2 files kept"),
        ],
    });
    rig.harness.run();
}

fn previewed(rig: &mut Rig, seq: u64, diff: Option<&str>) {
    rig.emit(Event::PanelVersionPreview {
        panel: "todos".to_string(),
        seq,
        diff: diff.map(str::to_string),
    });
    rig.harness.run();
}

const DIFF: &str = "diff --git a/.polywright/panels/todos.json b/.polywright/panels/todos.json\n\
    --- a/.polywright/panels/todos.json\n+++ b/.polywright/panels/todos.json\n\
    @@ -1,1 +1,1 @@\n-old\n+new\n";

#[test]
fn the_versions_dialog_lists_previews_and_restores_after_asking() {
    let _trace = tracing_guard();
    let mut rig = versions_open();
    assert_eq!(
        rig.commands(),
        [Command::LoadPanelVersions("todos".to_string())]
    );
    assert!(rig.has_label("Versions of “Todos”"));
    listed(&mut rig);
    assert!(rig.has_label_containing("· Project Agent"));
    assert!(rig.has_label_containing("· Task “Add charts”"));
    assert!(rig.has_label_containing("1 file changed · 2 KB"));
    assert!(rig.has_label(CHOOSE));
    assert!(rig.control(RESTORE).accesskit_node().is_disabled());

    rig.click("Version 1");
    assert_eq!(
        rig.commands(),
        [Command::LoadPanelVersion {
            panel: "todos".to_string(),
            seq: 1,
        }]
    );
    previewed(&mut rig, 1, Some(DIFF));
    assert!(rig.has_label("+1"));
    assert!(rig.has_label("−1"));

    rig.click(RESTORE);
    assert!(rig.has_label(CONFIRM));
    rig.click(BACK);
    assert!(!rig.has_label(CONFIRM));
    rig.click(RESTORE);
    rig.click(RESTORE_NOW);
    assert_eq!(
        rig.commands(),
        [Command::RestorePanelVersion {
            panel: "todos".to_string(),
            seq: 1,
        }]
    );
    assert!(!rig.has_label("Versions of “Todos”"));
}

#[test]
fn a_preview_says_when_a_version_is_the_panel_now_or_gone() {
    let _trace = tracing_guard();
    let mut rig = versions_open();
    listed(&mut rig);
    rig.click("Version 2");
    previewed(&mut rig, 2, Some(""));
    assert!(rig.has_label(SAME));
    rig.click("Version 1");
    previewed(&mut rig, 1, None);
    assert!(rig.has_label(GONE));
    rig.commands();
    // A change to the workspace makes the preview old: it is read again.
    rig.emit(Event::Workspace(WorkspaceManifest {
        views: vec![todos()],
    }));
    rig.harness.run();
    assert!(rig.commands().contains(&Command::LoadPanelVersion {
        panel: "todos".to_string(),
        seq: 1,
    }));
    // So does a new list.
    listed(&mut rig);
    assert!(rig.commands().contains(&Command::LoadPanelVersion {
        panel: "todos".to_string(),
        seq: 1,
    }));
}

#[test]
fn a_panel_with_no_versions_says_so_and_the_dialog_closes_every_way() {
    let _trace = tracing_guard();
    let mut rig = versions_open();
    rig.emit(Event::PanelVersions {
        panel: "todos".to_string(),
        versions: Vec::new(),
    });
    rig.harness.run();
    assert!(rig.has_label(NO_VERSIONS));
    rig.click(DONE);
    assert!(!rig.has_label(NO_VERSIONS));

    rig.click("Todos actions");
    rig.click(VERSIONS);
    assert!(rig.has_label(NO_VERSIONS));
    rig.click(CLOSE);
    assert!(!rig.has_label(NO_VERSIONS));

    rig.click("Todos actions");
    rig.click(VERSIONS);
    rig.harness.key_press(Key::Escape);
    rig.harness.run();
    assert!(!rig.has_label(NO_VERSIONS));
}

fn undecided(kind: &str, name: &str, pieces: &[&str]) -> polywright_core::worker::UndecidedKind {
    polywright_core::worker::UndecidedKind {
        kind: kind.to_string(),
        name: name.to_string(),
        pieces: pieces.iter().map(ToString::to_string).collect(),
        panels: vec!["todos".to_string()],
    }
}

#[test]
fn a_panels_menu_offers_to_choose_how_its_kinds_pieces_are_shown() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.emit(Event::Workspace(WorkspaceManifest {
        views: vec![todos()],
    }));
    rig.harness.run();
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.show("Todos");
    rig.commands();

    // Nothing to choose: the menu has no such row.
    rig.click("Todos actions");
    assert!(!rig.has_label_containing("Choose how"));
    rig.harness.key_press(Key::Escape);
    rig.harness.run();

    // One kind with pieces to choose for: the row counts them, and
    // choosing sends the kind and waits.
    rig.emit(Event::Undecided(vec![undecided(
        "beat",
        "Beat",
        &["screenplay", "summary"],
    )]));
    rig.harness.run();
    rig.click("Todos actions");
    rig.click("Choose how 2 pieces are shown");
    assert_eq!(rig.commands(), [Command::DecideKind("beat".to_string())]);
    rig.click("Todos actions");
    let choosing = crate::screens::project::panel::CHOOSING;
    assert!(rig.control(choosing).accesskit_node().is_disabled());
    rig.harness.key_press(Key::Escape);
    rig.harness.run();

    // The worker says what is left: two kinds, each named on its row.
    rig.emit(Event::Undecided(vec![
        undecided("beat", "Beat", &["summary"]),
        undecided("frame", "Frame", &["image", "mask"]),
    ]));
    rig.harness.run();
    rig.click("Todos actions");
    assert!(rig.has_label("Choose how 1 piece is shown (Beat)"));
    rig.click("Choose how 2 pieces are shown (Frame)");
    assert_eq!(rig.commands(), [Command::DecideKind("frame".to_string())]);
}

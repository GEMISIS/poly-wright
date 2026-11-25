//! New panel asks what the panel is for and has the panel builder make it.

use eframe::egui::accesskit::Role;
use egui_kittest::kittest::NodeT;
use polywright_core::Command;
use polywright_core::worker::PanelCommand;
use polywright_testkit::tracing_guard;

use super::Rig;
use crate::screens::project::drawer::CLOSE as CLOSE_DRAWER;
use crate::screens::project::new_panel::{CANCEL, CREATE, NEW_PANEL, NEW_PANEL_ABOUT};

/// A loaded rig with the drawer closed and nothing sent yet.
fn rig() -> Rig {
    let _ = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.click(CLOSE_DRAWER);
    rig.commands();
    rig
}

/// Draw a few frames.
fn frames(rig: &mut Rig) {
    for _ in 0..4 {
        rig.harness.step();
    }
}

#[test]
fn new_panel_asks_what_it_is_for_and_has_it_built_from_those_words() {
    let mut rig = rig();
    rig.click("New panel");
    frames(&mut rig);
    assert!(rig.has_label(NEW_PANEL_ABOUT), "the asking step");
    // Nothing to make until something is said.
    assert!(rig.control(CREATE).accesskit_node().is_disabled());
    assert!(rig.commands().is_empty());
    // Cancelled, nothing was asked of the worker.
    rig.click(CANCEL);
    frames(&mut rig);
    assert!(!rig.has_label(NEW_PANEL_ABOUT));
    assert!(rig.commands().is_empty());
    // Asked again and said, the panel builder is given the user's own
    // words, and the Project Agent is sent nothing.
    rig.click("New panel");
    frames(&mut rig);
    rig.type_into(
        Role::MultilineTextInput,
        NEW_PANEL,
        "  A place to work on the game ",
    );
    rig.click(CREATE);
    frames(&mut rig);
    assert_eq!(
        rig.commands(),
        [Command::Panel(PanelCommand::Build {
            request: "A place to work on the game".to_owned(),
            panel: None,
        })]
    );
    assert!(!rig.has_label(NEW_PANEL_ABOUT), "the step is over");
    assert_eq!(rig.project_screen().ui_state.new_panel.asking, None);
}

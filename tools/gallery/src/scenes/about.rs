//! About, and the menus as Windows and Linux show them: a strip in the
//! window.

use eframe::egui::os::OperatingSystem;

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// About's and the menu strip's scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("about", Launch::Project, about),
        Scene::app("about-start", Launch::Start, about_start),
        Scene::app("menu-strip-file", Launch::Project, strip_file),
        Scene::app("menu-strip-view", Launch::Project, strip_view),
        Scene::app("menu-strip-start", Launch::Start, strip_start),
    ]
}

/// A project with its panels, the drawer closed.
fn northstar(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
}

fn about(stage: &mut Stage) {
    northstar(stage);
    stage.harness.state_mut().open_about();
    stage.settle();
}

fn about_start(stage: &mut Stage) {
    stage.settle();
    stage.harness.state_mut().open_about();
    stage.settle();
}

/// Draw the window as Linux does, with the menus in a strip, and open
/// `menu`.
fn strip(stage: &mut Stage, menu: &str) {
    stage.harness.ctx.set_os(OperatingSystem::Nix);
    stage.settle();
    stage.click(menu);
}

fn strip_file(stage: &mut Stage) {
    northstar(stage);
    strip(stage, "File");
}

fn strip_view(stage: &mut Stage) {
    northstar(stage);
    strip(stage, "View");
}

fn strip_start(stage: &mut Stage) {
    stage.settle();
    strip(stage, "Help");
}

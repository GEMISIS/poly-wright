//! About, with each platform's close control, and the menus as Windows and
//! Linux show them: a strip in the window.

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
        Scene::app("about-mac-hover", Launch::Project, about_mac_hover),
        Scene::app("about-windows", Launch::Project, about_windows),
        Scene::app("about-windows-hover", Launch::Project, about_windows_hover),
        Scene::app("about-linux", Launch::Project, about_linux),
        Scene::app("about-linux-hover", Launch::Project, about_linux_hover),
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

/// About on `os`, with the pointer over its close control when `hover`.
fn about_on(stage: &mut Stage, os: OperatingSystem, hover: bool) {
    stage.harness.ctx.set_os(os);
    about(stage);
    if hover {
        stage.hover(CLOSE_ABOUT);
    }
}

/// What About's close control is called.
const CLOSE_ABOUT: &str = "Close About";

fn about_mac_hover(stage: &mut Stage) {
    about_on(stage, OperatingSystem::Mac, true);
}

fn about_windows(stage: &mut Stage) {
    about_on(stage, OperatingSystem::Windows, false);
}

fn about_windows_hover(stage: &mut Stage) {
    about_on(stage, OperatingSystem::Windows, true);
}

fn about_linux(stage: &mut Stage) {
    about_on(stage, OperatingSystem::Nix, false);
}

fn about_linux_hover(stage: &mut Stage) {
    about_on(stage, OperatingSystem::Nix, true);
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

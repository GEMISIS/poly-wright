//! Every scene, one file per area of the app, so each area's owner adds
//! scenes without touching anyone else's file.

mod common;
mod project;

use crate::stage::Stage;

/// How a scene's window is opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launch {
    /// On a project's workspace.
    Project,
}

/// A named, scripted state of the app.
pub struct Scene {
    /// The file name stem, such as `drawer-chat`.
    pub name: &'static str,
    /// How the window opens.
    pub launch: Launch,
    /// Script the fake worker and the user until the app shows the state.
    pub run: fn(&mut Stage),
}

/// Every scene, area by area.
pub fn all() -> Vec<Scene> {
    let mut scenes = Vec::new();
    scenes.extend(project::scenes());
    scenes
}

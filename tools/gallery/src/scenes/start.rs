//! The start page.

use super::{Launch, Scene};
use crate::stage::Stage;

/// The start page's scenes.
pub fn scenes() -> Vec<Scene> {
    vec![Scene::app("start", Launch::Start, start)]
}

fn start(stage: &mut Stage) {
    stage.settle();
}

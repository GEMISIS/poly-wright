//! What tests of setting a project up share: a proposal, and what a
//! task was started with and what each step said.

use polywright_backend::TaskRequest;
use polywright_core::worker::{CreationProgress, CreationStep, StepState};
use polywright_core::{Event, TaskId};
use serde_json::{Value, json};

use super::support::*;

/// A small game: one kind of its own, no agents, nothing to scaffold.
pub(crate) fn game(autonomy: &str) -> Value {
    json!({
        "name": "Slimes",
        "description": "A tiny platformer.",
        "kind": "2D platformer game",
        "tools": ["javascript"],
        "rationale": "The user wants a game.",
        "autonomy": autonomy,
        "starting_setup": "",
        "kinds": [{"id": "enemy", "name": "Enemy",
                   "fields": [{"name": "hp", "type": "integer", "default": "3",
                               "minimum": 1.0, "maximum": 10.0}],
                   "parts": [{"name": "sprite", "accepts": "image/png", "contract": "image@1", "spec": {"width": 64, "height": 64}}],
                   "folder": "enemies"}]
    })
}

/// The started request of `task`.
pub(crate) fn started(h: &Harness, task: &TaskId) -> TaskRequest {
    h.rig.backend.started_task(task)
}

/// The latest news of `step` among `events`.
pub(crate) fn latest(events: &[Event], step: CreationStep) -> Option<CreationProgress> {
    events.iter().rev().find_map(|event| match event {
        Event::CreationProgress(progress) if progress.step == step => Some(progress.clone()),
        _ => None,
    })
}

/// Wait until `step` reports `state`.
pub(crate) fn reached(h: &mut Harness, step: CreationStep, state: StepState) -> CreationProgress {
    let want = state.clone();
    h.until("the step", &|seen| {
        latest(seen, step).is_some_and(|progress| progress.state == want)
    });
    latest(&h.all(), step).unwrap()
}

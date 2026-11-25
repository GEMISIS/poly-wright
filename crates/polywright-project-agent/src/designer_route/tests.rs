//! Which way a request to the retired panel designer goes: never for a
//! new panel, and a change is a rework by what the two specs show.

use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_backend::{TurnItem, TurnRequest};
use polywright_core::panel::{self, PanelStorage};
use serde_json::{Value, json};

use super::*;
use crate::panels::PANEL_DESIGNER;
use crate::tests::designer::with_designer;
use crate::tests::kinds::with_story;
use crate::tests::support::{Harness, Rig, Step, call, calls, reply};

/// A spec of the panel `id`: one shot, in a form.
fn shots_spec(id: &str) -> String {
    format!(
        "panel_id: {id}\ntitle: Shots\nlayout: main\ncomponents:\n  - slot: main\n    \
         component: view.field_grid\n    bind: {{ item: \"shot/opening\" }}\n    \
         controllers: [ctl.field_edit]\n"
    )
}

/// A rig for the story's project, its reasoner scripted with `steps`.
fn story(steps: Vec<Step>) -> Rig {
    let rig = Rig::new(steps);
    with_story(&rig);
    rig
}

/// The Project Agent calling `tools` in one turn, then saying so.
fn agent(tools: Vec<(&str, &str, Value)>) -> Vec<Step> {
    let tools = tools
        .into_iter()
        .map(|(id, name, args)| call(id, name, args))
        .collect();
    vec![calls(tools), reply("Done.")]
}

/// What the Project Agent was told of its call `id`, and whether it was
/// refused, once the reasoner has had `count` requests.
fn told(h: &mut Harness, count: usize, id: &str) -> (String, bool) {
    let requests = h.requests(count);
    let answered = |request: &&TurnRequest| {
        request
            .history
            .iter()
            .any(|item| matches!(item, TurnItem::ToolResult { id: call, .. } if call == id))
    };
    let request = requests.iter().find(answered).expect("the call's result");
    let result = request.history.iter().find_map(|item| match item {
        TurnItem::ToolResult {
            id: call,
            output,
            is_error,
        } if call == id => Some((output.clone(), *is_error)),
        _ => None,
    });
    result.unwrap()
}

/// Write the panel `id` into the project of `rig`.
fn keep_panel(rig: &Rig, id: &str) {
    let file = panel::from_text(&shots_spec(id)).unwrap();
    panel::write_panel(&rig.project.root, PanelStorage::Committed, &file).unwrap();
}

#[test]
fn the_project_agent_cant_dispatch_the_designer_for_a_new_panel() {
    let designer = |title: &str, task: &str, new: Value| json!({"specialist": PANEL_DESIGNER, "title": title, "task": task, "new_panels": new});
    let steps = agent(vec![
        // A panel the project lacks.
        (
            "new",
            DISPATCH_SPECIALIST,
            designer("Gameplay", "A panel to play the game in.", json!([])),
        ),
        // One that exists, with a new one beside it.
        (
            "beside",
            DISPATCH_SPECIALIST,
            designer("Shots", "Change the shots panel.", json!(["levels"])),
        ),
    ]);
    let rig = with_designer(story(steps));
    keep_panel(&rig, "shots");
    let mut h = rig.start();
    let main = h.open();
    h.say(&main, "Make me a gameplay panel");
    for id in ["new", "beside"] {
        assert_eq!(told(&mut h, 2, id), (DESIGNER_REFUSED.to_string(), true));
    }
    h.turn_finished();
    assert!(h.rig.backend.started().is_empty(), "nothing started");
    h.stop();
}

#[test]
fn a_change_is_a_rework_by_what_the_two_specs_show() {
    let doc = |text: &str| panel::from_text(text).unwrap().doc;
    let before = doc(&shots_spec("shots"));
    // The same panel, retitled.
    let mut retitled = before.clone();
    retitled["title"] = json!("Every shot");
    assert_eq!(reworked(&before, &retitled), None);
    // Its one part showing something else.
    let mut table = before.clone();
    table["components"][0]["component"] = json!("view.table");
    let why = reworked(&before, &table).unwrap();
    assert_eq!(
        why,
        "its main part shows view.table in place of view.field_grid"
    );
    assert_eq!(
        rework_refused("shots", &why),
        "The panel \"shots\" wasn't changed: this reworks it (its main part shows view.table in \
         place of view.field_grid), and a rework is agreed with the user before it is made. \
         Call propose_panel with `panel` \"shots\" and what they asked for."
    );
    // A document that is no spec is the check's to speak for.
    assert_eq!(reworked(&before, &json!(null)), None);
    assert_eq!(reworked(&json!({"layout": 5}), &before), None);
}

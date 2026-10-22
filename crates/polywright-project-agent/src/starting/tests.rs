use polywright_backend::tools::{ProposeProjectArgs, ProposedKind};
use polywright_core::conversation::CreatorMode;
use polywright_core::creation::CreationRecord;
use polywright_core::kind::KindRef;
use polywright_core::store::{ItemStore, StateStore};
use serde_json::json;

use super::*;
use crate::tests::routing::mine;
use crate::tests::support::Rig;

fn kind(value: serde_json::Value) -> ProposedKind {
    serde_json::from_value(value).unwrap()
}

fn proposal(value: serde_json::Value) -> ProposeProjectArgs {
    let mut base = json!({"name": "n", "description": "d", "kind": "k", "rationale": "r"});
    for (key, field) in value.as_object().unwrap() {
        base[key] = field.clone();
    }
    serde_json::from_value(base).unwrap()
}

#[test]
fn a_proposed_kind_reads_as_a_project_kind() {
    let (defs, problems) = kind_defs(&[kind(json!({
        "id": " recipe ",
        "name": "Recipe",
        "extends": "file",
        "fields": [{"name": "tags", "type": "list"}, {"name": "serves", "type": "integer"},
                   {"name": "vegan", "type": "boolean", "description": " "}],
        "parts": [{"name": "content", "accepts": "image/png, ,image/jpeg", "many": false,
                   "image_size": " 64x64 ", "image_alpha": true, "image_pixel_art": true},
                  {"name": "thumb", "accepts": "image/png", "image_pixel_art": true},
                  {"name": "plain", "accepts": "image/png"}],
        "refs": [{"name": "ingredients", "kind": "ingredient", "many": true}],
        "folder": "recipes/"
    }))]);
    assert!(problems.is_empty());
    let recipe = &defs[0];
    assert_eq!(recipe.id.as_str(), "recipe");
    assert_eq!(recipe.extends.as_ref().unwrap().as_str(), "file");
    assert_eq!(
        recipe.fields,
        Some(json!({"type": "object", "properties": {
            "tags": {"type": "array", "items": {"type": "string"}},
            "serves": {"type": "integer"},
            "vegan": {"type": "boolean"}
        }}))
    );
    assert_eq!(recipe.parts[0].accepts, ["image/png", "image/jpeg"]);
    let image = recipe.parts[0].image.as_ref().unwrap();
    assert_eq!(image.dimensions(), Some((64, 64)));
    assert!(image.alpha && image.pixel_art);
    let thumb = recipe.parts[1].image.as_ref().unwrap();
    assert_eq!(
        (thumb.size.as_deref(), thumb.alpha, thumb.pixel_art),
        (None, false, true)
    );
    assert_eq!(recipe.parts[2].image, None);
    assert_eq!(recipe.refs[0].kind.as_ref().unwrap().as_str(), "ingredient");
    let layout = recipe.layout.as_ref().unwrap();
    assert_eq!(
        (layout.folder.as_str(), layout.file.as_str()),
        ("recipes", DEFAULT_LAYOUT_FILE)
    );
}

#[test]
fn a_workflow_reads_in_words() {
    let args = proposal(json!({}));
    assert_eq!(workflow_words(&args), None);
    let args = proposal(json!({
        "agents": [{"id": "a", "name": "A", "purpose": " Draws. ", "why": "w",
                    "produces": [{"kind": "page"}]}]
    }));
    assert_eq!(
        workflow_words(&args).unwrap(),
        "- a (A): consumes none named; produces page (being set up): Draws."
    );
    let args = proposal(json!({
        "workflow": [{"step": " sort ", "from": ["a", "b"], "to": ["c"], "by": "user"}]
    }));
    assert_eq!(
        workflow_words(&args).unwrap(),
        "- sort: a, b -> c, by the user"
    );
}

#[test]
fn the_designer_hears_the_project_s_agents_and_what_they_make_from_what() {
    let rig = Rig::new(Vec::new());
    let page = kind(json!({"id": "page", "name": "Page",
        "fields": [{"name": "title", "type": "string"}],
        "parts": [{"name": "text", "accepts": "text/markdown"}]}));
    let note = kind(json!({"id": "note", "name": "Note"}));
    for def in kind_defs(&[page, note]).0 {
        rig.store.inner.save_kind(&def).unwrap();
    }
    let mut writer = mine("writer", Vec::new(), true);
    writer.produces = vec![KindRef {
        kind: KindId::new("page").unwrap(),
        slot: None,
    }];
    rig.store.inner.save_specialist(&writer).unwrap();
    rig.store
        .inner
        .save_specialist(&mine("tidy", Vec::new(), true))
        .unwrap();
    let unit = rig.unit();
    let kinds = unit.service.kinds_input();
    assert!(
        kinds.contains("\n- page fields: {\"properties\""),
        "{kinds}"
    );
    assert!(!kinds.contains("- note fields"), "{kinds}");
    assert!(
        kinds.ends_with("Agents:\n- writer (writer name): consumes none named; produces page"),
        "{kinds}"
    );
    assert_eq!(
        unit.service.workflow_input(),
        "- writer name: none named -> page, by the agent writer"
    );

    // While setting up runs, the workflow the user accepted is the input;
    // once it is over, what the agents make is.
    let mut record = CreationRecord::started(
        CreatorMode::NewProject,
        "n",
        &polywright_core::ConversationId("c".to_string()),
        "p",
    );
    record.workflow = Some("- the accepted workflow".to_string());
    unit.service.begin_record(record);
    assert_eq!(unit.service.workflow_input(), "- the accepted workflow");
    unit.service
        .change_record(&mut |record| record.finished = true);
    assert!(unit.service.workflow_input().starts_with("- writer name"));
    unit.service.change_record(&mut |record| {
        record.finished = false;
        record.workflow = None;
    });
    assert!(unit.service.workflow_input().starts_with("- writer name"));
    assert!(unit.rig.store.inner.load_creation().unwrap().is_some());
}

#[test]
fn a_kind_laid_out_in_space_or_time_kept_as_free_text_is_flagged() {
    let kinds = [
        // By its name, id, description or a slot's description.
        kind(
            json!({"id": "stage", "name": "Level", "parts": [{"name": "plan", "accepts": "text/markdown"}]}),
        ),
        kind(
            json!({"id": "route", "name": "Route", "description": "A map of stops.",
            "parts": [{"name": "plan", "accepts": "text/plain, text/markdown"}]}),
        ),
        kind(json!({"id": "show", "name": "Show",
            "parts": [{"name": "plan", "accepts": "text/*", "description": "The timeline."}]})),
        kind(
            json!({"id": "boards", "name": "Boards", "parts": [{"name": "plan", "accepts": "text/*"}]}),
        ),
        // A structured or picture part, a part that also takes data, prose,
        // and a kind with no parts are fine.
        kind(
            json!({"id": "tile-map", "name": "Map", "parts": [{"name": "data", "accepts": "application/json"}]}),
        ),
        kind(
            json!({"id": "grid", "name": "Grid", "parts": [{"name": "data", "accepts": "text/csv, application/json"}]}),
        ),
        kind(
            json!({"id": "floor", "name": "Floor", "parts": [{"name": "pic", "accepts": "image/*"}]}),
        ),
        kind(
            json!({"id": "script", "name": "Script", "parts": [{"name": "text", "accepts": "text/markdown"}]}),
        ),
        kind(
            json!({"id": "roadmap", "name": "Roadmap", "parts": [{"name": "text", "accepts": "text/markdown"}]}),
        ),
        kind(json!({"id": "map-note", "name": "Map note"})),
        kind(json!({"id": "lane", "name": "Lane", "parts": [{"name": "empty", "accepts": ""}]})),
    ];
    let flagged = free_text_layouts(&kinds);
    assert_eq!(
        flagged,
        [
            "Level (stage): its part \"plan\" takes text/markdown",
            "Route (route): its part \"plan\" takes text/plain, text/markdown",
            "Show (show): its part \"plan\" takes text/*",
            "Boards (boards): its part \"plan\" takes text/*",
        ]
    );
}

#[test]
fn a_new_project_s_creator_is_sent_back_once_about_formats() {
    let unit = Rig::new(Vec::new()).unit();
    let id = polywright_core::ConversationId("c".to_string());
    let text = proposal(json!({"kinds": [
        {"id": "level", "name": "Level", "parts": [{"name": "plan", "accepts": "text/markdown"}]}
    ]}));
    let advice = unit.service.format_advice(&id, &text);
    assert!(advice.starts_with(REVISE_FORMATS), "{advice}");
    assert!(advice.ends_with("- Level (level): its part \"plan\" takes text/markdown"));
    // The second time it is the creator's last word.
    assert_eq!(unit.service.format_advice(&id, &text), "");
    // Another interview is advised on its own, and a proposal that has
    // nothing to say never uses the round up.
    let other = polywright_core::ConversationId("d".to_string());
    assert_eq!(unit.service.format_advice(&other, &proposal(json!({}))), "");
    assert!(!unit.service.format_advice(&other, &text).is_empty());
}

#[test]
fn a_proposed_live_view_is_in_the_question_s_lines() {
    let unit = Rig::new(Vec::new()).unit();
    let none = unit.service.proposal_lines(&proposal(json!({})));
    assert!(!none.contains("Live view"), "{none}");
    let lines = unit.service.proposal_lines(&proposal(
        json!({"live_view": " the game, run with ./game, in C++ "}),
    ));
    assert!(
        lines.contains(
            "Live view:\n- the game, run with ./game, in C++. Once the starting setup lands"
        ),
        "{lines}"
    );
}

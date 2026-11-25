//! When pieces are chosen for: as kinds are saved with nobody choosing,
//! and when the user asks. Never when a project is opened or read.

use polywright_backend::tools::{PieceArg, PieceType, ProposedKind, SetKindArgs};
use polywright_core::worker::UndecidedKind;
use polywright_core::{Command, Event};
use serde_json::json;

use crate::tests::kinds::{kind, with_story};
use crate::tests::support::*;

/// A film's kinds as a plan proposes them: a beat with a screenplay, and
/// a tag nothing is chosen for.
fn planned() -> Vec<ProposedKind> {
    let kinds = json!([
        {"id": "beat", "name": "Beat", "description": "One story beat",
         "fields": [
             {"name": "name", "type": "string"},
             {"name": "screenplay", "type": "string", "multiline": true,
              "description": "The scene, as a script"}
         ]},
        {"id": "tag", "name": "Tag", "fields": [{"name": "name", "type": "string"}]}
    ]);
    serde_json::from_value(kinds).unwrap()
}

/// What the workspace lists, by id.
fn panels(unit: &Unit) -> Vec<String> {
    let workspace = unit.service.store.load_workspace().unwrap();
    workspace.views.into_iter().map(|view| view.id).collect()
}

/// The kinds the UI was told have pieces to choose for, each time.
fn told(events: Vec<Event>) -> Vec<Vec<UndecidedKind>> {
    events
        .into_iter()
        .filter_map(|event| match event {
            Event::Undecided(kinds) => Some(kinds),
            _ => None,
        })
        .collect()
}

fn beat_undecided() -> UndecidedKind {
    UndecidedKind {
        kind: "beat".to_owned(),
        name: "Beat".to_owned(),
        pieces: vec!["screenplay".to_owned()],
        panels: vec!["beat".to_owned()],
    }
}

const DOC: &str = r#"{"component": "text.doc", "options": {"format": "screenplay"}}"#;

#[test]
fn kinds_saved_with_nobody_choosing_are_chosen_for_and_get_their_own_panels() {
    let unit = Rig::new(Vec::new()).unit();
    unit.rig
        .reasoner
        .decides(billed(reply(DOC), one_call(Some(30))));
    unit.service.save_kinds(&planned(), false).unwrap();

    // One question, for the one piece with a choice to make.
    assert_eq!(unit.rig.reasoner.decision_requests().len(), 1);
    assert_eq!(unit.rig.reasoner.request_count(), 0);
    let kinds = unit.service.store.load_kinds().unwrap();
    let beat = kinds.iter().find(|def| def.id == kind("beat")).unwrap();
    let shown = beat.piece("screenplay").unwrap().shown.unwrap();
    assert_eq!(shown.component, "text.doc");
    assert_eq!(shown.options["format"], "screenplay");

    // Each kind has a panel of its own, drawn with what was chosen.
    assert_eq!(panels(&unit), ["beat", "tag"]);
    let workspace = unit.service.store.load_workspace().unwrap();
    assert!(workspace.views[0].doc.to_string().contains("view.text_doc"));
    // Nothing is left to choose, so nothing is offered.
    assert_eq!(told(unit.events()), Vec::<Vec<UndecidedKind>>::new());
    assert_eq!(unit.service.undecided_kinds(), []);
}

#[test]
fn a_model_that_cannot_be_asked_never_keeps_kinds_from_being_saved() {
    // Nothing is scripted: the model fails, as with no provider.
    let unit = Rig::new(Vec::new()).unit();
    unit.service.save_kinds(&planned(), false).unwrap();
    assert_eq!(unit.rig.reasoner.decision_requests().len(), 1);
    let kinds = unit.service.store.load_kinds().unwrap();
    assert_eq!(kinds.len(), 2);
    let beat = kinds.iter().find(|def| def.id == kind("beat")).unwrap();
    assert_eq!(beat.piece("screenplay").unwrap().shown, None);
    // The panels are made all the same, and the choice is offered.
    assert_eq!(panels(&unit), ["beat", "tag"]);
    assert_eq!(told(unit.events()).last(), Some(&vec![beat_undecided()]));

    // Nor does a panel that can't be made: the kinds are saved.
    let unit = Rig::new(Vec::new()).unit();
    unit.rig.store.fail.set("save_workspace");
    unit.service.save_kinds(&planned(), false).unwrap();
    assert_eq!(unit.service.store.load_kinds().unwrap().len(), 2);
    unit.rig.store.fail.clear("save_workspace");
    assert_eq!(panels(&unit), Vec::<String>::new());
}

#[test]
fn opening_or_reading_a_project_only_lists_what_could_be_chosen() {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let scene: polywright_core::kind::KindDef = toml::from_str(
        r#"
id = "scene"
name = "Scene"
fields = { type = "object", properties = { script = { type = "string", maxLength = 20000 } } }
"#,
    )
    .unwrap();
    {
        use polywright_context::testing::Seed;
        rig.store.inner.save_kind(&scene).unwrap();
    }
    let unit = rig.unit();
    unit.service.handle(Command::LoadWorkspace);
    unit.service.handle(Command::ReadWorkspace);
    let told = told(unit.events());
    // Told once: the second read found nothing new to say.
    assert_eq!(told.len(), 1);
    let listed: Vec<(&str, Vec<&str>)> = told[0]
        .iter()
        .map(|kind| {
            let pieces = kind.pieces.iter().map(String::as_str).collect();
            (kind.kind.as_str(), pieces)
        })
        .collect();
    // The story's pictures are not listed: one component is made for a
    // picture, so there is nothing to choose and no model to ask.
    assert_eq!(listed, [("scene", vec!["script"])]);
    // No panel is kept as an arrangement, so none offers it.
    assert!(told[0].iter().all(|kind| kind.panels.is_empty()));
    // And no model was asked anything.
    assert_eq!(unit.rig.reasoner.decision_requests().len(), 0);
    assert_eq!(unit.rig.reasoner.request_count(), 0);

    // Kinds that can't be read list nothing.
    unit.rig.store.fail.set("load_kinds");
    assert_eq!(unit.service.undecided_kinds(), []);
}

#[test]
fn the_users_own_choose_decides_and_says_what_is_left() {
    let unit = Rig::new(Vec::new()).unit();
    unit.service
        .set_kind(&SetKindArgs {
            kind: "beat".to_owned(),
            name: Some("Beat".to_owned()),
            pieces: vec![PieceArg {
                name: "screenplay".to_owned(),
                holds: PieceType::LongText,
                ..PieceArg::default()
            }],
            ..SetKindArgs::default()
        })
        .unwrap();
    // The kind's own panel shows it, so that panel offers the choice.
    assert_eq!(told(unit.events()), [vec![beat_undecided()]]);

    // A model that can't be asked: still to choose, and said again so
    // whoever asked stops waiting.
    unit.service.handle(Command::DecideKind("beat".to_owned()));
    assert_eq!(told(unit.events()), [vec![beat_undecided()]]);

    unit.rig.reasoner.decides(reply(DOC));
    unit.service.handle(Command::DecideKind("beat".to_owned()));
    let told = told(unit.events());
    assert_eq!(told.last(), Some(&Vec::new()));
    assert_eq!(unit.rig.reasoner.decision_requests().len(), 2);
}

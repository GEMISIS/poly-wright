//! Arrangements compiled against the project and kept as its panels.

use panel_spec::arrange::{Area, Arrangement};
use polywright_backend::tools::{PieceArg, PieceType, SetKindArgs};
use polywright_core::panel_versions::ChangedBy;
use polywright_core::store::StateStore;

use crate::tests::kinds::*;
use crate::tests::support::*;

fn story() -> Unit {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.unit()
}

fn arrangement(id: &str, areas: Vec<Area>) -> Arrangement {
    Arrangement {
        id: id.to_owned(),
        title: "Shots".to_owned(),
        description: None,
        layout: "columns".to_owned(),
        areas,
    }
}

fn shots() -> Arrangement {
    arrangement("shots", vec![Area::list("shot"), Area::item("shot")])
}

fn listed(unit: &Unit) -> Vec<(String, bool)> {
    unit.service
        .store
        .load_workspace()
        .unwrap()
        .views
        .into_iter()
        .map(|view| (view.id, view.accepted))
        .collect()
}

fn making(kind: &str, name: &str) -> SetKindArgs {
    SetKindArgs {
        kind: kind.to_owned(),
        name: Some(name.to_owned()),
        pieces: vec![PieceArg {
            name: "name".to_owned(),
            holds: PieceType::ShortText,
            ..PieceArg::default()
        }],
        ..SetKindArgs::default()
    }
}

#[test]
fn the_project_is_its_kinds_as_pieces_its_agents_and_its_commands() {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.store.inner.save_specialist(&artist()).unwrap();
    let mut command = item("command/build");
    command
        .fields
        .insert("title".to_owned(), serde_json::json!("Build"));
    {
        use polywright_context::testing::Seed;
        rig.store.inner.save_item(&command).unwrap();
    }
    let unit = rig.unit();
    let model = unit.service.arrange_model().unwrap();
    let kinds: Vec<&str> = model.kinds.iter().map(|kind| kind.id.as_str()).collect();
    assert_eq!(kinds, ["character", "location", "shot"]);
    let shot = model.kind("shot").unwrap();
    let pieces: Vec<&str> = shot
        .pieces
        .iter()
        .map(|piece| piece.name.as_str())
        .collect();
    assert_eq!(
        pieces,
        ["title", "characters", "location", "frame", "boards"]
    );
    assert_eq!(model.agents.len(), 1);
    assert_eq!(model.agents[0].id, artist().id);
    assert!(
        model.agents[0]
            .makes
            .contains(&("shot".to_owned(), "frame".to_owned())),
        "{:?}",
        model.agents[0].makes
    );
    // What an agent takes in is told too, a kind as a whole when it
    // names no slot of it; nobody counts items to compile.
    assert_eq!(model.agents[0].reads, [("character".to_owned(), None)]);
    let described = model.kinds.iter().find(|kind| !kind.description.is_empty());
    assert!(described.is_some(), "{:?}", model.kinds);
    assert!(model.kinds.iter().all(|kind| kind.items.is_none()));
    assert_eq!(model.commands, ["build"]);

    unit.rig.store.fail.set("load_kinds");
    assert!(unit.service.arrange_model().is_err());
}

#[test]
fn an_arrangement_is_compiled_kept_and_listed_accepted() {
    let unit = story();
    unit.service
        .save_arrangement(&shots(), ChangedBy::Agent, "made")
        .unwrap();
    assert_eq!(listed(&unit), [("shots".to_owned(), true)]);
    assert_eq!(unit.service.arrangements(), [shots()]);
    assert!(unit.service.panel_state("shots").is_some());

    // Saved again, it replaces the panel it made.
    let mut retitled = shots();
    retitled.title = "Every shot".to_owned();
    unit.service
        .save_arrangement(&retitled, ChangedBy::Agent, "retitled")
        .unwrap();
    assert_eq!(listed(&unit).len(), 1);
    assert_eq!(unit.service.arrangements()[0].title, "Every shot");
}

#[test]
fn an_arrangement_that_does_not_compile_says_why_and_keeps_nothing() {
    let unit = story();
    let bad = arrangement("scenes", vec![Area::list("scene")]);
    let why = unit
        .service
        .save_arrangement(&bad, ChangedBy::Agent, "made")
        .unwrap_err();
    assert!(why.contains("scene"), "{why}");
    assert!(listed(&unit).is_empty());
    assert!(unit.service.arrangements().is_empty());

    unit.rig.store.fail.set("load_kinds");
    assert!(
        unit.service
            .save_arrangement(&shots(), ChangedBy::Agent, "made")
            .is_err()
    );
}

#[test]
fn a_new_kind_gets_a_panel_of_its_own_and_a_changed_one_s_panels_follow() {
    let unit = story();
    let said = unit.service.set_kind(&making("beat", "Beat")).unwrap();
    assert_eq!(
        said,
        "Made the kind Beat. Its pieces: name (short text). It has a panel of its own, \"beat\"."
    );
    assert_eq!(listed(&unit), [("beat".to_owned(), true)]);
    let before = unit.service.panel_hash("beat").unwrap();

    let said = unit
        .service
        .set_kind(&SetKindArgs {
            name: None,
            pieces: vec![PieceArg {
                name: "screenplay".to_owned(),
                holds: PieceType::LongText,
                ..PieceArg::default()
            }],
            ..making("beat", "Beat")
        })
        .unwrap();
    assert_eq!(
        said,
        "Changed the kind Beat. Its pieces: name (short text), screenplay (long text)."
    );
    assert_eq!(listed(&unit).len(), 1);
    assert_ne!(
        unit.service.panel_hash("beat").unwrap(),
        before,
        "its panel shows the new piece"
    );
}

#[test]
fn a_kind_a_panel_already_shows_or_whose_panel_id_is_taken_gets_none() {
    let unit = story();
    unit.service
        .save_arrangement(&shots(), ChangedBy::Agent, "made")
        .unwrap();
    assert_eq!(unit.service.automatic_panel("shot"), Ok(None));
    assert_eq!(unit.service.automatic_panel("nothing"), Ok(None));
    assert_eq!(
        unit.service.automatic_panel("location"),
        Ok(Some("location".to_owned()))
    );
    // A panel of that id made some other way is left alone.
    std::fs::remove_dir_all(unit.rig.project.root.join(".polywright/arrangements")).unwrap();
    assert_eq!(unit.service.automatic_panel("location"), Ok(None));
}

#[test]
fn an_arrangement_a_change_breaks_keeps_its_panel_and_is_named() {
    let unit = story();
    let mut picked = shots();
    picked.areas[1].show = Some(vec!["title".to_owned()]);
    unit.service
        .save_arrangement(&picked, ChangedBy::Agent, "made")
        .unwrap();
    let said = unit
        .service
        .set_kind(&SetKindArgs {
            remove: vec!["title".to_owned()],
            drop_values: true,
            ..SetKindArgs {
                kind: "shot".to_owned(),
                ..SetKindArgs::default()
            }
        })
        .unwrap();
    assert!(
        said.contains("The panel \"shots\" was left as it was: "),
        "{said}"
    );
    assert!(unit.service.rearrange("character").is_empty());
}

#[test]
fn a_new_kind_whose_panel_cannot_be_made_is_still_made() {
    let unit = story();
    unit.rig.store.fail.set("save_workspace");
    let said = unit.service.set_kind(&making("beat", "Beat")).unwrap();
    assert!(
        said.starts_with("Made the kind Beat.")
            && said.contains("It has no panel yet: PolyWright couldn't save the workspace"),
        "{said}"
    );
    unit.rig.store.fail.clear("save_workspace");
    unit.rig.store.fail.set("load_workspace");
    let why = unit.service.automatic_panel("location").unwrap_err();
    assert!(why.contains("couldn't read the workspace"), "{why}");
    unit.rig.store.fail.clear("load_workspace");
    unit.rig.store.fail.set("load_kinds");
    assert!(unit.service.automatic_panel("character").is_err());
}

#[test]
fn files_that_are_not_arrangements_are_passed_over_and_a_source_that_cannot_be_kept_is_not_in_the_way()
 {
    let unit = story();
    let dir = unit.rig.project.root.join(".polywright/arrangements");
    std::fs::create_dir_all(dir.join("folder.yaml")).unwrap();
    std::fs::write(dir.join("broken.yaml"), "areas: [").unwrap();
    assert!(unit.service.arrangements().is_empty());

    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::write(&dir, "in the way").unwrap();
    unit.service
        .save_arrangement(&shots(), ChangedBy::Agent, "made")
        .unwrap();
    assert_eq!(listed(&unit), [("shots".to_owned(), true)]);
    assert!(unit.service.arrangements().is_empty());
}

#[test]
fn a_panel_that_cannot_be_written_says_so() {
    let unit = story();
    let panels = unit.rig.project.root.join(".polywright/panels");
    let _ = std::fs::remove_dir_all(&panels);
    std::fs::create_dir_all(panels.parent().unwrap()).unwrap();
    std::fs::write(&panels, "in the way").unwrap();
    let why = unit
        .service
        .save_arrangement(&shots(), ChangedBy::Agent, "made")
        .unwrap_err();
    assert!(
        why.starts_with("PolyWright couldn't save the panel \"shots\""),
        "{why}"
    );
}

#[test]
fn a_new_kind_whose_panel_id_is_taken_is_made_without_one() {
    let unit = story();
    let taken = arrangement("beat", vec![Area::list("shot"), Area::item("shot")]);
    unit.service
        .save_arrangement(&taken, ChangedBy::Agent, "made")
        .unwrap();
    let said = unit.service.set_kind(&making("beat", "Beat")).unwrap();
    assert_eq!(said, "Made the kind Beat. Its pieces: name (short text).");
}

/// What set_panel says of `args`, or why it kept nothing.
fn set(unit: &Unit, args: &polywright_backend::tools::SetPanelArgs) -> Result<String, String> {
    unit.service.set_panel(args).map(|(said, ..)| said)
}

fn shots_panel(list: &str) -> polywright_backend::tools::SetPanelArgs {
    polywright_backend::tools::SetPanelArgs {
        id: Some("shots".to_owned()),
        title: Some("Shots".to_owned()),
        layout: Some("columns".to_owned()),
        areas: Some(vec![
            serde_json::json!({"list": list}),
            serde_json::json!({"item": "shot"}),
        ]),
        ..Default::default()
    }
}

#[test]
fn set_panel_makes_a_panel_changes_it_and_says_what_does_not_fit() {
    let unit = story();
    let said = set(&unit, &shots_panel("shot")).unwrap();
    assert_eq!(said, "Made the panel \"shots\", \"Shots\".");
    let mut again = shots_panel("shot");
    again.summary = "the same".to_owned();
    let said = set(&unit, &again).unwrap();
    assert!(said.starts_with("Changed the panel \"shots\"."), "{said}");

    let why = set(&unit, &shots_panel("scene")).unwrap_err();
    assert!(
        why.starts_with("Nothing was saved: the arrangement doesn't fit the project.")
            && why.contains("scene"),
        "{why}"
    );
    let mut unread = shots_panel("shot");
    unread.areas = Some(vec![serde_json::json!(7)]);
    let why = set(&unit, &unread).unwrap_err();
    assert!(
        why.starts_with("That doesn't read as an arrangement"),
        "{why}"
    );
    // A part left out is named, and a layout left out is columns.
    let mut untitled = shots_panel("shot");
    untitled.title = None;
    let why = set(&unit, &untitled).unwrap_err();
    assert_eq!(
        why,
        "That doesn't read as an arrangement: missing field `title`"
    );
    let mut plain = shots_panel("shot");
    plain.layout = None;
    set(&unit, &plain).unwrap();
    assert_eq!(unit.service.arrangements()[0].layout, "columns");
}

#[test]
fn set_panel_is_a_tool_the_project_agent_calls() {
    let rig = Rig::new(vec![
        calls(vec![call(
            "c",
            polywright_backend::tools::SET_PANEL,
            serde_json::json!({
                "id": "shots",
                "title": "Shots",
                "layout": "columns",
                "areas": [{"list": "shot"}, {"item": "shot"}]
            }),
        )]),
        reply("Made it."),
    ]);
    with_story(&rig);
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "A panel for shots");
    h.turn_finished();
    let (said, failed) = result_of(&h.requests(2)[1], "c");
    assert!(!failed && said.starts_with("Made the panel"), "{said}");
}

#[test]
fn a_kept_arrangement_is_compiled_as_this_build_would_with_nothing_saved() {
    let unit = story();
    let root = unit.service.project.root.clone();
    let store = unit.service.store.as_ref();
    let panel = |id: &str| super::arranged_panel(&root, store, id);
    // A panel written by hand keeps no arrangement.
    assert!(panel("shots").is_none());
    unit.service
        .save_arrangement(&shots(), ChangedBy::Agent, "made")
        .unwrap();
    let before = unit.service.panel_hash("shots");
    let spec = panel("shots").unwrap().unwrap();
    assert_eq!(spec.panel_id, "shots");
    assert!(spec.component_in("shot_list").is_some());
    assert_eq!(unit.service.panel_hash("shots"), before, "nothing is saved");

    // A source that doesn't read, and one that doesn't fit the project.
    let dir = root.join(".polywright").join(super::ARRANGEMENTS_DIR);
    std::fs::write(dir.join("broken.yaml"), "id: [").unwrap();
    assert!(panel("broken").unwrap().is_err());
    let scenes = arrangement("scenes", vec![Area::list("scene"), Area::item("scene")]);
    std::fs::write(dir.join("scenes.yaml"), panel_spec::yaml::to_yaml(&scenes)).unwrap();
    let why = panel("scenes").unwrap().unwrap_err();
    assert_eq!(why.lines().count(), 2, "{why}");
    assert!(why.contains("no kind `scene`"), "{why}");

    // The project's kinds can't be read.
    unit.rig.store.fail.set("load_kinds");
    assert!(panel("shots").unwrap().unwrap_err().contains("kinds"));
}

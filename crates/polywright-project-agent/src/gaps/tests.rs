use super::*;

/// What a game's review checks: an enemy and a level, an artist that makes
/// enemies, a level file and a sprite sheet, and two jobs that need panels.
fn subjects() -> Subjects {
    Subjects {
        kinds: vec![
            "enemy".to_string(),
            "level".to_string(),
            "spell".to_string(),
        ],
        agents: vec!["artist".to_string()],
        files: vec![
            "src/level.js".to_string(),
            "art/sheet.png".to_string(),
            "art/other.png".to_string(),
            "art/other.png".to_string(),
        ],
        jobs: vec![
            ("tune-enemy".to_string(), vec!["artist".to_string()]),
            ("lay-out-level".to_string(), vec!["mapper".to_string()]),
        ],
        links: BTreeMap::new(),
    }
}

/// The enemies panel: a list of enemies and the picked one's fields,
/// edited; a level's fields edited through a named binding; the spells
/// only shown; the artist started from its header; its sprite sheet named.
const ENEMIES: &str = "panel_id: enemies
title: Enemies
description: Tunes enemies; their sheet is art/sheet.png.
layout: { template: editor, main: fields, side: list, bottom: level }
selections:
  picked: { kind: enemy, default: first }
bindings:
  lv: { item: \"level/one\" }
header:
  - controllers: [{ pack: ctl.invoke, agent: artist }]
components:
  - slot: list
    component: view.table
    bind: { items: [enemy] }
    props: { sheet: art/sheet.png }
    controllers: [{ pack: ctl.select, into: picked }]
  - slot: fields
    component: view.field_grid
    bind: { item: $picked }
    controllers: [ctl.field_edit]
  - slot: level
    component: view.field_grid
    bind: lv
    controllers: [ctl.field_edit]
";

/// A board that only shows: spells, a log, a selection and the scout's
/// state, and a field of a key whose kind it can't tell.
const BOARD: &str = "panel_id: board
title: Board
layout: { template: dashboard, cards: spells }
selections:
  any: {}
components:
  - slot: spells
    component: view.table
    bind: { items: [spell] }
  - slot: history
    component: view.log
    bind: { log: {} }
    controllers: [ctl.field_edit]
  - slot: picked
    component: view.table
    bind: { selection: any }
    controllers: [ctl.field_edit]
  - slot: title
    component: view.field_grid
    bind: { field: [\"nokind\", /title] }
    controllers: [ctl.field_edit]
  - slot: scout
    component: view.agent_status
    bind: { item: \"agent/scout\" }
  - slot: stray
    component: view.agent_status
    bind: { items: [agent] }
  - slot: levels
    component: view.table
    bind: { items: [level] }
    controllers: [ctl.arrange]
";

/// `texts` read as specs, each with its text.
fn specs(texts: &[&str]) -> Vec<(PanelSpec, String)> {
    texts
        .iter()
        .map(|text| {
            (
                panel_spec::yaml::parse_panel(text).unwrap(),
                text.to_string(),
            )
        })
        .collect()
}

#[test]
fn every_kind_agent_file_and_job_without_a_place_is_a_gap() {
    let covers = BTreeMap::from([
        ("enemies".to_string(), vec!["tune-enemy".to_string()]),
        ("gone".to_string(), vec!["lay-out-level".to_string()]),
    ]);
    assert_eq!(
        gaps(&subjects(), &specs(&[ENEMIES, BOARD]), &covers),
        [
            "The kind spell is edited in no panel.",
            "The agent mapper can be started from no panel.",
            "The file art/other.png is editable in no panel.",
            "The job lay-out-level has no panel: gone was planned for it, but not added.",
        ]
    );
    assert!(gaps(&Subjects::default(), &[], &BTreeMap::new()).is_empty());
    // The scout is started from the board, by its status.
    let scouted = Subjects {
        agents: vec!["scout".to_string()],
        ..Subjects::default()
    };
    assert!(gaps(&scouted, &specs(&[BOARD]), &BTreeMap::new()).is_empty());
}

#[test]
fn only_a_pack_that_edits_makes_a_kind_editable() {
    let catalog = Catalog::builtin();
    let spec = panel_spec::yaml::parse_panel(ENEMIES).unwrap();
    let editing_ones: Vec<bool> = spec
        .components
        .iter()
        .map(|instance| editing(&catalog, instance))
        .collect();
    assert_eq!(editing_ones, [false, true, true]);
    // An invoke or a pack the catalog doesn't have edits nothing.
    assert!(!editing(&catalog, &spec.header[0]));
    let mut unknown = spec.components[1].clone();
    unknown.controllers = vec![panel_spec::PackRef::new("ctl.nothing")];
    assert!(!editing(&catalog, &unknown));
}

#[test]
fn only_a_job_no_panel_was_planned_for_goes_back_to_the_designer() {
    // One job has a panel, one a panel planned that wasn't added: neither
    // goes back, so there is no round.
    let mut covers = BTreeMap::from([
        ("enemies".to_string(), vec!["tune-enemy".to_string()]),
        ("gone".to_string(), vec!["lay-out-level".to_string()]),
    ]);
    assert!(unplanned(&subjects(), &covers).is_empty());
    covers.remove("gone");
    assert_eq!(
        unplanned(&subjects(), &covers),
        ["The job lay-out-level needs a panel and has none."]
    );
    // The gap says the same either way.
    assert!(
        gaps(&subjects(), &specs(&[ENEMIES]), &covers)
            .contains(&"The job lay-out-level needs a panel and has none.".to_string())
    );
}

#[test]
fn the_editor_edits_text_and_the_data_formats_as_text() {
    let registry = MimeRegistry::builtin();
    for path in [
        "src/main.rs",
        "README.md",
        "data/enemies.json",
        "Cargo.toml",
    ] {
        assert!(is_text(path, &registry), "{path}");
    }
    for path in ["art/sheet.png", "music/loop.ogg", "LICENSE"] {
        assert!(!is_text(path, &registry), "{path}");
    }
}

#[test]
fn a_file_the_slice_changed_in_several_pieces_and_a_source_file_need_no_panel() {
    // The live run's gap review said src/main.cpp was editable in no panel
    // three times: three code pieces changed it, and the registry knows no
    // .cpp, though the file is text PolyWright's editor edits.
    let root = tempfile::tempdir().unwrap();
    let put = |path: &str, bytes: &[u8]| {
        let file = root.path().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, bytes).unwrap();
    };
    put("src/main.cpp", b"int main() { return 0; }\n");
    put("art/blob.bin", &[0xff, 0xfe, 0x00, 0x81]);
    let planned = [
        "src/main.cpp",
        "art/blob.bin",
        "src/main.cpp",
        "art/gone.png",
        "README.md",
        "art/blob.bin",
    ];
    assert_eq!(
        needing_a_panel(root.path(), planned.map(str::to_string).to_vec()),
        ["art/blob.bin", "art/gone.png"]
    );
}

#[test]
fn the_offer_names_what_was_added_and_asks_once() {
    let question = offer_question(&["the kind spell".to_string(), "the agent sfx".to_string()]);
    assert!(
        question.prompt.starts_with(
            "Since the panels were planned, the project gained the kind spell and the agent sfx."
        ),
        "{}",
        question.prompt
    );
    let labels: Vec<&str> = question.options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, ["Update the panels", "Not now"]);
    assert!(!question.allow_free_text);
    assert_eq!(plural_gaps(1), "1 gap");
    assert_eq!(plural_gaps(2), "2 gaps");
}

/// A panel whose editing parts are bound in every odd way: to nothing, to
/// a binding it lacks, to selections it lacks, to the linked items of a
/// key.
const ODD: &str = "panel_id: odd
title: Odd
layout: { template: dashboard, cards: a }
components:
  - slot: a
    component: view.field_grid
    controllers: [ctl.field_edit]
  - slot: b
    component: view.field_grid
    bind: nowhere
    controllers: [ctl.field_edit]
  - slot: c
    component: view.table
    bind: { selection: ghost }
    controllers: [ctl.field_edit]
  - slot: d
    component: view.field_grid
    bind: { item: $ghost }
    controllers: [ctl.field_edit]
  - slot: e
    component: view.table
    bind: { linked: [\"enemy/a\", friends] }
    controllers: [ctl.field_edit]
  - slot: f
    component: view.table
    bind: { linked: [$ghost, friends] }
    controllers: [ctl.field_edit]
";

#[test]
fn a_part_bound_to_nothing_known_edits_no_kind() {
    let spec = panel_spec::yaml::parse_panel(ODD).unwrap();
    // The linked items are of the kind the link points at, not the
    // enemy's.
    let links = BTreeMap::from([(
        ("enemy".to_string(), "friends".to_string()),
        "ally".to_string(),
    )]);
    let (edited, started) = reach(&Catalog::builtin(), &spec, &links);
    assert_eq!(edited, BTreeSet::from(["ally".to_string()]));
    assert!(started.is_empty());
    // A link no kind declares edits no kind.
    let (edited, _) = reach(&Catalog::builtin(), &spec, &BTreeMap::new());
    assert!(edited.is_empty());
}

#[test]
fn a_file_is_named_only_as_a_whole_value_outside_titles_and_descriptions() {
    let text = "panel_id: p\ntitle: art/a.png\ndescription: art/a.png\nlayout: main\n\
        components:\n  - slot: main\n    component: view.table\n    \
        props: { files: [metadata/art/a.png, art/b.png], n: 3 }\n";
    assert!(
        !names_file(text, "art/a.png"),
        "a title, a description, a longer path"
    );
    assert!(names_file(text, "art/b.png"));
    assert!(!names_file("- [not: a panel", "art/b.png"));
}

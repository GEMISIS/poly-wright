use super::*;

/// What a game's review checks: an enemy and a level, an artist that makes
/// enemies, and two jobs that need panels.
fn subjects() -> Subjects {
    Subjects {
        kinds: vec![
            "enemy".to_string(),
            "level".to_string(),
            "spell".to_string(),
        ],
        agents: vec!["artist".to_string()],
        jobs: vec![
            ("tune-enemy".to_string(), vec!["artist".to_string()]),
            ("lay-out-level".to_string(), vec!["mapper".to_string()]),
        ],
        links: BTreeMap::new(),
        parts: BTreeMap::new(),
        fields: BTreeMap::new(),
        ..Subjects::default()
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
  - controllers: [{ pack: ctl.invoke, agent: artist, prompt: Go }]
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
fn every_kind_agent_and_job_without_a_place_is_a_gap() {
    let covers = BTreeMap::from([
        ("enemies".to_string(), vec!["tune-enemy".to_string()]),
        ("gone".to_string(), vec!["lay-out-level".to_string()]),
    ]);
    assert_eq!(
        gaps(&subjects(), &specs(&[ENEMIES, BOARD]), &covers),
        [
            "The kind spell is edited in no panel.",
            "The agent mapper can be started from no panel.",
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
    let reached = reach(&Catalog::builtin(), &spec, &links);
    assert_eq!(reached.edited, BTreeSet::from(["ally".to_string()]));
    assert!(reached.started.is_empty() && reached.runs.is_empty());
    // A link no kind declares edits no kind.
    let reached = reach(&Catalog::builtin(), &spec, &BTreeMap::new());
    assert!(reached.edited.is_empty());
    // What a picked item links to is of the kind its link points at too;
    // of no kind when its selection is undeclared or of any kind.
    let followed = |selections: &str| {
        let text = format!(
            "panel_id: p\ntitle: P\nlayout: a\nselections:\n{selections}components:\n  - slot: \
             a\n    component: view.field_grid\n    bind: {{ item: $foe.friends }}\n    \
             controllers: [ctl.field_edit]\n"
        );
        let spec = panel_spec::yaml::parse_panel(&text).unwrap();
        reach(&Catalog::builtin(), &spec, &links).edited
    };
    assert_eq!(
        followed("  foe: { kind: enemy }\n"),
        BTreeSet::from(["ally".to_string()])
    );
    assert!(followed("  foe: {}\n").is_empty());
    assert!(followed("  other: { kind: enemy }\n").is_empty());
}

/// The hop game's level editor as its writer wrote it: a tile map bound to
/// the picked level, its layout named only as a prop it doesn't read, and
/// the level's tileset's tiles in a gallery; the hero's sprite through a
/// named binding, and its index in a component the catalog hasn't.
const LEVELS: &str = "panel_id: lay-out-levels
title: Lay Out Levels
layout: { template: editor, main: map, side: [tiles, art, odd] }
selections:
  level: { kind: level, default: first }
bindings:
  hero: { item: \"character/hop\", asset: sprite }
components:
  - slot: map
    component: view.tile_grid
    bind: { item: $level, part: layout }
    props: { tiles_via_link: tileset, tile_asset: tiles }
    controllers: [ctl.tile_paint]
  - slot: tiles
    component: view.gallery
    bind: { linked: [$level, tileset] }
    props: { asset: tiles }
  - slot: art
    component: view.image_canvas
    bind: hero
  - slot: odd
    component: view.nothing
    bind: { item: \"character/hop\", asset: index }
  - slot: ghost
    component: view.table
    bind: { log: {} }
  - slot: none
    component: view.markdown
";

/// The hop game: a level keeps its layout as JSON; a tileset its tiles as
/// pictures; a character its sprite as pictures and a JSON index.
fn hop() -> Subjects {
    let parts = |list: &[(&str, &[&str])]| -> Vec<(String, Vec<String>)> {
        list.iter()
            .map(|(name, mimes)| {
                let mimes = mimes.iter().map(|mime| mime.to_string()).collect();
                (name.to_string(), mimes)
            })
            .collect()
    };
    let character = parts(&[
        ("sprite", &["application/json", "image/png"]),
        ("index", &["application/json"]),
    ]);
    Subjects {
        kinds: vec!["level".into(), "tileset".into(), "character".into()],
        links: BTreeMap::from([(("level".into(), "tileset".into()), "tileset".into())]),
        parts: BTreeMap::from([
            ("level".into(), parts(&[("layout", &["application/json"])])),
            ("tileset".into(), parts(&[("tiles", &["image/*"])])),
            ("character".into(), character),
        ]),
        fields: BTreeMap::from([(
            "level".into(),
            BTreeSet::from(["title".into(), "difficulty".into()]),
        )]),
        ..Subjects::default()
    }
}

/// The gaps of `hop` with the panel `text`, but the kinds no panel edits.
fn unshown_of(subjects: &Subjects, text: &str) -> Vec<String> {
    let found = gaps(subjects, &specs(&[text]), &BTreeMap::new());
    found
        .into_iter()
        .filter(|line| !line.starts_with("The kind"))
        .collect()
}

#[test]
fn a_part_no_bound_component_can_show_is_a_gap() {
    // The map can't draw the level's layout: the part is named only as a
    // prop the tile map doesn't take, and its cells come from a field a
    // level hasn't. The tiles show in the gallery; the hero's sprite in
    // the canvas, through a named binding; its index nowhere a component
    // can show it.
    // A map reading the level's JSON layout through `part` reads its
    // cells, and shows the layout.
    assert_eq!(
        unshown_of(&hop(), LEVELS),
        [
            "The character's index part (application/json) is shown in no panel: no component \
             that shows it is bound to it.",
        ]
    );
    let props = LEVELS
        .replace(
            "bind: { item: $level, part: layout }",
            "bind: { item: $level }",
        )
        .replace(
            "props: { tiles_via_link: tileset, tile_asset: tiles }",
            "props: { tiles_via_link: tileset, part: layout }",
        );
    assert_eq!(unshown_of(&hop(), &props).len(), 1, "a prop of its own too");
    // With no part, no field and no file, it draws nothing of the level.
    let bare = LEVELS.replace(
        "bind: { item: $level, part: layout }",
        "bind: { item: $level }",
    );
    assert_eq!(
        unshown_of(&hop(), &bare),
        [
            "The level's tile map (map in lay-out-levels) reads its cells from the field cells, \
             which a level hasn't: it draws no level's layout.",
            "The character's index part (application/json) is shown in no panel: no component \
             that shows it is bound to it.",
            "The level's layout part (application/json) is shown in no panel: no component that \
             shows it is bound to it.",
        ]
    );
    // A part a tile map names that holds no JSON is not shown by it.
    let mut pictures = hop();
    pictures.parts.insert(
        "level".into(),
        vec![("layout".into(), vec!["image/png".into()])],
    );
    let found = unshown_of(&pictures, LEVELS);
    assert!(
        found.iter().any(|line| line.contains("layout part")),
        "{found:?}"
    );
    // An item whose part holds no file is a gap, however a panel shows it.
    let mut empty = hop();
    empty.empty = vec![("level/forest".into(), "layout".into())];
    let found = unshown_of(&empty, LEVELS);
    assert!(
        found.contains(&"level/forest has no layout file.".to_string()),
        "{found:?}"
    );
    // A map reading a field the level has, from its binding or its props,
    // or bound to one of its files, reads its cells.
    for (from, to) in [
        (
            "bind: { item: $level, part: layout }",
            "bind: { item: $level, cells_from: difficulty }",
        ),
        (
            "bind: { item: $level, part: layout }",
            "bind: { item: $level, asset: layout }",
        ),
        (
            "props: { tiles_via_link: tileset, tile_asset: tiles }",
            "props: { cells_from: title }",
        ),
    ] {
        let found = unshown_of(&hop(), &LEVELS.replace(from, to));
        assert!(
            !found.iter().any(|line| line.contains("tile map")),
            "{found:?}"
        );
    }
    // A kind whose fields aren't known is never said to lack one.
    let mut unknown = hop();
    unknown.fields.clear();
    let found = unshown_of(&unknown, LEVELS);
    assert!(
        !found.iter().any(|line| line.contains("tile map")),
        "{found:?}"
    );
}

/// Sprites edited in one panel, with an agent button or not, and a Run
/// button in another.
const SPRITES: &str = "panel_id: sprites
title: Sprites
layout: main
components:
  - slot: main
    component: view.field_grid
    bind: { item: sprite/frog }
    controllers: [ctl.field_edit]
";

/// A dashboard that starts the artist and runs the tests, editing nothing.
const DASHBOARD: &str = "panel_id: dash
title: Dash
layout: main
header:
  - controllers: [{ pack: ctl.invoke, agent: artist, prompt: Go }, { pack: ctl.run, command: command/test }]
  - controllers: [ctl.run]
components:
  - slot: main
    component: view.command
    bind: { item: command/build }
    controllers: [ctl.run]
";

#[test]
fn an_agent_that_makes_items_needs_a_button_where_they_are_edited() {
    let subjects = Subjects {
        agents: vec!["artist".into(), "idle".into()],
        makes: BTreeMap::from([
            ("artist".into(), vec!["sprite".into()]),
            ("idle".into(), Vec::new()),
        ]),
        ..Subjects::default()
    };
    // Started only from a panel that doesn't edit sprites: a gap.
    let found = gaps(&subjects, &specs(&[SPRITES, DASHBOARD]), &BTreeMap::new());
    assert_eq!(
        found,
        [
            "The agent artist makes sprite items, but no panel where they are edited has a \
             button that starts it.",
            "The agent idle can be started from no panel.",
        ]
    );
    // A button where sprites are edited closes it.
    let with_button = SPRITES.replace(
        "controllers: [ctl.field_edit]",
        "controllers: [ctl.field_edit, { pack: ctl.invoke, agent: artist, prompt: Go }]",
    );
    let found = gaps(&subjects, &specs(&[&with_button]), &BTreeMap::new());
    assert_eq!(found, ["The agent idle can be started from no panel."]);
    // With no panel editing sprites, the dashboard's button starts it.
    let found = gaps(&subjects, &specs(&[DASHBOARD]), &BTreeMap::new());
    assert_eq!(found, ["The agent idle can be started from no panel."]);
}

#[test]
fn a_job_that_runs_a_command_needs_its_run_button() {
    let subjects = Subjects {
        commands: vec![
            (
                "test".into(),
                "cargo test".into(),
                Some("command/test".into()),
            ),
            (
                "test".into(),
                "cargo test".into(),
                Some("command/test".into()),
            ),
            (
                "build".into(),
                "cargo build".into(),
                Some("command/build".into()),
            ),
            (
                "ship".into(),
                "make ship".into(),
                Some("command/ship".into()),
            ),
            ("pipe".into(), "a | b".into(), None),
            ("pipe".into(), "a | b".into(), None),
        ],
        ..Subjects::default()
    };
    assert_eq!(
        gaps(&subjects, &specs(&[DASHBOARD]), &BTreeMap::new()),
        [
            "The job ship runs `make ship` (command/ship), but no panel has a Run button for it.",
            "The job pipe runs `a | b`, but no command item runs it, so no Run button can: \
             make a command item for it.",
        ]
    );
}

#[test]
fn a_job_with_no_command_yet_says_why_and_is_asked_no_panel() {
    // Issue #308: "The job playtest-game needs a panel and has none." went
    // back to the designer, who planned a Run button on a command item
    // that didn't exist and that nothing in its run could make.
    use polywright_core::jobs::{Job, Jobs, Need};
    use polywright_core::store::StateStore;
    let rig = crate::tests::support::Rig::new(Vec::new());
    let run_line = "no project file names a run line.";
    let jobs = Jobs {
        jobs: vec![
            Job {
                id: "playtest".into(),
                need: Need::Panel,
                no_command: run_line.into(),
                ..Job::default()
            },
            // Review of #308: no reason given, and nothing named.
            Job {
                id: "run".into(),
                need: Need::Panel,
                ..Job::default()
            },
            // Review of #308: no command, but levels and their designer:
            // it keeps its panel, with no Run button.
            Job {
                id: "playtest-level".into(),
                need: Need::Panel,
                kinds: vec!["level".into()],
                agents: vec!["level-designer".into()],
                no_command: run_line.into(),
                ..Job::default()
            },
            Job {
                id: "tune".into(),
                need: Need::Panel,
                kinds: vec!["enemy".into()],
                ..Job::default()
            },
        ],
        ..Jobs::default()
    };
    rig.store.save_jobs(&jobs).unwrap();
    let unit = rig.unit();
    let subjects = unit.service.subjects();
    let why = |job: &str, why: &str| (job.to_string(), why.to_string());
    assert_eq!(
        subjects.commandless,
        [
            why("playtest", run_line),
            why("run", polywright_core::jobs::NOTHING_NAMED),
            why("playtest-level", run_line),
        ]
    );
    let panel_jobs: Vec<&str> = subjects.jobs.iter().map(|(job, _)| job.as_str()).collect();
    assert_eq!(panel_jobs, ["playtest-level", "tune"]);
    let found = gaps(&subjects, &[], &BTreeMap::new());
    assert_eq!(
        found,
        [
            "The agent level-designer can be started from no panel.",
            "The job playtest has no command yet: no project file names a run line.",
            "The job run has no command yet: nothing names the line it runs.",
            "The job playtest-level has no command yet: no project file names a run line.",
            "The job playtest-level needs a panel and has none.",
            "The job tune needs a panel and has none.",
        ]
    );
    // Only the jobs that can have a panel go back to the designer.
    assert_eq!(
        unplanned(&subjects, &BTreeMap::new()),
        [
            "The job playtest-level needs a panel and has none.",
            "The job tune needs a panel and has none.",
        ]
    );
}

#[test]
fn the_panels_whose_buttons_run_a_command_are_named_by_its_key() {
    let on = run_buttons(&specs(&[DASHBOARD, SPRITES]));
    assert_eq!(
        on,
        BTreeMap::from([
            ("command/build".to_string(), vec!["Dash (dash)".to_string()]),
            ("command/test".to_string(), vec!["Dash (dash)".to_string()]),
        ])
    );
}

#[test]
fn a_projects_subjects_name_what_its_agents_make_and_its_jobs_run() {
    use polywright_core::jobs::{Job, Jobs};
    use polywright_core::store::StateStore;
    let rig = crate::tests::support::Rig::new(Vec::new());
    rig.store
        .inner
        .save_specialist(&crate::tests::animation::animator("sprite"))
        .unwrap();
    let jobs = Jobs {
        jobs: vec![Job {
            id: "check".into(),
            commands: vec!["cargo test".into(), "a | b".into()],
            ..Job::default()
        }],
        ..Jobs::default()
    };
    rig.store.save_jobs(&jobs).unwrap();
    let unit = rig.unit();
    unit.service.state().project_map = Some(polywright_core::project_map::ProjectMap {
        workflows: vec![polywright_core::project_map::WorkflowCommand {
            stage: "test".into(),
            command: "cargo test".into(),
            source: String::new(),
        }],
        ..Default::default()
    });
    unit.service.seed_commands();
    let subjects = unit.service.subjects();
    assert_eq!(subjects.agents, ["sprite-animator"]);
    assert_eq!(subjects.makes["sprite-animator"], ["sprite"]);
    assert_eq!(
        subjects.commands,
        [
            (
                "check".into(),
                "cargo test".into(),
                Some("command/test".into())
            ),
            ("check".into(), "a | b".into(), None),
        ]
    );
}

#[test]
fn a_projects_items_with_a_part_that_holds_no_file_are_its_gaps() {
    let rig = crate::tests::support::Rig::new(Vec::new());
    crate::tests::kinds::with_story(&rig);
    let unit = rig.unit();
    let empty = unit.service.subjects().empty;
    assert!(
        empty.contains(&("shot/opening".to_string(), "frame".to_string())),
        "{empty:?}"
    );
    assert!(
        !empty.iter().any(|(item, _)| item == "character/mira"),
        "Mira's sheet holds her picture: {empty:?}"
    );
}

#[test]
fn an_animated_part_short_of_a_frame_or_a_state_is_a_gap_with_the_check_s_finding() {
    // Live run 6: the frog's idle came back with 2 of its 4 frames, and
    // setting up said nothing of it. Live run 15's hop had 4 of 6.
    use polywright_context::testing::Seed;
    let rig = crate::tests::support::Rig::new(Vec::new());
    for kind in crate::tests::animation::animated_kinds() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    std::fs::create_dir_all(rig.project.root.join(".polywright")).unwrap();
    std::fs::write(rig.project.root.join(".polywright/project.toml"), "").unwrap();
    let animated = |id: &str, states: serde_json::Value| {
        let index = serde_json::json!({"frame_size": "4x4", "fps": 8, "states": states});
        let path = format!("art/heroes/{id}/sprite.json");
        let bytes = index.to_string().into_bytes();
        std::fs::create_dir_all(rig.project.root.join(format!("art/heroes/{id}"))).unwrap();
        std::fs::write(rig.project.root.join(&path), &bytes).unwrap();
        let mut hero = crate::tests::kinds::item(&format!("hero/{id}"));
        let sprite = crate::tests::kinds::part("sprite", &path, "application/json", &bytes);
        hero.parts = vec![sprite];
        rig.store.inner.save_item(&hero).unwrap();
    };
    // The knight's idle is short, and its index has jump where the kind
    // declares walk; the squire's walk is whole, but its idle is missing.
    animated(
        "knight",
        serde_json::json!([
            {"name": "idle", "frames": [{"file": "i1.png"}]},
            {"name": "jump", "frames": [{"file": "j1.png"}]}
        ]),
    );
    let walk = serde_json::json!([{"name": "walk", "frames": [
        {"file": "w1.png"}, {"file": "w2.png"}, {"file": "w3.png"}
    ]}]);
    animated("squire", walk);
    let unit = rig.unit();
    let stubs = unit.service.subjects().stubs;
    let knight = stubs
        .iter()
        .find(|line| line.starts_with("hero/knight's sprite"))
        .unwrap();
    assert!(
        knight.contains("at /states: expected the states idle, walk, found idle, jump"),
        "{knight}"
    );
    assert!(
        knight.contains("at /states/0/frames: expected 2 frames, found 1 frames"),
        "{knight}"
    );
    let squire = stubs
        .iter()
        .find(|line| line.starts_with("hero/squire's sprite"))
        .unwrap();
    assert!(
        squire.contains("expected the states idle, walk, found walk"),
        "{squire}"
    );
}

/// Live run 5's Level Audio, cut to its buttons: Remake on the picked
/// sound effect's audio, Recompose on the picked level's music, and one on
/// one level by key, for any part.
const LEVEL_AUDIO: &str = "panel_id: level-audio
title: Level Audio
description: Audition and remake the sounds.
layout: { template: editor, main: table }
selections:
  level: { kind: level, default: first }
  sfx: { kind: sound-effect, default: first }
header:
  - controllers:
      - { pack: ctl.invoke, agent: sound-designer, item: $sfx, label: Remake, slot: audio, prompt: Go }
      - { pack: ctl.invoke, agent: composer, item: $level, label: Recompose, slot: music, prompt: Go }
      - { pack: ctl.invoke, agent: mapper, item: level/two, prompt: Go }
      - { pack: ctl.invoke, agent: composer, item: $nothing, slot: music, prompt: Go }
components:
  - slot: table
    component: view.table
    bind: { items: [sound-effect] }
";

#[test]
fn a_part_a_panel_s_button_makes_is_not_made_yet_not_uncovered() {
    // Live run 5 said `sound-effect/hop-sound has no audio file.` under
    // "The panels still leave these uncovered", though Level Audio's
    // Remake makes it.
    let spec = panel_spec::yaml::parse_panel(LEVEL_AUDIO).unwrap();
    let specs = vec![(spec, LEVEL_AUDIO.to_string())];
    let subjects = Subjects {
        empty: vec![
            ("sound-effect/hop-sound".to_string(), "audio".to_string()),
            ("level/one".to_string(), "tilemap".to_string()),
            ("level/two".to_string(), "tilemap".to_string()),
            ("character/mira".to_string(), "sheet".to_string()),
            ("nokind".to_string(), "x".to_string()),
        ],
        ..Subjects::default()
    };
    let lines = gaps(&subjects, &specs, &BTreeMap::new());
    assert_eq!(
        lines,
        [
            "sound-effect/hop-sound's audio is not made yet: Remake in Level Audio.",
            "level/one has no tilemap file.",
            "level/two's tilemap is not made yet: Make it in Level Audio.",
            "character/mira has no sheet file.",
            "nokind has no x file.",
        ]
    );
    // Live run 8: a button whose agent can't run says why, and the fix.
    let why = "no model you set up handles audio/* for its generate stage; nothing PolyWright \
               knows of can yet";
    let subjects = Subjects {
        blocked: BTreeMap::from([("sound-designer".to_string(), why.to_string())]),
        ..subjects
    };
    let lines = gaps(&subjects, &specs, &BTreeMap::new());
    assert_eq!(
        lines[0],
        format!(
            "sound-effect/hop-sound's audio is not made yet: the sound-designer agent can't run: \
             {why}. Connect a model that makes it, then press Remake in Level Audio."
        )
    );
    assert_eq!(
        lines[2],
        "level/two's tilemap is not made yet: Make it in Level Audio."
    );
}

#[test]
fn the_notice_says_what_is_uncovered_apart_from_what_is_not_made_yet() {
    use polywright_core::Event;
    let unit = crate::tests::support::Rig::new(Vec::new()).unit();
    let home = ConversationId("conv_home".to_string());
    let fresh = unit.service.fresh(&home, ConversationKind::ProjectAgent);
    unit.service
        .state()
        .conversations
        .insert(home.clone(), fresh);
    let said = |found: &[&str]| {
        let found: Vec<String> = found.iter().map(|line| line.to_string()).collect();
        unit.service.gap_notice(&home, &found);
        let texts: Vec<String> = unit
            .events()
            .into_iter()
            .filter_map(|event| match event {
                Event::MessageAdded { message, .. } => match message.content {
                    MessageContent::Notice { text, .. } => Some(text),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        texts.last().cloned().unwrap_or_default()
    };
    let unmade = "sound-effect/hop-sound's audio is not made yet: Remake in Level Audio.";
    assert_eq!(
        said(&["The kind level is edited in no panel.", unmade]),
        format!(
            "The panels still leave these uncovered: ask the Project Agent for a panel for any \
             of them.\n- The kind level is edited in no panel.\n\nNot made yet, each with the \
             button in its panel that makes it:\n- {unmade}"
        )
    );
    assert_eq!(
        said(&[unmade]),
        format!("Not made yet, each with the button in its panel that makes it:\n- {unmade}")
    );
    let absent = "scripts/a.src:2 names asset://a.png, which isn't in the project, and nothing \
                  like it is: have its agent make it, or ask the coder to stop loading it.";
    assert_eq!(
        said(&[absent]),
        format!(
            "The project's code names files that aren't there, so it can't load them, each \
             with its fix:\n- {absent}"
        )
    );
    // A job's reason is free text: a reason holding another heading's
    // words stays under its own (review of #308).
    let lead = "No button runs these yet. Once the project names the line, ask the Project \
                Agent for its button:";
    for why in [
        "the README names tools/run.sh, which isn't in the project",
        "its script is not made yet: the scaffold left it out",
    ] {
        let line = commandless("run-game", why);
        assert_eq!(said(&[&line]), format!("{lead}\n- {line}"));
    }
}

#[test]
fn a_file_the_project_s_code_names_that_isn_t_there_is_a_gap() {
    // Live run 6's frog: its script loaded a sheet by a name its artist
    // never landed it at.
    let rig = crate::tests::support::Rig::new(Vec::new());
    let root = rig.project.root.clone();
    std::fs::create_dir_all(root.join("scripts")).unwrap();
    std::fs::create_dir_all(root.join("art")).unwrap();
    std::fs::write(
        root.join("scripts/player.src"),
        "const S = \"asset://art/frog.png\"\nconst T = \"asset://art/frog-sprite.png\"\n",
    )
    .unwrap();
    std::fs::write(root.join("art/frog-sprite.png"), "png").unwrap();
    let unit = rig.unit();
    let subjects = unit.service.subjects();
    let line = "scripts/player.src:1 names asset://art/frog.png, which isn't in the project: \
                art/frog-sprite.png is the file like it that is; ask the coder to load that one.";
    assert_eq!(subjects.missing, [line]);
    let lines = gaps(&subjects, &[], &BTreeMap::new());
    assert!(lines.contains(&line.to_string()), "{lines:?}");
}

#[test]
fn the_same_wrong_file_in_the_project_is_a_gap_with_the_one_check_s_error() {
    // The gap review read only a part's JSON and an index's short states:
    // a picture of the wrong size or a track of the wrong length passed.
    use crate::tests::wrong_files::{hop_items, hop_kinds, wrong_files};
    use polywright_context::testing::Seed;
    let rig = crate::tests::support::Rig::new(Vec::new());
    for kind in hop_kinds() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    std::fs::create_dir_all(rig.project.root.join(".polywright")).unwrap();
    std::fs::write(rig.project.root.join(".polywright/project.toml"), "").unwrap();
    std::fs::create_dir_all(rig.project.root.join("made")).unwrap();
    let mut items = hop_items();
    let mut expected = Vec::new();
    for wrong in wrong_files() {
        let path = format!("made/{}", wrong.name);
        std::fs::write(rig.project.root.join(&path), &wrong.bytes).unwrap();
        let item = items
            .iter_mut()
            .find(|item| item.key().to_string() == wrong.item)
            .unwrap();
        let part = crate::tests::kinds::part(wrong.slot, &path, wrong.mime, &wrong.bytes);
        item.parts.push(part);
        expected.push(format!("{}'s {} {}", wrong.item, wrong.slot, wrong.error));
    }
    for item in items {
        rig.store.inner.save_item(&item).unwrap();
    }
    let unit = rig.unit();
    let stubs = unit.service.subjects().stubs;
    for line in expected {
        assert!(stubs.contains(&line), "{line} not in {stubs:?}");
    }
}

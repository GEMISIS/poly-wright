use serde_json::json;

use polywright_core::item::ItemKey;

use super::*;

#[test]
fn a_panel_tunes_a_kind_s_numbers_and_switches() {
    let schema = json!({"properties": {
        "title": {"type": "string"},
        "move_speed": {"type": "number"},
        "lives": {"type": "integer"},
        "loop": {"type": "boolean"},
        "odd": {}
    }});
    let fields: Vec<String> = tunable(&schema).into_iter().collect();
    assert_eq!(fields, ["lives", "loop", "move_speed"]);
    assert!(tunable(&json!({})).is_empty());
}

/// The frog of `kind`, its values file at `values` (when given) and its
/// `move_speed` bound to `MOVE_SPEED` in `player.gd`.
fn frog(values: Option<&str>) -> ItemRecord {
    let mut frog = ItemRecord::new(
        polywright_core::kind::KindId::new("character").unwrap(),
        polywright_core::ItemId("frog".into()),
    );
    if let Some(values) = values {
        frog.parts.push(polywright_core::item::PartRef::detect(
            polywright_context::bound::VALUES_SLOT,
            panel_spec::path::ProjectPath::new(values).unwrap(),
            b"{}".to_vec(),
            &leviath_core::mime::MimeRegistry::builtin(),
        ));
    }
    frog.constants
        .push(polywright_context::bound::ConstantBinding {
            field: "move_speed".into(),
            path: panel_spec::path::ProjectPath::new("player.gd").unwrap(),
            name: "MOVE_SPEED".into(),
        });
    frog
}

/// The read site of the frog's `field` at `path:line`.
fn site(field: &str, path: &str, line: usize) -> ReadSite {
    ReadSite {
        item: "character/frog".to_owned(),
        field: field.to_owned(),
        path: panel_spec::path::ProjectPath::new(path).unwrap(),
        line,
    }
}

#[test]
fn a_field_the_code_only_names_is_not_read_and_one_bound_to_it_is() {
    // Live run 7: the code named every field while parsing PolyWright's
    // own records; naming a field is not binding it.
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let words: BTreeSet<String> = ["move_speed", "hop_strength", "lives"]
        .into_iter()
        .map(str::to_string)
        .collect();
    let fields = BTreeMap::from([("character".to_string(), words.clone())]);
    let items = [frog(Some("data/character/frog.json"))];
    let none = CodeReads::default();
    std::fs::write(root.join("README.md"), "move_speed and hop_strength").unwrap();
    std::fs::write(root.join("sprite.bin"), [0xff, 0xfe, 0x00]).unwrap();
    assert!(
        unread(root, &items, &fields, &none).is_empty(),
        "no code, nothing said"
    );
    std::fs::write(
        root.join("player.gd"),
        "var s = read(\"asset://.polywright/items/character/frog.yaml\")[\"move_speed\"]\n",
    )
    .unwrap();
    assert_eq!(
        unread(root, &items, &fields, &none)["character"],
        words,
        "named is not read"
    );
    // Bound to a constant the code defines once.
    std::fs::write(root.join("player.gd"), "const MOVE_SPEED = 90\n").unwrap();
    let left: Vec<String> = unread(root, &items, &fields, &none)["character"]
        .iter()
        .cloned()
        .collect();
    assert_eq!(left, ["hop_strength", "lives"]);
    // A values file the code loads, by its folder, reads none of its
    // members by itself (run 14's beetle): only a read site that reads one.
    std::fs::create_dir_all(root.join("data/character")).unwrap();
    std::fs::write(
        root.join("data/character/frog.json"),
        "{\"hop_strength\": 2, \"lives\": 3}",
    )
    .unwrap();
    std::fs::write(
        root.join("load.gd"),
        "var d = load(\"asset://data/character/\" + id)\nhop = d[\"hop_strength\"]\n",
    )
    .unwrap();
    let left: Vec<String> = unread(root, &items, &fields, &none)["character"]
        .iter()
        .cloned()
        .collect();
    assert_eq!(left, ["hop_strength", "lives"], "loaded is not read");
    let mut reads = CodeReads::default();
    reads.keep(&[
        site("hop_strength", "load.gd", 2),
        site("lives", "load.gd", 2),
    ]);
    let left: Vec<String> = unread(root, &items, &fields, &reads)["character"]
        .iter()
        .cloned()
        .collect();
    assert_eq!(left, ["lives"], "a site that doesn't read is not read");
    // An item of another kind, or merged away, says nothing.
    reads.keep(&[site("lives", "load.gd", 1)]);
    std::fs::write(
        root.join("load.gd"),
        "var d = load(\"asset://data/character/\" + id)\nhop = d[\"hop_strength\"]\nl = d['lives']\n",
    )
    .unwrap();
    assert!(unread(root, &items, &fields, &reads).is_empty());
    let mut merged = frog(None);
    merged.tombstone = Some(ItemKey::parse("character/other").unwrap());
    let other = ItemRecord::new(
        polywright_core::kind::KindId::new("level").unwrap(),
        polywright_core::ItemId("one".into()),
    );
    assert!(unread(root, &[merged, other], &fields, &reads).is_empty());
}

#[test]
fn code_that_reads_polywrights_folder_is_a_gap() {
    let texts = [
        (
            "scripts/enemy.gd".to_string(),
            "load(\"asset://.polywright/items/x.yaml\")".to_string(),
        ),
        (
            "scripts/ok.gd".to_string(),
            "# polywright: character/frog.speed".to_string(),
        ),
    ];
    assert_eq!(
        own_folder_reads(&texts, &Roots::of("asset://")),
        [
            "scripts/enemy.gd reads PolyWright's own .polywright/ folder, which the project's code \
          never may: bind the values it needs through a values file or marked constants instead."
        ]
    );
}

#[test]
fn only_a_path_into_polywrights_folder_reads_it_never_a_mention() {
    // Live run 8's slice check `check(".polywright" not in allcode, "no code
    // reads .polywright/")` was flagged as code that reads the folder.
    let read = |text: &str| {
        own_folder_reads(
            &[("src/game.py".to_string(), text.to_string())],
            &Roots::of("asset://"),
        )
    };
    let mentions = [
        "check(\".polywright\" not in allcode, \"no code reads .polywright/\")",
        "assert '.polywright/' not in text, 'never read .polywright/ at run time'",
        "# values come from data/, never .polywright/items/x.yaml",
        "// never open .polywright/kinds at run time",
        "  -- .polywright/panels is PolyWright's",
        "/* .polywright/local */",
        "print(\"PolyWright keeps its state in .polywright\")",
        "x = load(\"data/x.json\") # never .polywright/items",
        "x = load('data/x.json') // never .polywright/items",
        "FORBIDDEN = [\".polywright\", \"secrets\"]",
    ];
    for text in mentions {
        assert!(read(text).is_empty(), "{text}");
    }
    let reads = [
        "load(\"asset://.polywright/items/x.yaml\")",
        "var base := \"asset://.polywright/\"",
        "open(\".polywright/items/hero/frog.yaml\")",
        "fs.readFileSync('.polywright/local/creation.json')",
        "os.path.join(root, \".polywright\", \"items\")",
        "Path(\".polywright\") / \"kinds\"",
        "let path = format!(\"{root}/.polywright/{kind}/{id}.yaml\");",
        "s = \"a \\\" # b\"; open(\".polywright/items/a\")",
    ];
    for text in reads {
        assert_eq!(read(text).len(), 1, "{text}");
    }
}

#[test]
fn the_designer_is_told_which_values_the_code_reads() {
    let tunable: BTreeSet<String> = ["hop_strength", "move_speed"]
        .into_iter()
        .map(str::to_string)
        .collect();
    let read: BTreeSet<String> = ["move_speed".to_string()].into();
    assert_eq!(
        values_words(&tunable, Some(&read)),
        "values the code reads: move_speed; values no code reads, so tune none: hop_strength"
    );
    assert_eq!(
        values_words(&tunable, Some(&tunable)),
        "values the code reads: hop_strength, move_speed"
    );
    assert_eq!(values_words(&tunable, None), "");
    assert_eq!(values_words(&BTreeSet::new(), Some(&read)), "");
}

#[test]
fn a_panel_that_tunes_a_value_no_code_reads_is_a_gap() {
    let text = "panel_id: playtest
title: Playtest
description: Tune the frog.
layout: { template: editor, main: [frog, by_props, beetle] }
selections:
  hero: { kind: character, default: first }
components:
  - slot: frog
    component: view.field_grid
    bind: { item: character/frog-hero }
    controllers:
      - { pack: ctl.field_edit, fields: [move_speed, hop_strength, title] }
  - slot: by_props
    component: view.field_grid
    bind: { item: $hero }
    props: { fields: [hop_strength] }
    controllers:
      - ctl.field_edit
      - ctl.navigate
  - slot: beetle
    component: view.field_grid
    bind: { item: level/one }
    controllers:
      - { pack: ctl.field_edit, fields: [hop_strength] }
";
    let spec = panel_spec::yaml::parse_panel(text).unwrap();
    let specs = vec![(spec, text.to_string())];
    let subjects = Subjects {
        unread: BTreeMap::from([(
            "character".to_string(),
            BTreeSet::from(["hop_strength".to_string()]),
        )]),
        ..Subjects::default()
    };
    let line = "Playtest tunes the character's hop_strength, which no code of the project reads: \
                tuning it changes nothing until it is bound to the code, through the item's \
                values file or a marked constant.";
    assert_eq!(untuned(&subjects, &specs), [line, line]);
    assert!(untuned(&Subjects::default(), &specs).is_empty());
}

#[test]
fn the_gap_review_flags_code_reading_polywright_and_values_that_drifted() {
    use crate::tests::support::Rig;
    use polywright_context::testing::Seed;
    let rig = Rig::new(Vec::new());
    let character: polywright_core::kind::KindDef = toml::from_str(
        "id = \"character\"\nname = \"Character\"\n[fields]\ntype = \"object\"\n\
         [fields.properties.move_speed]\ntype = \"number\"\n",
    )
    .unwrap();
    rig.store.inner.save_kind(&character).unwrap();
    let mut item = frog(None);
    item.fields.insert("move_speed".into(), json!(120));
    rig.store.inner.save_item(&item).unwrap();
    let root = rig.project.root.clone();
    std::fs::write(
        root.join("player.gd"),
        "const MOVE_SPEED = 90\nvar r = \"asset://.polywright/items\"\n",
    )
    .unwrap();
    let unit = rig.unit();
    let gaps = unit.service.subjects(None).bindings;
    assert_eq!(
        gaps,
        [
            "player.gd reads PolyWright's own .polywright/ folder, which the project's code \
             never may: bind the values it needs through a values file or marked constants \
             instead.",
            "character/frog's move_speed is 120, but MOVE_SPEED in player.gd is 90.",
        ]
    );
}

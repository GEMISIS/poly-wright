use serde_json::json;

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

#[test]
fn a_field_is_read_when_code_names_it_as_a_whole_word() {
    assert!(names_word("var move_speed = 1", "move_speed"));
    assert!(names_word("get(\"move_speed\")", "move_speed"));
    assert!(names_word("move_speed", "move_speed"));
    assert!(!names_word("var move_speed_max = 1", "move_speed"));
    assert!(!names_word("remove_speed", "move_speed"));
    assert!(!names_word("RUN_SPEED", "move_speed"));
}

#[test]
fn only_code_counts_and_a_project_with_none_says_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let words: BTreeSet<String> = ["move_speed", "hop_strength"]
        .into_iter()
        .map(str::to_string)
        .collect();
    let fields = BTreeMap::from([("character".to_string(), words.clone())]);
    std::fs::write(dir.path().join("README.md"), "move_speed and hop_strength").unwrap();
    assert_eq!(read_by_code(dir.path(), &words), None);
    assert!(unread(dir.path(), &fields).is_empty());
    std::fs::write(
        dir.path().join("player.gd"),
        "var s = fields[\"move_speed\"]",
    )
    .unwrap();
    let read: Vec<String> = read_by_code(dir.path(), &words)
        .unwrap()
        .into_iter()
        .collect();
    assert_eq!(read, ["move_speed"]);
    let left: Vec<String> = unread(dir.path(), &fields)["character"]
        .iter()
        .cloned()
        .collect();
    assert_eq!(left, ["hop_strength"]);
    std::fs::write(dir.path().join("hop.gd"), "var h = hop_strength").unwrap();
    assert!(unread(dir.path(), &fields).is_empty());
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
                tuning it changes nothing until the code reads it from the item.";
    assert_eq!(untuned(&subjects, &specs), [line, line]);
    assert!(untuned(&Subjects::default(), &specs).is_empty());
}

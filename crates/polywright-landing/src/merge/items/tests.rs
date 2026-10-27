use super::*;

/// The ember spark's record before either task: its fields and a link.
const BASE: &str = r#"id: ember-spark
kind: spell
created: "2026-10-26T13:53:29Z"
updated: "2026-10-26T13:53:29Z"
fields:
  title: "Ember Spark"
refs:
  - { name: levels, kind: level, id: emberwood-gate }
"#;

/// A part in `slot`, as a task records it: one entry of `parts`.
fn part(slot: &str, sha: char) -> String {
    format!(
        "  - {{ slot: {slot}, path: art/spells/ember-spark-{slot}.png, sha256: {}, \
         mime_type: image/png, size: 10 }}\n",
        sha.to_string().repeat(64)
    )
}

/// `BASE` with `parts`, last changed at `minute` past the hour, by `task`.
fn with(parts: &[String], minute: u32, task: &str) -> String {
    let base = BASE.replace(
        "updated: \"2026-10-26T13:53:29Z\"",
        &format!("updated: \"2026-10-26T14:{minute:02}:00Z\""),
    );
    let parts = match parts.is_empty() {
        true => String::new(),
        false => format!("parts:\n{}", parts.concat()),
    };
    let made = format!("provenance:\n  agent: sprite-artist\n  task: {task}\n");
    format!("{base}{parts}{made}")
}

fn record(bytes: &[u8]) -> ItemRecord {
    panel_spec::yaml::from_yaml(std::str::from_utf8(bytes).unwrap()).unwrap()
}

fn slots(item: &ItemRecord) -> Vec<&str> {
    item.parts.iter().map(|part| part.slot.as_str()).collect()
}

#[test]
fn only_an_item_s_record_is_one() {
    assert!(is_record(".polywright/items/spell/ember-spark.yaml"));
    for path in [
        ".polywright/items/spell.yaml",
        ".polywright/items/spell/ember-spark.json",
        ".polywright/items//ember-spark.yaml",
        ".polywright/items/spell/.yaml",
        ".polywright/kinds/spell/ember-spark.yaml",
        "items/spell/ember-spark.yaml",
        "x/.polywright/items/spell/ember-spark.yaml",
    ] {
        assert!(!is_record(path), "{path}");
    }
}

#[test]
fn two_tasks_filling_different_slots_of_one_item_both_keep_theirs() {
    let icon = with(&[part("icon", 'a')], 1, "task_icon");
    let effect = with(&[part("effect", 'b')], 2, "task_effect");
    let both = merged(Some(BASE.as_bytes()), icon.as_bytes(), effect.as_bytes()).unwrap();
    let item = record(&both);
    assert_eq!(slots(&item), ["icon", "effect"]);
    assert_eq!(item.fields["title"], "Ember Spark");
    assert_eq!(item.refs.len(), 1);
    // Made when first made, changed when last changed, by the later task.
    assert_eq!(item.created, record(BASE.as_bytes()).created);
    assert_eq!(item.updated, record(effect.as_bytes()).updated);
    let made = item.provenance.unwrap();
    assert_eq!(made.task.unwrap().0, "task_effect");
}

#[test]
fn a_field_one_side_changed_and_a_part_the_other_added_both_land() {
    let renamed = BASE.replace("\"Ember Spark\"", "\"Ember Bolt\"");
    let added = BASE
        .replace("fields:\n", "fields:\n  mana: 3\n")
        .replace("refs:", &format!("parts:\n{}refs:", part("icon", 'a')));
    let both = merged(Some(BASE.as_bytes()), renamed.as_bytes(), added.as_bytes()).unwrap();
    let item = record(&both);
    assert_eq!(item.fields["title"], "Ember Bolt");
    assert_eq!(item.fields["mana"], 3);
    assert_eq!(slots(&item), ["icon"]);
    // A field one side removed stays removed.
    let removed = BASE.replace("fields:\n  title: \"Ember Spark\"\n", "");
    let both = merged(Some(BASE.as_bytes()), removed.as_bytes(), added.as_bytes()).unwrap();
    let item = record(&both);
    assert!(!item.fields.contains_key("title"));
    assert_eq!(item.fields["mana"], 3);
}

#[test]
fn a_record_both_sides_added_merges_against_an_empty_one() {
    let icon = with(&[part("icon", 'a')], 1, "task_icon");
    let effect = with(&[part("effect", 'b')], 2, "task_effect");
    let both = merged(None, icon.as_bytes(), effect.as_bytes()).unwrap();
    assert_eq!(slots(&record(&both)), ["icon", "effect"]);
}

/// A part in the many-file slot `layers`, at its own `path`.
fn layer(path: &str, sha: char) -> String {
    part("layers", sha).replace("art/spells/ember-spark-layers.png", path)
}

#[test]
fn parts_both_sides_added_to_one_slot_at_paths_of_their_own_both_land() {
    // The far and mid parallax layers, drawn by two tasks side by side.
    let far = layer("art/far.png", 'a');
    let mid = layer("art/mid.png", 'b');
    let ours = with(std::slice::from_ref(&far), 1, "task_far");
    let theirs = with(std::slice::from_ref(&mid), 2, "task_mid");
    let base = Some(BASE.as_bytes());
    let both = record(&merged(base, ours.as_bytes(), theirs.as_bytes()).unwrap());
    let paths: Vec<&str> = both.parts.iter().map(|part| part.path.as_str()).collect();
    assert_eq!(paths, ["art/far.png", "art/mid.png"]);
    // A layer the record had stays, beside both new ones; one added alike
    // on both sides is kept once.
    let old = layer("art/old.png", 'c');
    let had = with(std::slice::from_ref(&old), 0, "task_old");
    let ours = with(&[old.clone(), far.clone()], 1, "task_far");
    let theirs = with(&[old.clone(), far.clone(), mid.clone()], 2, "task_mid");
    let merged_in = merged(Some(had.as_bytes()), ours.as_bytes(), theirs.as_bytes()).unwrap();
    let paths: Vec<String> = record(&merged_in)
        .parts
        .iter()
        .map(|part| part.path.as_str().to_owned())
        .collect();
    assert_eq!(paths, ["art/old.png", "art/far.png", "art/mid.png"]);
    // A side that dropped what the record had, or two parts at one path,
    // don't merge.
    let dropped = with(std::slice::from_ref(&mid), 2, "task_mid");
    assert_eq!(
        merged(Some(had.as_bytes()), ours.as_bytes(), dropped.as_bytes()),
        None
    );
    let same_path = with(&[layer("art/far.png", 'd')], 2, "task_mid");
    let ours = with(std::slice::from_ref(&far), 1, "task_far");
    assert_eq!(merged(base, ours.as_bytes(), same_path.as_bytes()), None);
    // Links both sides changed differently still don't merge.
    let linked = |id: &str| BASE.replace("emberwood-gate", id);
    let (a, b) = (linked("a"), linked("b"));
    assert_eq!(merged(base, a.as_bytes(), b.as_bytes()), None);
}

#[test]
fn what_both_changed_differently_or_isn_t_one_item_does_not_merge() {
    let one = with(&[part("icon", 'a')], 1, "task_1");
    let other = with(&[part("icon", 'b')], 2, "task_2");
    let base = Some(BASE.as_bytes());
    assert_eq!(merged(base, one.as_bytes(), other.as_bytes()), None);
    // The same part on both sides is that part.
    let same = merged(base, one.as_bytes(), one.as_bytes()).unwrap();
    assert_eq!(slots(&record(&same)), ["icon"]);
    // Another item, or what reads as no record, is no merge.
    let elsewhere = other.replace("id: ember-spark\n", "id: frost\n");
    assert_eq!(merged(base, one.as_bytes(), elsewhere.as_bytes()), None);
    assert_eq!(merged(base, b"not: [yaml", other.as_bytes()), None);
    assert_eq!(merged(base, one.as_bytes(), &[0xff, 0xfe]), None);
    assert_eq!(
        merged(Some(b"id = 3"), one.as_bytes(), other.as_bytes()),
        None
    );
    // Both changing one field differently is no merge either.
    let a = BASE.replace("\"Ember Spark\"", "\"A\"");
    let b = BASE.replace("\"Ember Spark\"", "\"B\"");
    assert_eq!(merged(base, a.as_bytes(), b.as_bytes()), None);
}

#[test]
fn notes_both_sides_added_are_all_kept_and_the_version_is_the_later() {
    let note = |text: &str| {
        format!(
            "annotations:\n  - {{ note: {text}, by: {{ type: user }}, at: \"2026-10-26T14:00:00Z\" }}\n"
        )
    };
    let ours = format!("{BASE}{}version: 3\n", note("ours"));
    let theirs = format!("{BASE}{}version: 5\n", note("theirs"));
    let both = record(&merged(Some(BASE.as_bytes()), ours.as_bytes(), theirs.as_bytes()).unwrap());
    let notes: Vec<&str> = both.annotations.iter().map(|n| n.note.as_str()).collect();
    assert_eq!(notes, ["ours", "theirs"]);
    assert_eq!(both.version, 5);
    let same = record(&merged(Some(BASE.as_bytes()), ours.as_bytes(), ours.as_bytes()).unwrap());
    assert_eq!(same.annotations.len(), 1);
}

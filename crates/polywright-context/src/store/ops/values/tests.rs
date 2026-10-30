use panel_spec::slice::{Actor, Mutation, Origin};
use serde_json::{Value, json};

use crate::bound::ConstantBinding;
use crate::fixture_tests::{Project, create, env, project};
use crate::item::{ItemKey, ItemRecord};
use crate::log::Entry;
use crate::store::{Applied, Refusal};

/// The values file Mira's code reads, as written by hand: her kind's
/// fields, nothing else.
const VALUES: &str = "{\n  \"age\": 30,\n  \"town\": \"Oslo\"\n}\n";

/// Mira, aged 30 in Oslo, her values in `data/character/mira.json`.
fn valued(p: &Project) {
    create(
        &p.store,
        "character",
        "mira",
        json!({"name": "Mira", "age": 30, "town": "Oslo"}),
    )
    .unwrap();
    p.file("data/character/mira.json", VALUES.as_bytes());
    p.store
        .apply(env(Mutation::SetAsset {
            item: "character/mira".into(),
            slot: crate::bound::VALUES_SLOT.into(),
            path: "data/character/mira.json".into(),
        }))
        .unwrap();
}

/// Mira's record now.
fn mira(p: &Project) -> ItemRecord {
    let key = ItemKey::parse("character/mira").unwrap();
    p.store.backend().load_item(&key).unwrap().unwrap()
}

/// The project file `path`'s text.
fn text(p: &Project, path: &str) -> String {
    std::fs::read_to_string(p.root().join(path)).unwrap()
}

/// Set Mira's `path` to `value`, from a panel.
fn set(p: &Project, path: &str, value: Value) -> Result<Applied, Refusal> {
    p.store.apply(env(Mutation::SetField {
        item: "character/mira".into(),
        path: path.into(),
        value,
    }))
}

#[test]
fn a_field_set_rewrites_its_values_file_member_in_the_same_undoable_entry() {
    let p = project();
    valued(&p);
    let entries = p.store.log().entries().unwrap().len();
    let applied = set(&p, "/age", json!(31)).unwrap();
    assert_eq!(
        text(&p, "data/character/mira.json"),
        VALUES.replace("30", "31")
    );
    assert_eq!(mira(&p).fields["age"], 31);
    let part = &mira(&p).parts[0];
    let sha = leviath_core::mime::sha256_hex(VALUES.replace("30", "31").as_bytes());
    assert_eq!(part.blob.sha256, sha, "the part names the new version");
    assert_eq!(
        p.store.log().entries().unwrap().len(),
        entries + 1,
        "one entry"
    );
    // The watcher finds nothing to explain.
    assert!(p.store.check_files().edits.is_empty());
    // One undo puts both back.
    p.store
        .undo(applied.seq.unwrap(), Actor::User, false)
        .unwrap();
    assert_eq!(text(&p, "data/character/mira.json"), VALUES);
    assert_eq!(mira(&p).fields["age"], 30);
    // A field the file doesn't keep leaves it alone.
    set(&p, "/name", json!("Mi")).unwrap();
    assert_eq!(text(&p, "data/character/mira.json"), VALUES);
}

#[test]
fn a_field_set_the_values_file_can_not_take_is_refused() {
    let p = project();
    valued(&p);
    // Taking a field it keeps off the item.
    let off = set(&p, "", json!({"name": "Mira", "town": "Oslo"})).unwrap_err();
    assert!(off.to_string().contains("keeps age"), "{off}");
    // A file that isn't JSON any more.
    p.file("data/character/mira.json", b"{ broken");
    p.store.check_files();
    let broken = set(&p, "/age", json!(31)).unwrap_err();
    assert!(broken.to_string().contains("isn't JSON"), "{broken}");
    assert_eq!(text(&p, "data/character/mira.json"), "{ broken");
}

#[test]
fn a_values_file_changed_outside_flows_into_the_fields_or_is_flagged() {
    let p = project();
    valued(&p);
    p.file(
        "data/character/mira.json",
        VALUES.replace("30", "40").as_bytes(),
    );
    let report = p.store.files_seen(&["data/character/mira.json".to_owned()]);
    assert_eq!(report.edits.len(), 1);
    assert!(report.problems.is_empty());
    assert_eq!(mira(&p).fields["age"], 40, "taken in");
    // A value that doesn't fit: the file is taken, the field stays, and
    // the drift is flagged until they agree.
    p.file("data/character/mira.json", b"{\"age\": \"old\"}");
    let report = p.store.files_seen(&["data/character/mira.json".to_owned()]);
    assert_eq!(mira(&p).fields["age"], 40);
    let flagged = &report.problems[0];
    assert_eq!(flagged.path, "data/character/mira.json");
    assert!(
        flagged.message.contains("says age is \"old\""),
        "{flagged:?}"
    );
    assert_eq!(p.store.record_problems().len(), 1);
    p.file("data/character/mira.json", b"{\"age\": 40}");
    let report = p.store.files_seen(&["data/character/mira.json".to_owned()]);
    assert!(report.problems.is_empty());
    assert!(p.store.record_problems().is_empty());
    // A member that is no field of her kind: not taken, flagged until it
    // goes, never read around.
    p.file(
        "data/character/mira.json",
        b"{\"age\": 41, \"extra\": [1, 2]}",
    );
    let report = p.store.files_seen(&["data/character/mira.json".to_owned()]);
    assert_eq!(mira(&p).fields["age"], 40);
    let flagged = &report.problems[0];
    assert!(
        flagged
            .message
            .contains("names extra, which is no field of character"),
        "{flagged:?}"
    );
    assert_eq!(p.store.record_problems().len(), 1);
    p.file("data/character/mira.json", b"{\"age\": 41}");
    let report = p.store.files_seen(&["data/character/mira.json".to_owned()]);
    assert!(report.problems.is_empty());
    assert_eq!(mira(&p).fields["age"], 41);
}

#[test]
fn a_value_set_in_the_values_part_is_taken_into_the_fields() {
    let p = project();
    valued(&p);
    let part = |path: &str, value: Value| {
        p.store.apply(env(Mutation::SetPartValue {
            item: "character/mira".into(),
            slot: crate::bound::VALUES_SLOT.into(),
            path: path.into(),
            value,
        }))
    };
    part("/age", json!(33)).unwrap();
    assert_eq!(mira(&p).fields["age"], 33);
    let refused = part("/age", json!("x")).unwrap_err();
    assert!(refused.to_string().contains("can't take"), "{refused}");
    // A member that is no field of her kind is refused the same way.
    let refused = part("", json!({"age": 33, "town": "Oslo", "extra": 1})).unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("names extra, which is no field of character"),
        "{refused}"
    );
}

#[test]
fn a_whole_record_saved_rewrites_its_files_too() {
    let p = project();
    valued(&p);
    let mut record = mira(&p);
    record.fields.insert("town".into(), json!("Bergen"));
    p.store
        .apply_record(record, Actor::User, Origin::System, None)
        .unwrap();
    assert!(text(&p, "data/character/mira.json").contains("\"Bergen\""));
}

#[test]
fn values_are_never_bound_in_polywrights_own_folder() {
    let p = project();
    create(
        &p.store,
        "character",
        "mira",
        json!({"name": "Mira", "age": 1}),
    )
    .unwrap();
    p.file(".polywright/mira.json", b"{\"age\": 1}");
    p.file(".polywright/mira.gd", b"AGE = 1\n");
    let mut record = mira(&p);
    record.parts.push(crate::item::PartRef::detect(
        crate::bound::VALUES_SLOT,
        panel_spec::path::ProjectPath::new(".polywright/mira.json").unwrap(),
        b"{\"age\": 1}".to_vec(),
        &leviath_core::mime::MimeRegistry::builtin(),
    ));
    p.store
        .apply_record(record.clone(), Actor::User, Origin::System, None)
        .unwrap();
    let refused = set(&p, "/age", json!(2)).unwrap_err();
    assert!(
        refused.to_string().contains("PolyWright's own folder"),
        "{refused}"
    );
    record = mira(&p);
    record.parts.clear();
    record.constants = vec![binding(".polywright/mira.gd", "AGE", "age")];
    p.store
        .apply_record(record, Actor::User, Origin::System, None)
        .unwrap();
    let refused = set(&p, "/age", json!(2)).unwrap_err();
    assert!(
        refused.to_string().contains("PolyWright's own folder"),
        "{refused}"
    );
}

/// `field` bound to `name` in `path`.
fn binding(path: &str, name: &str, field: &str) -> ConstantBinding {
    ConstantBinding {
        field: field.into(),
        path: panel_spec::path::ProjectPath::new(path).unwrap(),
        name: name.into(),
    }
}

/// Mira with her age and town bound to `AGE` and `TOWN` in `scripts/mira.gd`.
fn constant(p: &Project) {
    create(
        &p.store,
        "character",
        "mira",
        json!({"name": "Mira", "age": 30, "town": "Oslo"}),
    )
    .unwrap();
    p.file(
        "scripts/mira.gd",
        b"const AGE: int = 30\nconst TOWN := 'Oslo'\nfunc f():\n\tpass\n",
    );
    let mut record = mira(p);
    record.constants = vec![
        binding("scripts/mira.gd", "AGE", "age"),
        binding("scripts/mira.gd", "TOWN", "town"),
    ];
    p.store
        .apply_record(record, Actor::User, Origin::System, None)
        .unwrap();
}

#[test]
fn a_field_set_rewrites_its_constant_and_one_undo_puts_it_back() {
    let p = project();
    constant(&p);
    let before = text(&p, "scripts/mira.gd");
    let applied = set(&p, "/age", json!(31)).unwrap();
    assert_eq!(
        text(&p, "scripts/mira.gd"),
        before.replace("AGE: int = 30", "AGE: int = 31")
    );
    let entries = p.store.log().entries().unwrap();
    let Some(Entry::Mutation(last)) = entries.last() else {
        panic!()
    };
    assert_eq!(last.seq, applied.seq.unwrap());
    p.store
        .undo(applied.seq.unwrap(), Actor::User, false)
        .unwrap();
    assert_eq!(text(&p, "scripts/mira.gd"), before);
    assert_eq!(mira(&p).fields["age"], 30);
    // Two constants of one file set at once.
    set(&p, "", json!({"name": "Mira", "age": 5, "town": "Bergen"})).unwrap();
    let both = text(&p, "scripts/mira.gd");
    assert!(
        both.contains("AGE: int = 5") && both.contains("TOWN := 'Bergen'"),
        "{both}"
    );
}

#[test]
fn a_constant_the_code_changed_or_that_moved_or_left_is_handled_safely() {
    let p = project();
    constant(&p);
    // Changed in the code since: refused, the code kept.
    p.file("scripts/mira.gd", b"const AGE = 50\nconst TOWN = 'Oslo'\n");
    let refused = set(&p, "/age", json!(31)).unwrap_err();
    assert_eq!(
        refused.code(),
        panel_spec::error::ErrorCode::StaleWorkingCopy
    );
    assert!(
        refused.to_string().contains("the code changed since"),
        "{refused}"
    );
    // Taken off the item: refused.
    p.file("scripts/mira.gd", b"const AGE = 30\nconst TOWN = 'Oslo'\n");
    let off = set(&p, "", json!({"name": "Mira", "town": "Oslo"})).unwrap_err();
    assert!(off.to_string().contains("can't be taken off"), "{off}");
    // Moved to one other file: set there, and bound there, in one change.
    p.file("scripts/mira.gd", b"const TOWN = 'Oslo'\n");
    p.file("scripts/age.gd", b"const AGE = 30\n");
    set(&p, "/age", json!(32)).unwrap();
    assert_eq!(text(&p, "scripts/age.gd"), "const AGE = 32\n");
    assert_eq!(mira(&p).constants[0].path.as_str(), "scripts/age.gd");
    // Gone: refused, nothing written.
    p.file("scripts/age.gd", b"# gone\n");
    let gone = set(&p, "/age", json!(33)).unwrap_err();
    assert_eq!(
        gone.code(),
        panel_spec::error::ErrorCode::BindingUnresolvable
    );
}

#[test]
fn a_store_with_no_project_on_disk_changes_no_constant() {
    let store = crate::fixture_tests::memory();
    create(
        &store,
        "character",
        "mira",
        json!({"name": "Mira", "age": 1}),
    )
    .unwrap();
    let key = ItemKey::parse("character/mira").unwrap();
    let mut record = store.backend().load_item(&key).unwrap().unwrap();
    record.constants = vec![binding("scripts/mira.gd", "AGE", "age")];
    store
        .apply_record(record, Actor::User, Origin::System, None)
        .unwrap();
    let refused = store
        .apply(env(Mutation::SetField {
            item: "character/mira".into(),
            path: "/name".into(),
            value: json!("M"),
        }))
        .map(|_| ());
    assert_eq!(refused, Ok(()), "a field that isn't bound is set");
    let refused = store
        .apply(env(Mutation::SetField {
            item: "character/mira".into(),
            path: "/age".into(),
            value: json!(2),
        }))
        .unwrap_err();
    assert!(
        refused.to_string().contains("only a project on disk"),
        "{refused}"
    );
}

#[test]
fn another_item_holding_the_values_file_follows_it() {
    let p = project();
    valued(&p);
    create(
        &p.store,
        "character",
        "twin",
        json!({"name": "Twin", "age": 30}),
    )
    .unwrap();
    p.store
        .apply(env(Mutation::SetAsset {
            item: "character/twin".into(),
            slot: crate::bound::VALUES_SLOT.into(),
            path: "data/character/mira.json".into(),
        }))
        .unwrap();
    set(&p, "/age", json!(44)).unwrap();
    let key = ItemKey::parse("character/twin").unwrap();
    let twin = p.store.backend().load_item(&key).unwrap().unwrap();
    assert_eq!(twin.fields["age"], 44);
}

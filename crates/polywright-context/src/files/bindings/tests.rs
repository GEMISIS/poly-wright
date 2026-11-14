use serde_json::json;

use super::*;
use panel_spec::path::ProjectPath;

use crate::bound::ConstantBinding;
use crate::fixture_tests::{Project, create, env, project};
use crate::log::Entry;

/// Mira, aged 30, her age bound to `AGE` in `scripts/mira.gd`.
fn bound_mira(p: &Project) {
    create(
        &p.store,
        "character",
        "mira",
        json!({"name": "Mira", "age": 30}),
    )
    .unwrap();
    p.file("scripts/mira.gd", b"const AGE = 30\n");
    let key = ItemKey::parse("character/mira").unwrap();
    let mut record = p.store.backend().load_item(&key).unwrap().unwrap();
    record.constants = vec![ConstantBinding {
        field: "age".into(),
        path: ProjectPath::new("scripts/mira.gd").unwrap(),
        name: "AGE".into(),
    }];
    p.store
        .apply_record(record, Actor::User, Origin::System, None)
        .unwrap();
}

/// Mira's record now.
fn mira(p: &Project) -> ItemRecord {
    let key = ItemKey::parse("character/mira").unwrap();
    p.store.backend().load_item(&key).unwrap().unwrap()
}

#[test]
fn a_constant_still_where_it_is_bound_is_fine() {
    let p = project();
    bound_mira(&p);
    let report = p.store.check_files();
    assert!(report.rebound.is_empty() && !report.bindings);
    assert!(p.store.broken_bindings().is_empty());
}

#[test]
fn a_constant_moved_to_one_other_file_is_bound_there_as_one_undoable_change() {
    let p = project();
    bound_mira(&p);
    p.file("scripts/mira.gd", b"# moved out\n");
    p.file("scripts/people/mira.gd", b"const AGE = 30\n");
    let report = p.store.check_item_files("character/mira");
    assert_eq!(report.rebound, ["character/mira"]);
    assert_eq!(
        mira(&p).constants[0].path.as_str(),
        "scripts/people/mira.gd"
    );
    // Logged as the watcher's, and undone like any change.
    let entries = p.store.log().entries().unwrap();
    let Some(Entry::Mutation(last)) = entries.last() else {
        panic!("{entries:?}")
    };
    assert_eq!(last.actor, Actor::External);
    // Logged as what it did, the binding following its constant, not as
    // a blank field set.
    assert_eq!(
        serde_json::to_value(&last.mutation).unwrap(),
        json!({"op": "Rebind", "item": "character/mira", "field": "age", "name": "AGE",
               "path": "scripts/people/mira.gd"})
    );
    p.store.undo(last.seq, Actor::User, false).unwrap();
    assert_eq!(mira(&p).constants[0].path.as_str(), "scripts/mira.gd");
}

#[test]
fn a_constant_gone_or_defined_twice_is_broken_until_the_user_rebinds_it() {
    let p = project();
    bound_mira(&p);
    p.file("scripts/mira.gd", b"# gone\n");
    let report = p.store.check_files();
    assert!(report.bindings, "the broken ones changed");
    let broken = p.store.broken_bindings();
    assert_eq!(
        broken[0].reason(),
        "Age (years)'s constant AGE is no longer in scripts/mira.gd as a plain value, and no \
         code of the project defines it"
    );
    assert!(broken[0].candidates.is_empty());
    // A field set is refused, with why; nothing is written.
    let set = p.store.apply(env(panel_spec::slice::Mutation::SetField {
        item: "character/mira".into(),
        path: "/age".into(),
        value: json!(31),
    }));
    let why = set.unwrap_err().to_string();
    assert!(why.contains("fix the binding before changing it"), "{why}");
    // Two files define it: it can be bound to either, never guessed.
    p.file("scripts/a.gd", b"AGE = 30\n");
    p.file("scripts/b.gd", b"AGE = 30\n");
    let report = p.store.files_seen(&["scripts/a.gd".to_owned()]);
    assert!(report.rebound.is_empty());
    assert_eq!(
        p.store.broken_bindings()[0].candidates,
        ["scripts/a.gd", "scripts/b.gd"]
    );
    // A file that doesn't define it once is refused.
    let refused = p
        .store
        .rebind(
            "character/mira",
            "age",
            Some("scripts/mira.gd"),
            Actor::User,
            Origin::System,
        )
        .unwrap_err();
    assert!(
        refused.to_string().contains("can't be bound there"),
        "{refused}"
    );
    let bad = p.store.rebind(
        "character/mira",
        "age",
        Some("/abs"),
        Actor::User,
        Origin::System,
    );
    assert!(bad.is_err());
    p.store
        .rebind(
            "character/mira",
            "age",
            Some("scripts/b.gd"),
            Actor::User,
            Origin::System,
        )
        .unwrap();
    assert_eq!(mira(&p).constants[0].path.as_str(), "scripts/b.gd");
    assert!(p.store.broken_bindings().is_empty());
    // Unbound, the field is the item's alone.
    p.store
        .rebind("character/mira", "age", None, Actor::User, Origin::System)
        .unwrap();
    assert!(mira(&p).constants.is_empty());
    for (item, field) in [
        ("character/mira", "age"),
        ("character/nobody", "age"),
        ("x", "age"),
    ] {
        let none = p
            .store
            .rebind(item, field, None, Actor::User, Origin::System);
        assert!(none.is_err(), "{item}");
    }
}

#[test]
fn a_bound_file_the_watcher_saw_is_checked_and_a_locked_item_is_not_rebound() {
    let p = project();
    bound_mira(&p);
    p.file("scripts/mira.gd", b"# moved out\n");
    p.file("scripts/people/mira.gd", b"const AGE = 30\n");
    let report = p.store.files_seen(&["scripts/mira.gd".to_owned()]);
    assert_eq!(report.rebound, ["character/mira"]);
    // A locked item takes no rebinding.
    use crate::testing::Seed;
    let mut sealed = ItemRecord::new(
        crate::kind::KindId::new("sealed").unwrap(),
        crate::ids::ItemId("s".into()),
    );
    sealed.constants = mira(&p).constants;
    p.store.backend().save_item(&sealed).unwrap();
    let refused = p
        .store
        .rebind("sealed/s", "age", None, Actor::User, Origin::System);
    assert!(refused.is_err());
}

#[test]
fn a_whole_record_that_changes_a_field_bound_to_a_lost_constant_is_refused() {
    let p = project();
    bound_mira(&p);
    p.file("scripts/mira.gd", b"# gone\n");
    let mut record = mira(&p);
    record.fields.insert("age".into(), json!(31));
    let refused = p
        .store
        .apply_record(record, Actor::User, Origin::System, None);
    assert!(refused.is_err());
}

#[test]
fn a_binding_that_can_not_follow_or_a_store_with_no_project_is_left_be() {
    let p = project();
    bound_mira(&p);
    p.file("scripts/mira.gd", b"# moved out\n");
    p.file("scripts/people/mira.gd", b"const AGE = 30\n");
    // Saved over an older version: the move is held, not lost.
    let mut stale = mira(&p);
    stale.version -= 1;
    let checked = p.store.check_bindings(&[stale]);
    assert!(checked.rebound.is_empty());
    let memory = crate::fixture_tests::memory();
    assert_eq!(memory.check_bindings(&[mira(&p)]), Checked::default());
}

#[test]
fn a_field_bound_to_a_constant_the_code_lost_is_locked_in_its_slice_with_why() {
    let p = project();
    bound_mira(&p);
    let catalog = p.store.catalog().unwrap();
    let slice = |root| {
        crate::query::slice_item(
            &mira(&p),
            &catalog,
            root,
            &crate::kind::contracts::files::unlinked,
        )
    };
    assert!(slice(Some(p.root())).locked.is_empty());
    p.file("scripts/mira.gd", b"AGE = 1\nAGE = 2\n");
    assert_eq!(
        slice(Some(p.root())).locked["age"],
        "Age (years)'s constant AGE is defined 2 times in scripts/mira.gd, so which one is \
         bound is unclear"
    );
    assert!(slice(None).locked.is_empty());
}

#[test]
fn a_rebind_names_the_constant_it_moves_and_an_unbind_logs_no_file() {
    let p = project();
    bound_mira(&p);
    let rebind = |name: &str| {
        p.store.apply(env(Mutation::Rebind {
            item: "character/mira".into(),
            field: "age".into(),
            name: name.into(),
            path: None,
        }))
    };
    // A constant the field is not bound to is refused, with what it is.
    let refused = rebind("YEARS").unwrap_err().to_string();
    assert!(refused.contains("bound to no constant YEARS"), "{refused}");
    rebind("AGE").unwrap();
    assert!(mira(&p).constants.is_empty());
    let entries = p.store.log().entries().unwrap();
    let Some(Entry::Mutation(last)) = entries.last() else {
        panic!("{entries:?}")
    };
    assert_eq!(
        serde_json::to_value(&last.mutation).unwrap(),
        json!({"op": "Rebind", "item": "character/mira", "field": "age", "name": "AGE"})
    );
    // Undone, the field is bound again.
    p.store.undo(last.seq, Actor::User, false).unwrap();
    assert_eq!(mira(&p).constants[0].name, "AGE");
}

#[test]
fn a_whole_record_that_keeps_its_bindings_logs_only_what_it_changed() {
    let p = project();
    bound_mira(&p);
    let mut record = mira(&p);
    record.fields.insert("town".into(), json!("Bergen"));
    p.store
        .apply_record(record, Actor::User, Origin::System, None)
        .unwrap();
    let entries = p.store.log().entries().unwrap();
    let Some(Entry::Mutation(last)) = entries.last() else {
        panic!("{entries:?}")
    };
    assert_eq!(last.effects.len(), 1, "{:?}", last.effects);
    assert_eq!(
        serde_json::to_value(&last.mutation).unwrap()["path"],
        json!("/town")
    );
}

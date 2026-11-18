//! A run can't move a value an item's part is held to (issue #331).

use panel_spec::error::ErrorCode;
use panel_spec::slice::{Actor, Mutation, Origin};
use panel_spec::yaml;
use serde_json::{Value, json};

use super::super::*;
use crate::backend::MemoryItems;
use crate::fixture_tests::{agent, env, fields, kinds};
use crate::kind::KindDef;
use crate::testing::Seed;

/// A theme: music held to `seconds` (60 by the kind), a cover held to
/// `width` and `height`, and a `mood` that sets nothing. A tile set,
/// whose tiles no kind value gives. A level, whose map is read through
/// its `set` link, and whose `song` link no spec reads.
const SPEC_KINDS: [&str; 3] = [
    r#"
id: level
name: Level
parts:
  - { name: map, accepts: [application/json], contract: tile_map@1, spec: { width: 2, height: 1, tileset: set } }
refs:
  - { name: set, kind: tileset }
  - { name: song, kind: theme }
"#,
    r#"
id: theme
name: Theme
fields: { type: object, properties: { title: { type: string }, mood: { type: string } } }
parts:
  - { name: music, accepts: ["audio/*"], contract: audio@1, spec: { seconds: 60 } }
  - { name: cover, accepts: ["image/*"], contract: image@1, spec: { width: 64, height: 64 } }
"#,
    r#"
id: tileset
name: Tile set
parts:
  - { name: sheet, accepts: ["image/*"], contract: tile_sheet@1, spec: { tile_size: 16 } }
"#,
];

/// A store in memory with the fixture's kinds and [`SPEC_KINDS`], a theme
/// `t` the user made at 90 s, `bare` (no fields of its own) and a tile
/// set `forest` with no tiles.
fn store() -> Store {
    let items = MemoryItems::default();
    let extra = SPEC_KINDS
        .iter()
        .map(|text| yaml::from_yaml::<KindDef>(text).unwrap());
    for kind in kinds().into_iter().chain(extra) {
        items.save_kind(&kind).unwrap();
    }
    let store = Store::new(std::sync::Arc::new(items));
    for (kind, id, value) in [
        ("theme", "t", json!({"title": "Opening", "seconds": 90})),
        ("theme", "bare", json!({"title": "Bare"})),
        ("tileset", "forest", json!({"title": "Forest"})),
        ("tileset", "desert", json!({"title": "Desert"})),
        ("level", "one", json!({})),
        ("level", "two", json!({})),
    ] {
        store.apply(env(create(kind, id, value))).unwrap();
    }
    store
        .apply(env(link("level/one", "set", "tileset/forest")))
        .unwrap();
    store
}

fn link(from: &str, name: &str, to: &str) -> Mutation {
    Mutation::AddLink {
        from: from.to_owned(),
        link: name.to_owned(),
        to: to.to_owned(),
    }
}

fn unlink(from: &str, name: &str, to: &str) -> Mutation {
    Mutation::RemoveLink {
        from: from.to_owned(),
        link: name.to_owned(),
        to: to.to_owned(),
    }
}

fn linked(store: &Store, key: &str, name: &str) -> Vec<String> {
    let key = crate::item::ItemKey::parse(key).unwrap();
    let record = store.backend().load_item(&key).unwrap().unwrap();
    let links = record.refs.iter().filter(|link| link.name == name);
    links.map(|link| link.key().to_string()).collect()
}

fn create(kind: &str, id: &str, value: Value) -> Mutation {
    Mutation::CreateItem {
        kind: kind.to_owned(),
        id: Some(id.to_owned()),
        fields: fields(value),
    }
}

fn set(item: &str, path: &str, value: Value) -> Mutation {
    Mutation::SetField {
        item: item.to_owned(),
        path: path.to_owned(),
        value,
    }
}

/// `mutation` by run `r1`'s agent, which may change and create themes,
/// tile sets and levels.
fn by_run(mutation: Mutation) -> Envelope {
    let kinds: std::collections::BTreeSet<String> =
        ["theme", "tileset", "level"].map(str::to_owned).into();
    let scope = RunScope {
        create_kinds: kinds.clone(),
        mutate_kinds: kinds,
        ..RunScope::default()
    };
    Envelope::new(mutation, agent("r1"), Origin::Run { id: "r1".into() }).scope(scope)
}

fn field(store: &Store, key: &str, name: &str) -> Value {
    let key = crate::item::ItemKey::parse(key).unwrap();
    let record = store.backend().load_item(&key).unwrap().unwrap();
    record.fields.get(name).cloned().unwrap_or(Value::Null)
}

#[test]
fn a_runs_change_of_a_spec_value_of_an_item_that_existed_is_refused_naming_field_and_part() {
    let store = store();
    let refused = store
        .apply(by_run(set("theme/t", "/seconds", json!(30))))
        .unwrap_err();
    let error = refused.panel_error();
    assert_eq!(error.code, ErrorCode::OutOfScope);
    assert_eq!(
        error.message,
        "`seconds` sets what theme/t's music part is held to (its seconds, 90): that is the \
         asker's to change, not this run's. Make the music at seconds 90, as the item has it, \
         or say in your result that it can't be made so and what can."
    );
    assert_eq!(error.expected.as_deref(), Some("`seconds` left at 90"));
    assert_eq!(error.actual.as_deref(), Some("`seconds` set to 30"));
    assert_eq!(field(&store, "theme/t", "seconds"), json!(90));
}

#[test]
fn a_runs_taking_off_a_spec_field_says_the_kinds_value_would_stand_in_its_place() {
    let store = store();
    // Fields saved whole without it (a null is refused by the kind's
    // schema first).
    {
        let change = set("theme/t", "", json!({"title": "Opening"}));
        let off = store.apply(by_run(change)).unwrap_err().panel_error();
        assert_eq!(
            off.message,
            "`seconds` sets what theme/t's music part is held to (its seconds, 90): that is \
             the asker's to change, not this run's. Keep `seconds` at 90 and make the music \
             at it, as the item has it, or say in your result that it can't be made so and \
             what can."
        );
        assert_eq!(
            off.actual.as_deref(),
            Some("`seconds` taken off, so the kind's 60 would stand in place of the item's 90")
        );
    }
}

#[test]
fn a_runs_change_of_a_value_the_kind_gives_an_item_that_sets_none_is_refused() {
    let store = store();
    let refused = store
        .apply(by_run(set("theme/bare", "/seconds", json!(30))))
        .unwrap_err()
        .panel_error();
    assert!(
        refused.message.contains("(its seconds, 60)"),
        "{}",
        refused.message
    );
    assert_eq!(refused.expected.as_deref(), Some("`seconds` left at 60"));
}

#[test]
fn a_kind_with_two_parts_refuses_each_field_for_its_own_part() {
    let store = store();
    let cover = store
        .apply(by_run(set("theme/t", "/width", json!(32))))
        .unwrap_err()
        .panel_error();
    assert!(
        cover
            .message
            .starts_with("`width` sets what theme/t's cover part is held to (its width, 64)"),
        "{}",
        cover.message
    );
    assert!(!cover.message.contains("music"));
    // Both at once: each named for its part.
    let mut whole = fields(field_map(&store, "theme/t"));
    whole.insert("seconds".into(), json!(30));
    whole.insert("height".into(), json!(32));
    let both = store
        .apply(by_run(set("theme/t", "", Value::Object(whole))))
        .unwrap_err()
        .panel_error();
    assert!(
        both.message
            .contains("music part is held to (its seconds, 90)")
    );
    assert!(
        both.message
            .contains("cover part is held to (its height, 64)")
    );
    assert!(
        both.message.contains(
            "Make the music at seconds 90 and make the cover at height 64, as the item has it"
        ),
        "{}",
        both.message
    );
    assert_eq!(
        both.actual.as_deref(),
        Some("`seconds` set to 30; `height` set to 32")
    );
}

fn field_map(store: &Store, key: &str) -> Value {
    let key = crate::item::ItemKey::parse(key).unwrap();
    let record = store.backend().load_item(&key).unwrap().unwrap();
    Value::Object(record.fields)
}

#[test]
fn a_field_that_sets_no_spec_value_and_the_same_value_again_are_allowed() {
    let store = store();
    store
        .apply(by_run(set("theme/t", "/mood", json!("calm"))))
        .unwrap();
    store
        .apply(by_run(set("theme/t", "/title", json!("Close"))))
        .unwrap();
    // The value it has, or the kind's value written out: no change.
    store
        .apply(by_run(set("theme/t", "/seconds", json!(90.0))))
        .unwrap();
    store
        .apply(by_run(set("theme/bare", "/seconds", json!(60))))
        .unwrap();
    assert_eq!(field(&store, "theme/t", "mood"), json!("calm"));
}

#[test]
fn a_plan_run_filling_an_unset_spec_value_on_an_existing_item_is_allowed() {
    let store = store();
    // As spec-first planning saves it: the whole fields, fenced to the item.
    let mut planned = fields(field_map(&store, "tileset/forest"));
    planned.insert("tiles".into(), json!([{"name": "grass", "shape": "fill"}]));
    let scope = RunScope {
        mutate_items: ["tileset/forest".to_owned()].into(),
        ..RunScope::default()
    };
    let plan = Envelope::new(
        set("tileset/forest", "", Value::Object(planned)),
        agent("plan"),
        Origin::Run { id: "plan".into() },
    )
    .scope(scope);
    store.apply(plan).unwrap();
    assert_eq!(field(&store, "tileset/forest", "tiles")[0]["name"], "grass");
    // Once given, it is held: another run may not change it.
    let refused = store
        .apply(by_run(set(
            "tileset/forest",
            "/tiles",
            json!([{"name": "sand", "shape": "fill"}]),
        )))
        .unwrap_err();
    assert_eq!(refused.code(), ErrorCode::OutOfScope);
    let off = store
        .apply(by_run(set(
            "tileset/forest",
            "",
            json!({"title": "Forest"}),
        )))
        .unwrap_err();
    assert_eq!(
        off.panel_error().actual.as_deref(),
        Some("`tiles` taken off")
    );
}

#[test]
fn an_item_the_run_made_placed_or_staged_is_its_own_to_shape() {
    let store = store();
    store
        .apply(by_run(create("theme", "mine", json!({"title": "Mine"}))))
        .unwrap();
    store
        .apply(by_run(set("theme/mine", "/seconds", json!(30))))
        .unwrap();
    store
        .apply(by_run(set("theme/mine", "/width", json!(128))))
        .unwrap();
    assert_eq!(field(&store, "theme/mine", "seconds"), json!(30));
    // Staged, not placed: rehearsed in order, it is the run's own too.
    let staged = [
        by_run(create("theme", "later", json!({"title": "Later"}))),
        by_run(set("theme/later", "/seconds", json!(20))),
        by_run(set("theme/t", "/seconds", json!(20))),
    ];
    let rehearsed = store.rehearse(None, &staged);
    assert!(
        rehearsed[0].is_ok() && rehearsed[1].is_ok(),
        "{rehearsed:?}"
    );
    let other = rehearsed[2].as_ref().unwrap_err();
    assert_eq!(other.code(), ErrorCode::OutOfScope);
    // Another run's item is not this one's.
    let stranger = Envelope::new(
        set("theme/mine", "/seconds", json!(10)),
        agent("r2"),
        Origin::Run { id: "r2".into() },
    )
    .scope(RunScope {
        mutate_kinds: ["theme".to_owned()].into(),
        ..RunScope::default()
    });
    assert_eq!(
        store.apply(stranger).unwrap_err().code(),
        ErrorCode::OutOfScope
    );
}

#[test]
fn the_project_agent_the_user_a_panel_button_and_polywright_are_not_held() {
    let store = store();
    let project_agent = Actor::Agent {
        id: "project-agent".to_owned(),
        run: None,
    };
    let unscoped = |actor: Actor, origin: Origin, seconds: u32| {
        Envelope::new(set("theme/t", "/seconds", json!(seconds)), actor, origin)
    };
    store
        .apply(unscoped(project_agent, Origin::System, 30))
        .unwrap();
    store
        .apply(unscoped(Actor::User, Origin::System, 40))
        .unwrap();
    store
        .apply(unscoped(Actor::User, Origin::Panel { id: "p".into() }, 50))
        .unwrap();
    store
        .apply(unscoped(Actor::System, Origin::System, 70))
        .unwrap();
    assert_eq!(field(&store, "theme/t", "seconds"), json!(70));
}

#[test]
fn a_create_reusing_an_existing_item_writes_none_of_its_values() {
    let store = store();
    let reused = store
        .apply(
            by_run(create(
                "theme",
                "t",
                json!({"title": "Opening", "seconds": 30}),
            ))
            .on_duplicate(OnDuplicate::Reuse),
        )
        .unwrap();
    assert_eq!(reused.reused.as_deref(), Some("theme/t"));
    assert_eq!(field(&store, "theme/t", "seconds"), json!(90));
    // Made anyway, it is a new item, the run's own.
    let made = store
        .apply(
            by_run(Mutation::CreateItem {
                kind: "theme".into(),
                id: None,
                fields: fields(json!({"title": "Opening", "seconds": 30})),
            })
            .on_duplicate(OnDuplicate::CreateAnyway),
        )
        .unwrap();
    assert_ne!(made.created.as_deref(), Some("theme/t"));
}

#[test]
fn a_runs_merge_that_would_move_a_survivors_spec_value_is_refused() {
    let store = store();
    store
        .apply(env(create(
            "theme",
            "copy",
            json!({"title": "Copy", "seconds": 30}),
        )))
        .unwrap();
    let merge = |survivor: &str| {
        by_run(Mutation::MergeItems {
            survivor: survivor.to_owned(),
            duplicate: "theme/copy".to_owned(),
        })
    };
    // `bare` lacks seconds: it would take the copy's 30 over the kind's 60.
    let refused = store.apply(merge("theme/bare")).unwrap_err();
    assert!(
        refused
            .panel_error()
            .message
            .starts_with("`seconds` sets what theme/bare's music part"),
        "{refused:?}"
    );
    // `t` keeps its own 90: nothing it is held to moves.
    store.apply(merge("theme/t")).unwrap();
    assert_eq!(field(&store, "theme/t", "seconds"), json!(90));
}

#[test]
fn a_runs_re_pointing_or_removing_a_link_a_spec_reads_through_is_refused() {
    let store = store();
    let repointed = store
        .apply(by_run(link("level/one", "set", "tileset/desert")))
        .unwrap_err()
        .panel_error();
    assert_eq!(repointed.code, ErrorCode::OutOfScope);
    assert_eq!(
        repointed.message,
        "its link `set` sets what level/one's map part is held to (its tileset, \
         tileset/forest): that is the asker's to change, not this run's. Keep `set` linked to \
         tileset/forest and make the map from it, as the item has it, or say in your result \
         that it can't be made so and what can."
    );
    assert_eq!(
        repointed.expected.as_deref(),
        Some("`set` left linked to tileset/forest")
    );
    assert_eq!(
        repointed.actual.as_deref(),
        Some("`set` linked to tileset/desert")
    );
    let removed = store
        .apply(by_run(unlink("level/one", "set", "tileset/forest")))
        .unwrap_err()
        .panel_error();
    assert_eq!(removed.actual.as_deref(), Some("`set` unlinked"));
    assert_eq!(linked(&store, "level/one", "set"), ["tileset/forest"]);
}

#[test]
fn linking_where_none_was_a_link_no_spec_reads_and_the_runs_own_item_are_free() {
    let store = store();
    // Level two links no set yet: linking one fills a gap.
    store
        .apply(by_run(link("level/two", "set", "tileset/desert")))
        .unwrap();
    // A link no spec reads through comes and goes.
    store
        .apply(by_run(link("level/one", "song", "theme/t")))
        .unwrap();
    store
        .apply(by_run(unlink("level/one", "song", "theme/t")))
        .unwrap();
    // A level the run made it may point anywhere.
    store
        .apply(by_run(create("level", "mine", json!({}))))
        .unwrap();
    for to in ["tileset/forest", "tileset/desert"] {
        store.apply(by_run(link("level/mine", "set", to))).unwrap();
    }
    store
        .apply(by_run(unlink("level/mine", "set", "tileset/desert")))
        .unwrap();
    assert!(linked(&store, "level/mine", "set").is_empty());
}

#[test]
fn the_user_a_panel_button_the_project_agent_and_polywright_may_re_point_such_a_link() {
    let store = store();
    let project_agent = Actor::Agent {
        id: "project-agent".to_owned(),
        run: None,
    };
    let at = [
        (project_agent, Origin::System, "tileset/desert"),
        (Actor::User, Origin::System, "tileset/forest"),
        (
            Actor::User,
            Origin::Panel { id: "p".into() },
            "tileset/desert",
        ),
        (Actor::System, Origin::System, "tileset/forest"),
    ];
    for (actor, origin, to) in at {
        let change = link("level/one", "set", to);
        store.apply(Envelope::new(change, actor, origin)).unwrap();
        assert_eq!(linked(&store, "level/one", "set"), [to]);
    }
    let off = unlink("level/one", "set", "tileset/forest");
    store.apply(env(off)).unwrap();
    assert!(linked(&store, "level/one", "set").is_empty());
}

#[test]
fn a_runs_merge_keeps_a_survivors_link_and_moves_no_other_items() {
    let store = store();
    // A merged level keeps the survivor's set: the duplicate's is left.
    store
        .apply(env(link("level/two", "set", "tileset/desert")))
        .unwrap();
    let levels = by_run(Mutation::MergeItems {
        survivor: "level/one".to_owned(),
        duplicate: "level/two".to_owned(),
    });
    store.apply(levels).unwrap();
    assert_eq!(linked(&store, "level/one", "set"), ["tileset/forest"]);
    // Merging the forest into the desert would re-point level one's set,
    // which the run did not make: refused.
    let sets = by_run(Mutation::MergeItems {
        survivor: "tileset/desert".to_owned(),
        duplicate: "tileset/forest".to_owned(),
    });
    let refused = store.apply(sets).unwrap_err().panel_error();
    assert!(
        refused
            .message
            .starts_with("its link `set` sets what level/one's map part"),
        "{}",
        refused.message
    );
}

#[test]
fn the_user_accepting_a_runs_proposal_wins_over_what_a_part_is_held_to() {
    let store = store();
    let proposal = by_run(set("theme/t", "/seconds", json!(30)));
    assert!(store.apply(proposal.clone()).is_err());
    store.apply(proposal.clone().accepted()).unwrap();
    assert_eq!(field(&store, "theme/t", "seconds"), json!(30));
    // Held because the item changed, then kept as theirs by the user.
    let guarded = by_run(set("theme/t", "/seconds", json!(20))).base(1);
    let refusal = store.apply(guarded.clone()).unwrap_err();
    let held = crate::HeldPlacement::from_refusal(&store, guarded, &refusal).unwrap();
    store.force_held(&held).unwrap();
    assert_eq!(field(&store, "theme/t", "seconds"), json!(20));
}

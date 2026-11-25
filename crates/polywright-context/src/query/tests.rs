use std::collections::BTreeMap;

use panel_spec::address::{TABLE_HEAD, TEXT_HEAD};
use panel_spec::binding::{Binding, ItemRef, LogFilter, Source, TransformStep};
use panel_spec::slice::{ModelSlice, Mutation, PartStatus, ViewState};
use serde_json::json;

use super::*;
use crate::bus::Changed;
use crate::fixture_tests::{character, create, env, fields, memory, project};
use crate::store::OnDuplicate;

mod status;

fn bind(source: Source) -> Binding {
    Binding::new(source)
}

fn item(key: &str) -> Source {
    Source::Item(ItemRef::Key(key.to_owned()))
}

fn none() -> BTreeMap<String, Binding> {
    BTreeMap::new()
}

fn keys(slice: &ModelSlice) -> Vec<String> {
    match slice {
        ModelSlice::Collection { items } => items.iter().map(|i| i.key.clone()).collect(),
        ModelSlice::Item { item } => vec![item.key.clone()],
        other => panic!("{other:?}"),
    }
}

fn link(store: &crate::Store, from: &str, name: &str, to: &str) {
    store
        .apply(env(Mutation::AddLink {
            from: from.into(),
            link: name.into(),
            to: to.into(),
        }))
        .unwrap();
}

#[test]
fn an_item_binding_resolves_to_the_item_or_one_of_its_files() {
    let p = project();
    character(&p.store, "mira", "Mira");
    p.file("a.png", &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    p.store
        .apply(env(Mutation::SetAsset {
            item: "character/mira".into(),
            slot: "sheet".into(),
            path: "a.png".into(),
        }))
        .unwrap();
    let view = ViewState::default();
    let slice = p
        .store
        .resolve(&bind(item("character/mira")), &view, &none())
        .unwrap();
    let ModelSlice::Item { item: mira } = &slice else {
        panic!("{slice:?}");
    };
    assert_eq!(mira.version, 2);
    assert_eq!(mira.first_part("sheet").unwrap().status, PartStatus::Made);
    let mut asset = bind(item("character/mira"));
    asset.asset = Some("sheet".into());
    let slice = p.store.resolve(&asset, &view, &none()).unwrap();
    assert!(matches!(slice, ModelSlice::Asset { ref slot, .. } if slot == "sheet"));
    asset.asset = Some("nope".into());
    assert!(p.store.resolve(&asset, &view, &none()).is_err());
    // The file changed, then went.
    p.file("a.png", b"other");
    let slice = p
        .store
        .resolve(&bind(item("character/mira")), &view, &none())
        .unwrap();
    let ModelSlice::Item { item: mira } = slice else {
        panic!()
    };
    assert_eq!(mira.parts[0].status, PartStatus::Stale);
    std::fs::remove_file(p.root().join("a.png")).unwrap();
    let slice = p
        .store
        .resolve(&bind(item("character/mira")), &view, &none())
        .unwrap();
    let ModelSlice::Item { item: mira } = slice else {
        panic!()
    };
    assert_eq!(mira.parts[0].status, PartStatus::Missing);
    // An item that isn't there, or a key that isn't one.
    assert!(
        p.store
            .resolve(&bind(item("character/zed")), &view, &none())
            .is_err()
    );
    assert!(p.store.resolve(&bind(item("zed")), &view, &none()).is_err());
}

#[test]
fn a_selection_binding_reads_what_the_panel_selected() {
    let store = memory();
    character(&store, "mira", "Mira");
    character(&store, "tomas", "Tomas");
    let mut view = ViewState::default();
    let selected = bind(Source::Item(ItemRef::Selection("hero".into())));
    let empty = store.resolve(&selected, &view, &none()).unwrap();
    assert_eq!(
        empty,
        ModelSlice::Empty {
            hint: "Select hero".into()
        }
    );
    view.select("hero", vec!["character/tomas".into()]);
    assert_eq!(
        keys(&store.resolve(&selected, &view, &none()).unwrap()),
        ["character/tomas"]
    );
    view.select(
        "cast",
        vec!["character/mira".into(), "character/tomas".into()],
    );
    let cast = store
        .resolve(&bind(Source::Selection("cast".into())), &view, &none())
        .unwrap();
    assert_eq!(keys(&cast), ["character/mira", "character/tomas"]);
    view.select("cast", vec!["character/zed".into()]);
    assert!(
        store
            .resolve(&bind(Source::Selection("cast".into())), &view, &none())
            .is_err()
    );
    // An empty selection makes every source on it empty.
    let field = bind(Source::Field {
        item: ItemRef::Selection("none".into()),
        path: "/name".into(),
    });
    assert!(matches!(
        store.resolve(&field, &view, &none()).unwrap(),
        ModelSlice::Empty { .. }
    ));
    let linked = bind(Source::Linked {
        from: ItemRef::Selection("none".into()),
        link: "friends".into(),
    });
    assert!(matches!(
        store.resolve(&linked, &view, &none()).unwrap(),
        ModelSlice::Empty { .. }
    ));
    let log = bind(Source::Log(LogFilter {
        item: Some(ItemRef::Selection("none".into())),
        ..LogFilter::default()
    }));
    assert!(matches!(
        store.resolve(&log, &view, &none()).unwrap(),
        ModelSlice::Empty { .. }
    ));
    assert_eq!(
        super::empty(&ItemRef::Key("a/b".into())),
        ModelSlice::Empty {
            hint: "Nothing to show".into()
        }
    );
}

#[test]
fn an_items_binding_lists_a_kind_s_live_items_that_fit_its_filter() {
    let store = memory();
    create(
        &store,
        "character",
        "mira",
        json!({"name": "Mira", "role": "lead"}),
    )
    .unwrap();
    create(
        &store,
        "character",
        "tomas",
        json!({"name": "Tomas", "role": "extra"}),
    )
    .unwrap();
    store
        .apply(
            env(Mutation::CreateItem {
                kind: "character".into(),
                id: Some("mira2".into()),
                fields: fields(json!({"name": "Mira Two", "role": "lead"})),
            })
            .on_duplicate(OnDuplicate::CreateAnyway),
        )
        .unwrap();
    store
        .apply(env(Mutation::MergeItems {
            survivor: "character/mira".into(),
            duplicate: "character/mira2".into(),
        }))
        .unwrap();
    let view = ViewState::default();
    let all = bind(Source::Items {
        kind: "character".into(),
        filter: Default::default(),
    });
    assert_eq!(
        keys(&store.resolve(&all, &view, &none()).unwrap()),
        ["character/mira", "character/tomas"]
    );
    let leads = bind(Source::Items {
        kind: "character".into(),
        filter: fields(json!({"role": "lead"})),
    });
    assert_eq!(
        keys(&store.resolve(&leads, &view, &none()).unwrap()),
        ["character/mira"]
    );
    let unknown = bind(Source::Items {
        kind: "charcter".into(),
        filter: Default::default(),
    });
    let error = store.resolve(&unknown, &view, &none()).unwrap_err();
    assert!(error.suggestions.contains(&"character".to_owned()));
    // A merged item's key reads as its survivor.
    let survivor = store
        .resolve(&bind(item("character/mira2")), &view, &none())
        .unwrap();
    assert_eq!(keys(&survivor), ["character/mira"]);
}

#[test]
fn a_tombstone_loop_is_an_error_not_a_hang() {
    let store = memory();
    let backend = store.backend();
    use crate::testing::Seed;
    for (id, to) in [("a", "b"), ("b", "a")] {
        let mut record = crate::item::ItemRecord::new(
            crate::kind::KindId::new("character").unwrap(),
            crate::ids::ItemId(id.into()),
        );
        record.tombstone = Some(crate::item::ItemKey::parse(&format!("character/{to}")).unwrap());
        backend.save_item(&record).unwrap();
    }
    let error = store
        .resolve(&bind(item("character/a")), &ViewState::default(), &none())
        .unwrap_err();
    assert!(error.message.contains("loop"), "{error}");
}

#[test]
fn a_linked_binding_follows_links_both_ways() {
    let store = memory();
    character(&store, "mira", "Mira");
    character(&store, "tomas", "Tomas");
    create(&store, "shot", "s1", json!({"title": "One"})).unwrap();
    link(&store, "character/mira", "friends", "character/tomas");
    link(&store, "shot/s1", "cast", "character/mira");
    let view = ViewState::default();
    let linked = |from: &str, name: &str| {
        store.resolve(
            &bind(Source::Linked {
                from: ItemRef::Key(from.into()),
                link: name.into(),
            }),
            &view,
            &none(),
        )
    };
    assert_eq!(
        keys(&linked("character/mira", "friends").unwrap()),
        ["character/tomas"]
    );
    // A character has no `cast`: the shots that cast her.
    assert_eq!(
        keys(&linked("character/mira", "cast").unwrap()),
        ["shot/s1"]
    );
    assert_eq!(
        keys(&linked("character/tomas", "rival").unwrap()),
        Vec::<String>::new()
    );
    // A link to an item that went is an error.
    store
        .apply(env(Mutation::DeleteItem {
            item: "character/tomas".into(),
        }))
        .unwrap();
    assert!(linked("character/mira", "friends").is_err());
}

#[test]
fn field_log_named_and_transformed_bindings_resolve() {
    let store = memory();
    create(
        &store,
        "character",
        "mira",
        json!({"name": "Mira", "age": 3}),
    )
    .unwrap();
    let view = ViewState::default();
    let field = |path: &str| {
        store.resolve(
            &bind(Source::Field {
                item: ItemRef::Key("character/mira".into()),
                path: path.into(),
            }),
            &view,
            &none(),
        )
    };
    assert_eq!(
        field("/age").unwrap(),
        ModelSlice::Field {
            item: "character/mira".into(),
            path: "/age".into(),
            value: json!(3)
        }
    );
    assert!(matches!(field("/nope").unwrap(), ModelSlice::Field { value, .. } if value.is_null()));
    let log = bind(Source::Log(LogFilter {
        item: Some(ItemRef::Key("character/mira".into())),
        kind: None,
        actor: Some("user".into()),
        limit: Some(5),
    }));
    let ModelSlice::Log { entries } = store.resolve(&log, &view, &none()).unwrap() else {
        panic!();
    };
    assert_eq!(entries.len(), 1);
    let mut named = BTreeMap::new();
    named.insert("hero".to_owned(), bind(item("character/mira")));
    named.insert("loop".to_owned(), bind(Source::Named("loop".into())));
    let mut hero = bind(Source::Named("hero".into()));
    hero.asset = Some("sheet".into());
    assert!(matches!(
        store.resolve(&hero, &view, &named).unwrap(),
        ModelSlice::Asset { .. }
    ));
    let missing = store
        .resolve(&bind(Source::Named("heroo".into())), &view, &named)
        .unwrap_err();
    assert!(missing.suggestions.contains(&"hero".to_owned()));
    let looping = store
        .resolve(&bind(Source::Named("loop".into())), &view, &named)
        .unwrap_err();
    assert!(looping.message.contains("itself"));
    let mut transformed = bind(item("character/mira"));
    transformed.transform.push(TransformStep::new("tf.ocr"));
    assert_eq!(
        store.resolve(&transformed, &view, &none()).unwrap(),
        ModelSlice::Pending
    );
}

#[test]
fn a_store_that_cannot_be_read_resolves_nothing() {
    let p = project();
    character(&p.store, "mira", "Mira");
    let view = ViewState::default();
    let items = p.root().join(".polywright/items");
    std::fs::remove_dir_all(&items).unwrap();
    std::fs::write(&items, "x").unwrap();
    let all = bind(Source::Items {
        kind: "character".into(),
        filter: Default::default(),
    });
    assert!(p.store.resolve(&all, &view, &none()).is_err());
    let log_dir = p.root().join(".polywright/local/log");
    std::fs::remove_dir_all(&log_dir).unwrap();
    std::fs::write(&log_dir, "x").unwrap();
    assert!(
        p.store
            .resolve(&bind(Source::Log(LogFilter::default())), &view, &none())
            .is_err()
    );
    let kinds = p.root().join(".polywright/kinds");
    std::fs::remove_dir_all(&kinds).unwrap();
    std::fs::write(&kinds, "x").unwrap();
    assert!(p.store.resolve(&all, &view, &none()).is_err());
    // An item read fails too.
    std::fs::remove_file(&kinds).unwrap();
    assert!(
        p.store
            .resolve(&bind(item("character/mira")), &view, &none())
            .is_err()
    );
}

#[test]
fn subscriptions_say_which_bindings_a_change_touches() {
    let store = memory();
    character(&store, "mira", "Mira");
    character(&store, "tomas", "Tomas");
    link(&store, "character/mira", "friends", "character/tomas");
    let view = ViewState::default();
    let mut named = BTreeMap::new();
    named.insert("hero".to_owned(), bind(item("character/mira")));
    let bindings = [
        ("hero", bind(Source::Named("hero".into()))),
        ("ghost", bind(Source::Named("ghost".into()))),
        (
            "friends",
            bind(Source::Linked {
                from: ItemRef::Key("character/mira".into()),
                link: "friends".into(),
            }),
        ),
        (
            "all",
            bind(Source::Items {
                kind: "shot".into(),
                filter: Default::default(),
            }),
        ),
        (
            "age",
            bind(Source::Field {
                item: ItemRef::Key("character/tomas".into()),
                path: "/age".into(),
            }),
        ),
        ("log", bind(Source::Log(LogFilter::default()))),
        ("picked", bind(Source::Selection("x".into()))),
    ];
    let mut subs = Subscriptions::new();
    for (name, binding) in &bindings {
        let slice = store
            .resolve(binding, &view, &named)
            .unwrap_or(ModelSlice::Pending);
        subs.track(name, binding, &slice, &named);
    }
    let touched = |subs: &Subscriptions, keys: &[&str], kinds: &[&str], seq: Option<u64>| {
        subs.affected(&Changed {
            keys: keys.iter().map(|k| (*k).to_owned()).collect(),
            kinds: kinds.iter().map(|k| (*k).to_owned()).collect(),
            seq,
        })
    };
    assert_eq!(
        touched(&subs, &["character/mira"], &[], None),
        ["friends", "hero"]
    );
    assert_eq!(
        touched(&subs, &["character/tomas"], &[], None),
        ["age", "friends", "hero"]
    );
    assert_eq!(touched(&subs, &[], &["shot"], None), ["all"]);
    assert_eq!(touched(&subs, &[], &["character"], None), ["friends"]);
    assert_eq!(touched(&subs, &[], &[], Some(3)), ["log"]);
    subs.untrack("log");
    assert!(touched(&subs, &[], &[], Some(3)).is_empty());
    let deps = Deps::of(&bind(item("a/b")), &ModelSlice::Pending, &none());
    assert_eq!(deps.keys.len(), 1);
}

#[test]
fn links_and_fields_of_a_missing_item_are_errors_and_an_asset_tracks_its_item() {
    let store = memory();
    character(&store, "mira", "Mira");
    let view = ViewState::default();
    let linked = bind(Source::Linked {
        from: ItemRef::Key("character/zed".into()),
        link: "friends".into(),
    });
    assert!(store.resolve(&linked, &view, &none()).is_err());
    let field = bind(Source::Field {
        item: ItemRef::Key("character/zed".into()),
        path: "/name".into(),
    });
    assert!(store.resolve(&field, &view, &none()).is_err());
    let mut asset = bind(item("character/mira"));
    asset.asset = Some("sheet".into());
    let slice = store.resolve(&asset, &view, &none()).unwrap();
    let deps = Deps::of(&asset, &slice, &none());
    assert!(deps.keys.contains("character/mira"));
}

#[test]
fn a_small_json_part_carries_its_content() {
    let p = project();
    character(&p.store, "mira", "Mira");
    let catalog = p.store.catalog().unwrap();
    let extras = |path: &str, bytes: &[u8]| {
        p.file(path, bytes);
        p.store
            .apply(env(Mutation::SetAsset {
                item: "character/mira".into(),
                slot: "extras".into(),
                path: path.into(),
            }))
            .unwrap();
        let record = p
            .store
            .backend()
            .load_item(&crate::item::ItemKey::parse("character/mira").unwrap())
            .unwrap()
            .unwrap();
        slice_item(
            &record,
            &catalog,
            Some(p.root()),
            &crate::kind::contracts::files::unlinked,
        )
        .parts[0]
            .value
            .clone()
    };
    assert_eq!(
        extras("levels/a.json", br#"{"tiles": ["G."]}"#),
        Some(json!({"tiles": ["G."]}))
    );
    // Not JSON, too large, gone, or broken: nothing carried.
    assert_eq!(extras("notes.txt", b"hello"), None);
    let large = format!("[{}0]", "0,".repeat(MAX_INLINE_JSON as usize));
    assert_eq!(extras("levels/large.json", large.as_bytes()), None);
    std::fs::remove_file(p.root().join("levels/a.json")).unwrap();
    let record = p
        .store
        .backend()
        .load_item(&crate::item::ItemKey::parse("character/mira").unwrap())
        .unwrap()
        .unwrap();
    let mut gone = record.clone();
    gone.parts[0].path = panel_spec::path::ProjectPath::new("levels/a.json").unwrap();
    gone.parts[0].blob.mime_type = leviath_core::mime::MimeType::parse("application/json").unwrap();
    gone.parts[0].blob.size = 4;
    assert_eq!(
        slice_item(
            &gone,
            &catalog,
            Some(p.root()),
            &crate::kind::contracts::files::unlinked
        )
        .parts[0]
            .value,
        None
    );
    p.file("levels/a.json", b"{broken");
    assert_eq!(
        slice_item(
            &gone,
            &catalog,
            Some(p.root()),
            &crate::kind::contracts::files::unlinked
        )
        .parts[0]
            .value,
        None
    );
    // A store not on disk reads no file.
    assert_eq!(
        slice_item(
            &gone,
            &catalog,
            None,
            &crate::kind::contracts::files::unlinked
        )
        .parts[0]
            .value,
        None
    );
}

#[test]
fn a_part_carries_its_size_and_a_text_one_its_start() {
    let p = project();
    character(&p.store, "mira", "Mira");
    let catalog = p.store.catalog().unwrap();
    let load = || {
        let key = crate::item::ItemKey::parse("character/mira").unwrap();
        p.store.backend().load_item(&key).unwrap().unwrap()
    };
    let shown = |path: &str| {
        let unlinked = &crate::kind::contracts::files::unlinked;
        let item = slice_item(&load(), &catalog, Some(p.root()), unlinked);
        let mut parts = item.parts.into_iter();
        parts
            .find(|part| part.path.as_deref() == Some(path))
            .unwrap()
    };
    let extras = |path: &str, bytes: &[u8]| {
        p.file(path, bytes);
        p.store
            .apply(env(Mutation::SetAsset {
                item: "character/mira".into(),
                slot: "extras".into(),
                path: path.into(),
            }))
            .unwrap();
        shown(path)
    };
    let notes = extras("notes.txt", b"hello\nthere\n");
    assert_eq!(notes.size, Some(12));
    assert_eq!(notes.head.as_deref(), Some("hello\nthere\n"));
    // Once the file went it carries no text.
    std::fs::remove_file(p.root().join("notes.txt")).unwrap();
    let gone = shown("notes.txt");
    assert_eq!((gone.status, gone.head), (PartStatus::Missing, None));
    // A long one carries its start only.
    let long = "line\n".repeat(TEXT_HEAD);
    let cut = extras("long.md", long.as_bytes());
    assert_eq!(cut.size, Some(long.len() as u64));
    assert_eq!(cut.head.map(|head| head.len()), Some(TEXT_HEAD));
    // A file of rows carries far more of them, for its table.
    let rows = "1,2\n".repeat(TEXT_HEAD);
    let table = extras("rows.csv", rows.as_bytes());
    assert_eq!(table.head.map(|head| head.len()), Some(rows.len()));
    let rows = "1,2\n".repeat(TABLE_HEAD);
    let cut = extras("many.csv", rows.as_bytes());
    assert_eq!(cut.head.map(|head| head.len()), Some(TABLE_HEAD));
    // Any other file carries its size, and no text.
    let blob = extras("data.bin", &[0, 159, 146, 150]);
    assert_eq!((blob.size, blob.head), (Some(4), None));
}

#[test]
fn a_project_file_read_as_an_item_is_made_without_hashing_it_again() {
    let p = project();
    let catalog = p.store.catalog().unwrap();
    let registry = leviath_core::mime::MimeRegistry::builtin();
    p.file("scripts/a.gd", b"extends Node\n");
    let path = panel_spec::path::ProjectPath::new("scripts/a.gd").unwrap();
    let part = crate::item::PartRef::detect("content", path, b"old bytes".to_vec(), &registry);
    let file = crate::kind::KindId::new(crate::kind::FILE).unwrap();
    let mut record = ItemRecord::new(file, crate::ids::ItemId("scripts/a.gd".into()));
    record.parts.push(part.clone());
    // Its part describes the file as it is: made, whatever it hashes to.
    let shown = slice_item(
        &record,
        &catalog,
        Some(p.root()),
        &crate::kind::contracts::files::unlinked,
    );
    assert_eq!(shown.parts[0].status, PartStatus::Made);
    // A file record elsewhere is checked as any part is.
    let mut other = ItemRecord::new(record.kind.clone(), crate::ids::ItemId("other".into()));
    other.parts.push(part);
    let shown = slice_item(
        &other,
        &catalog,
        Some(p.root()),
        &crate::kind::contracts::files::unlinked,
    );
    assert_eq!(shown.parts[0].status, PartStatus::Stale);
}

#[test]
fn an_items_slice_carries_each_contracted_part_s_spec() {
    let set: crate::kind::KindDef = toml::from_str(
        "id = \"tileset\"\nname = \"Tile set\"\n[[parts]]\nname = \"tiles\"\n\
         accepts = [\"image/*\"]\ncontract = \"tile_sheet@1\"\nspec = { tile_size = 16 }\n\
         [[parts]]\nname = \"notes\"\naccepts = [\"text/*\"]\n",
    )
    .unwrap();
    let (catalog, problems) = KindCatalog::with_project(vec![set]);
    assert!(problems.is_empty(), "{problems:?}");
    let mut meadow = ItemRecord::new(
        crate::kind::KindId::new("tileset").unwrap(),
        crate::ids::ItemId("meadow".into()),
    );
    // With no tiles named, its spec isn't complete: the slice says why.
    let bare = slice_item(
        &meadow,
        &catalog,
        None,
        &crate::kind::contracts::files::unlinked,
    );
    let spec = &bare.specs["tiles"];
    assert_eq!(spec.contract.to_string(), "tile_sheet@1");
    assert!(spec.spec.is_null());
    assert_eq!(spec.problems[0].pointer, "/tiles");
    assert!(!bare.specs.contains_key("notes"), "no contract, no spec");
    meadow.fields.insert(
        "tiles".to_owned(),
        json!([{"name": "grass", "shape": "fill"}]),
    );
    let named = slice_item(
        &meadow,
        &catalog,
        None,
        &crate::kind::contracts::files::unlinked,
    );
    assert_eq!(named.specs["tiles"].spec["tile_size"], 16);
    assert!(named.specs["tiles"].problems.is_empty());
    // A kind the catalog hasn't has none.
    let ghost = ItemRecord::new(
        crate::kind::KindId::new("ghost").unwrap(),
        crate::ids::ItemId("x".into()),
    );
    assert!(
        slice_item(
            &ghost,
            &catalog,
            None,
            &crate::kind::contracts::files::unlinked
        )
        .specs
        .is_empty()
    );
}

#[test]
fn an_item_reached_through_the_picked_item_s_link_follows_the_pick() {
    let store = memory();
    character(&store, "mira", "Mira");
    character(&store, "tomas", "Tomas");
    create(&store, "character", "nameless", json!({})).unwrap();
    link(&store, "character/mira", "friends", "character/tomas");
    let friend = bind(Source::Item(ItemRef::parse("$hero.friends")));
    let mut view = ViewState::default();
    let shown = |view: &ViewState| store.resolve(&friend, view, &none()).unwrap();
    // Nothing picked: pick one.
    let hint = |text: &str| ModelSlice::Empty { hint: text.into() };
    assert_eq!(shown(&view), hint("Select hero"));
    // Mira links to Tomas: he is shown, and changes with the pick.
    view.select("hero", vec!["character/mira".into()]);
    assert_eq!(keys(&shown(&view)), ["character/tomas"]);
    // Tomas links to no one, and says so by his name; an item with no
    // name says so by its id.
    view.select("hero", vec!["character/tomas".into()]);
    assert_eq!(shown(&view), hint("No friends for Tomas yet"));
    view.select("hero", vec!["character/nameless".into()]);
    assert_eq!(shown(&view), hint("No friends for nameless yet"));
    // A pick that is gone is an empty pick.
    view.select("hero", vec!["character/gone".into()]);
    assert_eq!(shown(&view), hint("Select hero"));
}

#[test]
fn an_items_binding_lists_the_items_whose_link_points_at_the_picked_one() {
    let store = memory();
    character(&store, "mira", "Mira");
    character(&store, "tomas", "Tomas");
    for (id, title, mood) in [("s1", "One", "calm"), ("s2", "Two", "tense")] {
        create(&store, "shot", id, json!({"title": title, "mood": mood})).unwrap();
    }
    link(&store, "shot/s1", "cast", "character/mira");
    link(&store, "shot/s2", "cast", "character/mira");
    let shots = |filter: serde_json::Value| {
        bind(Source::Items {
            kind: "shot".into(),
            filter: fields(filter),
        })
    };
    let of_hero = shots(json!({"cast": "$hero"}));
    let mut view = ViewState::default();
    let shown = |binding: &Binding, view: &ViewState| store.resolve(binding, view, &none());
    // Nothing picked: pick one.
    let hint = |text: &str| ModelSlice::Empty { hint: text.into() };
    assert_eq!(shown(&of_hero, &view).unwrap(), hint("Select hero"));
    // The shots that cast the picked character, and of those the ones
    // whose fields fit.
    view.select("hero", vec!["character/mira".into()]);
    assert_eq!(
        keys(&shown(&of_hero, &view).unwrap()),
        ["shot/s1", "shot/s2"]
    );
    let tense = shots(json!({"cast": "$hero", "mood": "tense"}));
    assert_eq!(keys(&shown(&tense, &view).unwrap()), ["shot/s2"]);
    // One nothing points at: the empty list, not a hint to pick.
    view.select("hero", vec!["character/tomas".into()]);
    let empty = shown(&of_hero, &view).unwrap();
    assert_eq!(keys(&empty), Vec::<String>::new());
    // A link made to it is a change to a shot, which lists them again.
    let mut subs = Subscriptions::new();
    subs.track("shots", &of_hero, &empty, &none());
    let heard = store.subscribe();
    link(&store, "shot/s1", "cast", "character/tomas");
    assert_eq!(subs.affected(&heard.recv().unwrap()), ["shots"]);
    assert_eq!(keys(&shown(&of_hero, &view).unwrap()), ["shot/s1"]);
    // A pick that is gone lists nothing, and says why.
    view.select("hero", vec!["character/gone".into()]);
    let error = shown(&of_hero, &view).unwrap_err();
    assert!(error.message.contains("character/gone"), "{error}");
}

#[test]
fn a_list_comes_in_its_items_order_with_the_unplaced_after() {
    let store = memory();
    for (id, order) in [
        ("ada", json!(null)),
        ("bo", json!(2)),
        ("cy", json!(1)),
        ("di", json!("soon")),
    ] {
        let mut held = json!({"name": id});
        if !order.is_null() {
            held["order"] = order;
        }
        create(&store, "character", id, held).unwrap();
    }
    let all = bind(Source::Items {
        kind: "character".into(),
        filter: Default::default(),
    });
    assert_eq!(
        keys(&store.resolve(&all, &ViewState::default(), &none()).unwrap()),
        [
            "character/cy",
            "character/bo",
            "character/ada",
            "character/di"
        ]
    );
}

use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::Arc;

use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use panel_spec::binding::{Binding, ItemRef, Source, TransformStep};
use panel_spec::catalog::{Catalog, TransformSpec};
use panel_spec::error::ErrorCode;
use panel_spec::shape::Shape;
use panel_spec::slice::{Actor, ModelSlice, Mutation, Origin, SliceItem, ViewState};
use serde_json::{Map, Value, json};

use super::fake::FakeRunner;
use super::*;
use crate::faulty_tests::faulty;
use crate::fixture_tests::{Project, character, create, env, fields, memory, project};
use crate::item::ItemKey;
use crate::store::Envelope;

/// A PNG of `w` by `h` whose pixel at (x, y) has red `x * 10`.
fn png_bytes(w: u32, h: u32) -> Vec<u8> {
    let image = RgbaImage::from_fn(w, h, |x, y| Rgba([(x * 10) as u8, (y * 10) as u8, 0, 255]));
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image)
        .write_to(&mut out, ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

/// The character `id` with a `w` by `h` sheet picture.
fn sheet(p: &Project, id: &str, w: u32, h: u32) {
    character(&p.store, id, id);
    let path = format!("art/{id}.png");
    p.file(&path, &png_bytes(w, h));
    p.store
        .apply(env(Mutation::SetAsset {
            item: format!("character/{id}"),
            slot: "sheet".into(),
            path,
        }))
        .unwrap();
}

/// A binding on `source` through `steps` (`(id, params)`).
fn bind(source: Source, asset: Option<&str>, steps: &[(&str, Value)]) -> Binding {
    let mut binding = Binding::new(source);
    binding.asset = asset.map(str::to_owned);
    for (id, params) in steps {
        let mut step = TransformStep::new(*id);
        step.params = fields(params.clone());
        binding.transform.push(step);
    }
    binding
}

fn item(key: &str) -> Source {
    Source::Item(ItemRef::Key(key.to_owned()))
}

fn characters() -> Source {
    Source::Items {
        kind: "character".into(),
        filter: Map::new(),
    }
}

fn none() -> BTreeMap<String, Binding> {
    BTreeMap::new()
}

fn resolve(t: &Transforms, p: &Project, binding: &Binding) -> Result<ModelSlice, PanelError> {
    t.resolve(&p.store, binding, &ViewState::default(), &none())
}

fn one(slice: ModelSlice) -> SliceItem {
    match slice {
        ModelSlice::Item { item } => item,
        other => panic!("{other:?}"),
    }
}

fn many(slice: ModelSlice) -> Vec<SliceItem> {
    match slice {
        ModelSlice::Collection { items } => items,
        other => panic!("{other:?}"),
    }
}

fn record(p: &Project, key: &str) -> ItemRecord {
    p.store
        .backend()
        .load_item(&ItemKey::parse(key).unwrap())
        .unwrap()
        .unwrap()
}

fn set_age(p: &Project, id: &str, age: i64) {
    p.store
        .apply(env(Mutation::SetField {
            item: format!("character/{id}"),
            path: "/age".into(),
            value: json!(age),
        }))
        .unwrap();
}

#[test]
fn tabulate_makes_a_derived_table_that_recomputes_when_an_input_changes() {
    let p = project();
    create(
        &p.store,
        "character",
        "mira",
        json!({"name": "Mira", "age": 30}),
    )
    .unwrap();
    create(
        &p.store,
        "character",
        "tomas",
        json!({"name": "Tomas", "age": 41}),
    )
    .unwrap();
    let t = Transforms::default();
    let by_hand = bind(
        characters(),
        None,
        &[("tf.tabulate", json!({"columns": ["name", "age"]}))],
    );
    let table = one(resolve(&t, &p, &by_hand).unwrap());
    assert!(table.derived);
    assert!(!table.pending);
    assert_eq!(table.kind, "derived_tabulate");
    assert_eq!(table.fields["columns"], json!(["name", "age"]));
    assert_eq!(table.fields["rows"], json!([["Mira", 30], ["Tomas", 41]]));
    assert_eq!(table.refs["derived_from"].len(), 2);
    let stored = record(&p, &table.key);
    let derivation = stored.derivation.unwrap();
    assert_eq!(derivation.transform, "tf.tabulate");
    assert_eq!(
        derivation
            .inputs
            .iter()
            .map(|i| (i.item.to_string(), i.version))
            .collect::<Vec<_>>(),
        [
            ("character/mira".to_owned(), 1),
            ("character/tomas".to_owned(), 1)
        ]
    );
    assert_eq!(derivation.config["columns"], json!(["name", "age"]));
    assert_eq!(stored.provenance.unwrap().created_by, Some(Actor::System));
    // Nothing changed: resolving again writes nothing.
    let again = one(resolve(&t, &p, &by_hand).unwrap());
    assert_eq!(again.version, table.version);
    assert_eq!(
        t.freshness(&p.store, &by_hand, &ViewState::default(), &none())
            .unwrap(),
        [("tf.tabulate".to_owned(), Freshness::Fresh)]
    );
    // An input moves on: the table is stale, and resolving recomputes it.
    set_age(&p, "mira", 31);
    assert_eq!(
        resolve_state(&t, &p, &by_hand),
        Freshness::Stale,
        "inputs moved on"
    );
    let fresh = one(resolve(&t, &p, &by_hand).unwrap());
    assert_eq!(fresh.key, table.key);
    assert_eq!(fresh.version, table.version + 1);
    assert_eq!(fresh.fields["rows"][0], json!(["Mira", 31]));
    // So does a new member of the collection.
    create(
        &p.store,
        "character",
        "ana",
        json!({"name": "Ana", "age": 5}),
    )
    .unwrap();
    let grown = one(resolve(&t, &p, &by_hand).unwrap());
    assert_eq!(grown.key, table.key);
    assert_eq!(grown.fields["rows"].as_array().unwrap().len(), 3);
    // Columns not given come from the kind's schema.
    let inferred = bind(characters(), None, &[("tf.tabulate", json!({}))]);
    let table = one(resolve(&t, &p, &inferred).unwrap());
    assert_eq!(
        table.fields["columns"],
        json!(["age", "name", "role", "score", "town"])
    );
    // Bad columns are refused.
    let bad = bind(
        characters(),
        None,
        &[("tf.tabulate", json!({"columns": 3}))],
    );
    let error = resolve(&t, &p, &bad).unwrap_err();
    assert_eq!(error.code, ErrorCode::BindingUnresolvable);
}

/// How fresh the (only) step of `binding` is.
fn resolve_state(t: &Transforms, p: &Project, binding: &Binding) -> Freshness {
    t.freshness(&p.store, binding, &ViewState::default(), &none())
        .unwrap()
        .remove(0)
        .1
}

#[test]
fn tabulate_without_a_schema_lists_the_fields_the_items_have() {
    let store = memory();
    for (id, fields) in [("a", json!({"x": 1})), ("b", json!({"y": 2}))] {
        let mut definition = crate::kind::KindDef::new(
            crate::kind::KindId::new(&format!("free_{id}")).unwrap(),
            "Free",
        );
        definition.fields = None;
        crate::testing::Seed::save_kind(store.backend(), &definition).unwrap();
        create(&store, &format!("free_{id}"), id, fields).unwrap();
    }
    let rows = Source::Items {
        kind: "free_a".into(),
        filter: Map::new(),
    };
    let t = Transforms::default();
    let slice = t
        .resolve(
            &store,
            &bind(rows, None, &[("tf.tabulate", json!({}))]),
            &ViewState::default(),
            &none(),
        )
        .unwrap();
    assert_eq!(one(slice).fields["columns"], json!(["x"]));
    // A table of nothing is a table with no rows.
    let empty = Source::Items {
        kind: "free_b".into(),
        filter: fields(json!({"y": 99})),
    };
    let slice = t
        .resolve(
            &store,
            &bind(empty, None, &[("tf.tabulate", json!({}))]),
            &ViewState::default(),
            &none(),
        )
        .unwrap();
    assert_eq!(one(slice).fields["rows"], json!([]));
}

#[test]
fn series_extract_pairs_two_numeric_fields_in_order() {
    let p = project();
    for (id, age, town) in [("a", 30, "9"), ("b", 10, "3"), ("c", 20, "x")] {
        create(
            &p.store,
            "character",
            id,
            json!({"name": id, "age": age, "town": town}),
        )
        .unwrap();
    }
    p.store
        .apply(env(Mutation::SetField {
            item: "character/a".into(),
            path: "/score".into(),
            value: json!(1.5),
        }))
        .unwrap();
    create(&p.store, "character", "d", json!({"name": "d"})).unwrap();
    let t = Transforms::default();
    let series = bind(
        characters(),
        None,
        &[("tf.series_extract", json!({"x": "age", "y": "age"}))],
    );
    let out = one(resolve(&t, &p, &series).unwrap());
    assert_eq!(out.kind, "derived_series_extract");
    assert_eq!(
        out.fields["points"],
        json!([[10.0, 10.0], [20.0, 20.0], [30.0, 30.0]])
    );
    let scored = bind(
        characters(),
        None,
        &[("tf.series_extract", json!({"x": "age", "y": "score"}))],
    );
    let out = one(resolve(&t, &p, &scored).unwrap());
    assert_eq!(out.fields["points"], json!([[30.0, 1.5]]));
    let missing = bind(
        characters(),
        None,
        &[("tf.series_extract", json!({"x": "age"}))],
    );
    let error = resolve(&t, &p, &missing).unwrap_err();
    assert!(error.message.contains("\"y\""), "{error:?}");
    let missing = bind(
        characters(),
        None,
        &[("tf.series_extract", json!({"y": "age"}))],
    );
    let error = resolve(&t, &p, &missing).unwrap_err();
    assert!(error.message.contains("\"x\""), "{error:?}");
}

#[test]
fn thumbnail_shrinks_a_picture_into_an_image_part() {
    let p = project();
    sheet(&p, "mira", 40, 20);
    let t = Transforms::default();
    let by_slot = bind(
        item("character/mira"),
        Some("sheet"),
        &[("tf.thumbnail", json!({"size": 10}))],
    );
    let thumb = one(resolve(&t, &p, &by_slot).unwrap());
    assert_eq!(thumb.kind, "derived_thumbnail");
    assert!(thumb.derived);
    assert_eq!(thumb.fields["width"], 10);
    assert_eq!(thumb.fields["height"], 5);
    let part = thumb.first_part("image").unwrap();
    assert_eq!(part.mime.as_deref(), Some("image/png"));
    let stored = record(&p, &thumb.key);
    let bytes = std::fs::read(p.root().join(stored.parts[0].path.as_str())).unwrap();
    assert_eq!(image::load_from_memory(&bytes).unwrap().width(), 10);
    assert_eq!(stored.refs[0].key().to_string(), "character/mira");
    // The item as a whole works too, and the default size is 64.
    let whole = bind(item("character/mira"), None, &[("tf.thumbnail", json!({}))]);
    let small = one(resolve(&t, &p, &whole).unwrap());
    assert_eq!(small.fields["width"], 40);
    // A different size is a different derivation of the same question.
    let bigger = one(resolve(&t, &p, &by_slot).unwrap());
    assert_eq!(bigger.key, thumb.key);
    let resized = bind(
        item("character/mira"),
        Some("sheet"),
        &[("tf.thumbnail", json!({"size": 20}))],
    );
    let resized = one(resolve(&t, &p, &resized).unwrap());
    assert_eq!(resized.key, thumb.key);
    assert_eq!(resized.fields["width"], 20);
    assert_eq!(resized.version, thumb.version + 1);
}

#[test]
fn thumbnail_of_a_missing_or_broken_picture_says_so() {
    let p = project();
    character(&p.store, "mira", "Mira");
    let t = Transforms::default();
    let step = [("tf.thumbnail", json!({}))];
    // No picture on the item: the item is not an image.
    let error = resolve(&t, &p, &bind(item("character/mira"), None, &step)).unwrap_err();
    assert_eq!(error.code, ErrorCode::ShapeMismatch);
    // A picture that is not one.
    p.file("art/mira.png", b"not a picture");
    p.store
        .apply(env(Mutation::SetAsset {
            item: "character/mira".into(),
            slot: "extras".into(),
            path: "art/mira.png".into(),
        }))
        .unwrap();
    sheet(&p, "tomas", 4, 4);
    p.file("art/tomas.png", b"not a picture");
    let error = resolve(&t, &p, &bind(item("character/tomas"), Some("sheet"), &step)).unwrap_err();
    assert!(error.message.contains("picture"), "{error:?}");
    // Two items at once: it takes one.
    let both = Source::Items {
        kind: "character".into(),
        filter: Map::new(),
    };
    let error = resolve(&t, &p, &bind(both, None, &step)).unwrap_err();
    assert_eq!(error.code, ErrorCode::ShapeMismatch);
}

#[test]
fn sprite_frames_split_makes_a_gallery_of_frames() {
    let p = project();
    sheet(&p, "hero", 8, 4);
    let t = Transforms::default();
    let grid = bind(
        item("character/hero"),
        Some("sheet"),
        &[("tf.sprite_frames_split", json!({"cols": 4, "rows": 2}))],
    );
    let frames = many(resolve(&t, &p, &grid).unwrap());
    assert_eq!(frames.len(), 8);
    assert!(frames.iter().all(|f| f.derived));
    assert_eq!(frames[0].kind, "derived_sprite_frames_split");
    assert_eq!(frames[5].fields["index"], 5);
    assert_eq!(frames[5].fields["x"], 2);
    assert_eq!(frames[5].fields["y"], 2);
    let bytes = std::fs::read(
        p.root()
            .join(record(&p, &frames[5].key).parts[0].path.as_str()),
    )
    .unwrap();
    let frame = image::load_from_memory(&bytes).unwrap().to_rgba8();
    assert_eq!(frame.dimensions(), (2, 2));
    assert_eq!(frame.get_pixel(0, 0).0, [20, 20, 0, 255]);
    // By frame size instead.
    let sized = bind(
        item("character/hero"),
        Some("sheet"),
        &[(
            "tf.sprite_frames_split",
            json!({"frame_width": 4, "frame_height": 4}),
        )],
    );
    let halves = many(resolve(&t, &p, &sized).unwrap());
    assert_eq!(halves.len(), 2);
    // The gallery shrank: the frames left over are gone.
    assert_eq!(
        p.store
            .backend()
            .load_items(&crate::kind::KindId::new("derived_sprite_frames_split").unwrap())
            .unwrap()
            .len(),
        2
    );
    // A sheet that carries its own index.
    p.store
        .apply(env(Mutation::SetField {
            item: "character/hero".into(),
            path: "/frames".into(),
            value: json!([{"x": 0, "y": 0, "w": 3, "h": 2}, {"x": 5, "y": 2, "w": 3, "h": 2}]),
        }))
        .ok();
    let mut hero = record(&p, "character/hero");
    hero.fields.insert(
        "frames".into(),
        json!([{"x": 0, "y": 0, "w": 3, "h": 2}, {"x": 5, "y": 2, "w": 3, "h": 2}]),
    );
    p.store
        .apply_record(hero, Actor::User, Origin::Panel { id: "p".into() }, None)
        .unwrap();
    let indexed = bind(
        item("character/hero"),
        Some("sheet"),
        &[("tf.sprite_frames_split", json!({}))],
    );
    let two = many(resolve(&t, &p, &indexed).unwrap());
    assert_eq!(two.len(), 2);
    assert_eq!(two[1].fields["x"], 5);
}

#[test]
fn sprite_frames_that_do_not_fit_are_refused() {
    let p = project();
    sheet(&p, "hero", 8, 4);
    let t = Transforms::default();
    let step = |params: Value| {
        bind(
            item("character/hero"),
            Some("sheet"),
            &[("tf.sprite_frames_split", params)],
        )
    };
    let nothing = resolve(&t, &p, &step(json!({}))).unwrap_err();
    assert!(nothing.message.contains("frame_width"), "{nothing:?}");
    let too_many = resolve(&t, &p, &step(json!({"cols": 20, "rows": 1}))).unwrap_err();
    assert!(too_many.message.contains("don't fit"), "{too_many:?}");
    // An index with a frame outside the sheet, or none at all.
    let mut hero = record(&p, "character/hero");
    for frames in [
        json!([{"x": 7, "y": 0, "w": 3, "h": 2}]),
        json!([]),
        json!([{}]),
    ] {
        hero.fields.insert("frames".into(), frames);
        p.store
            .apply_record(
                hero.clone(),
                Actor::User,
                Origin::Panel { id: "p".into() },
                None,
            )
            .unwrap();
        let error = resolve(&t, &p, &step(json!({}))).unwrap_err();
        assert!(error.message.contains("don't fit"), "{error:?}");
        hero = record(&p, "character/hero");
    }
}

#[test]
fn steps_chain_and_each_is_typed_against_the_catalog() {
    let p = project();
    sheet(&p, "hero", 8, 4);
    let t = Transforms::default();
    // A thumbnail's picture goes on to be cut up.
    let chain = bind(
        item("character/hero"),
        Some("sheet"),
        &[
            ("tf.thumbnail", json!({"size": 4})),
            ("tf.sprite_frames_split", json!({"cols": 2, "rows": 1})),
        ],
    );
    assert_eq!(
        t.freshness(&p.store, &chain, &ViewState::default(), &none())
            .unwrap(),
        [("tf.thumbnail".to_owned(), Freshness::Absent)]
    );
    let frames = many(resolve(&t, &p, &chain).unwrap());
    assert_eq!(frames.len(), 2);
    assert_eq!(
        t.freshness(&p.store, &chain, &ViewState::default(), &none())
            .unwrap()
            .iter()
            .map(|(_, f)| f.clone())
            .collect::<Vec<_>>(),
        [Freshness::Fresh, Freshness::Fresh]
    );
    // A table is not a picture.
    let wrong = bind(
        characters(),
        None,
        &[("tf.tabulate", json!({})), ("tf.thumbnail", json!({}))],
    );
    let error = resolve(&t, &p, &wrong).unwrap_err();
    assert_eq!(error.code, ErrorCode::ShapeMismatch);
    assert!(error.expected.as_deref().unwrap().contains("asset"));
    // Many items are not a picture either, and the error offers what takes them.
    let items = bind(characters(), None, &[("tf.ocr", json!({}))]);
    let error = resolve(&t, &p, &items).unwrap_err();
    assert_eq!(error.code, ErrorCode::ShapeMismatch);
    assert!(error.suggestions.contains(&"tf.tabulate".to_owned()));
    // An unknown transform has near matches.
    let typo = bind(characters(), None, &[("tf.tabulat", json!({}))]);
    let error = resolve(&t, &p, &typo).unwrap_err();
    assert!(error.suggestions.contains(&"tf.tabulate".to_owned()));
    // In the catalog, but with nothing to run it.
    let mut catalog = Catalog::builtin();
    catalog.add_transforms(vec![TransformSpec {
        id: "tf.ghost".into(),
        summary: "Nothing".into(),
        input: Shape::Any,
        output: Shape::Any,
        heavy: false,
        params: json!({"type": "object"}),
    }]);
    let ghost = Transforms::new(catalog);
    let error = resolve(
        &ghost,
        &p,
        &bind(characters(), None, &[("tf.ghost", json!({}))]),
    )
    .unwrap_err();
    assert!(error.message.contains("no implementation"), "{error:?}");
    // Without an engine, a binding with steps is pending.
    assert_eq!(
        p.store
            .resolve(&chain, &ViewState::default(), &none())
            .unwrap(),
        ModelSlice::Pending
    );
    assert!(t.ids().contains(&"tf.ocr".to_owned()));
}

#[test]
fn an_empty_selection_or_a_pending_source_runs_no_step() {
    let p = project();
    let t = Transforms::default();
    let nothing = bind(
        Source::Item(ItemRef::Selection("picked".into())),
        None,
        &[("tf.thumbnail", json!({}))],
    );
    assert!(matches!(
        resolve(&t, &p, &nothing).unwrap(),
        ModelSlice::Empty { .. }
    ));
    assert_eq!(
        t.freshness(&p.store, &nothing, &ViewState::default(), &none())
            .unwrap(),
        []
    );
    // A field is no input.
    let field = bind(
        Source::Field {
            item: ItemRef::Key("character/x".into()),
            path: "/a".into(),
        },
        None,
        &[("tf.tabulate", json!({}))],
    );
    assert!(resolve(&t, &p, &field).is_err());
    // A slice that no step reads from.
    let slice = ModelSlice::Value { value: json!(1) };
    let base = bind(characters(), None, &[]);
    let catalog = crate::kind::KindCatalog::core();
    let steps = [TransformStep::new("tf.tabulate")];
    let error = t
        .apply(&p.store, &catalog, &base, slice, &steps)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ShapeMismatch);
    assert!(error.actual.as_deref().unwrap().is_empty());
    // A slice naming an item that is gone.
    let gone = ModelSlice::Item {
        item: SliceItem::new("character", "ghost"),
    };
    let error = t
        .apply(&p.store, &catalog, &base, gone, &steps)
        .unwrap_err();
    assert!(error.message.contains("no item"), "{error:?}");
    let bad = ModelSlice::Item {
        item: SliceItem::new("Bad Kind", "ghost"),
    };
    assert!(t.apply(&p.store, &catalog, &base, bad, &steps).is_err());
}

fn ocr_binding() -> Binding {
    bind(
        item("character/mira"),
        Some("sheet"),
        &[("tf.ocr", json!({}))],
    )
}

fn text(words: &str) -> Output {
    Output {
        items: vec![OutputItem {
            fields: fields(json!({"text": words})),
            files: vec![],
        }],
    }
}

#[test]
fn a_heavy_transform_is_pending_until_its_item_lands_and_never_runs_unasked() {
    let p = project();
    sheet(&p, "mira", 4, 4);
    let runner = Arc::new(FakeRunner::new());
    let t = Transforms::default().with_runner(runner.clone());
    let binding = ocr_binding();
    let view = ViewState::default();
    // Resolving never starts the work.
    assert_eq!(resolve(&t, &p, &binding).unwrap(), ModelSlice::Pending);
    assert!(runner.requests().is_empty());
    assert_eq!(resolve_state(&t, &p, &binding), Freshness::Absent);
    // A refresh starts it.
    let jobs = t.refresh(&p.store, &binding, &view, &none()).unwrap();
    assert_eq!(jobs, [JobId(1)]);
    assert_eq!(jobs[0].to_string(), "job-1");
    let request = &runner.requests()[0];
    assert_eq!(request.transform, "tf.ocr");
    assert_eq!(request.inputs[0].key().to_string(), "character/mira");
    assert_eq!(request.slot.as_deref(), Some("sheet"));
    assert_eq!(resolve(&t, &p, &binding).unwrap(), ModelSlice::Pending);
    assert_eq!(resolve_state(&t, &p, &binding), Freshness::Running);
    // Asking again while it runs starts nothing more.
    assert!(
        t.refresh(&p.store, &binding, &view, &none())
            .unwrap()
            .is_empty()
    );
    assert_eq!(runner.requests().len(), 1);
    // The job ends: the derived item lands.
    runner.finish(JobId(1), Ok(text("hello")));
    runner.finish(JobId(1), Ok(text("ignored")));
    runner.finish(JobId(99), Ok(text("ignored")));
    let landed = one(resolve(&t, &p, &binding).unwrap());
    assert_eq!(landed.kind, "derived_ocr");
    assert_eq!(landed.fields["text"], "hello");
    assert!(landed.derived && !landed.pending);
    assert_eq!(resolve_state(&t, &p, &binding), Freshness::Fresh);
    assert_eq!(
        record(&p, &landed.key).provenance.unwrap().created_by,
        Some(Actor::System)
    );
    // The picture changes: stale, shown as it was, and still not run.
    p.file("art/mira.png", &png_bytes(5, 5));
    p.store
        .apply(env(Mutation::SetAsset {
            item: "character/mira".into(),
            slot: "sheet".into(),
            path: "art/mira.png".into(),
        }))
        .unwrap();
    assert_eq!(resolve_state(&t, &p, &binding), Freshness::Stale);
    let old = one(resolve(&t, &p, &binding).unwrap());
    assert_eq!(old.fields["text"], "hello");
    assert!(!old.pending);
    assert_eq!(runner.requests().len(), 1);
    // Refreshing marks the old item pending until the new one lands.
    let jobs = t.refresh(&p.store, &binding, &view, &none()).unwrap();
    assert_eq!(jobs, [JobId(2)]);
    assert!(one(resolve(&t, &p, &binding).unwrap()).pending);
    runner.finish(JobId(2), Ok(text("world")));
    let renewed = one(resolve(&t, &p, &binding).unwrap());
    assert_eq!(renewed.fields["text"], "world");
    assert_eq!(renewed.version, landed.version + 1);
}

#[test]
fn a_heavy_job_that_fails_says_so_until_refreshed() {
    let p = project();
    sheet(&p, "mira", 4, 4);
    let runner = Arc::new(FakeRunner::new());
    let t = Transforms::default().with_runner(runner.clone());
    let binding = ocr_binding();
    let view = ViewState::default();
    t.refresh(&p.store, &binding, &view, &none()).unwrap();
    runner.finish(JobId(1), Err("the model refused".into()));
    assert_eq!(
        resolve_state(&t, &p, &binding),
        Freshness::Failed("the model refused".into())
    );
    let error = resolve(&t, &p, &binding).unwrap_err();
    assert!(error.message.contains("refused"), "{error:?}");
    // An output that cannot be saved (a file in no slot) fails the same way.
    t.refresh(&p.store, &binding, &view, &none()).unwrap();
    let stray = Output {
        items: vec![OutputItem {
            fields: Map::new(),
            files: vec![OutputFile {
                slot: "nowhere".into(),
                name: "a.png".into(),
                bytes: png_bytes(1, 1),
            }],
        }],
    };
    runner.finish(JobId(2), Ok(stray));
    assert!(matches!(
        resolve_state(&t, &p, &binding),
        Freshness::Failed(_)
    ));
    // A runner that will not start leaves the step as it was.
    runner.refuse(Some("no capacity"));
    let error = t.refresh(&p.store, &binding, &view, &none()).unwrap_err();
    assert!(error.message.contains("no capacity"), "{error:?}");
    assert_eq!(resolve_state(&t, &p, &binding), Freshness::Absent);
    // Retrying after a failure works.
    runner.refuse(None);
    assert_eq!(
        t.refresh(&p.store, &binding, &view, &none()).unwrap(),
        [JobId(3)]
    );
    runner.finish(JobId(3), Ok(text("finally")));
    assert_eq!(
        one(resolve(&t, &p, &binding).unwrap()).fields["text"],
        "finally"
    );
    // Without a runner there is nothing to start it.
    let bare = Transforms::default();
    let error = bare
        .refresh(
            &p.store,
            &bind(
                item("character/mira"),
                Some("sheet"),
                &[("tf.image_regions", json!({}))],
            ),
            &view,
            &none(),
        )
        .unwrap_err();
    assert!(error.message.contains("no runner"), "{error:?}");
}

/// The derived target and request of the OCR step over mira's sheet.
fn ocr_target(t: &Transforms, p: &Project) -> (super::derive::Target, HeavyRequest) {
    let mira = record(p, "character/mira");
    let transform = t.registry.get("tf.ocr").unwrap();
    let anchor = format!("{}#sheet", mira.key());
    let target = super::derive::Target::new(
        &p.store,
        transform,
        &anchor,
        std::slice::from_ref(&mira),
        &Map::new(),
    )
    .unwrap();
    let request = HeavyRequest {
        transform: "tf.ocr".into(),
        inputs: vec![mira],
        config: Map::new(),
        slot: Some("sheet".into()),
    };
    (target, request)
}

/// The OCR step's derived item, when there is one.
fn ocr_record(t: &Transforms, p: &Project) -> Option<ItemRecord> {
    let (target, _) = ocr_target(t, p);
    target.existing().unwrap().pop()
}

#[test]
fn two_refreshes_that_both_saw_the_step_idle_start_one_job() {
    let p = project();
    sheet(&p, "mira", 4, 4);
    let runner = Arc::new(FakeRunner::new());
    let t = Transforms::default().with_runner(runner.clone());
    // Both refreshes read the step as absent before either started it.
    let (target, request) = ocr_target(&t, &p);
    let first = t.start(&target, request.clone(), Vec::new()).unwrap();
    assert!(matches!(first, super::chain::Heavy::Started(JobId(1), _)));
    let second = t.start(&target, request, Vec::new()).unwrap();
    assert!(matches!(second, super::chain::Heavy::Waiting(_)));
    assert_eq!(runner.requests().len(), 1);
}

#[test]
fn a_heavy_job_whose_answer_never_comes_does_not_wedge_its_step() {
    let p = project();
    sheet(&p, "mira", 4, 4);
    let runner = Arc::new(FakeRunner::new());
    let t = Transforms::default().with_runner(runner.clone());
    let binding = ocr_binding();
    let view = ViewState::default();
    t.refresh(&p.store, &binding, &view, &none()).unwrap();
    assert_eq!(resolve_state(&t, &p, &binding), Freshness::Running);
    // The runner lost the job: its completion is dropped unanswered.
    runner.forget(JobId(1));
    assert!(matches!(
        resolve_state(&t, &p, &binding),
        Freshness::Failed(message) if message.contains("without")
    ));
    assert_eq!(
        t.refresh(&p.store, &binding, &view, &none()).unwrap(),
        [JobId(2)]
    );
    runner.finish(JobId(2), Ok(text("back")));
    assert_eq!(ocr_record(&t, &p).unwrap().fields["text"], "back");
}

#[test]
fn a_heavy_job_that_runs_past_its_time_can_be_started_again() {
    let p = project();
    sheet(&p, "mira", 4, 4);
    let runner = Arc::new(FakeRunner::new());
    let t = Transforms::default()
        .with_runner(runner.clone())
        .with_timeout(std::time::Duration::ZERO);
    let binding = ocr_binding();
    let view = ViewState::default();
    assert_eq!(
        t.refresh(&p.store, &binding, &view, &none()).unwrap(),
        [JobId(1)]
    );
    // Out of time at once: no longer running, so a refresh starts it again.
    assert_eq!(resolve_state(&t, &p, &binding), Freshness::Absent);
    assert_eq!(
        t.refresh(&p.store, &binding, &view, &none()).unwrap(),
        [JobId(2)]
    );
    assert_eq!(
        t.refresh(&p.store, &binding, &view, &none()).unwrap(),
        [JobId(3)]
    );
    // The jobs another took the place of: a late answer is passed over,
    // and one lost fails nothing.
    runner.finish(JobId(1), Ok(text("late")));
    assert!(ocr_record(&t, &p).is_none());
    runner.forget(JobId(2));
    assert!(t.lock().failed.is_empty());
    // The newest one's answer lands.
    runner.finish(JobId(3), Ok(text("on time")));
    assert_eq!(ocr_record(&t, &p).unwrap().fields["text"], "on time");
}

#[test]
fn heavy_transforms_take_their_catalogued_shapes() {
    let p = project();
    sheet(&p, "mira", 4, 4);
    let t = Transforms::default();
    // Audio is not a picture, nor a picture audio.
    let audio = bind(
        item("character/mira"),
        Some("sheet"),
        &[("tf.transcribe", json!({}))],
    );
    assert_eq!(
        resolve(&t, &p, &audio).unwrap_err().code,
        ErrorCode::ShapeMismatch
    );
    let regions = bind(
        item("character/mira"),
        Some("sheet"),
        &[("tf.image_regions", json!({"prompt": "faces"}))],
    );
    assert_eq!(resolve(&t, &p, &regions).unwrap(), ModelSlice::Pending);
    // The heavy transforms do not run in process.
    let transform = &t.registry["tf.ocr"];
    let items: Vec<ItemRecord> = vec![];
    let config = Map::new();
    let cx = Context {
        items: &items,
        config: &config,
        slot: None,
        catalog: &crate::kind::KindCatalog::core(),
        backend: p.store.backend(),
    };
    let error = transform.run(&cx).unwrap_err();
    assert!(error.to_string().contains("background"));
    assert_eq!(PanelError::from(error).code, ErrorCode::BindingUnresolvable);
}

#[test]
fn derived_items_refuse_authored_edits() {
    let p = project();
    create(
        &p.store,
        "character",
        "mira",
        json!({"name": "Mira", "age": 3}),
    )
    .unwrap();
    let t = Transforms::default();
    let table = one(resolve(
        &t,
        &p,
        &bind(characters(), None, &[("tf.tabulate", json!({}))]),
    )
    .unwrap());
    for actor in [Actor::User, crate::fixture_tests::agent("run1")] {
        let edit = Envelope::new(
            Mutation::SetField {
                item: table.key.clone(),
                path: "/rows".into(),
                value: json!([]),
            },
            actor,
            Origin::Panel { id: "p".into() },
        );
        let refused = p.store.apply(edit).unwrap_err();
        assert_eq!(refused.code(), ErrorCode::MutationNotPermitted);
        assert!(refused.to_string().contains("derived"), "{refused}");
    }
    // Discarding one is allowed: it is computed again when next asked for.
    p.store
        .apply(env(Mutation::DeleteItem {
            item: table.key.clone(),
        }))
        .unwrap();
    let back = one(resolve(
        &t,
        &p,
        &bind(characters(), None, &[("tf.tabulate", json!({}))]),
    )
    .unwrap());
    assert_eq!(back.key, table.key);
}

#[test]
fn a_store_without_a_project_folder_keeps_pictures_in_its_blob_cache() {
    let store = memory();
    let bytes = png_bytes(6, 6);
    let sha = leviath_core::mime::sha256_hex(&bytes);
    let path = store.backend().put_blob(&sha, &bytes).unwrap();
    let mut mira = ItemRecord::new(
        crate::kind::KindId::new("character").unwrap(),
        crate::ids::ItemId("mira".into()),
    );
    mira.fields = fields(json!({"name": "Mira"}));
    mira.parts.push(crate::item::PartRef::detect(
        "sheet",
        path,
        bytes,
        &leviath_core::mime::MimeRegistry::builtin(),
    ));
    store
        .apply_record(mira, Actor::User, Origin::System, None)
        .unwrap();
    let t = Transforms::default();
    let thumb = t
        .resolve(
            &store,
            &bind(
                item("character/mira"),
                Some("sheet"),
                &[("tf.thumbnail", json!({"size": 3}))],
            ),
            &ViewState::default(),
            &none(),
        )
        .unwrap();
    assert_eq!(one(thumb).fields["width"], 3);
    // A part whose bytes are gone can't be read.
    let mut lost = store
        .backend()
        .load_item(&ItemKey::parse("character/mira").unwrap())
        .unwrap()
        .unwrap();
    lost.parts[0].blob.sha256 = "0".repeat(64);
    store
        .apply_record(lost, Actor::User, Origin::System, None)
        .unwrap();
    let error = t
        .resolve(
            &store,
            &bind(
                item("character/mira"),
                Some("sheet"),
                &[("tf.thumbnail", json!({"size": 3}))],
            ),
            &ViewState::default(),
            &none(),
        )
        .unwrap_err();
    assert!(error.message.contains("can't be read"), "{error:?}");
}

/// A transform that makes what it is told.
struct Custom {
    id: &'static str,
    items: usize,
}

impl Transform for Custom {
    fn id(&self) -> &str {
        self.id
    }
    fn run(&self, _cx: &Context<'_>) -> Result<Output, TransformError> {
        Ok(Output {
            items: vec![OutputItem::default(); self.items],
        })
    }
}

#[test]
fn custom_transforms_register_by_id_and_odd_ones_are_refused_cleanly() {
    let p = project();
    create(&p.store, "character", "mira", json!({"name": "Mira"})).unwrap();
    let mut catalog = Catalog::builtin();
    for id in ["tf.nothing", "tf.Odd!"] {
        catalog.add_transforms(vec![TransformSpec {
            id: id.into(),
            summary: "Custom".into(),
            input: Shape::Any,
            output: Shape::Any,
            heavy: false,
            params: json!({"type": "object"}),
        }]);
    }
    let mut t = Transforms::new(catalog);
    t.register(Arc::new(Custom {
        id: "tf.nothing",
        items: 0,
    }));
    t.register(Arc::new(Custom {
        id: "tf.Odd!",
        items: 1,
    }));
    // One that makes nothing shows nothing.
    let none_made = resolve(
        &t,
        &p,
        &bind(characters(), None, &[("tf.nothing", json!({}))]),
    );
    assert_eq!(none_made.unwrap(), ModelSlice::Pending);
    // An id that can't name a kind is sanitised into one that can.
    let odd = one(resolve(&t, &p, &bind(characters(), None, &[("tf.Odd!", json!({}))])).unwrap());
    assert_eq!(odd.kind, "derived_odd_");
    let wide = "tf.".to_owned() + &"x".repeat(80);
    let mut catalog = Catalog::builtin();
    catalog.add_transforms(vec![TransformSpec {
        id: wide.clone(),
        summary: "Long".into(),
        input: Shape::Any,
        output: Shape::Any,
        heavy: false,
        params: json!({"type": "object"}),
    }]);
    let mut long = Transforms::new(catalog);
    long.register(Arc::new(Custom {
        id: Box::leak(wide.clone().into_boxed_str()),
        items: 1,
    }));
    let error = resolve(
        &long,
        &p,
        &bind(characters(), None, &[(wide.as_str(), json!({}))]),
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::BindingUnresolvable);
}

#[test]
fn a_failing_store_fails_the_binding_not_the_app() {
    let t = Transforms::default();
    let view = ViewState::default();
    let bindings = [
        bind(
            item("character/mira"),
            Some("sheet"),
            &[("tf.thumbnail", json!({}))],
        ),
        bind(
            item("character/mira"),
            Some("sheet"),
            &[(
                "tf.sprite_frames_split",
                json!({"cols": 2, "rows": 2, "x": 1}),
            )],
        ),
        bind(characters(), None, &[("tf.tabulate", json!({}))]),
    ];
    let ops = [
        "load_kinds",
        "write_kind",
        "load_item",
        "write_item",
        "put_blob",
        "load_mime_rows",
    ];
    for binding in &bindings {
        for op in ops {
            // Fail the operation after more and more calls, until the
            // binding gets through: whatever fails, it is refused or
            // answered, never a panic.
            for after in 0.. {
                let p = project();
                sheet(&p, "mira", 4, 4);
                let (backend, store) = faulty(&p);
                backend.fail(op, after);
                let _ = t.freshness(&store, binding, &view, &none());
                if t.resolve(&store, binding, &view, &none()).is_ok() {
                    break;
                }
            }
        }
    }
    // A gallery that shrinks while a frame can't be removed still answers.
    let p = project();
    sheet(&p, "mira", 4, 4);
    let split = |cols: u64| {
        bind(
            item("character/mira"),
            Some("sheet"),
            &[("tf.sprite_frames_split", json!({"cols": cols, "rows": 1}))],
        )
    };
    assert_eq!(many(resolve(&t, &p, &split(4)).unwrap()).len(), 4);
    let (backend, store) = faulty(&p);
    backend.fail("delete_item", 0);
    let shrunk = t.resolve(&store, &split(2), &view, &none()).unwrap();
    assert_eq!(many(shrunk).len(), 4);
}

#[test]
fn local_transforms_refuse_what_they_cannot_read() {
    let p = project();
    sheet(&p, "mira", 4, 4);
    character(&p.store, "tomas", "Tomas");
    let t = Transforms::default();
    let mira = record(&p, "character/mira");
    let tomas = record(&p, "character/tomas");
    let catalog = crate::kind::KindCatalog::core();
    let config = Map::new();
    let run = |id: &str, items: &[ItemRecord], slot: Option<&str>| {
        let cx = Context {
            items,
            config: &config,
            slot,
            catalog: &catalog,
            backend: p.store.backend(),
        };
        t.registry[id].run(&cx)
    };
    for id in ["tf.thumbnail", "tf.sprite_frames_split"] {
        // No item, two items, an item with no picture, the wrong slot.
        assert!(
            run(id, &[], None)
                .unwrap_err()
                .to_string()
                .contains("takes one item")
        );
        let two = [mira.clone(), mira.clone()];
        assert!(run(id, &two, None).is_err());
        let error = run(id, std::slice::from_ref(&tomas), None).unwrap_err();
        assert!(error.to_string().contains("no image/*"), "{error}");
        let error = run(id, std::slice::from_ref(&mira), Some("extras")).unwrap_err();
        assert!(error.to_string().contains("no image/*"), "{error}");
    }
    // Pictures the encoder can't write fail instead of making a file.
    let wide = DynamicImage::ImageRgb32F(image::Rgb32FImage::new(1, 1));
    let error = local::png(&wide).unwrap_err();
    assert!(error.to_string().contains("picture"), "{error}");
    let members = vec![(json!({}), "a.png".to_owned(), wide)];
    assert!(local::pictures(members).is_err());
    let part = &mira.parts[0];
    let cx = Context {
        items: std::slice::from_ref(&mira),
        config: &config,
        slot: None,
        catalog: &catalog,
        backend: p.store.backend(),
    };
    assert!(!cx.bytes(part).unwrap().is_empty());
}

#[test]
fn refreshing_or_inspecting_a_binding_that_cannot_resolve_says_why() {
    let p = project();
    let t = Transforms::default();
    let view = ViewState::default();
    let gone = bind(
        item("character/ghost"),
        None,
        &[("tf.thumbnail", json!({}))],
    );
    assert!(t.refresh(&p.store, &gone, &view, &none()).is_err());
    assert!(t.freshness(&p.store, &gone, &view, &none()).is_err());
}

#[test]
fn transform_errors_become_panel_errors() {
    for (error, code) in [
        (
            TransformError::Unknown("x".into()),
            ErrorCode::BindingUnresolvable,
        ),
        (TransformError::Input("x".into()), ErrorCode::ShapeMismatch),
        (
            TransformError::Config("x".into()),
            ErrorCode::BindingUnresolvable,
        ),
        (
            TransformError::Failed("x".into()),
            ErrorCode::BindingUnresolvable,
        ),
        (
            TransformError::NoRunner("x".into()),
            ErrorCode::BindingUnresolvable,
        ),
    ] {
        let message = error.to_string();
        let panel = PanelError::from(error);
        assert_eq!(panel.code, code);
        assert_eq!(panel.message, message);
    }
    let refusal = Refusal::rejected(ErrorCode::OutOfScope, "no");
    assert_eq!(
        PanelError::from(TransformError::from(refusal)).code,
        ErrorCode::OutOfScope
    );
    let store = crate::StoreError::NotInitialized;
    assert!(!PanelError::from(store).message.is_empty());
}

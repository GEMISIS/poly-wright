//! Stale working copies: what code rebases by itself, and what it leaves
//! for the resolver.

use base64::Engine;
use panel_spec::raster::Raster;
use panel_spec::slice::{EditLayer, LayerKind, Mutation};
use serde_json::{Value, json};

use super::*;
use crate::fixture_tests::{Project, drawn, env, memory, project};
use crate::testing::Seed;
use crate::working::encode;
use crate::working::tests::png;

const MIRA: &str = "character/mira";
const SHEET: &str = "sheet";
const PATH: &str = "art/mira.png";
const WHITE: [u8; 4] = [255; 4];
const BLUE: [u8; 4] = [0, 0, 255, 255];

/// A white 4 by 4 picture with the pixel `at` blue.
fn dotted(at: [i64; 2]) -> Vec<u8> {
    let mut picture = Raster {
        width: 4,
        height: 4,
        pixels: vec![WHITE; 16],
    };
    picture.put(at, BLUE);
    encode(&picture, b"")
}

/// Change Mira's sheet outside to `bytes`, as the watcher sees it.
fn changed(p: &Project, bytes: &[u8]) {
    p.file(PATH, bytes);
    p.store.check_files();
}

/// Mira's copy after the drawn dot is swapped for a layer of `kind`.
fn only(p: &Project, kind: LayerKind, payload: Value) {
    p.store
        .apply(env(Mutation::RemoveLayer {
            item: MIRA.into(),
            slot: SHEET.into(),
            layer: "s1".into(),
        }))
        .unwrap();
    add(p, "l1", kind, payload);
}

/// Add the layer `id` of `kind` to Mira's copy.
fn add(p: &Project, id: &str, kind: LayerKind, payload: Value) {
    p.store
        .apply(env(Mutation::AddEditLayer {
            item: MIRA.into(),
            slot: SHEET.into(),
            layer: EditLayer {
                id: id.into(),
                kind,
                payload,
                visible: true,
            },
        }))
        .unwrap();
}

/// Why Mira's copy is left open, or a panic when it was settled.
fn open_why(p: &Project) -> String {
    match p.store.settle_stale(MIRA, SHEET) {
        Settled::Open { why, conflict } => {
            assert_eq!(conflict.item, MIRA);
            why
        }
        other => panic!("settled: {other:?}"),
    }
}

#[test]
fn a_copy_that_is_not_stale_is_done() {
    let p = project();
    drawn(&p);
    assert!(p.store.stale_conflict(MIRA, SHEET).is_none());
    assert!(matches!(p.store.settle_stale(MIRA, SHEET), Settled::Done));
    assert!(p.store.stale_conflict("character/nobody", SHEET).is_none());
    assert!(memory().stale_conflict("bad key", SHEET).is_none());
}

#[test]
fn layers_away_from_the_change_move_onto_it_by_themselves() {
    let p = project();
    drawn(&p);
    changed(&p, &dotted([3, 3]));
    let conflict = p.store.stale_conflict(MIRA, SHEET).unwrap();
    assert_eq!(conflict.path, PATH);
    assert_eq!(conflict.layers.len(), 1);
    assert!(conflict.new_sha256.is_some());
    let Settled::Applied(applied) = p.store.settle_stale(MIRA, SHEET) else {
        panic!("not rebased");
    };
    assert!(applied.seq.is_some());
    let shown = p.store.composite(MIRA, SHEET).unwrap();
    assert_eq!(shown.get([0, 0]), Some([255, 0, 0, 255]));
    assert_eq!(shown.get([3, 3]), Some(BLUE));
}

#[test]
fn masks_and_transforms_move_onto_any_change() {
    let p = project();
    drawn(&p);
    only(&p, LayerKind::TransformOp, json!({"op": "flip_h"}));
    add(
        &p,
        "m",
        LayerKind::Mask,
        json!({"region": {"shape": "rect", "x": 0.0, "y": 0.0, "w": 2.0, "h": 2.0}}),
    );
    changed(&p, &png(8, 8, BLUE));
    assert!(matches!(
        p.store.settle_stale(MIRA, SHEET),
        Settled::Applied(_)
    ));
}

#[test]
fn layers_over_the_change_are_left_open() {
    let p = project();
    drawn(&p);
    changed(&p, &dotted([0, 0]));
    assert!(open_why(&p).contains("pixels"));
}

#[test]
fn a_fill_or_a_mixed_transform_is_left_open() {
    let p = project();
    drawn(&p);
    only(
        &p,
        LayerKind::Strokes,
        json!({"ops": [{"op": "fill", "at": [0, 0], "color": "#00ff00"}]}),
    );
    changed(&p, &dotted([3, 3]));
    assert!(open_why(&p).contains("fill"));
    add(&p, "t", LayerKind::TransformOp, json!({"op": "flip_v"}));
    assert!(open_why(&p).contains("transform"));
}

#[test]
fn a_new_size_is_left_open() {
    let p = project();
    drawn(&p);
    changed(&p, &png(8, 8, BLUE));
    assert!(open_why(&p).contains("size"));
}

#[test]
fn a_gone_file_or_a_lost_base_is_left_open() {
    let p = project();
    drawn(&p);
    let key = crate::item::ItemKey::parse(MIRA).unwrap();
    let mut copy = p.store.working_copy(MIRA, SHEET).unwrap().unwrap();
    copy.base_sha256 = "0".repeat(64);
    crate::working::save(Some(p.root()), &key, SHEET, Some(&copy)).unwrap();
    assert!(open_why(&p).contains("no longer kept"));
    std::fs::remove_file(p.root().join(PATH)).unwrap();
    let conflict = p.store.stale_conflict(MIRA, SHEET).unwrap();
    assert_eq!(conflict.new_sha256, None);
    assert!(open_why(&p).contains("gone"));
}

#[test]
fn an_image_layer_counts_where_it_lands() {
    let p = project();
    drawn(&p);
    let picture = base64::engine::general_purpose::STANDARD.encode(png(1, 1, BLUE));
    only(
        &p,
        LayerKind::Image,
        json!({"base64": picture, "x": 0, "y": 0}),
    );
    changed(&p, &dotted([3, 3]));
    assert!(matches!(
        p.store.settle_stale(MIRA, SHEET),
        Settled::Applied(_)
    ));
}

#[test]
fn an_image_layer_whose_picture_is_lost_is_skipped() {
    let p = project();
    drawn(&p);
    let picture = base64::engine::general_purpose::STANDARD.encode(png(1, 1, BLUE));
    only(
        &p,
        LayerKind::Image,
        json!({"base64": picture, "x": 0, "y": 0}),
    );
    let key = crate::item::ItemKey::parse(MIRA).unwrap();
    let mut copy = p.store.working_copy(MIRA, SHEET).unwrap().unwrap();
    copy.layers[0].payload["blob"] = json!("1".repeat(64));
    crate::working::save(Some(p.root()), &key, SHEET, Some(&copy)).unwrap();
    changed(&p, &dotted([0, 0]));
    assert!(matches!(
        p.store.settle_stale(MIRA, SHEET),
        Settled::Applied(_)
    ));
}

#[test]
fn a_rebase_the_store_refuses_is_left_open() {
    let p = project();
    drawn(&p);
    changed(&p, &dotted([3, 3]));
    let key = crate::item::ItemKey::parse(MIRA).unwrap();
    let mut record = p.store.backend().load_item(&key).unwrap().unwrap();
    record.tombstone = Some(crate::item::ItemKey::parse("character/other").unwrap());
    p.store.backend().save_item(&record).unwrap();
    assert!(open_why(&p).contains("merged into"));
}

#[test]
fn a_copy_whose_file_is_no_longer_a_part_is_no_conflict() {
    let p = project();
    drawn(&p);
    assert!(p.store.stale_conflict("character/nobody", SHEET).is_none());
    let key = crate::item::ItemKey::parse(MIRA).unwrap();
    let mut record = p.store.backend().load_item(&key).unwrap().unwrap();
    record.parts.clear();
    p.store.backend().save_item(&record).unwrap();
    assert!(p.store.stale_conflict(MIRA, SHEET).is_none());
}

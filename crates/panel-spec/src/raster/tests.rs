//! Tests for pixels and the composite: each layer kind, in order, and
//! payloads that do not parse changing nothing.

use std::sync::Arc;

use serde_json::json;

use super::*;
use crate::slice::Actor;

const RED: Rgba = [255, 0, 0, 255];
const BLUE: Rgba = [0, 0, 255, 255];
const WHITE: Rgba = [255, 255, 255, 255];

fn layer(id: &str, kind: LayerKind, payload: Value) -> LayerInfo {
    LayerInfo {
        id: id.into(),
        kind,
        actor: Actor::User,
        visible: true,
        payload,
    }
}

fn white(width: u32, height: u32) -> Raster {
    let mut raster = Raster::new(width, height);
    raster.pixels.fill(WHITE);
    raster
}

fn working(layers: Vec<LayerInfo>) -> WorkingInfo {
    WorkingInfo {
        layers,
        ..WorkingInfo::default()
    }
}

fn none(_: &LayerInfo) -> Option<Arc<Raster>> {
    None
}

#[test]
fn rasters_round_trip_bytes_and_stay_on_the_picture() {
    let mut raster = Raster::new(2, 1);
    assert_eq!(raster.rgba(), vec![0; 8]);
    raster.put([1, 0], RED);
    raster.put([-1, 0], RED);
    raster.put([2, 0], RED);
    raster.put([0, 5], RED);
    assert_eq!(raster.get([1, 0]), Some(RED));
    assert_eq!(raster.get([0, -1]), None);
    let back = Raster::from_rgba(2, 1, &raster.rgba()).unwrap();
    assert_eq!(back, raster);
    assert!(Raster::from_rgba(2, 2, &raster.rgba()).is_none());
}

#[test]
fn fills_spread_within_their_tolerance() {
    let mut raster = white(3, 3);
    raster.put([1, 0], [250, 250, 250, 255]);
    raster.put([1, 1], BLUE);
    raster.fill([0, 0], RED, 0);
    assert_eq!(raster.get([1, 0]), Some([250, 250, 250, 255]));
    assert_eq!(raster.get([2, 2]), Some(RED));
    raster.fill([1, 0], RED, 10);
    assert_eq!(raster.get([1, 0]), Some(RED));
    assert_eq!(raster.get([1, 1]), Some(BLUE));
    // Same color, or off the picture: nothing.
    let before = raster.clone();
    raster.fill([0, 0], RED, 0);
    raster.fill([9, 9], BLUE, 0);
    assert_eq!(raster, before);
}

#[test]
fn flips_and_blends() {
    let mut raster = Raster::new(2, 2);
    raster.put([0, 0], RED);
    raster.flip_h();
    assert_eq!(raster.get([1, 0]), Some(RED));
    raster.flip_v();
    assert_eq!(raster.get([1, 1]), Some(RED));
    assert_eq!(blend(CLEAR, CLEAR), CLEAR);
    assert_eq!(blend(RED, WHITE), RED);
    assert_eq!(blend([0, 0, 255, 0], RED), RED);
    let half = blend([0, 0, 0, 128], WHITE);
    assert_eq!(half[3], 255);
    assert!(half[0] > 100 && half[0] < 140);
}

#[test]
fn colors_read_and_write_as_hex() {
    assert_eq!(parse_hex("#ff0000"), Some(RED));
    assert_eq!(parse_hex(" #0000ff80 "), Some([0, 0, 255, 128]));
    assert_eq!(parse_hex("ff0000"), None);
    assert_eq!(parse_hex("#ff00"), None);
    assert_eq!(parse_hex("#gg0000"), None);
    assert_eq!(parse_hex("#00gg00"), None);
    assert_eq!(parse_hex("#0000gg"), None);
    assert_eq!(parse_hex("#ff0000zz"), None);
    assert_eq!(hex(RED), "#ff0000");
    assert_eq!(hex([0, 0, 255, 128]), "#0000ff80");
    assert!(near(RED, [250, 0, 0, 255], 5));
    assert!(!near(RED, BLUE, 5));
}

#[test]
fn lines_join_their_ends() {
    assert_eq!(line_between([0, 0], [0, 0]), vec![[0, 0]]);
    assert_eq!(line_between([0, 0], [3, 0]).len(), 4);
    assert_eq!(line_between([2, 2], [0, 0]), vec![[2, 2], [1, 1], [0, 0]]);
    assert_eq!(line_between([0, 0], [1, 3]).last(), Some(&[1, 3]));
}

#[test]
fn regions_cover_their_pixels() {
    let rect = Region::Rect {
        x: 1.0,
        y: 0.0,
        w: 1.0,
        h: 2.0,
    };
    assert_eq!(
        coverage(&rect, 3, 2).unwrap(),
        vec![false, true, false, false, true, false]
    );
    // Runs alternate unset and set, starting unset; a mask narrower than
    // the picture covers nothing past its edge.
    let mask = Region::Mask {
        width: 2,
        height: 2,
        runs: vec![1, 2],
    };
    assert_eq!(
        coverage(&mask, 3, 2).unwrap(),
        vec![false, true, false, true, false, false]
    );
    assert!(
        coverage(
            &Region::TimeRange {
                start_ms: 0,
                end_ms: 1
            },
            3,
            2
        )
        .is_none()
    );
}

#[test]
fn strokes_paint_erase_and_fill_in_order() {
    let base = white(5, 5);
    let ops = StrokesPayload {
        ops: vec![
            StrokeOp::Set {
                points: vec![[0, 0], [4, 0]],
                color: "#ff0000".into(),
                size: 1,
            },
            StrokeOp::Erase {
                points: vec![[2, 0]],
                size: 1,
            },
            StrokeOp::Set {
                points: vec![[2, 2]],
                color: "#0000ff".into(),
                size: 3,
            },
            StrokeOp::Fill {
                at: [0, 4],
                color: "#00ff00".into(),
                tolerance: 0,
            },
            // Colors that do not parse paint nothing.
            StrokeOp::Set {
                points: vec![[4, 4]],
                color: "red".into(),
                size: 1,
            },
            StrokeOp::Fill {
                at: [4, 4],
                color: "red".into(),
                tolerance: 0,
            },
        ],
    };
    let out = composite(
        &base,
        &working(vec![layer("user-1", LayerKind::Strokes, ops.to_value())]),
        &none,
    );
    assert_eq!(out.get([4, 0]), Some(RED));
    assert_eq!(out.get([2, 0]), Some(CLEAR));
    assert_eq!(out.get([1, 1]), Some(BLUE));
    assert_eq!(out.get([3, 3]), Some(BLUE));
    assert_eq!(out.get([4, 4]), Some([0, 255, 0, 255]));
    // The file is untouched.
    assert_eq!(base, white(5, 5));
}

#[test]
fn stroke_payloads_skip_what_does_not_parse() {
    let payload =
        json!({"ops": [{"op": "set", "points": [[0, 0]], "color": "#ff0000"}, {"op": "teleport"}]});
    let parsed = StrokesPayload::of(&payload);
    assert_eq!(parsed.ops.len(), 1);
    assert!(matches!(&parsed.ops[0], StrokeOp::Set { size: 1, .. }));
    assert_eq!(StrokesPayload::of(&json!(null)), StrokesPayload::default());
    let op: StrokeOp = serde_json::from_value(json!({"op": "erase", "points": []})).unwrap();
    assert_eq!(
        op,
        StrokeOp::Erase {
            points: vec![],
            size: 1
        }
    );
    let fill: StrokeOp =
        serde_json::from_value(json!({"op": "fill", "at": [0, 0], "color": "#fff"})).unwrap();
    assert!(matches!(fill, StrokeOp::Fill { tolerance: 0, .. }));
}

#[test]
fn image_layers_lay_over_inside_their_region() {
    let base = white(4, 1);
    let mut patch = Raster::new(2, 1);
    patch.pixels.fill(BLUE);
    let patch = Arc::new(patch);
    let pixels = |_: &LayerInfo| Some(Arc::clone(&patch));
    let placed = layer(
        "agent-1",
        LayerKind::Image,
        json!({"x": 1, "y": 0, "region": {"shape": "rect", "x": 2.0, "y": 0.0, "w": 2.0, "h": 1.0}}),
    );
    let out = composite(&base, &working(vec![placed]), &pixels);
    assert_eq!(out.pixels, vec![WHITE, WHITE, BLUE, WHITE]);
    // Off the picture, or with no region, it lays where it lands.
    let anywhere = layer("agent-2", LayerKind::Image, json!({"x": 3}));
    let out = composite(&base, &working(vec![anywhere.clone()]), &pixels);
    assert_eq!(out.pixels, vec![WHITE, WHITE, WHITE, BLUE]);
    // No pixels yet, or a payload that does not parse: nothing.
    assert_eq!(composite(&base, &working(vec![anywhere]), &none), base);
    let broken = layer("agent-3", LayerKind::Image, json!({"x": "left"}));
    assert_eq!(composite(&base, &working(vec![broken]), &pixels), base);
}

#[test]
fn masks_undo_the_layers_below_outside_their_region() {
    let base = white(3, 1);
    let paint = layer(
        "user-1",
        LayerKind::Strokes,
        json!({"ops": [{"op": "set", "points": [[0, 0], [2, 0]], "color": "#ff0000"}]}),
    );
    let mask = layer(
        "mask-1",
        LayerKind::Mask,
        json!({"region": {"shape": "rect", "x": 1.0, "y": 0.0, "w": 1.0, "h": 1.0}}),
    );
    let out = composite(&base, &working(vec![paint.clone(), mask]), &none);
    assert_eq!(out.pixels, vec![WHITE, RED, WHITE]);
    // A mask that is not an area, or does not parse, changes nothing.
    let timed = layer(
        "mask-2",
        LayerKind::Mask,
        json!({"region": {"shape": "time_range", "start_ms": 0, "end_ms": 1}}),
    );
    let broken = layer("mask-3", LayerKind::Mask, json!({}));
    let out = composite(&base, &working(vec![paint, timed, broken]), &none);
    assert_eq!(out.pixels, vec![RED, RED, RED]);
}

#[test]
fn transforms_flip_and_hidden_layers_are_skipped() {
    let mut base = white(2, 2);
    base.put([0, 0], RED);
    let flip = |op: &str| layer(op, LayerKind::TransformOp, json!({"op": op}));
    let out = composite(&base, &working(vec![flip("flip_h")]), &none);
    assert_eq!(out.get([1, 0]), Some(RED));
    let out = composite(&base, &working(vec![flip("flip_v")]), &none);
    assert_eq!(out.get([0, 1]), Some(RED));
    let out = composite(
        &base,
        &working(vec![
            flip("spin"),
            layer("t", LayerKind::TransformOp, json!(1)),
        ]),
        &none,
    );
    assert_eq!(out, base);
    let mut hidden = flip("flip_h");
    hidden.visible = false;
    assert_eq!(composite(&base, &working(vec![hidden]), &none), base);
}

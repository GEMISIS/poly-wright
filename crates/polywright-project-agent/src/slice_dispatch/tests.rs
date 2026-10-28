//! Slice-operate-replace: which part a selection is in, and how its
//! replacement is shape-checked and spliced.

use base64::Engine as _;
use panel_spec::slice::Region;
use polywright_context::item::ItemKey;
use polywright_context::stage::{RunDesk, SliceScope};
use polywright_context::testing::Seed;
use serde_json::json;

use super::*;
use crate::context_mcp::Run;
use crate::context_mcp::tests::{Fixture, fixture, png};

fn rect(w: f64, h: f64) -> Region {
    Region::Rect {
        x: 1.0,
        y: 0.0,
        w,
        h,
    }
}

/// The run `f` opens on a desk whose slice is `slice`.
fn run(f: &Fixture, slice: Option<SliceScope>) -> Run {
    f.desk(|desk: &mut RunDesk| desk.slice = slice);
    Run::open(&f.site).unwrap()
}

fn scope(item: &str, slot: Option<&str>, field: Option<&str>, region: Region) -> SliceScope {
    SliceScope {
        item: item.to_owned(),
        slot: slot.map(str::to_owned),
        field: field.map(str::to_owned),
        region,
        halo: None,
    }
}

fn record(f: &Fixture, key: &str) -> ItemRecord {
    let store = Run::open(&f.site).unwrap().store;
    store
        .backend()
        .load_item(&ItemKey::parse(key).unwrap())
        .unwrap()
        .unwrap()
}

fn code(error: PanelError) -> ErrorCode {
    error.code
}

#[test]
fn a_selection_is_in_the_part_its_shape_takes() {
    let f = fixture();
    f.desk(|_| {});
    let catalog = Run::open(&f.site).unwrap().store.catalog().unwrap();
    let mira = record(&f, "character/mira");
    let picked = slice_scope(&mira, &catalog, &rect(1.0, 1.0), Some(0.1)).unwrap();
    assert_eq!(picked.slot.as_deref(), Some("sheet"));
    assert_eq!(picked.halo, Some(0.1));
    let mask = Region::Mask {
        width: 2,
        height: 2,
        runs: vec![0, 4],
    };
    assert!(slice_scope(&mira, &catalog, &mask, None).is_some());
    let mut opening = record(&f, "shot/opening");
    // No picture to select in.
    assert_eq!(slice_scope(&opening, &catalog, &rect(1.0, 1.0), None), None);
    let text = Region::TextRange { start: 0, end: 2 };
    let field = slice_scope(&opening, &catalog, &text, None).unwrap();
    assert_eq!(field.field.as_deref(), Some("/title"));
    let cells = Region::CellRange {
        row0: 0,
        col0: 0,
        row1: 0,
        col1: 0,
    };
    assert_eq!(
        slice_scope(&opening, &catalog, &cells, None),
        None,
        "no rows yet"
    );
    opening.fields.insert("grid".to_owned(), json!([[1]]));
    let grid = slice_scope(&opening, &catalog, &cells, None).unwrap();
    assert_eq!(grid.field.as_deref(), Some("/grid"));
    let time = Region::TimeRange {
        start_ms: 0,
        end_ms: 1,
    };
    assert_eq!(slice_scope(&opening, &catalog, &time, None), None);
    // A kind with no fields has nothing to splice.
    let note = ItemRecord::new(
        polywright_context::kind::KindId::new("ghost").unwrap(),
        polywright_context::ids::ItemId("x".to_owned()),
    );
    assert_eq!(slice_scope(&note, &catalog, &text, None), None);
}

#[test]
fn a_picture_the_size_of_the_selection_becomes_a_masked_layer() {
    let f = fixture();
    let run = run(
        &f,
        Some(scope("character/mira", Some("sheet"), None, rect(1.0, 2.0))),
    );
    let encode = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
    let (mutations, region, note) =
        replacement(&run, &json!({"base64": encode(&png(1, 2))})).unwrap();
    assert_eq!(region, rect(1.0, 2.0));
    assert_eq!(note, "artist replaced this part");
    let Mutation::AddEditLayer { item, slot, layer } = &mutations[0] else {
        panic!("{mutations:?}")
    };
    assert_eq!((item.as_str(), slot.as_str()), ("character/mira", "sheet"));
    assert_eq!(layer.kind, LayerKind::Image);
    assert_eq!(layer.id, "task_1-1");
    assert_eq!(layer.payload["x"], 1);
    assert_eq!(layer.payload["region"]["shape"], "rect");
    // The wrong size, or no picture at all, is a misfit.
    let wrong = replacement(&run, &json!({"base64": encode(&png(2, 2)), "note": "n"}));
    let error = wrong.unwrap_err();
    assert_eq!(error.code, ErrorCode::ShapeMismatch);
    assert_eq!(error.expected.as_deref(), Some("a 1x2 picture"));
    assert_eq!(
        code(replacement(&run, &json!({"base64": "!!"})).unwrap_err()),
        ErrorCode::ShapeMismatch
    );
    let text = encode(b"not a picture");
    assert_eq!(
        code(replacement(&run, &json!({"base64": text})).unwrap_err()),
        ErrorCode::ShapeMismatch
    );
    // A mask's picture is the mask's size, laid at the corner.
    let mask = Region::Mask {
        width: 2,
        height: 2,
        runs: vec![0, 4],
    };
    let run = self::run(&f, Some(scope("character/mira", Some("sheet"), None, mask)));
    let (mutations, _, _) = replacement(&run, &json!({"base64": encode(&png(2, 2))})).unwrap();
    let Mutation::AddEditLayer { layer, .. } = &mutations[0] else {
        panic!()
    };
    assert_eq!(layer.payload["x"], 0);
    // A file selection of a shape no picture takes fits nothing.
    let odd = Region::TextRange { start: 0, end: 1 };
    let run = self::run(&f, Some(scope("character/mira", Some("sheet"), None, odd)));
    let error = replacement(&run, &json!({"base64": encode(&png(1, 1))})).unwrap_err();
    assert_eq!(error.expected.as_deref(), Some("a 0x0 picture"));
}

#[test]
fn text_and_cells_are_spliced_into_their_field_with_a_note_on_the_selection() {
    let f = fixture();
    let text = Region::TextRange { start: 1, end: 3 };
    let run = run(
        &f,
        Some(scope("shot/opening", None, Some("/title"), text.clone())),
    );
    let (mutations, _, note) =
        replacement(&run, &json!({"text": "ver", "note": "tighter"})).unwrap();
    assert_eq!(note, "tighter");
    assert_eq!(
        mutations[0],
        Mutation::SetField {
            item: "shot/opening".to_owned(),
            path: "/title".to_owned(),
            value: json!("Overning"),
        }
    );
    assert_eq!(
        mutations[1],
        Mutation::Annotate {
            item: "shot/opening".to_owned(),
            note: "tighter".to_owned(),
            region: Some(text),
        }
    );
    assert_eq!(
        code(replacement(&run, &json!({"rows": []})).unwrap_err()),
        ErrorCode::ShapeMismatch
    );
    let past = Region::TextRange { start: 3, end: 40 };
    let run = self::run(&f, Some(scope("shot/opening", None, Some("/title"), past)));
    assert_eq!(
        code(replacement(&run, &json!({"text": "x"})).unwrap_err()),
        ErrorCode::ShapeMismatch
    );
    // Cells: the same rows and columns, the rest kept.
    let store = Run::open(&f.site).unwrap().store;
    let mut opening = record(&f, "shot/opening");
    opening
        .fields
        .insert("grid".to_owned(), json!([[1, 2, 3], [4, 5]]));
    store.backend().save_item(&opening).unwrap();
    let cells = Region::CellRange {
        row0: 0,
        col0: 1,
        row1: 1,
        col1: 2,
    };
    let run = self::run(
        &f,
        Some(scope("shot/opening", None, Some("/grid"), cells.clone())),
    );
    let (mutations, _, _) = replacement(&run, &json!({"rows": [["b", "c"], ["e", "f"]]})).unwrap();
    let Mutation::SetField { value, .. } = &mutations[0] else {
        panic!()
    };
    assert_eq!(value, &json!([[1, "b", "c"], [4, "e", "f"]]));
    let error = replacement(&run, &json!({"rows": [["b"]]})).unwrap_err();
    assert_eq!(error.expected.as_deref(), Some("2 rows of 2 cells"));
    let ragged = replacement(&run, &json!({"rows": [["b", "c"], ["e"]]})).unwrap_err();
    assert_eq!(ragged.code, ErrorCode::ShapeMismatch);
    let deep = Region::CellRange {
        row0: 1,
        col0: 0,
        row1: 2,
        col1: 0,
    };
    let run = self::run(&f, Some(scope("shot/opening", None, Some("/grid"), deep)));
    let short = replacement(&run, &json!({"rows": [[1], [2]]})).unwrap_err();
    assert_eq!(short.code, ErrorCode::ShapeMismatch);
    // A cell range on text, or a field that isn't there, fits nothing.
    let run = self::run(&f, Some(scope("shot/opening", None, Some("/title"), cells)));
    let error = replacement(&run, &json!({"rows": [[1, 2], [3, 4]]})).unwrap_err();
    assert_eq!(error.code, ErrorCode::ShapeMismatch);
}

#[test]
fn a_selection_on_a_changed_item_or_turned_inside_out_splices_nothing() {
    let f = fixture();
    let text = Region::TextRange { start: 0, end: 1 };
    // The item moved on since it was given to the run.
    f.desk(|desk| {
        desk.fed.insert("shot/opening".to_owned(), 0);
        desk.slice = Some(scope("shot/opening", None, Some("/title"), text.clone()));
    });
    let stale = Run::open(&f.site).unwrap();
    let error = replacement(&stale, &json!({"text": "x"})).unwrap_err();
    assert_eq!(error.code, ErrorCode::MutationNotPermitted);
    assert!(error.message.contains("changed since the selection"));
    // A cell range whose last cell comes before its first.
    let store = Run::open(&f.site).unwrap().store;
    let mut opening = record(&f, "shot/opening");
    opening
        .fields
        .insert("grid".to_owned(), json!([[1, 2], [3, 4]]));
    store.backend().save_item(&opening).unwrap();
    for (row0, col0) in [(1, 0), (0, 1)] {
        let inside_out = Region::CellRange {
            row0,
            col0,
            row1: 0,
            col1: 0,
        };
        let run = run(
            &f,
            Some(scope("shot/opening", None, Some("/grid"), inside_out)),
        );
        let error = replacement(&run, &json!({"rows": [[1]]})).unwrap_err();
        assert_eq!(error.code, ErrorCode::ShapeMismatch);
    }
}

#[test]
fn a_run_with_no_selection_or_no_item_to_splice_is_refused() {
    let f = fixture();
    let run = run(&f, None);
    assert_eq!(
        code(replacement(&run, &json!({})).unwrap_err()),
        ErrorCode::OutOfScope
    );
    let nowhere = scope(
        "shot/opening",
        None,
        None,
        Region::TextRange { start: 0, end: 1 },
    );
    let run = self::run(&f, Some(nowhere));
    assert_eq!(
        code(replacement(&run, &json!({})).unwrap_err()),
        ErrorCode::UnknownSelection
    );
    let text = Region::TextRange { start: 0, end: 1 };
    let gone = scope("shot/ghost", None, Some("/title"), text.clone());
    let run = self::run(&f, Some(gone));
    assert_eq!(
        code(replacement(&run, &json!({"text": "x"})).unwrap_err()),
        ErrorCode::BindingUnresolvable
    );
    let bad = scope("not a key", None, Some("/title"), text.clone());
    let run = self::run(&f, Some(bad));
    assert_eq!(
        code(replacement(&run, &json!({"text": "x"})).unwrap_err()),
        ErrorCode::BindingUnresolvable
    );
    // Items that can't be read.
    let run = self::run(&f, Some(scope("shot/opening", None, Some("/title"), text)));
    let items = f.root().join(".polywright/items/shot");
    std::fs::remove_dir_all(&items).unwrap();
    std::fs::write(&items, "in the way").unwrap();
    let error = replacement(&run, &json!({"text": "x"})).unwrap_err();
    assert!(
        matches!(
            error.code,
            ErrorCode::MutationNotPermitted | ErrorCode::BindingUnresolvable
        ),
        "{error:?}"
    );
}

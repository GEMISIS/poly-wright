use egui_kittest::kittest::Queryable;
use panel_spec::slice::{ModelSlice, SliceItem, SlicePart};
use serde_json::json;

use super::*;
use crate::tests::{ViewBench, item, view_harness};

fn size() -> egui::Vec2 {
    egui::vec2(520.0, 700.0)
}

/// A paper whose `source_file` slot holds `part`, when it holds one.
fn paper(part: Option<SlicePart>) -> ModelSlice {
    let mut paper: SliceItem = item("paper", "tides", json!({"title": "Tides"}));
    paper.parts.extend(part);
    ModelSlice::Asset {
        item: paper,
        slot: "source_file".into(),
    }
}

/// A made file at `path` of type `mime`, `size` bytes, with `head` as the
/// start of its text.
fn made(path: &str, mime: &str, size: u64, head: Option<&str>) -> SlicePart {
    SlicePart {
        size: Some(size),
        head: head.map(str::to_owned),
        ..SlicePart::made("source_file", path, mime)
    }
}

#[test]
fn a_file_no_view_shows_says_what_it_is_called_its_name_its_type_and_its_size() {
    let pdf = made("papers/tides.pdf", "application/pdf", 2765, None);
    let harness = view_harness(FileView, ViewBench::new(paper(Some(pdf))), size());
    // Its slot, as words; then the file.
    assert!(harness.query_by_label("Source file").is_some());
    assert!(
        harness
            .query_by_label("tides.pdf · application/pdf · 2.7 KB")
            .is_some()
    );
    // What the kind calls it, when the panel says.
    let pdf = made("papers/tides.pdf", "application/pdf", 2765, None);
    let bench = ViewBench::new(paper(Some(pdf))).props(json!({"label": "The paper"}));
    let harness = view_harness(FileView, bench, size());
    assert!(harness.query_by_label("The paper").is_some());
    assert!(harness.query_by_label("Source file").is_none());
    // A file of no known type or size says what it can; one of several in
    // its slot is called by the slot.
    let bare = SlicePart {
        slot: "source_file#2".into(),
        status: panel_spec::slice::PartStatus::Made,
        ..SlicePart::default()
    };
    assert_eq!(facts(&bare), format!("source_file#2 · {UNKNOWN_TYPE}"));
    let harness = view_harness(FileView, ViewBench::new(paper(Some(bare))), size());
    assert!(harness.query_by_label("Source file").is_some());
}

#[test]
fn a_slot_with_no_file_yet_says_not_made_yet() {
    let harness = view_harness(FileView, ViewBench::new(paper(None)), size());
    assert!(harness.query_by_label("Source file").is_some());
    assert!(harness.query_by_label(NOT_MADE).is_some());
    assert!(harness.query_by_label_contains(UNKNOWN_TYPE).is_none());
}

#[test]
fn a_text_file_shows_its_first_lines_and_says_when_there_are_more() {
    // A short one, whole: its lines, and nothing about more.
    let csv = "day,height\n1,0.4\n2,0.9\n";
    let part = made("data/tides.csv", "text/csv", csv.len() as u64, Some(csv));
    assert_eq!(
        first_lines(&part),
        Some(("day,height\n1,0.4\n2,0.9".to_owned(), false))
    );
    let harness = view_harness(FileView, ViewBench::new(paper(Some(part))), size());
    assert!(harness.query_by_label_contains("day,height").is_some());
    assert!(
        harness
            .query_by_label_contains("the file has more")
            .is_none()
    );
    // More lines than are shown: the first of them, and that there are
    // more.
    let long: String = (1..=MAX_LINES + 5).map(|n| format!("row {n}\n")).collect();
    let part = made("data/long.csv", "text/csv", long.len() as u64, Some(&long));
    let (shown, more) = first_lines(&part).unwrap();
    assert_eq!(shown.lines().count(), MAX_LINES);
    assert!(more && shown.ends_with(&format!("row {MAX_LINES}")));
    let harness = view_harness(FileView, ViewBench::new(paper(Some(part))), size());
    assert!(harness.query_by_label(&cut_note(MAX_LINES)).is_some());
    // A file larger than what its slice carries: the line it was cut in
    // is left out, unless it is all there is.
    let part = made("notes.txt", "text/plain", 9000, Some("one\ntwo\nthr"));
    assert_eq!(first_lines(&part), Some(("one\ntwo".to_owned(), true)));
    let part = made("min.json", "application/json", 9000, Some("{\"a\":"));
    assert_eq!(first_lines(&part), Some(("{\"a\":".to_owned(), true)));
    assert_eq!(cut_note(1), "The first line; the file has more");
    // A long line ends where it would run on; an empty file shows none.
    let wide = "x".repeat(MAX_COLUMNS + 20);
    let part = made("wide.txt", "text/plain", wide.len() as u64, Some(&wide));
    let (shown, more) = first_lines(&part).unwrap();
    assert_eq!(shown.chars().count(), MAX_COLUMNS + 1);
    assert!(shown.ends_with('…') && !more);
    assert_eq!(
        first_lines(&made("empty.txt", "text/plain", 0, Some(""))),
        None
    );
    // A size not known is taken for what was read.
    let unsized_part = SlicePart {
        head: Some("all of it\n".to_owned()),
        ..SlicePart::made("source_file", "a.txt", "text/plain")
    };
    assert_eq!(
        first_lines(&unsized_part),
        Some(("all of it".to_owned(), false))
    );
}

#[test]
fn empty_pending_and_wrong_slices_say_so() {
    let empty = ModelSlice::Empty {
        hint: "Select a paper".into(),
    };
    let harness = view_harness(FileView, ViewBench::new(empty), size());
    assert!(harness.query_by_label("Select a paper").is_some());
    let harness = view_harness(FileView, ViewBench::new(ModelSlice::Pending), size());
    assert!(harness.query_by_label("Working on it...").is_some());
    let value = ModelSlice::Value { value: json!(1) };
    let harness = view_harness(FileView, ViewBench::new(value), size());
    assert!(
        harness
            .query_by_label("view.file cannot show a value")
            .is_some()
    );
}

#[test]
fn as_a_part_of_an_items_area_it_leaves_what_it_is_called_to_the_area() {
    // The area says what each part is called over it, a file as a picture.
    let pdf = made("papers/tides.pdf", "application/pdf", 2765, None);
    let props = json!({"label": "The paper", "section": "next", "section_label": "The paper"});
    let bench = ViewBench::new(paper(Some(pdf))).props(props);
    let harness = view_harness(FileView, bench, size());
    assert!(harness.query_by_label("The paper").is_none());
    assert!(
        harness
            .query_by_label("tides.pdf · application/pdf · 2.7 KB")
            .is_some()
    );
}

#[test]
fn a_made_file_offers_to_open_and_a_press_says_which_file() {
    use egui::Role;
    let pdf = made("papers/tides.pdf", "application/pdf", 2765, None);
    let mut harness = view_harness(FileView, ViewBench::new(paper(Some(pdf))), size());
    // Nothing is asked for until the button is pressed.
    let asked = |harness: &egui_kittest::Harness<'static, ViewBench>| -> Vec<String> {
        let responses = &harness.state().responses;
        responses
            .iter()
            .filter_map(|r| r.open_file.clone())
            .collect()
    };
    assert!(asked(&harness).is_empty());
    harness.get_by_role_and_label(Role::Button, OPEN).click();
    harness.run_ok();
    assert_eq!(asked(&harness), ["papers/tides.pdf"]);
    // A file not made yet, or one with no place in the project, has
    // nothing to open.
    let harness = view_harness(FileView, ViewBench::new(paper(None)), size());
    assert!(
        harness
            .query_by_role_and_label(Role::Button, OPEN)
            .is_none()
    );
    let placeless = SlicePart {
        slot: "source_file".into(),
        status: panel_spec::slice::PartStatus::Made,
        ..SlicePart::default()
    };
    let harness = view_harness(FileView, ViewBench::new(paper(Some(placeless))), size());
    assert!(
        harness
            .query_by_role_and_label(Role::Button, OPEN)
            .is_none()
    );
}

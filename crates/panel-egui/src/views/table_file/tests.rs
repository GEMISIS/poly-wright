use egui::Role;
use egui_kittest::kittest::Queryable;
use panel_spec::slice::{PartStatus, SliceItem};
use serde_json::json;

use super::*;
use crate::tests::{ViewBench, brand_item, item, view_harness};

fn size() -> egui::Vec2 {
    egui::vec2(640.0, 420.0)
}

/// Heat pump prices by year and place.
const PRICES: &str = "year,place,price,rebate\n\
                      2021,Oslo,\"9,800\",1200\n\
                      2022,Oslo,\"9,100\",1500\n\
                      2023,\"Lund, Sweden\",8700,\n";

/// A part in `data` at `path` of `mime` that says `text`.
fn part(path: &str, mime: &str, text: &str) -> SlicePart {
    SlicePart {
        size: Some(text.len() as u64),
        head: Some(text.to_owned()),
        ..SlicePart::made("data", path, mime)
    }
}

/// The slice of an item holding `part`.
fn slice_of(part: SlicePart) -> ModelSlice {
    let mut one: SliceItem = item("study", "prices", json!({"title": "Prices"}));
    let slot = part.slot.clone();
    one.parts.push(part);
    ModelSlice::Asset { item: one, slot }
}

/// A bench showing `text` as a CSV file.
fn csv(text: &str) -> ViewBench {
    ViewBench::new(slice_of(part("data/prices.csv", "text/csv", text)))
}

#[test]
fn a_file_s_rows_are_read_with_its_columns_and_which_hold_numbers() {
    let read = read(&part("p.csv", "text/csv", PRICES), true).unwrap();
    assert_eq!(read.table.columns, ["year", "place", "price", "rebate"]);
    assert_eq!(read.table.rows.len(), 3);
    assert_eq!(read.table.cell(2, 1), "Lund, Sweden");
    // An empty cell doesn't make a column of numbers any less one.
    assert_eq!(read.numeric, [true, false, true, true]);
    assert!(!read.cut);
    // Tabs, by the file's type.
    let tabbed = part("p.tsv", TSV_TYPE, "a\tb\n1\tx,y\n");
    let read = super::read(&tabbed, true).unwrap();
    assert_eq!(read.table.columns, ["a", "b"]);
    assert_eq!(read.numeric, [true, false]);
    // With no header every record is a row, and a column with nothing
    // in it holds no numbers.
    let bare = super::read(&part("p.csv", "text/csv", "1,\n2,\n"), false).unwrap();
    assert_eq!(bare.table.columns, ["Column 1", "Column 2"]);
    assert_eq!(bare.numeric, [true, false]);
    // A part whose text the slice doesn't carry.
    assert_eq!(
        super::read(&SlicePart::made("data", "p.csv", "text/csv"), true),
        None
    );
}

/// The media type of tab-separated values.
const TSV_TYPE: &str = crate::delimited::TSV;

#[test]
fn only_the_start_of_a_large_file_is_shown_and_it_says_so() {
    // The slice carries less than the file: its last record may be cut.
    let mut large = part("p.csv", "text/csv", "n,m\n1,2\n3,4\n5,");
    large.size = Some(4_000);
    let read = read(&large, true).unwrap();
    assert_eq!(read.table.rows, [["1", "2"], ["3", "4"]]);
    assert!(read.cut);
    // One line, cut: nothing of it is a whole record.
    let mut line = part("p.csv", "text/csv", "n,m,o");
    line.size = Some(4_000);
    let read = super::read(&line, true).unwrap();
    assert!(read.table.columns.is_empty() && read.cut);
    // A size nobody knows is taken as all there is.
    let mut unsized_ = part("p.csv", "text/csv", "n\n1\n");
    unsized_.size = None;
    assert!(!super::read(&unsized_, true).unwrap().cut);
    assert_eq!(
        cut_note(2),
        "Showing the first 2 rows. The file has more: open it to see them all."
    );
    assert!(cut_note(1).starts_with("Showing the first row."));
    assert!(cut_note(50_000).starts_with("Showing the first 50,000 rows."));
    let harness = view_harness(TableFile, ViewBench::new(slice_of(large)), size());
    assert!(harness.query_by_label(&cut_note(2)).is_some());
}

#[test]
fn rows_and_columns_are_counted_in_words() {
    let one = delimited::table("a\n1\n", ',', true, 10);
    assert_eq!(counted(&one), "1 row, 1 column");
    let more = delimited::table("a,b\n1,2\n3,4\n", ',', true, 10);
    assert_eq!(counted(&more), "2 rows, 2 columns");
}

#[test]
fn a_file_is_a_table_with_its_header_and_its_facts() {
    let harness = view_harness(TableFile, csv(PRICES), size());
    // What it is called, then what it is and how much it holds.
    assert!(harness.query_by_label("Data").is_some());
    let facts = format!(
        "prices.csv · text/csv · {} bytes · 3 rows, 4 columns",
        PRICES.len()
    );
    assert!(harness.query_by_label(&facts).is_some(), "{facts}");
    for cell in [
        "year",
        "place",
        "price",
        "rebate",
        "Lund, Sweden",
        "9,800",
        "1500",
    ] {
        assert!(harness.query_by_label(cell).is_some(), "{cell}");
    }
    // The header is over the rows, and numbers are set to the right of
    // their column: a short one ends where a long one does.
    let header = harness.get_by_label("price").rect();
    let long = harness.get_by_label("9,800").rect();
    let short = harness.get_by_label("8700").rect();
    assert!(header.bottom() <= long.top() + 1.0);
    assert!((long.right() - short.right()).abs() < 1.0);
    assert!(long.left() < short.left());
    // Text is set to the left.
    let oslo = harness.get_all_by_label("Oslo").next().unwrap().rect();
    let lund = harness.get_by_label("Lund, Sweden").rect();
    assert!((oslo.left() - lund.left()).abs() < 1.0);
}

#[test]
fn it_is_called_what_its_label_says_and_by_its_area_when_it_is_a_part_of_one() {
    let labelled = csv(PRICES).props(json!({"label": "Price list"}));
    let harness = view_harness(TableFile, labelled, size());
    assert!(harness.query_by_label("Price list").is_some());
    let sectioned = csv(PRICES).props(json!({"label": "Price list", "section": "next"}));
    let harness = view_harness(TableFile, sectioned, size());
    assert!(harness.query_by_label("Price list").is_none());
    assert_eq!(harness.query_all_by_label("Oslo").count(), 2);
}

#[test]
fn a_file_with_no_header_numbers_its_columns() {
    let bare = csv("1,one\n2,two\n").props(json!({"header": "no"}));
    let harness = view_harness(TableFile, bare, size());
    for cell in ["Column 1", "Column 2", "one", "two"] {
        assert!(harness.query_by_label(cell).is_some(), "{cell}");
    }
    // Read with a header, the first record is no row.
    let headed = csv("1,one\n2,two\n").props(json!({"header": "yes"}));
    let harness = view_harness(TableFile, headed, size());
    assert!(harness.query_by_label("Column 1").is_none());
    assert!(harness.query_by_label("two").is_some());
}

#[test]
fn a_long_file_lays_out_only_the_rows_in_sight() {
    let text: String = std::iter::once("n,name\n".to_owned())
        .chain((1..=5_000).map(|n| format!("{n},row {n}\n")))
        .collect();
    let mut bench = csv(&text);
    bench.fill = true;
    let harness = view_harness(TableFile, bench, size());
    assert!(harness.query_by_label("row 1").is_some());
    assert!(harness.query_by_label("row 4000").is_none());
    assert!(
        harness
            .query_by_label_contains("5,000 rows, 2 columns")
            .is_some()
    );
}

#[test]
fn a_file_is_read_once_until_it_or_the_way_it_is_read_changes() {
    let size = egui::vec2(200.0, 100.0);
    let first = part("p.csv", "text/csv", "a\n1\n");
    let mut again = first.clone();
    again.head = Some("a\n1\n2\n".to_owned());
    let state = (first, true, Vec::<Arc<Loaded>>::new());
    let mut harness = crate::tests::ui_harness(state, size, |ui, (part, header, seen)| {
        let id = egui::Id::unique("file");
        seen.extend(loaded(ui, id, part, *header));
    });
    harness.run_steps(2);
    let seen = &harness.state().2;
    assert!(seen.len() >= 2 && seen.windows(2).all(|pair| Arc::ptr_eq(&pair[0], &pair[1])));
    // Another version of the file is read afresh, and so is the same one
    // read another way.
    let before = Arc::clone(seen.last().unwrap());
    harness.state_mut().0 = again;
    harness.run_steps(1);
    let changed = Arc::clone(harness.state().2.last().unwrap());
    assert!(!Arc::ptr_eq(&before, &changed));
    assert_eq!(changed.table.rows.len(), 2);
    harness.state_mut().1 = false;
    harness.run_steps(1);
    assert_eq!(harness.state().2.last().unwrap().table.rows.len(), 3);
    // A part with no text is nothing to keep.
    let state = (SlicePart::made("data", "p.csv", "text/csv"), 0_usize);
    let harness = crate::tests::ui_harness(state, size, |ui, (part, found)| {
        *found += loaded(ui, egui::Id::unique("none"), part, true)
            .iter()
            .count();
    });
    assert_eq!(harness.state().1, 0);
}

#[test]
fn a_file_s_numbers_are_plotted_over_its_first_column_of_words() {
    let loaded = read(&part("p.csv", "text/csv", PRICES), true).unwrap();
    let charted = charted(&loaded).unwrap();
    assert_eq!(charted.labels, ["Oslo", "Oslo", "Lund, Sweden"]);
    let names: Vec<&str> = charted
        .series
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(names, ["year", "price", "rebate"]);
    assert_eq!(
        charted.series[1].1,
        [Some(9800.0), Some(9100.0), Some(8700.0)]
    );
    // An empty cell is a gap.
    assert_eq!(charted.series[2].1, [Some(1200.0), Some(1500.0), None]);
    assert_eq!(charted.xs, None);
    assert_eq!(charted.keys, [None, None, None]);
    // All numbers: over the first column, and placed along it.
    let all = read(&part("p.csv", "text/csv", "t,v\n1,5\n2,7\n"), true).unwrap();
    let charted = super::charted(&all).unwrap();
    assert_eq!(charted.labels, ["1", "2"]);
    assert_eq!(
        charted.series,
        [("v".to_owned(), vec![Some(5.0), Some(7.0)])]
    );
    assert_eq!(charted.xs, Some(vec![1.0, 2.0]));
    // No more series than a legend can say.
    let wide = "n,a,b,c,d,e,f,g,h\nx,1,2,3,4,5,6,7,8\n";
    let wide = read(&part("p.csv", "text/csv", wide), true).unwrap();
    assert_eq!(super::charted(&wide).unwrap().series.len(), MAX_SERIES);
    // Nothing but words, one column of numbers alone, or nothing at all.
    for text in ["a,b\nx,y\n", "n\n1\n2\n", ""] {
        let none = read(&part("p.csv", "text/csv", text), true).unwrap();
        assert_eq!(super::charted(&none), None, "{text:?}");
    }
}

#[test]
fn a_file_with_numbers_has_a_chart_tab_and_opens_on_what_it_is_told_to() {
    let mut harness = view_harness(TableFile, csv(PRICES), size());
    // The table first.
    assert_eq!(harness.query_all_by_label("Oslo").count(), 2);
    assert!(harness.query_by_label_contains("Line chart of").is_none());
    harness.get_by_role_and_label(Role::Tab, MODES[1]).click();
    harness.run_ok();
    assert!(
        harness
            .query_by_label("Line chart of year, price, rebate")
            .is_some()
    );
    assert!(harness.query_by_label("Lund, Sweden").is_none());
    assert_eq!(harness.state().state, json!({"mode": 1}));
    harness.get_by_role_and_label(Role::Tab, MODES[0]).click();
    harness.run_ok();
    assert!(harness.query_by_label("Lund, Sweden").is_some());
    // Told to start on the chart; one series needs no legend.
    let charted = csv("t,v\n1,5\n2,7\n").props(json!({"start": "chart"}));
    let harness = view_harness(TableFile, charted, size());
    assert!(harness.query_by_label("Line chart of v").is_some());
    // A file with nothing to plot has no tabs, whatever it is told.
    let words = csv("a,b\nx,y\n").props(json!({"start": "chart"}));
    let harness = view_harness(TableFile, words, size());
    assert!(
        harness
            .query_by_role_and_label(Role::Tab, MODES[1])
            .is_none()
    );
    assert!(harness.query_by_label("x").is_some());
}

#[test]
fn a_file_with_nothing_to_show_says_so() {
    // A header and nothing under it.
    let harness = view_harness(TableFile, csv("name,age\n"), size());
    assert!(harness.query_by_label("name").is_some());
    assert!(harness.query_by_label(NO_ROWS).is_some());
    // Not made yet.
    let mut missing = SlicePart::made("data", "p.csv", "text/csv");
    missing.status = PartStatus::Missing;
    let harness = view_harness(TableFile, ViewBench::new(slice_of(missing)), size());
    assert!(harness.query_by_label(NOT_MADE).is_some());
    // Made, and its text not carried.
    let untold = SlicePart::made("data", "data/p.csv", "text/csv");
    let harness = view_harness(TableFile, ViewBench::new(slice_of(untold)), size());
    assert!(harness.query_by_label(NO_TEXT).is_some());
    assert!(harness.query_by_label("p.csv · text/csv").is_some());
    // No file at all, and a slice still on its way.
    let harness = view_harness(TableFile, ViewBench::new(brand_item("logo")), size());
    assert!(harness.query_by_label_contains("view.table_file").is_some());
    let harness = view_harness(TableFile, ViewBench::new(ModelSlice::Pending), size());
    assert!(harness.query_by_label(states::PENDING).is_some());
    assert_eq!(TableFile.id(), "view.table_file");
}

#[test]
fn a_file_s_open_button_asks_for_the_file_whether_or_not_its_rows_are_read() {
    use crate::views::file::OPEN;
    let asked = |harness: &egui_kittest::Harness<'static, ViewBench>| -> Vec<String> {
        let responses = &harness.state().responses;
        responses
            .iter()
            .filter_map(|r| r.open_file.clone())
            .collect()
    };
    let mut harness = view_harness(TableFile, csv(PRICES), size());
    harness.get_by_role_and_label(Role::Button, OPEN).click();
    harness.run_ok();
    assert_eq!(asked(&harness), ["data/prices.csv"]);
    let untold = SlicePart::made("data", "data/p.csv", "text/csv");
    let mut harness = view_harness(TableFile, ViewBench::new(slice_of(untold)), size());
    harness.get_by_role_and_label(Role::Button, OPEN).click();
    harness.run_ok();
    assert_eq!(asked(&harness), ["data/p.csv"]);
}

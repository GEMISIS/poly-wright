//! Tables, and the Markdown that draws them: in a chat message and in the
//! editor's preview.

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;

use super::*;
use crate::tests::themed_in;
use crate::views::messages;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_string()).collect()
}

/// A table's columns and rows.
type Grid = (Vec<String>, Vec<Vec<String>>);

#[test]
fn table_cells_cut_to_fit_say_themselves_in_a_tooltip() {
    let long = "A very long task title that cannot possibly fit in a narrow column at all";
    let mut rows: Vec<Vec<String>> = (0..40)
        .map(|at| vec![format!("Task {at}"), format!("{at}%")])
        .collect();
    rows[0][0] = long.to_string();
    let grid: Grid = (strings(&["Title", "Done"]), rows);
    let mut harness = themed_in(
        egui::Theme::Dark,
        |ui, (columns, rows): &mut Grid| show(ui, egui::Id::unique("t"), columns, rows),
        grid,
    );
    harness.set_size(egui::vec2(360.0, 600.0));
    harness.run();
    let cell = harness.get_by_role_and_label(Role::Cell, long).rect();
    harness.hover_at(cell.center());
    harness.run();
    assert!(
        harness.query_all_by_label(long).count() >= 2,
        "the cell and its tooltip"
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Cell, "Task 39")
            .is_none(),
        "rows past the scroll are not drawn"
    );
    let empty = themed_in(
        egui::Theme::Light,
        |ui, (columns, rows): &mut Grid| show(ui, egui::Id::unique("e"), columns, rows),
        (strings(&["Title"]), Vec::new()),
    );
    assert!(empty.query_by_label(NO_ROWS).is_some());
}

#[test]
fn columns_share_the_room() {
    assert_eq!(share(&[100.0, 100.0], 400.0), vec![200.0, 200.0]);
    assert_eq!(
        share(&[80.0, 400.0, 600.0], 600.0),
        vec![80.0, 208.0, 312.0]
    );
    assert_eq!(share(&[500.0, 500.0], 100.0), vec![64.0, 64.0]);
    let rows = vec![
        strings(&["1,204", "a"]),
        strings(&["40%", ""]),
        strings(&["-3.5", "7"]),
    ];
    assert!(is_numeric(&rows, 0));
    assert!(!is_numeric(&rows, 1));
    assert!(!is_numeric(&rows, 5), "a column with nothing in it");
}

#[test]
fn chat_markdown_shows_a_diagram_as_its_source() {
    let harness = themed_in(
        egui::Theme::Dark,
        |ui, text: &mut String| messages::markdown(ui, text),
        "> quoted\n\n```mermaid\ngraph TD\n```\n\n| A |\n|---|\n| 1 |\n\n***\n\nSo *very* much."
            .to_string(),
    );
    assert!(harness.query_by_label("graph TD").is_some());
    assert!(harness.query_by_label("quoted").is_some());
    assert!(harness.query_by_role_and_label(Role::Cell, "1").is_some());
    assert!(harness.query_by_label("So very much.").is_some());
    assert!(harness.query_by_role(Role::Canvas).is_none());
}

#[test]
fn a_document_s_headings_step_down_from_a_title() {
    assert_eq!(messages::document_heading(1), crate::theme::Text::Title);
    assert_eq!(messages::document_heading(2), crate::theme::Text::Headline);
    assert_eq!(
        messages::document_heading(3),
        crate::theme::Text::BodyStrong
    );
    assert_eq!(crate::theme::Text::Label.rich("Panels").text(), "PANELS");
}

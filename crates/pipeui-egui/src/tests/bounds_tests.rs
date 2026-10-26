//! Narrow panels: everything fits the panel's width, so the page scrolls
//! down only; and the page scrolls sideways too when something still
//! doesn't fit.

use egui_kittest::kittest::{By, NodeT, Queryable};
use serde_json::json;

use super::*;
use crate::page::{self, FITS_BY, WIDER_BY, sideways};

/// The widths a hostile panel must fit.
const WIDTHS: [f32; 3] = [360.0, 600.0, 1120.0];

/// A 500-character line, for a `code` element.
fn long_line() -> String {
    "let wide = 1; ".repeat(36)
}

/// A panel built to run off the side: a row of 20 buttons, 12 tabs, a
/// 15-column table, a wide Markdown table, a grid of wide children, a form
/// with long labels, and code with a 500-character line.
fn hostile() -> Compiled {
    let buttons: Vec<Value> = (1..=20)
        .map(|at| json!({"kind": "button", "label": format!("Action {at}")}))
        .collect();
    let labels: Vec<String> = (1..=12).map(|at| format!("Tab number {at}")).collect();
    let pages: Vec<Value> = labels
        .iter()
        .map(|label| json!({"kind": "text", "text": format!("{label} page")}))
        .collect();
    let header = (1..=8)
        .map(|at| format!("Heading {at}"))
        .collect::<Vec<_>>()
        .join(" | ");
    let cells = (1..=8)
        .map(|at| format!("a cell with quite a lot of words in it, number {at}"))
        .collect::<Vec<_>>()
        .join(" | ");
    let markdown = format!("| {header} |\n|{}\n| {cells} |\n", "---|".repeat(8));
    let long = "Unbreakable".repeat(12);
    let wide = vec![
        json!({"kind": "text", "text": long}),
        json!({"kind": "row", "children": buttons[..6].to_vec()}),
        json!({"kind": "badge", "text": "A badge with a great many words in it, far too many for a cell"}),
        json!({"kind": "code", "text": long_line()}),
    ];
    let label = "A label long enough to wrap across several lines on a narrow panel";
    let schema = json!({
        "type": "object",
        "properties": {
            "name": {"type": "string", "title": format!("{label}: name")},
            "workers": {"type": "integer", "title": format!("{label}: workers")},
            "watch": {"type": "boolean", "title": format!("{label}: watch")},
            "region": {"enum": ["us", "eu"], "title": format!("{label}: region")},
            "tags": {"type": "array", "title": format!("{label}: tags"), "items": {"type": "string"}}
        }
    });
    compiled_doc(
        json!({"pipeui": 1, "id": "t", "title": "T", "schemas": {"cfg": schema},
        "ui": {"kind": "column", "children": [
            {"kind": "row", "children": buttons},
            {"kind": "tabs", "labels": labels, "children": pages},
            {"kind": "table", "id": "wide"},
            {"kind": "markdown", "text": markdown},
            {"kind": "grid", "columns": 4, "children": wide},
            {"kind": "form", "id": "f", "schema": "cfg"},
            {"kind": "number", "label": label},
            {"kind": "code", "text": long_line()}
        ]}}),
    )
}

/// The 15-column table's rows.
fn wide_rows() -> Update {
    let rows: Vec<Value> = (1..=3)
        .map(|row| {
            let cells: serde_json::Map<String, Value> = (1..=15)
                .map(|column| {
                    let key = format!("column_{column:02}");
                    (
                        key,
                        json!(format!("row {row}, a long value for column {column}")),
                    )
                })
                .collect();
            Value::Object(cells)
        })
        .collect();
    value("wide", "value", Payload::json(&Value::Array(rows)))
}

/// A panel drawn on a page, and where the page and its content were.
pub(super) struct Paged {
    pub view: PanelView,
    pub host: StandaloneHost,
    /// The page's width: its content's room.
    pub page: egui::Rect,
    /// Where its content reached.
    pub content: egui::Rect,
    /// Something wider than the page to draw after the panel, if any.
    pub extra: Option<f32>,
}

/// A harness `width` wide drawing `compiled` on a page.
pub(super) fn paged(compiled: &Compiled, width: f32) -> Harness<'static, Paged> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(width, 2400.0))
        .with_max_steps(64)
        .build_ui_state(
            |ui, paged: &mut Paged| {
                page::scroll(ui, "page", |ui| {
                    paged.page = ui.max_rect();
                    paged.view.show(ui, &mut paged.host);
                    if let Some(extra) = paged.extra {
                        let (_, response) =
                            ui.allocate_exact_size(egui::vec2(extra, 20.0), egui::Sense::hover());
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Label, true, "Too wide")
                        });
                    }
                    paged.content = ui.min_rect();
                });
            },
            Paged {
                view: PanelView::new(compiled),
                host: StandaloneHost::default(),
                page: egui::Rect::NOTHING,
                content: egui::Rect::NOTHING,
                extra: None,
            },
        );
    harness.run_ok();
    harness
}

/// What a node is called: its label, or its value.
fn name(node: &egui_kittest::Node<'_>) -> String {
    let node = node.accesskit_node();
    node.label().or_else(|| node.value()).unwrap_or_default()
}

#[test]
fn a_hostile_panel_fits_narrow_pages() {
    for width in WIDTHS {
        let mut harness = paged(&hostile(), width);
        harness.state_mut().view.apply(vec![wide_rows()]);
        harness.run_ok();
        let (page, content) = (harness.state().page, harness.state().content);
        assert!(
            content.right() <= page.right() + FITS_BY,
            "at {width}: the content reached {} on a page ending at {}",
            content.right(),
            page.right()
        );
        // Only what scrolls inside itself reaches past the edge: the code's
        // long line and, when it can't fit, the table (its cells, and its
        // rows, which are unnamed).
        let table_scrolls = width < 15.0 * crate::table::TIGHTEST + 40.0;
        let past = By::new().predicate(move |node| {
            node.bounding_box()
                .is_some_and(|rect| rect.x1 as f32 > page.right() + FITS_BY)
        });
        let mut scrolled = 0;
        for node in harness.query_all(past) {
            let name = name(&node);
            let in_table =
                name.is_empty() || name.starts_with("row ") || name.starts_with("column_");
            let inside = name.contains("wide = 1;") || (table_scrolls && in_table);
            assert!(inside, "at {width}: `{name}` reaches past the edge");
            scrolled += usize::from(in_table);
        }
        assert_eq!(scrolled > 0, table_scrolls, "at {width}");
        // Every button, tab and label is on the page.
        for at in 1..=12 {
            let tab = harness.get_by_label(&format!("Tab number {at}")).rect();
            assert!(
                tab.right() <= page.right() + FITS_BY,
                "at {width}: tab {at}"
            );
        }
        for button in harness.get_all_by_label("Action 20") {
            assert!(button.rect().right() <= page.right() + FITS_BY);
        }
    }
}

#[test]
fn a_table_with_room_cuts_its_columns_rather_than_scrolling() {
    let mut harness = paged(&hostile(), 1120.0);
    harness.state_mut().view.apply(vec![wide_rows()]);
    harness.run_ok();
    let last = harness.get_by_label("column_15").rect();
    assert!(last.right() <= harness.state().page.right() + FITS_BY);
    let widths = crate::table::columns(&[100.0; 15], 750.0);
    assert!(widths.iter().all(|width| *width == 50.0));
    let scrolled = crate::table::columns(&[100.0, 400.0], 50.0);
    assert_eq!(scrolled, [100.0, crate::table::SCROLLED_COLUMN]);
}

#[test]
fn a_row_that_does_not_wrap_scrolls_inside_itself() {
    let buttons: Vec<Value> = (1..=20)
        .map(|at| json!({"kind": "button", "label": format!("Action {at}")}))
        .collect();
    let compiled = compiled(json!({"kind": "row", "wrap": false, "children": buttons}));
    let harness = paged(&compiled, 360.0);
    let (page, content) = (harness.state().page, harness.state().content);
    assert!(content.right() <= page.right() + FITS_BY);
    assert!(harness.get_by_label("Action 20").rect().right() > page.right());
}

#[test]
fn the_page_scrolls_sideways_only_while_its_content_is_too_wide() {
    let compiled = compiled(json!({"kind": "text", "text": "Short"}));
    let mut harness = paged(&compiled, 360.0);
    harness.state_mut().extra = Some(1200.0);
    harness.run_ok();
    let before = harness.get_by_label("Too wide").rect();
    harness.get_by_label("Too wide").hover();
    harness.run_ok();
    harness.get_by_label("Too wide").scroll_left();
    harness.run_ok();
    let after = harness.get_by_label("Too wide").rect();
    assert!(after.left() < before.left(), "{after:?} vs {before:?}");
    // Narrow again: back to scrolling down only, at the left.
    harness.state_mut().extra = Some(100.0);
    harness.run_ok();
    let back = harness.get_by_label("Too wide").rect();
    assert_eq!(back.left(), before.left());
    assert!(!sideways(false, WIDER_BY));
    assert!(sideways(false, WIDER_BY + 0.1));
    assert!(sideways(true, 1.0));
    assert!(!sideways(true, FITS_BY));
}

/// The lanes called "Cut", asking for `height`, on a page `size` tall.
fn lanes_on_page(height: f32, size: f32) -> Harness<'static, Paged> {
    let panel = compiled(json!({"kind": "lanes", "id": "cut", "label": "Cut", "height": height}));
    let mut harness = Harness::builder()
        .with_size(egui::vec2(600.0, size))
        .with_max_steps(64)
        .build_ui_state(
            |ui, paged: &mut Paged| {
                page::scroll(ui, "page", |ui| {
                    paged.view.show(ui, &mut paged.host);
                });
            },
            Paged {
                view: PanelView::new(&panel),
                host: StandaloneHost::default(),
                page: egui::Rect::NOTHING,
                content: egui::Rect::NOTHING,
                extra: None,
            },
        );
    harness.run_ok();
    harness
}

#[test]
fn a_canvas_on_a_page_shrinks_to_the_room_the_page_has_but_never_below_the_least() {
    let tall = lanes_on_page(5000.0, 600.0);
    let canvas = tall.get_by_label("Cut").rect();
    assert!(canvas.height() < 600.0, "{canvas:?}");
    assert!(canvas.height() >= crate::editor::LEAST_HEIGHT, "{canvas:?}");
    // The controls under it stay on the page.
    assert!(canvas.bottom() <= 600.0, "{canvas:?}");
    // A page with less room than the least keeps the least.
    let cramped = lanes_on_page(5000.0, 150.0);
    let canvas = cramped.get_by_label("Cut").rect();
    assert_eq!(canvas.height(), crate::editor::LEAST_HEIGHT);
    // A canvas that asks for less than the room has is not shrunk.
    let short = lanes_on_page(200.0, 600.0);
    assert_eq!(short.get_by_label("Cut").rect().height(), 200.0);
}

#[test]
fn a_canvas_in_an_endless_ui_keeps_the_height_it_asks_for() {
    let panel = compiled(json!({"kind": "lanes", "id": "cut", "label": "Cut", "height": 300}));
    let mut harness = Harness::builder()
        .with_size(egui::vec2(600.0, 150.0))
        .with_max_steps(64)
        .build_ui_state(
            |ui, state: &mut (PanelView, StandaloneHost)| {
                // A ui with no bottom, as one inside a scroll area it
                // grows without end can be.
                ui.set_max_height(f32::INFINITY);
                state.0.show(ui, &mut state.1);
            },
            (PanelView::new(&panel), StandaloneHost::default()),
        );
    harness.run_ok();
    assert_eq!(harness.get_by_label("Cut").rect().height(), 300.0);
}

/// A camera draws a whole page as the window lays it out, one viewport at
/// a time: scrolled to an offset, the page says how tall its content is
/// and where its viewport is, and its content starts that far above it.
#[test]
fn a_page_scrolled_to_an_offset_says_where_its_content_lies() {
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 200.0));
    let input = egui::RawInput {
        screen_rect: Some(screen),
        ..egui::RawInput::default()
    };
    let mut seen = Vec::new();
    for offset in [0.0, 100.0] {
        // The second frame of each, once the offset has settled.
        for _ in 0..2 {
            let mut output = ctx.run_ui(input.clone(), |ui| {
                let drawn = page::scroll_to(ui, "page", offset, |ui| {
                    let top = ui.min_rect().top();
                    ui.allocate_space(egui::vec2(100.0, 1000.0));
                    top
                });
                seen.push(drawn);
            });
            output.textures_delta.clear();
        }
    }
    let (top, scrolled) = seen[1];
    assert!(scrolled.content_height >= 1000.0, "{scrolled:?}");
    assert_eq!(scrolled.viewport.height(), 200.0, "{scrolled:?}");
    assert_eq!(top, scrolled.viewport.top());
    let (top, scrolled) = seen[3];
    assert_eq!(top, scrolled.viewport.top() - 100.0);
}

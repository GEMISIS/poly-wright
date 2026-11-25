use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::slice::ModelSlice;
use serde_json::json;

use super::*;
use crate::tests::{ViewBench, item, view_harness};
use crate::views::Table;
use crate::views::table::{shown, with_units};

/// A column of the field `spec`, read as stored.
fn column(spec: &str) -> Column {
    Column {
        spec: spec.to_owned(),
        header: spec.to_owned(),
        unit: None,
        numeric: false,
        size_unit: None,
        files: false,
        default: None,
        lead: false,
        own: false,
        said: std::collections::BTreeMap::new(),
        held: Held::Plain,
    }
}

fn schema() -> serde_json::Value {
    json!({"type": "object", "properties": {
        "title": {"type": "string"},
        "day": {"type": "string", "format": "date"},
        "at": {"type": "string", "format": "date-time"},
        "accent": {"type": "string", "format": "color"},
        "page": {"type": "string", "format": "uri"}
    }})
}

fn columns() -> Vec<Column> {
    let all = ["title", "day", "at", "accent", "page"]
        .map(column)
        .to_vec();
    with_units(all, Some(&schema()))
}

#[test]
fn a_column_is_read_as_its_field_s_schema_says() {
    let held: Vec<Held> = columns().iter().map(|column| column.held).collect();
    assert_eq!(
        held,
        [
            Held::Plain,
            Held::Date { time: false },
            Held::Date { time: true },
            Held::Color,
            Held::Url
        ]
    );
    assert_eq!(Held::default(), Held::Plain);
    // A column no field of the schema is named by is read as stored.
    let other = with_units(vec![column("key")], Some(&schema()));
    assert_eq!(other[0].held, Held::Plain);
}

#[test]
fn a_cell_reads_a_date_in_words_a_color_as_hex_and_an_address_by_where_it_goes() {
    let columns = columns();
    let launch = item(
        "launch",
        "spring",
        json!({
            "title": "Spring",
            "day": "2026-11-24",
            "at": "2026-11-24T14:30",
            "accent": "#36C",
            "page": "https://example.org/launch"
        }),
    );
    let texts: Vec<String> = columns
        .iter()
        .map(|column| shown(&launch, column))
        .collect();
    assert_eq!(
        texts,
        [
            "Spring",
            "24 Nov 2026",
            "24 Nov 2026, 14:30",
            "#3366cc",
            "example.org/launch"
        ]
    );
    assert_eq!(swatch_of(&launch, &columns[3]), Some([0x33, 0x66, 0xcc]));
    assert_eq!(lead(&launch, &columns[3]), SWATCH_ROOM);
    assert_eq!(swatch_of(&launch, &columns[0]), None);
    assert_eq!(lead(&launch, &columns[1]), 0.0);
    let theme = crate::Theme::dark();
    assert_eq!(tint(&theme, &launch, &columns[4]), theme.accent);
    assert_eq!(tint(&theme, &launch, &columns[0]), theme.text);

    // What is none of them is shown as it is stored, with no swatch and
    // not as a link.
    let odd = item(
        "launch",
        "odd",
        json!({"day": "next week", "accent": "teal", "page": "example.org", "at": 5}),
    );
    let texts: Vec<String> = columns.iter().map(|column| shown(&odd, column)).collect();
    assert_eq!(texts, ["odd", "next week", "5", "teal", "example.org"]);
    assert_eq!(swatch_of(&odd, &columns[3]), None);
    assert_eq!(swatch_of(&odd, &columns[2]), None);
    assert_eq!(tint(&theme, &odd, &columns[4]), theme.text);
    assert_eq!(Held::Plain.said("2026-11-24"), None);
}

#[test]
fn a_table_paints_a_color_s_swatch_and_an_address_as_a_link() {
    let items = vec![item(
        "launch",
        "spring",
        json!({
            "title": "Spring",
            "day": "2026-11-24",
            "accent": "#3366cc",
            "page": "https://example.org/launch"
        }),
    )];
    let mut bench = ViewBench::new(ModelSlice::Collection { items })
        .props(json!({"columns": ["title", "day", "accent", "page"]}));
    bench.host.schemas.insert("launch".into(), schema());
    let harness = view_harness(Table, bench, egui::vec2(720.0, 300.0));
    let row = harness.get_by_label("Spring");
    assert_eq!(row.accesskit_node().role(), egui::Role::Button);
    let theme = crate::Theme::default();
    let blue = egui::Color32::from_rgb(0x33, 0x66, 0xcc);
    let shapes = &harness.output().shapes;
    assert!(
        shapes
            .iter()
            .any(|clipped| matches!(&clipped.shape, egui::Shape::Rect(rect) if rect.fill == blue))
    );
    let painted = |text: &str| {
        shapes.iter().find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(shape) if shape.galley.text() == text => Some(shape.fallback_color),
            _ => None,
        })
    };
    assert_eq!(painted("24 Nov 2026"), Some(theme.text));
    assert_eq!(painted("#3366cc"), Some(theme.text));
    assert_eq!(painted("example.org/launch"), Some(theme.accent));
}

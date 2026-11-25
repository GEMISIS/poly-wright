//! `view.table`: items as rows.
//!
//! Columns come from the `columns` prop (with the title in front when it
//! names nothing that says which item a row is: its key, a title-like
//! field, or the column its `lead` prop names), else the title and the
//! first few short fields of the kind's schema, else of the items' own
//! values. A column named
//! `part_status:<slot>` shows whether that file is "made" or "not made
//! yet", one named `part_length:<slot>` how long its sound or clip runs, and
//! one named for a link the names of the items linked. The selected rows are highlighted; a click is reported (a
//! `ctl.select` or `ctl.navigate` turns it into a selection), a header
//! click sorts, and with `ctl.arrange` a row drags to a new place. With
//! `ctl.copy` on its rows, a row's own menu (a right click) offers to
//! duplicate its item.

use std::collections::BTreeMap;

use egui::{Margin, Sense, Stroke, Ui, pos2, vec2};
use panel_spec::catalog::{BUILT_IN_COLUMNS, LEAD_COLUMN};
use panel_spec::slice::{ModelSlice, PartStatus, SliceItem};
use serde_json::{Value, json};

use crate::fields::{FieldKind, count_rows, from_schema, from_values, humanize, json_text};
use crate::fit;
use crate::states;
use crate::view::{ComponentState, Props, ViewComponent, ViewCx, ViewResponse};
use crate::views::{
    RUNNING_BADGE, TITLE_FIELDS, busy_items, drag_item, item_menu, item_title, part_status_text,
    running_badge, share_leading,
};

/// The kind of a project's files.
pub const FILE_KIND: &str = "file";
/// The kind of an agent's tasks.
pub const TASK_KIND: &str = "task";
/// A row's height.
pub const ROW: f32 = 30.0;
/// The header's height.
pub const HEADER: f32 = 30.0;
/// The tallest the rows get before they scroll.
pub const MAX_ROWS_HEIGHT: f32 = 400.0;
/// How many rows a table filling its pane shows at least.
pub const LEAST_ROWS: usize = 4;
/// A cell's side padding.
pub const PAD: f32 = 8.0;
/// The narrowest a column gets.
pub const MIN_COLUMN: f32 = 56.0;
/// The narrowest the first column (what each row is) gets before the
/// last columns are left out: until then every column shrinks, its header
/// and cells cut short with an ellipsis.
pub const MIN_LEAD: f32 = 100.0;
/// What a numeric last column keeps clear on its right, where the vertical
/// scroll bar floats over the rows.
pub const GUTTER: f32 = 14.0;
/// What the table's own frame leaves inside its hairline, on each side.
pub const INSET: f32 = 4.0;
/// The widest a column counts towards what its table asks of the split
/// it is in: a longer text is cut, and read whole on hover, as a list
/// leaves the whole to the detail beside it.
pub const FULL_COLUMN: f32 = 240.0;
/// The most columns a table makes by itself.
pub const AUTO_COLUMNS: usize = 5;
/// What marks the sorted column, ascending and descending.
pub const SORT_MARKS: [&str; 2] = [" ^", " v"];
/// The prefix of a column that shows a file's status.
pub const PART_STATUS: &str = panel_spec::catalog::PART_STATUS_COLUMN;
/// The prefix of a column that shows how long a file's sound or clip
/// runs.
pub const PART_LENGTH: &str = panel_spec::catalog::PART_LENGTH_COLUMN;
/// How many rows a column is asked about beyond their own values (the
/// names of what they link to, how long their files run): the ones a
/// table measures its columns by.
pub const ASKED_ROWS: usize = 200;

/// `view.table`.
pub struct Table;

/// One column: what it shows, and its header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    /// A field name, `key`, `kind`, or `part_status:<slot>`.
    pub spec: String,
    /// What the header says.
    pub header: String,
    /// What its numbers count, from its field's `format` of `unit:<unit>`.
    pub unit: Option<String>,
    /// Whether it counts or measures (a number or size): narrow, and its
    /// header and cells right-aligned, so the digits line up.
    pub numeric: bool,
    /// The one unit a column of byte counts is read in, by its place in
    /// [`SIZE_UNITS`], from its largest value ([`with_sizes`]); `None`
    /// reads each count in its own.
    pub size_unit: Option<usize>,
    /// Whether its rows are files, as the binding says (its kind is `file`
    /// or extends it): a file's name then shows its path.
    pub files: bool,
    /// What the kind's schema gives a row that has set nothing for it: shown
    /// as the form shows it ([`with_units`] reads it).
    pub default: Option<Value>,
    /// Whether it leads the table: a row with nothing in it is called by its
    /// title ([`item_title`]) instead, so a row always says which item it is.
    pub lead: bool,
    /// Whether the kind's schema has a field of this name: its value is
    /// what is shown, never the built-in column of the same name (a
    /// track's `key` is its musical key, not the item's).
    pub own: bool,
    /// What it says of a row that the row's own values don't, by the
    /// row's key ([`with_said`]): a link's column the names of the items
    /// linked, a length column how long the file runs.
    pub said: BTreeMap<String, String>,
    /// What its values are read as, by its field's schema: dates, colors
    /// and web addresses each read their own way ([`with_units`] sets it).
    pub held: Held,
}

/// How long `ms` is, as a list says it: `0:31`, `12:05`, `1:02:03`.
pub fn length_text(ms: u64) -> String {
    let seconds = (ms + 500) / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, (seconds / 60) % 60, seconds % 60);
    match hours {
        0 => format!("{minutes}:{seconds:02}"),
        _ => format!("{hours}:{minutes:02}:{seconds:02}"),
    }
}

/// `columns` with what each says of `items` beyond their own values
/// ([`Column::said`]), asked of the host for the first [`ASKED_ROWS`]:
///
/// - a column named for one of the items' links says the names of the
///   items linked, as the form's picker calls them (live, a level's
///   Tileset and Music columns were blank: a link is no field);
/// - a `part_length:<slot>` column says how long the slot's sound or clip
///   runs, once the host has measured it.
pub fn with_said(columns: Vec<Column>, cx: &ViewCx<'_>, items: &[SliceItem]) -> Vec<Column> {
    let mut picks: BTreeMap<String, std::sync::Arc<Vec<panel_spec::Pick>>> = BTreeMap::new();
    let mut called = |key: &String| {
        let (kind, id) = key.split_once('/').unwrap_or(("", key));
        let known = picks
            .entry(kind.to_owned())
            .or_insert_with(|| cx.host.pickable(kind, &serde_json::Map::new()));
        let pick = known.iter().find(|pick| pick.key == *key);
        pick.map_or_else(|| id.to_owned(), |pick| pick.label.clone())
    };
    columns
        .into_iter()
        .map(|mut column| {
            for item in items.iter().take(ASKED_ROWS) {
                let length = column.spec.strip_prefix(PART_LENGTH);
                let text = match (length, item.refs.get(&column.spec)) {
                    (Some(slot), _) => cx.host.duration_ms(&item.key, slot).map(length_text),
                    (None, Some(keys)) if !item.fields.contains_key(&column.spec) => {
                        let names: Vec<String> = keys.iter().map(&mut called).collect();
                        Some(names.join(", "))
                    }
                    _ => None,
                };
                column
                    .said
                    .extend(text.map(|text| (item.key.clone(), text)));
            }
            // A length reads as a number does: narrow, its digits in line.
            column.numeric |= column.spec.starts_with(PART_LENGTH);
            column
        })
        .collect()
}

/// The units a count of bytes is read in, smallest first.
pub const SIZE_UNITS: [&str; 4] = ["bytes", "KB", "MB", "GB"];

/// `columns` with the unit each field's schema says its numbers count in
/// (`format: unit:bytes`), by the items' kind's `schema`.
pub fn with_units(columns: Vec<Column>, schema: Option<&Value>) -> Vec<Column> {
    let Some(schema) = schema else {
        return columns;
    };
    let fields = from_schema(schema);
    columns
        .into_iter()
        .map(|column| {
            let field = fields.iter().find(|field| field.key == column.spec);
            Column {
                unit: field.and_then(|field| field.unit.clone()),
                default: field.and_then(|field| field.default.clone()),
                own: field.is_some(),
                held: field.map_or(Held::Plain, |field| Held::of(&field.kind)),
                numeric: field.is_some_and(|field| {
                    matches!(field.kind, FieldKind::Number | FieldKind::Integer)
                }),
                ..column
            }
        })
        .collect()
}

/// `columns` of byte counts set to read in one unit, the one their largest
/// value in `items` reads best in, so a size column never mixes `417 bytes`
/// and `2.6 MB`.
pub fn with_sizes(columns: Vec<Column>, items: &[SliceItem]) -> Vec<Column> {
    columns
        .into_iter()
        .map(|column| {
            let most = items
                .iter()
                .filter_map(|item| item.fields.get(&column.spec).and_then(Value::as_f64))
                .fold(0.0_f64, f64::max);
            let size_unit = (column.unit.as_deref() == Some("bytes")).then(|| unit_of(most));
            Column {
                size_unit,
                ..column
            }
        })
        .collect()
}

/// The place in [`SIZE_UNITS`] of the unit `bytes` reads best in.
fn unit_of(bytes: f64) -> usize {
    let mut size = bytes / 1024.0;
    let mut unit = 0;
    while size >= 1.0 && unit < SIZE_UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    unit
}

/// `bytes` in the unit `unit` of [`SIZE_UNITS`]: `417 bytes`, `0.4 KB`,
/// `<0.1 MB` for what rounds to nothing.
pub fn in_unit(bytes: f64, unit: usize) -> String {
    if unit == 0 {
        let count = bytes as u64;
        return format!("{count} {}", if count == 1 { "byte" } else { "bytes" });
    }
    let size = bytes / 1024.0_f64.powi(unit as i32);
    match size < 0.05 && bytes > 0.0 {
        true => format!("<0.1 {}", SIZE_UNITS[unit]),
        false => format!("{size:.1} {}", SIZE_UNITS[unit]),
    }
}

/// `columns` marking numeric each whose `items` values are all numbers
/// (at least one), for the fields no schema says.
pub fn with_numbers(columns: Vec<Column>, items: &[SliceItem]) -> Vec<Column> {
    columns
        .into_iter()
        .map(|column| {
            let mut values = items
                .iter()
                .take(200)
                .filter_map(|item| item.fields.get(&column.spec))
                .peekable();
            let numbers = values.peek().is_some() && values.all(Value::is_number);
            Column {
                numeric: column.numeric || numbers,
                ..column
            }
        })
        .collect()
}

/// What `column` shows for `item`, as read: a number in its column's unit
/// (`4 tiles per second`), a count of bytes as a size (`2.7 KB`; live run
/// 10's Godot table listed bare byte counts).
pub fn shown(item: &SliceItem, column: &Column) -> String {
    let text = cell_of(item, column);
    if let Some(said) = column.held.said(&text) {
        return said;
    }
    let number = item
        .fields
        .get(&column.spec)
        .or(column.default.as_ref())
        .and_then(Value::as_f64);
    match (column.unit.as_deref(), number) {
        (Some("bytes"), Some(bytes)) => match column.size_unit {
            Some(unit) => in_unit(bytes, unit),
            None => human_size(bytes as u64),
        },
        (Some(unit), Some(_)) => format!("{text} {unit}"),
        _ => text,
    }
}

/// `bytes` as a size: `417 bytes`, `2.7 KB`, `1.4 MB`.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 3] = ["KB", "MB", "GB"];
    if bytes < 1024 {
        return format!("{bytes} {}", if bytes == 1 { "byte" } else { "bytes" });
    }
    let mut size = bytes as f64 / 1024.0;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    format!("{size:.1} {}", UNITS[unit])
}

/// The columns for `items`: the prop's, else the schema's, else the
/// values'. What each row is comes first: a `columns` prop that names
/// no identity column (only statuses, say) gets the title in front. A
/// file's path says which file it is, when the binding lists files (the
/// binding decides, never the rows, so the columns stay put as rows come
/// and go and sort state keeps its column).
pub fn columns_for(props: &Props<'_>, cx: &ViewCx<'_>, items: &[SliceItem]) -> Vec<Column> {
    let mut named = props.strings("columns");
    let files = bound_to(cx, FILE_KIND);
    // The column the panel says each row is known by (a finding's claim).
    let lead = props.str(LEAD_COLUMN);
    let specs: Vec<String> = if named.is_empty() {
        automatic(cx, items, files)
    } else {
        let says = |spec: &String| is_identity(spec, files) || Some(spec.as_str()) == lead;
        if !named.iter().any(says) {
            named.insert(0, "title".to_owned());
        }
        named
    };
    let columns: Vec<Column> = specs
        .into_iter()
        .map(|spec| Column {
            header: match (
                spec.strip_prefix(PART_STATUS),
                spec.strip_prefix(PART_LENGTH),
            ) {
                (Some(slot), _) => format!("{} status", humanize(slot)),
                (None, Some(_)) => "Length".to_owned(),
                (None, None) => humanize(&spec),
            },
            spec,
            unit: None,
            numeric: false,
            size_unit: None,
            files,
            default: None,
            lead: false,
            own: false,
            said: BTreeMap::new(),
            held: Held::Plain,
        })
        .collect();
    let columns = columns
        .into_iter()
        .enumerate()
        .map(|(at, column)| Column {
            lead: at == 0,
            ..column
        })
        .collect();
    let schema = kind_of(cx, items).and_then(|kind| cx.host.kind_schema(kind));
    let columns = with_sizes(
        with_numbers(with_units(columns, schema.as_ref()), items),
        items,
    );
    with_said(columns, cx, items)
}

/// Whether the binding lists `core` items, or a kind extending it.
pub fn bound_to(cx: &ViewCx<'_>, core: &str) -> bool {
    cx.kind
        .is_some_and(|kind| crate::view::kind_is(cx.host, kind, core))
}

/// The kind of the rows: the binding's, else the first row's.
fn kind_of<'a>(cx: &ViewCx<'a>, items: &'a [SliceItem]) -> Option<&'a str> {
    cx.kind
        .or_else(|| items.first().map(|first| first.kind.as_str()))
}

/// Whether the column `spec` says which item a row is: its key or a
/// title-like field, or its path when the rows are `files`.
fn is_identity(spec: &str, files: bool) -> bool {
    spec == "key" || TITLE_FIELDS.contains(&spec) || (files && spec == "path")
}

/// The title (what each row is; a file's path when the rows are `files`),
/// then the first few short fields of the items' kind, else of their
/// values: no second title-like field, no prose, no link, nothing a cell
/// can't show.
fn automatic(cx: &ViewCx<'_>, items: &[SliceItem], files: bool) -> Vec<String> {
    let Some(kind) = kind_of(cx, items) else {
        return Vec::new();
    };
    let fields = match cx.host.kind_schema(kind) {
        Some(schema) => from_schema(&schema),
        None => {
            let mut all = serde_json::Map::new();
            for item in items.iter().take(20) {
                for (key, value) in &item.fields {
                    all.entry(key.clone()).or_insert_with(|| value.clone());
                }
            }
            from_values(&all)
        }
    };
    let lead = if files { "path" } else { "title" };
    let mut keys = vec![lead.to_owned()];
    keys.extend(
        fields
            .into_iter()
            .filter(|field| {
                !field.multiline
                    && !is_identity(&field.key, files)
                    && !matches!(
                        field.kind,
                        FieldKind::Unsupported
                            | FieldKind::Object(_)
                            | FieldKind::Item { link: true, .. }
                    )
            })
            .map(|field| field.key),
    );
    keys.truncate(AUTO_COLUMNS);
    keys
}

/// What `column` shows for `item`, a file's name as its path when the
/// column's rows are files or the item is one.
fn cell_of(item: &SliceItem, column: &Column) -> String {
    if let Some(said) = column.said.get(&item.key) {
        return said.clone();
    }
    let file = column.files || item.kind == FILE_KIND;
    let own = column.own && BUILT_IN_COLUMNS[..2].contains(&column.spec.as_str());
    let text = match (item.fields.get(&column.spec), &column.default) {
        (None, Some(default)) => value_text(&column.spec, Some(default)),
        // The kind's own field, where a built-in column has its name.
        (value, _) if own => value_text(&column.spec, value),
        _ => cell_as(item, &column.spec, file),
    };
    match column.lead && text.trim().is_empty() {
        true => item_title(item),
        false => text,
    }
}

/// What a column shows for `item`.
pub fn cell(item: &SliceItem, spec: &str) -> String {
    cell_as(item, spec, item.kind == FILE_KIND)
}

/// What the column `spec` shows for `item`, a `file`'s name as its path.
fn cell_as(item: &SliceItem, spec: &str, file: bool) -> String {
    if let Some(slot) = spec.strip_prefix(PART_STATUS) {
        // The part a view of the slot shows (a sprite's sheet, not its
        // index recorded first).
        return item
            .media_part(slot)
            .map_or("not made yet", |part| part_status_text(part.status))
            .to_owned();
    }
    match spec {
        // A field of the item wins over the built-in of its name.
        "key" if !item.fields.contains_key(spec) => item.key.clone(),
        "kind" if !item.fields.contains_key(spec) => item.kind.clone(),
        "title" if !item.fields.contains_key("title") => item_title(item),
        // A file by its path, so its folder shows (live run 12's code
        // list read "player.gd").
        "name" if file => {
            let field = |name: &str| item.fields.get(name).and_then(Value::as_str);
            match (field("name"), field("path")) {
                (Some(name), Some(path)) if path.rsplit('/').next() == Some(name) => {
                    path.to_owned()
                }
                (name, _) => name.unwrap_or_default().to_owned(),
            }
        }
        _ => value_text(spec, item.fields.get(spec)),
    }
}

/// What a cell of the field `spec` shows for its `value`, empty for none.
fn value_text(spec: &str, value: Option<&Value>) -> String {
    match value {
        Some(Value::Bool(on)) => (if *on { "Yes" } else { "No" }).to_owned(),
        // A list of objects by how many, as "6 tiles", not as JSON
        // (live run 2026-11-10's tile sets).
        Some(Value::Array(rows)) if !rows.is_empty() && rows.iter().all(Value::is_object) => {
            count_rows(rows.len(), &humanize(spec), None)
        }
        Some(value) => json_text(value),
        None => String::new(),
    }
}

/// The row order: by the sort's column (numbers as numbers), else as given
/// (`tasks`, or rows that are all tasks, newest first: their ids are made
/// in time order). Each row's sort key is made once, never per comparison.
pub fn sorted(
    items: &[SliceItem],
    columns: &[Column],
    sort: Option<(usize, bool)>,
    tasks: bool,
) -> Vec<usize> {
    let mut order: Vec<usize> = (0..items.len()).collect();
    let Some((column, descending)) = sort.filter(|(column, _)| *column < columns.len()) else {
        if tasks || items.iter().all(|item| item.kind == TASK_KIND) {
            order.sort_by(|a, b| items[*b].key.cmp(&items[*a].key));
        }
        return order;
    };
    let texts: Vec<String> = items
        .iter()
        .map(|item| cell_of(item, &columns[column]))
        .collect();
    let numbers: Vec<Option<f64>> = texts.iter().map(|text| text.trim().parse().ok()).collect();
    let numeric = !texts.is_empty() && numbers.iter().all(Option::is_some);
    let folded: Vec<String> = match numeric {
        true => Vec::new(),
        false => texts.iter().map(|text| text.to_lowercase()).collect(),
    };
    order.sort_by(|a, b| {
        let by = if numeric {
            numbers[*a]
                .partial_cmp(&numbers[*b])
                .unwrap_or(std::cmp::Ordering::Equal)
        } else {
            folded[*a].cmp(&folded[*b])
        };
        if descending { by.reverse() } else { by }
    });
    order
}

impl ViewComponent for Table {
    fn id(&self) -> &'static str {
        "view.table"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        props: &Props<'_>,
        state: &mut ComponentState,
    ) -> ViewResponse {
        // The note is shown in every state, under the table, and the rows
        // leave it room: the table's bottom edge, the space after it and
        // the note's lines.
        let note = caption(ui, cx.theme, props);
        let under = ui.spacing().item_spacing.y + INSET;
        let reserved = note.as_ref().map_or(0.0, |galley| galley.size().y + under);
        let out = self.table(ui, cx, slice, props, state, reserved);
        if let Some(galley) = note {
            ui.add_space(INSET);
            ui.add(egui::Label::new(egui::WidgetText::Galley(galley)));
        }
        out
    }
}

impl Table {
    /// The table, or the state in its place, leaving `reserved` height under
    /// its rows for the caption.
    fn table(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        props: &Props<'_>,
        state: &mut ComponentState,
        reserved: f32,
    ) -> ViewResponse {
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return ViewResponse::default();
        }
        let ModelSlice::Collection { items } = slice else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return ViewResponse::default();
        };
        let theme = cx.theme;
        let top = ui.cursor().top();
        let kept = super::with_extensions(items, props);
        let items = kept.as_slice();
        if items.is_empty() {
            states::empty(ui, theme, cx.empty_hint);
            return ViewResponse::default();
        }
        let columns = columns_for(props, cx, items);
        let sort = state
            .get("sort")
            .and_then(|sort| Some((sort.get(0)?.as_u64()? as usize, sort.get(1)?.as_bool()?)));
        let order = sorted(items, &columns, sort, bound_to(cx, TASK_KIND));
        let mut out = ViewResponse::default();
        let mut header_hit = None;
        egui::Frame::NONE
            .fill(theme.raised)
            .stroke(Stroke::new(1.0, theme.hairline))
            .corner_radius(theme.radius)
            .inner_margin(Margin::same(INSET as i8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                // What it needs to show every cell of every column whole,
                // for the split it is beside to widen its pane to that.
                let natural = natural_widths(ui, cx, items, &columns);
                crate::view::keep_least_width(ui, cx, least_width(&natural));
                // The columns there is room for, each still readable: what
                // each row is, then where it stands, then the rest.
                let fit = columns_that_fit(columns.len(), ui.available_width());
                let kept = kept_columns(&columns, fit);
                let pick = |keep: bool| -> Vec<Column> {
                    (0..columns.len())
                        .filter(|at| kept.contains(at) == keep)
                        .map(|at| columns[at].clone())
                        .collect()
                };
                let (shown, left_out) = (pick(true), pick(false));
                let columns = shown.as_slice();
                let widths = widths(ui, cx, items, columns);
                let marked =
                    sort.and_then(|(at, down)| Some((kept.iter().position(|k| *k == at)?, down)));
                header_hit =
                    header(ui, cx, columns, &widths, marked).and_then(|at| kept.get(at).copied());
                let arrange = cx.needs.reorder && sort.is_none();
                // It grows: in its pane, it needs what stands over its rows,
                // a few of them, its bottom edge and its note.
                let few = order.len().min(LEAST_ROWS) as f32 * ROW;
                let edge = INSET + 1.0;
                let least = ui.cursor().top() - top + few + edge + reserved;
                crate::view::keep_least_height(ui, cx, least);
                let (most, least) =
                    rows_height(cx.fill, ui.available_height() - reserved, order.len());
                let busy = busy_items(cx);
                egui::ScrollArea::vertical()
                    .id_salt(cx.id.with("rows"))
                    .max_height(most)
                    .min_scrolled_height(least)
                    .auto_shrink([false, !cx.fill])
                    .show_rows(ui, ROW, order.len(), |ui, shown| {
                        for at in shown {
                            let item = &items[order[at]];
                            let running = busy.contains(&item.key);
                            let response =
                                row(ui, cx, item, (columns, &widths, &left_out), (at, running));
                            if response.clicked() {
                                out.clicked = Some(item.key.clone());
                            }
                            if response.hovered() {
                                out.hovered = Some(item.key.clone());
                            }
                            if arrange {
                                drag_item(ui, cx, state, &item.key, at, &response, &mut out);
                            }
                            item_menu(cx, &item.key, &response, &mut out);
                        }
                    });
            });
        if let Some(column) = header_hit {
            let descending = sort.is_some_and(|(have, down)| have == column && !down);
            state["sort"] = json!([column, descending]);
        }
        out
    }
}

/// The table's caption laid out in secondary text, wrapped to the table's
/// width: a constant note under it. `None` when the prop is absent or
/// blank.
fn caption(
    ui: &Ui,
    theme: &crate::Theme,
    props: &Props<'_>,
) -> Option<std::sync::Arc<egui::Galley>> {
    let note = props
        .str("caption")
        .map(str::trim)
        .filter(|n| !n.is_empty())?;
    Some(ui.painter().layout(
        note.to_owned(),
        theme.font(theme.caption_size),
        theme.text_secondary,
        ui.available_width(),
    ))
}

/// The most and least height of the rows under the header, `room` being
/// the height left in the table: a table filling its pane runs to the
/// bottom; any other stops at its rows, at most [`MAX_ROWS_HEIGHT`].
pub fn rows_height(fill: bool, room: f32, rows: usize) -> (f32, f32) {
    let natural = rows as f32 * ROW;
    if fill && room.is_finite() {
        let most = room.max(ROW);
        return (most, most);
    }
    (MAX_ROWS_HEIGHT, natural.min(MAX_ROWS_HEIGHT))
}

/// Raise each width under its `floor` (a header's own width) to it,
/// taking what that costs from the columns with more than their floor, in
/// proportion to what they have to spare. When they don't have enough,
/// the widths stay as they were.
pub fn keep_floors(widths: &[f32], floors: &[f32]) -> Vec<f32> {
    let short: f32 = widths
        .iter()
        .zip(floors)
        .map(|(width, floor)| (floor - width).max(0.0))
        .sum();
    let spare: f32 = widths
        .iter()
        .zip(floors)
        .map(|(width, floor)| (width - floor).max(0.0))
        .sum();
    if short <= 0.0 || spare < short {
        return widths.to_vec();
    }
    let keep = 1.0 - short / spare;
    widths
        .iter()
        .zip(floors)
        .map(|(width, floor)| match width < floor {
            true => *floor,
            false => floor + (width - floor) * keep,
        })
        .collect()
}

/// Each column's width: as wide as its widest text, shared out to fit,
/// every header shown whole when there is room for that, else cut short.
fn widths(ui: &Ui, cx: &ViewCx<'_>, items: &[SliceItem], columns: &[Column]) -> Vec<f32> {
    let caption = cx.theme.font(cx.theme.caption_size);
    let floors: Vec<f32> = columns
        .iter()
        .map(|column| fit::natural(ui, &column.header, caption.clone()) + 2.0 * PAD + 2.0)
        .collect();
    let natural = natural_widths(ui, cx, items, columns);
    let numeric: Vec<bool> = columns.iter().map(|column| column.numeric).collect();
    let shared = share_numeric(&natural, &numeric, ui.available_width(), MIN_COLUMN);
    keep_floors(&shared, &floors)
}

/// [`share_leading`], except that when every column fits, the `numeric`
/// ones keep their natural width (they are narrow) and the text columns
/// take the rest of `room`, in proportion.
pub fn share_numeric(natural: &[f32], numeric: &[bool], room: f32, least: f32) -> Vec<f32> {
    let total: f32 = natural.iter().sum();
    let of = |wanted: bool| -> f32 {
        natural
            .iter()
            .zip(numeric)
            .filter(|(_, numeric)| **numeric == wanted)
            .map(|(width, _)| width)
            .sum()
    };
    let (counts, texts) = (of(true), of(false));
    if total > room || counts == 0.0 || texts == 0.0 {
        return share_leading(natural, room, least);
    }
    let scale = (room - counts) / texts;
    natural
        .iter()
        .zip(numeric)
        .map(|(width, numeric)| if *numeric { *width } else { width * scale })
        .collect()
}

/// Each column's natural width: its widest text (of the first 200 rows,
/// or its heading) with its padding, at least a column's narrowest.
fn natural_widths(ui: &Ui, cx: &ViewCx<'_>, items: &[SliceItem], columns: &[Column]) -> Vec<f32> {
    let font = cx.theme.font(cx.theme.body_size);
    columns
        .iter()
        .enumerate()
        .map(|(at, column)| {
            let heading = fit::natural(ui, &column.header, font.clone()) + 14.0;
            items
                .iter()
                .take(200)
                .map(|item| {
                    fit::natural(ui, &shown(item, column), font.clone()) + cells::lead(item, column)
                })
                .fold(heading, f32::max)
                .max(MIN_COLUMN - 2.0 * PAD)
                + 2.0 * PAD
                + right_gutter(columns, at)
        })
        .collect()
}

/// Which `fit` of `columns` a narrow table keeps, in their order: the
/// first (what each row is), then the ones that say where a row stands (a
/// file's status, a `status` field), then the rest from the first; the
/// others are left out, and shown when a row is hovered.
pub fn kept_columns(columns: &[Column], fit: usize) -> Vec<usize> {
    let standing =
        |column: &Column| column.spec.starts_with(PART_STATUS) || column.spec == "status";
    let (status, rest): (Vec<usize>, Vec<usize>) =
        (1..columns.len()).partition(|at| standing(&columns[*at]));
    let mut kept: Vec<usize> = std::iter::once(0)
        .filter(|_| !columns.is_empty())
        .chain(status)
        .chain(rest)
        .take(fit)
        .collect();
    kept.sort_unstable();
    kept
}

/// What the `left_out` columns say of `item`, one `Header: value` each,
/// for the hover over a row of a table too narrow to show them.
pub fn rest_of(item: &SliceItem, left_out: &[Column]) -> String {
    left_out
        .iter()
        .map(|column| format!("{}: {}", column.header, shown(item, column)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// How many of `count` columns, from the first, fit in `room` still
/// readable: the first at least [`MIN_LEAD`] wide, each other at least
/// [`MIN_COLUMN`]. Columns shrink, their headers and cells cut short,
/// before any is left out; only then do the last go, as a narrow list
/// leaves them to the details beside it (the last resort, for a window
/// too narrow for the table and what is beside it: a split first widens
/// the table's pane to [`least_width`]). Always at least one of some.
pub fn columns_that_fit(count: usize, room: f32) -> usize {
    let others = ((room - MIN_LEAD) / MIN_COLUMN).floor().max(0.0) as usize;
    count.min(1 + others)
}

/// The width a table whose columns are `natural` wide needs to show every
/// cell whole, within reason: each column up to [`FULL_COLUMN`], and at
/// least the room [`columns_that_fit`] keeps them all in (the lead at
/// [`MIN_LEAD`], every other at [`MIN_COLUMN`]); in its frame, the
/// hairline and inset on each side, and a point over so a pane sized to
/// it exactly isn't short by a rounding.
pub fn least_width(natural: &[f32]) -> f32 {
    let readable = MIN_LEAD + MIN_COLUMN * natural.len().saturating_sub(1) as f32;
    let whole: f32 = natural.iter().map(|width| width.min(FULL_COLUMN)).sum();
    readable.max(whole) + 2.0 * (INSET + 1.0) + 1.0
}

/// What the column `at` of `columns` keeps clear on its right: a numeric
/// last column leaves [`GUTTER`] for the scroll bar.
pub fn right_gutter(columns: &[Column], at: usize) -> f32 {
    if columns[at].numeric && at + 1 == columns.len() {
        GUTTER
    } else {
        0.0
    }
}

/// How far in from a row's right edge its running badge goes: left of a
/// numeric last column, so the badge never covers its number.
pub fn badge_inset(columns: &[Column], widths: &[f32]) -> f32 {
    match (columns.last(), widths.last()) {
        (Some(last), Some(width)) if last.numeric => *width,
        _ => 0.0,
    }
}

/// The column a running row's badge sits at the end of: the last, or the
/// one before a numeric last column ([`badge_inset`]).
pub fn badge_column(columns: &[Column]) -> usize {
    let last = columns.len().saturating_sub(1);
    match columns.last() {
        Some(column) if column.numeric => last.saturating_sub(1),
        _ => last,
    }
}

/// The room a running row's badge takes at the end of its column, a
/// little space before it included.
fn badge_room(ui: &Ui, theme: &crate::Theme) -> f32 {
    let galley = ui.painter().layout_no_wrap(
        RUNNING_BADGE.to_owned(),
        theme.font(theme.caption_size),
        theme.pending,
    );
    galley.size().x + BADGE_CHROME + PAD / 2.0
}

/// What a running badge adds around its word: its dot and its ends.
pub const BADGE_CHROME: f32 = 16.0;

/// Where a text of `text_width` starts in `column`'s cell of `width` at
/// `left`: after its padding, or, for a numeric column, flush right of what
/// it leaves clear (`gutter`).
pub fn aligned(column: &Column, left: f32, width: f32, text_width: f32, gutter: f32) -> f32 {
    if column.numeric {
        (left + width - PAD - gutter - text_width).max(left + PAD)
    } else {
        left + PAD
    }
}

/// The header row; the column clicked, to sort by.
fn header(
    ui: &mut Ui,
    cx: &ViewCx<'_>,
    columns: &[Column],
    widths: &[f32],
    sort: Option<(usize, bool)>,
) -> Option<usize> {
    let theme = cx.theme;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEADER), Sense::hover());
    let mut left = rect.left();
    let mut hit = None;
    for (at, (column, width)) in columns.iter().zip(widths).enumerate() {
        let cell = egui::Rect::from_min_size(pos2(left, rect.top()), vec2(*width, HEADER));
        let gutter = right_gutter(columns, at);
        let response = ui.interact(cell, cx.id.with(("header", at)), Sense::click());
        let mut label = column.header.clone();
        if let Some((have, descending)) = sort
            && have == at
        {
            label.push_str(SORT_MARKS[usize::from(descending)]);
        }
        let (galley, _) = fit::line(
            ui,
            &label,
            theme.font(theme.caption_size),
            width - 2.0 * PAD - gutter,
        );
        let top = cell.center().y - galley.size().y / 2.0;
        let x = aligned(column, cell.left(), *width, galley.size().x, gutter);
        ui.painter()
            .galley(pos2(x, top), galley, theme.text_secondary);
        let name = column.header.clone();
        response
            .widget_info(move || egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone()));
        if response.clicked() {
            hit = Some(at);
        }
        left += width;
    }
    ui.painter().hline(
        rect.x_range(),
        rect.bottom(),
        Stroke::new(1.0, theme.hairline),
    );
    hit
}

/// The field an item keeps the whole of a title it shortened in.
pub const OPENING: &str = "opening";

/// What hovering a row of `item` says: the whole of each of its `cut`
/// cells (live run 11's Decisions cut a summary that could be read
/// nowhere), the whole of a title the item shortened itself
/// ([`OPENING`]: a conversation's first line), then what the `left_out`
/// columns say ([`rest_of`]); `None` when every cell shows whole.
pub fn row_hover(item: &SliceItem, cut: &[&Column], left_out: &[Column]) -> Option<String> {
    let mut lines: Vec<String> = cut.iter().map(|column| shown(item, column)).collect();
    let opening = item.fields.get(OPENING).and_then(Value::as_str);
    lines.extend(
        opening
            .filter(|whole| !lines.iter().any(|line| line == whole))
            .map(str::to_owned),
    );
    if !left_out.is_empty() {
        lines.push(rest_of(item, left_out));
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Why each part a status column of `columns` shows of `item` reads out of
/// date because its file no longer meets what the item asks of it now
/// ([`panel_spec::slice::SliceSpec::unmet`]), a line each in the
/// contract's own words (`Music is out of date: expected ..., found ...`),
/// each problem about a place in the file said at it, as its other tellings
/// say it (`at /grid/0/1: expected ...`). Nothing for a part that reads
/// otherwise.
pub fn out_of_date(item: &SliceItem, columns: &[Column]) -> Vec<String> {
    let slots = columns
        .iter()
        .filter_map(|column| column.spec.strip_prefix(PART_STATUS));
    slots
        .filter_map(|slot| {
            let part = item.media_part(slot)?;
            let unmet = &item.specs.get(slot)?.unmet;
            let why: Vec<String> = unmet
                .iter()
                .map(|error| {
                    let what = format!("expected {}, found {}", error.expected, error.actual);
                    match error.pointer.is_empty() {
                        true => what,
                        false => format!("at {}: {what}", error.pointer),
                    }
                })
                .collect();
            let stale = part.status == PartStatus::Stale && !why.is_empty();
            stale.then(|| format!("{} is out of date: {}", humanize(slot), why.join("; ")))
        })
        .collect()
}

/// One row; its response (click, hover, drag). What it can't show whole
/// (its cut cells, the `left_out` columns) is told on hover, and is its
/// accessibility value, so a reader or a headless listing of the panel
/// gets it too.
fn row(
    ui: &mut Ui,
    cx: &ViewCx<'_>,
    item: &SliceItem,
    (columns, widths, left_out): (&[Column], &[f32], &[Column]),
    (at, running): (usize, bool),
) -> egui::Response {
    let theme = cx.theme;
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click_and_drag());
    let picked = cx.selected.contains(&item.key);
    if picked {
        ui.painter()
            .rect_filled(rect, 6.0, theme.accent.gamma_multiply(0.22));
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 6.0, theme.raised_hover);
    } else if at % 2 == 1 {
        ui.painter()
            .rect_filled(rect, 6.0, theme.raised_hover.gamma_multiply(0.4));
    }
    let mut left = rect.left();
    let mut cut = Vec::new();
    // A running row's badge has its own room at the end of the column it
    // sits in: that column's text stops short of it.
    let badge = running.then(|| (badge_column(columns), badge_room(ui, theme)));
    for (place, (column, width)) in columns.iter().zip(widths).enumerate() {
        let text = shown(item, column);
        let gutter = match badge {
            Some((at, room)) if at == place => right_gutter(columns, place) + room,
            _ => right_gutter(columns, place),
        };
        // A color's cell starts with its swatch.
        let lead = cells::lead(item, column);
        let room = width - 2.0 * PAD - gutter - lead;
        let (galley, short) = fit::line(ui, &text, theme.font(theme.body_size), room);
        if short {
            cut.push(place);
        }
        let top = rect.center().y - galley.size().y / 2.0;
        let x = aligned(column, left, *width, galley.size().x + lead, gutter);
        if let Some(rgb) = cells::swatch_of(item, column) {
            cells::paint_swatch(ui, theme, rgb, x, rect.center().y);
        }
        let tint = cells::tint(theme, item, column);
        ui.painter().galley(pos2(x + lead, top), galley, tint);
        left += width;
    }
    let mut label = columns
        .first()
        .map(|column| shown(item, column))
        .unwrap_or_default();
    if running {
        let corner = pos2(
            rect.right() - PAD - badge_inset(columns, widths),
            rect.center().y - theme.caption_size / 2.0 - 2.0,
        );
        running_badge(ui, theme, corner);
        label = format!("{label} ({RUNNING_BADGE})");
    }
    let cut: Vec<&Column> = cut.iter().map(|at| &columns[*at]).collect();
    let mut lines: Vec<String> = row_hover(item, &cut, left_out).into_iter().collect();
    lines.extend(out_of_date(item, columns));
    let hidden = (!lines.is_empty()).then(|| lines.join("\n"));
    let told = hidden.clone();
    response.widget_info(move || egui::WidgetInfo {
        current_text_value: told.clone(),
        ..egui::WidgetInfo::selected(egui::Role::Button, true, picked, label.clone())
    });
    match hidden {
        Some(text) => response.on_hover_text(text),
        None => response,
    }
}

mod cells;
pub use cells::Held;

#[cfg(test)]
mod tests;

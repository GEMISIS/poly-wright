//! Reading what arrives on ports and in props: text, JSON, tables, series,
//! statuses, progress, and the click events elements emit. Pure functions,
//! unit-tested without a window.

use pipeui_core::doc::Element;
use pipeui_core::mime::Mime;
use pipeui_core::payload::Payload;
use pipeui_core::wellknown::{
    self, Column, Event, Exit, Level, Modifiers, Progress, Run, RunState, Series, Status, Table,
};
use serde_json::Value;

/// A payload as text to show: text as itself, a JSON string as its
/// content, other JSON scalars as written, anything else pretty-printed.
/// Bytes that are not UTF-8 show lossily.
pub fn text_of(payload: &Payload) -> String {
    if let Some(value) = payload
        .mime
        .is_json()
        .then(|| payload.as_json().ok())
        .flatten()
    {
        return json_text(&value);
    }
    String::from_utf8_lossy(&payload.data).into_owned()
}

/// What a text element says of `payload`, and at what level: an object with
/// a `text` field says that (and its `level`, when it names one); any other
/// object a short summary of its fields; everything else as [`text_of`].
/// Never raw JSON for an object.
pub fn spoken(payload: &Payload) -> (String, Option<Level>) {
    let object = payload
        .mime
        .is_json()
        .then(|| payload.as_json().ok())
        .flatten()
        .and_then(|value| match value {
            Value::Object(map) => Some(map),
            _ => None,
        });
    let Some(map) = object else {
        return (text_of(payload), None);
    };
    match map.get("text").and_then(Value::as_str) {
        Some(text) => {
            let level = map.get("level").and_then(Value::as_str).map(level_named);
            (text.to_owned(), level)
        }
        None => (summary(&map), None),
    }
}

/// The fields of `map` on one line, as `name: value, name: value`: names
/// with their underscores as spaces, scalars as written, a list of scalars
/// as its items, anything nested as an ellipsis.
pub fn summary(map: &serde_json::Map<String, Value>) -> String {
    let scalar = |value: &Value| match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(_) | Value::Bool(_) => Some(value.to_string()),
        _ => None,
    };
    let parts: Vec<String> = map
        .iter()
        .map(|(key, value)| {
            let shown = match value {
                Value::Array(items) => items
                    .iter()
                    .map(scalar)
                    .collect::<Option<Vec<_>>>()
                    .map(|items| items.join(", ")),
                other => scalar(other),
            };
            format!(
                "{}: {}",
                key.replace('_', " "),
                shown.unwrap_or("...".to_owned())
            )
        })
        .collect();
    parts.join(", ")
}

/// A JSON value as text: a string as its content, a list of strings (a
/// log's last lines) as its lines, others as JSON (pretty for arrays and
/// objects).
pub fn json_text(value: &Value) -> String {
    if let Some(lines) = string_lines(value) {
        return lines;
    }
    match value {
        Value::String(text) => text.clone(),
        Value::Array(_) | Value::Object(_) => {
            serde_json::to_string_pretty(value).unwrap_or_default()
        }
        other => other.to_string(),
    }
}

/// A non-empty list of strings as its lines, one per string; `None` for
/// any other value.
pub fn string_lines(value: &Value) -> Option<String> {
    let items = value.as_array().filter(|items| !items.is_empty())?;
    let lines: Option<Vec<&str>> = items.iter().map(Value::as_str).collect();
    lines.map(|lines| lines.join("\n"))
}

/// A prop as a string.
pub fn prop_str<'a>(element: &'a Element, name: &str) -> Option<&'a str> {
    element.prop(name).and_then(Value::as_str)
}

/// A prop as a bool, or `default`.
pub fn prop_bool(element: &Element, name: &str, default: bool) -> bool {
    element
        .prop(name)
        .and_then(Value::as_bool)
        .unwrap_or(default)
}

/// A prop as a number.
pub fn prop_f64(element: &Element, name: &str) -> Option<f64> {
    element.prop(name).and_then(Value::as_f64)
}

/// A prop as a list of strings.
pub fn prop_strings(element: &Element, name: &str) -> Vec<String> {
    element
        .prop(name)
        .and_then(Value::as_array)
        .map(|items| items.iter().map(json_text).collect())
        .unwrap_or_default()
}

/// The click (or select, link) event an element emits.
pub fn event(kind: &str, modifiers: egui::Modifiers, hit: Option<Value>) -> Payload {
    event_valued(kind, modifiers, hit, None)
}

/// [`event`], carrying `value` too.
pub fn event_valued(
    kind: &str,
    modifiers: egui::Modifiers,
    hit: Option<Value>,
    value: Option<Value>,
) -> Payload {
    event_with(Event {
        kind: kind.to_owned(),
        modifiers: Modifiers {
            shift: modifiers.shift,
            ctrl: modifiers.ctrl,
            alt: modifiers.alt,
            meta: modifiers.mac_cmd,
        },
        hit,
        value,
        ..Event::default()
    })
}

/// `event` as a `vnd.pipeui.event+json` payload.
pub fn event_with(event: Event) -> Payload {
    let value = serde_json::to_value(&event).unwrap_or(Value::Null);
    Payload::json_as(mime(wellknown::EVENT), &value)
}

/// A well-known media type by name.
pub fn mime(name: &str) -> Mime {
    Mime::parse(name).unwrap_or_else(|_| Mime::json())
}

/// A payload as JSON `true`/`false` (a JSON bool, or text `true`).
pub fn bool_of(payload: &Payload) -> bool {
    match payload.as_json() {
        Ok(Value::Bool(on)) => on,
        _ => text_of(payload).trim() == "true",
    }
}

/// A payload as a number (JSON, or text that parses).
pub fn number_of(payload: &Payload) -> Option<f64> {
    match payload.as_json() {
        Ok(value) => value
            .as_f64()
            .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok())),
        Err(_) => text_of(payload).trim().parse().ok(),
    }
}

/// Whether a `busy` payload means busy: `true`, or a run that is running.
pub fn busy_of(payload: &Payload) -> bool {
    match payload.as_json() {
        Ok(Value::Bool(on)) => on,
        Ok(value) => serde_json::from_value::<Run>(value).is_ok_and(|run| run.state.is_busy()),
        Err(_) => false,
    }
}

/// What a progress element shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Shown {
    /// A fraction done, 0 to 1, and a label.
    Fraction(f64, Option<String>),
    /// A spinner, and a label.
    Busy(Option<String>),
    /// A finished run, healthy or not, and a label.
    Done(Level, String),
    /// Nothing is in progress: no value yet, a payload that is not JSON, or a
    /// run that has not started (or is over and cleared). Nothing to draw,
    /// not an empty bar.
    Resting,
}

/// What a progress or run payload shows.
pub fn progress_of(payload: &Payload) -> Shown {
    let Ok(value) = payload.as_json() else {
        return Shown::Resting;
    };
    if let Ok(run) = serde_json::from_value::<Run>(value.clone()) {
        let message = run.message.clone();
        return match run.state {
            RunState::Idle => Shown::Resting,
            state if state.is_busy() => Shown::Busy(message.or_else(|| Some(run_label(state)))),
            RunState::Succeeded => Shown::Done(Level::Ok, run_label(run.state)),
            state => Shown::Done(Level::Error, message.unwrap_or_else(|| run_label(state))),
        };
    }
    let progress: Progress = serde_json::from_value(value).unwrap_or_default();
    match progress.value {
        Some(fraction) => Shown::Fraction(fraction.clamp(0.0, 1.0), progress.label),
        None => Shown::Busy(progress.label),
    }
}

/// How a run state reads.
pub fn run_label(state: RunState) -> String {
    let text = match state {
        RunState::Idle => "Idle",
        RunState::AwaitingApproval => "Waiting for approval",
        RunState::Queued => "Queued",
        RunState::Running => "Running",
        RunState::Succeeded => "Succeeded",
        RunState::Failed => "Failed",
        RunState::Cancelled => "Cancelled",
        RunState::Denied => "Denied",
    };
    text.to_owned()
}

/// A level by its name.
pub fn level_named(name: &str) -> Level {
    serde_json::from_value(Value::String(name.to_owned())).unwrap_or(Level::Unknown)
}

/// A badge's status: a status payload, a command's run state, or plain
/// text at `level`.
pub fn status_of(payload: &Payload, level: Level) -> Status {
    if let Ok(status) = payload.from_json::<Status>() {
        return status;
    }
    if let Ok(run) = payload.from_json::<Run>() {
        return run_status(&run);
    }
    Status {
        level,
        text: text_of(payload),
        detail: None,
    }
}

/// How a run reads on a badge: running, succeeded, or failed with its
/// exit status; its message, or how it exited, on hover.
pub fn run_status(run: &Run) -> Status {
    let level = match run.state {
        RunState::Idle => Level::Unknown,
        RunState::Succeeded => Level::Ok,
        RunState::Failed => Level::Error,
        RunState::Cancelled | RunState::Denied => Level::Warn,
        RunState::AwaitingApproval | RunState::Queued | RunState::Running => Level::Pending,
    };
    let exit = run.exit.as_ref().map(exit_text);
    let text = match (run.state, &exit) {
        (RunState::Failed, Some(exit)) => format!("Failed ({exit})"),
        (state, _) => run_label(state),
    };
    let detail = run.message.clone().or(exit);
    Status {
        level,
        text,
        detail,
    }
}

/// How a run ended, in a few words: `exit 2`, `timed out`, `cancelled` or
/// `ended by a signal`.
fn exit_text(exit: &Exit) -> String {
    match exit.code {
        _ if exit.timed_out => "timed out".to_owned(),
        _ if exit.cancelled => "cancelled".to_owned(),
        Some(code) => format!("exit {code}"),
        None => "ended by a signal".to_owned(),
    }
}

/// A table ready to draw: headings and cells as text.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Grid {
    /// The columns.
    pub columns: Vec<Column>,
    /// One text per column per row.
    pub rows: Vec<Vec<String>>,
    /// Each row's key, its `$key`, when the rows are keyed.
    pub keys: Vec<Option<String>>,
    /// The row marked `$selected`, when one is.
    pub marked: Option<usize>,
}

/// The row member that keys a row: picks name it, never the row's place.
pub const ROW_KEY: &str = "$key";

/// The row member that marks the open row.
pub const ROW_SELECTED: &str = "$selected";

/// A table payload: a `vnd.pipeui.table+json`, a JSON array of objects (or
/// arrays), or CSV. `columns` (the prop) override the data's.
pub fn table_of(payload: &Payload, columns: Option<&Value>) -> Result<Grid, String> {
    let essence = payload.mime.essence();
    let table = if payload.mime.is_json() {
        match payload.as_json().map_err(|e| e.to_string())? {
            Value::Array(rows) => Table {
                columns: Vec::new(),
                rows,
            },
            value => serde_json::from_value::<Table>(value)
                .map_err(|e| format!("expected a table, or an array of rows: {e}"))?,
        }
    } else if essence == "text/csv" {
        csv_table(&text_of(payload))
    } else {
        return Err(format!("a table can't show {essence}"));
    };
    Ok(grid(table, columns))
}

/// A table as text cells: columns from `columns`, else the table's, else
/// the first object row's keys (or the longest array row's indices).
pub fn grid(table: Table, columns: Option<&Value>) -> Grid {
    let given = columns
        .and_then(|value| serde_json::from_value::<Vec<Column>>(value.clone()).ok())
        .filter(|given| !given.is_empty());
    let columns = given
        .or_else(|| (!table.columns.is_empty()).then(|| table.columns.clone()))
        .unwrap_or_else(|| inferred_columns(&table.rows));
    let rows = table
        .rows
        .iter()
        .map(|row| {
            columns
                .iter()
                .map(|column| cell(row, &column.key))
                .collect()
        })
        .collect();
    let keys = table
        .rows
        .iter()
        .map(|row| row.get(ROW_KEY).and_then(Value::as_str).map(str::to_owned))
        .collect();
    let marked = table
        .rows
        .iter()
        .position(|row| row.get(ROW_SELECTED) == Some(&Value::Bool(true)));
    Grid {
        columns,
        rows,
        keys,
        marked,
    }
}

/// Columns read off the rows.
fn inferred_columns(rows: &[Value]) -> Vec<Column> {
    let keys: Vec<String> = match rows.first() {
        // A `$` member (a row's key, its mark) is never a column.
        Some(Value::Object(first)) => first
            .keys()
            .filter(|key| !key.starts_with('$'))
            .cloned()
            .collect(),
        _ => {
            let width = rows
                .iter()
                .filter_map(Value::as_array)
                .map(Vec::len)
                .max()
                .unwrap_or(0);
            (0..width).map(|at| at.to_string()).collect()
        }
    };
    keys.into_iter()
        .map(|key| Column {
            key,
            label: None,
            kind: None,
            align: None,
        })
        .collect()
}

/// A row's cell at `key`: an object member, or an array index.
fn cell(row: &Value, key: &str) -> String {
    let value = match row {
        Value::Array(items) => key.parse::<usize>().ok().and_then(|at| items.get(at)),
        other => other.get(key),
    };
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    }
}

/// CSV text as a table: the first record is the header. Quoted fields may
/// hold commas, doubled quotes and line breaks.
pub fn csv_table(text: &str) -> Table {
    let mut records = csv_records(text).into_iter();
    let header = records.next().unwrap_or_default();
    let columns = header
        .into_iter()
        .enumerate()
        .map(|(at, label)| Column {
            key: at.to_string(),
            label: Some(label),
            kind: None,
            align: None,
        })
        .collect();
    let rows = records
        .map(|record| Value::Array(record.into_iter().map(Value::String).collect()))
        .collect();
    Table { columns, rows }
}

/// CSV records, skipping blank lines.
pub fn csv_records(text: &str) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let mut record = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            (true, '"') => quoted = false,
            (true, c) => field.push(c),
            (false, '"') => quoted = true,
            (false, ',') => record.push(std::mem::take(&mut field)),
            (false, '\r') => {}
            (false, '\n') => end_record(&mut records, &mut record, &mut field),
            (false, c) => field.push(c),
        }
    }
    end_record(&mut records, &mut record, &mut field);
    records
}

/// Close the record being read, unless it is a blank line.
fn end_record(records: &mut Vec<Vec<String>>, record: &mut Vec<String>, field: &mut String) {
    if record.is_empty() && field.is_empty() {
        return;
    }
    record.push(std::mem::take(field));
    records.push(std::mem::take(record));
}

/// A series payload.
pub fn series_of(payload: &Payload) -> Result<Series, String> {
    payload
        .from_json::<Series>()
        .map_err(|e| format!("expected named series: {e}"))
}

/// Whether every cell of `column` that says something is a number, such as
/// `12`, `-3.5`, `1,204` or `40%`.
pub fn is_numeric(rows: &[Vec<String>], column: usize) -> bool {
    let mut cells = rows
        .iter()
        .filter_map(|row| row.get(column))
        .map(|cell| cell.trim())
        .filter(|cell| !cell.is_empty())
        .peekable();
    cells.peek().is_some() && cells.all(|cell| numeric(cell).is_some())
}

/// A cell's number, reading `1,204` and `40%`.
pub fn numeric(cell: &str) -> Option<f64> {
    let cell = cell.trim();
    let bare = cell.strip_suffix('%').unwrap_or(cell).replace(',', "");
    bare.parse::<f64>().ok()
}

#[cfg(test)]
mod tests;

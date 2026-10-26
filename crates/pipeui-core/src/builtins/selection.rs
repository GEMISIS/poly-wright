//! The `selection` builtin: which record of a list is open, by its key,
//! kept by the runtime rather than a panel's script.
//!
//! It takes the records (`items`: `{"items": [...]}` or a list, each with
//! a `key`), a table's `select` (a keyed row's hit, `{"key"}`) and a
//! `key` (a select's value, a held state, a record just made). The pick is
//! kept by key, so it follows its record when the list refreshes or
//! reorders, and is dropped when its record goes. A key not in the list
//! yet (a record just made) waits for the list's next change. With
//! nothing picked, the first record is (unless `config.first` is false).
//!
//! It emits the open record as a `subject` (`{"key", "item", "keys"}`,
//! with every record's key, for an editor's `subject`, `subject` first so
//! an editor rebinds before any other value reaches it), and as `item`, `key`, `fields`, `part` (the
//! file of `config.slot` a viewer shows: its picture, sound or clip
//! before any other, so an animated slot's key frame rather than its JSON
//! index; `{"path": ""}` while it has none) and `target`
//! (`{"key", "slot"}`, for a part sink); the list as keyed table `rows`
//! (each row's `$key`, and `$selected` on the open one) and as `options`
//! for a select.

use serde_json::{Map, Value, json};

use super::{fail, input_json, values};
use crate::host::{
    CancelToken, Named, Transform, TransformCall, TransformError, TransformErrorKind,
};
use crate::mime::Mime;
use crate::payload::{ContentHash, Payload};

/// What a row's cell for a part says when the record has no such part.
pub const NOT_MADE: &str = "not made yet";

/// What a part's cell says when its file is as recorded.
pub const MADE: &str = "made";

/// A column of the `rows`: a field of the records (or `id`, `key`), or,
/// with `slot`, whether the record's file there is made.
#[derive(Debug, Clone, PartialEq)]
struct Column {
    /// The row member, and the field it shows.
    key: String,
    /// The heading.
    label: Option<String>,
    /// The part slot it shows the state of.
    slot: Option<String>,
}

/// `selection`.
pub(super) struct Selection {
    /// Pick the first record while nothing is picked.
    first: bool,
    /// The field the records are labelled by; their first text field, else
    /// their id, when absent.
    label: Option<String>,
    /// The `rows` columns.
    columns: Vec<Column>,
    /// The slot `part` and `target` name.
    slot: Option<String>,
    /// The open record's key.
    key: Option<String>,
    /// A key asked for that the list doesn't hold yet, and the list's hash
    /// when it was asked for: it waits for the list's next change.
    waiting: Option<(String, ContentHash)>,
    /// The `select` last taken, so an old one is never taken again.
    select_seen: Option<ContentHash>,
    /// The `key` last taken.
    key_seen: Option<ContentHash>,
    /// The declared outputs.
    outs: Vec<(String, Mime)>,
}

impl Selection {
    /// `selection` with `config`, emitting `outs`.
    pub(super) fn new(
        config: &Map<String, Value>,
        outs: Vec<(String, Mime)>,
    ) -> Result<Self, String> {
        let first = match config.get("first") {
            None => true,
            Some(Value::Bool(first)) => *first,
            Some(_) => return Err("selection's config.first is true or false".to_owned()),
        };
        let text = |name: &str| match config.get(name) {
            None => Ok(None),
            Some(Value::String(text)) if !text.is_empty() => Ok(Some(text.clone())),
            Some(_) => Err(format!("selection's config.{name} is a name")),
        };
        let columns = match config.get("columns") {
            None => Vec::new(),
            Some(Value::Array(columns)) => columns
                .iter()
                .map(column)
                .collect::<Option<Vec<_>>>()
                .ok_or(
                "selection's config.columns is a list of {\"key\", \"label\", \"slot\"}",
            )?,
            Some(_) => {
                return Err(
                    "selection's config.columns is a list of {\"key\", \"label\", \"slot\"}"
                        .to_owned(),
                );
            }
        };
        Ok(Self {
            first,
            label: text("label")?,
            columns,
            slot: text("slot")?,
            key: None,
            waiting: None,
            select_seen: None,
            key_seen: None,
            outs,
        })
    }

    /// Take what the inputs ask for; the records.
    fn take(&mut self, inputs: &[Named]) -> Result<Vec<Value>, TransformError> {
        let mut records = None;
        // What the inputs ask for, the one that arrived last winning: the
        // inputs come in the order they arrived, the latest last. A pick
        // or key already taken is a replay, never asked again.
        let mut wanted = None;
        for input in inputs {
            let hash = input.payload.hash();
            match input.port.as_str() {
                "items" => records = Some((records_of(&input_json(input)?)?, hash)),
                "select" if self.select_seen != Some(hash) => {
                    self.select_seen = Some(hash);
                    // A row with no key names nothing.
                    if let Some(key) = picked_key(&input_json(input)?) {
                        wanted = Some(Some(key));
                    }
                }
                "key" if self.key_seen != Some(hash) => {
                    self.key_seen = Some(hash);
                    wanted = Some(named_key(&input_json(input)?));
                }
                _ => {}
            }
        }
        let (records, list) = records.unwrap_or((Vec::new(), ContentHash(0)));
        match wanted {
            Some(Some(key)) if find(&records, &key).is_none() => {
                self.waiting = Some((key, list));
            }
            Some(key) => {
                self.key = key;
                self.waiting = None;
            }
            None => {}
        }
        if let Some((key, asked)) = self.waiting.take() {
            match find(&records, &key) {
                Some(_) => self.key = Some(key),
                None if asked == list => self.waiting = Some((key, asked)),
                None => {}
            }
        }
        if self
            .key
            .as_ref()
            .is_some_and(|key| find(&records, key).is_none())
        {
            self.key = None;
        }
        if self.key.is_none() && self.first {
            self.key = records.first().and_then(key_of).map(str::to_owned);
        }
        Ok(records)
    }

    /// What each output says of `records` with the pick as it is.
    fn said(&self, records: &[Value], port: &str) -> Value {
        let open = self.key.as_deref().and_then(|key| find(records, key));
        let slot = self.slot.as_deref();
        match port {
            "subject" => {
                let keys: Vec<&str> = records.iter().filter_map(key_of).collect();
                json!({"key": self.key, "item": open, "keys": keys})
            }
            "item" => open.cloned().unwrap_or(Value::Null),
            "key" => json!(self.key),
            "fields" => open
                .and_then(|item| item.get("fields"))
                .filter(|fields| fields.is_object())
                .cloned()
                .unwrap_or_else(|| json!({})),
            "part" => open
                .and_then(|item| shown_part(item, slot))
                .filter(|part| part.get("status").and_then(Value::as_str) != Some("missing"))
                .cloned()
                .unwrap_or_else(|| json!({"path": ""})),
            "target" => match &self.key {
                Some(key) => json!({"key": key, "slot": slot}),
                None => Value::Null,
            },
            "options" => Value::Array(
                records
                    .iter()
                    .map(|item| json!({"value": key_of(item), "label": self.label_of(item)}))
                    .collect(),
            ),
            _ => self.rows(records),
        }
    }

    /// `records` as keyed table rows.
    fn rows(&self, records: &[Value]) -> Value {
        let named = [Column {
            key: "name".to_owned(),
            label: Some("Name".to_owned()),
            slot: None,
        }];
        let columns = match self.columns.is_empty() {
            true => &named[..],
            false => &self.columns[..],
        };
        let rows: Vec<Value> = records
            .iter()
            .map(|item| {
                let mut row = Map::new();
                let key = key_of(item);
                row.insert("$key".to_owned(), json!(key));
                if key.is_some() && key == self.key.as_deref() {
                    row.insert("$selected".to_owned(), Value::Bool(true));
                }
                for column in columns {
                    row.insert(column.key.clone(), self.cell(item, column));
                }
                Value::Object(row)
            })
            .collect();
        let heads: Vec<Value> = columns
            .iter()
            .map(|column| match &column.label {
                Some(label) => json!({"key": column.key, "label": label}),
                None => json!({"key": column.key}),
            })
            .collect();
        json!({"columns": heads, "rows": rows})
    }

    /// What `item` shows in `column`. A column with no slot whose key
    /// names no field of the record but a part slot it has shows that
    /// part's state: a panel that listed a part as a field shows it made.
    fn cell(&self, item: &Value, column: &Column) -> Value {
        let key = column.key.as_str();
        let a_part = || {
            let field = item.get("fields").and_then(|fields| fields.get(key));
            (field.is_none() && shown_part(item, Some(key)).is_some()).then_some(key)
        };
        if let Some(slot) = column.slot.as_deref().or_else(a_part) {
            let state = match shown_part(item, Some(slot)) {
                None => NOT_MADE,
                Some(part) => match part.get("status").and_then(Value::as_str) {
                    None | Some("present") => MADE,
                    Some(status) => return json!(status),
                },
            };
            return json!(state);
        }
        let field = item
            .get("fields")
            .and_then(|fields| fields.get(&column.key))
            .cloned();
        match column.key.as_str() {
            "id" | "key" => item.get(&column.key).cloned().unwrap_or(Value::Null),
            "name" => field.unwrap_or_else(|| json!(self.label_of(item))),
            _ => field.unwrap_or(Value::Null),
        }
    }

    /// What `item` is called: its `config.label` field, else its first
    /// text field, else its id, else its key.
    fn label_of(&self, item: &Value) -> String {
        let fields = item.get("fields").and_then(Value::as_object);
        let text = |value: &Value| {
            value
                .as_str()
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        };
        let named = match &self.label {
            Some(label) => fields.and_then(|fields| fields.get(label)).and_then(text),
            None => fields.and_then(|fields| fields.values().find_map(text)),
        };
        named
            .or_else(|| item.get("id").and_then(text))
            .or_else(|| key_of(item).map(str::to_owned))
            .unwrap_or_default()
    }
}

impl Transform for Selection {
    fn run(&mut self, call: TransformCall, _: &CancelToken) -> Result<Vec<Named>, TransformError> {
        let inputs = values(call)?;
        let records = self.take(&inputs)?;
        Ok(self
            .outs
            .iter()
            .map(|(port, mime)| Named {
                port: port.clone(),
                payload: Payload::json_as(mime.clone(), &self.said(&records, port)),
            })
            .collect())
    }
}

/// The outputs in the order they go out: `subject` first, so an editor
/// rebinds before the other values of the same pick reach it.
pub(super) fn ordered(mut outs: Vec<(String, Mime)>) -> Vec<(String, Mime)> {
    outs.sort_by_key(|(port, _)| port != "subject");
    outs
}

/// A `columns` entry.
fn column(value: &Value) -> Option<Column> {
    let text = |name: &str| value.get(name).and_then(Value::as_str).map(str::to_owned);
    Some(Column {
        key: text("key").filter(|key| !key.starts_with('$'))?,
        label: text("label"),
        slot: text("slot"),
    })
}

/// The records in `value`: `{"items": [...]}` or a list; each needs a
/// key.
fn records_of(value: &Value) -> Result<Vec<Value>, TransformError> {
    let list = match value {
        Value::Array(list) => list,
        other => match other.get("items") {
            Some(Value::Array(list)) => list,
            _ => {
                return Err(fail(
                    TransformErrorKind::Runtime,
                    "selection's items are {\"items\": [...]} or a list of records",
                ));
            }
        },
    };
    match list.iter().position(|item| key_of(item).is_none()) {
        Some(at) => Err(fail(
            TransformErrorKind::Runtime,
            format!("selection's record {at} has no key"),
        )),
        None => Ok(list.clone()),
    }
}

/// A record's key: its `key`, else its `id`.
fn key_of(item: &Value) -> Option<&str> {
    item.get("key")
        .or_else(|| item.get("id"))
        .and_then(Value::as_str)
        .filter(|key| !key.is_empty())
}

/// The record in `records` keyed `key`.
fn find<'a>(records: &'a [Value], key: &str) -> Option<&'a Value> {
    records.iter().find(|item| key_of(item) == Some(key))
}

/// The part of `item` in `slot` (of any slot when none is named) that a
/// viewer shows: its first picture, sound or clip, else its first. An
/// animated slot holds its JSON index first, then its key frame and its
/// sheet or frames, so its picture is the key frame (or, with none, the
/// sheet or the first frame), never the index.
fn shown_part<'a>(item: &'a Value, slot: Option<&str>) -> Option<&'a Value> {
    let parts = item.get("parts").and_then(Value::as_array)?;
    let in_slot = |part: &&Value| {
        slot.is_none_or(|slot| part.get("slot").and_then(Value::as_str) == Some(slot))
    };
    let shown = |part: &&Value| {
        let mime = part.get("mime").and_then(Value::as_str).unwrap_or_default();
        MEDIA.iter().any(|media| mime.starts_with(media))
    };
    parts
        .iter()
        .filter(in_slot)
        .find(shown)
        .or_else(|| parts.iter().find(in_slot))
}

/// The types a viewer shows, by their prefix.
const MEDIA: [&str; 3] = ["image/", "audio/", "video/"];

/// The key a table's `select` names: its hit's `key` (a keyed row). An
/// index alone names nothing: rows are picked by key, never by place.
fn picked_key(event: &Value) -> Option<String> {
    let hit = event.get("hit").unwrap_or(event);
    hit.get("key")
        .and_then(Value::as_str)
        .filter(|key| !key.is_empty())
        .map(str::to_owned)
}

/// The key a `key` input names: a string, or `{"key"}` (a record); null or
/// blank for none.
fn named_key(value: &Value) -> Option<String> {
    let key = match value {
        Value::String(key) => Some(key.as_str()),
        other => other.get("key").and_then(Value::as_str),
    };
    key.map(str::trim)
        .filter(|key| !key.is_empty())
        .map(str::to_owned)
}

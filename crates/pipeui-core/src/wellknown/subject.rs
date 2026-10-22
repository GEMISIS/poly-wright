//! The subject: the one record an editor edits, by its key. A `selection`
//! builtin emits it, and an editor bound to it keeps its edits, undo and
//! saved drafts under that key, so one record's edits never show on, or
//! save into, another.

use serde_json::{Map, Value, json};

use super::titled;

/// The record an editor edits: `{"key", "item"}`, from a `selection`
/// builtin's `subject` port, for an editor's `subject`.
pub const SUBJECT: &str = "application/vnd.pipeui.subject+json";

/// The media type parameter on a subject-bound editor's save that names
/// the record it was made on (`image/png; subject="hero/a"`): bytes carry
/// no key of their own, so a sink can still refuse a save for another.
pub const SUBJECT_PARAM: &str = "subject";

/// The schema of [`SUBJECT`].
pub(super) fn subject_schema() -> Value {
    titled(
        SUBJECT,
        json!({
            "type": "object",
            "required": ["key"],
            "properties": {
                "key": {"type": ["string", "null"]},
                "item": {},
                "keys": {"type": "array", "items": {"type": "string"}}
            }
        }),
    )
}

/// [`SUBJECT`], read: the record's key and the record.
#[derive(Debug, Clone, PartialEq)]
pub struct Subject {
    /// The record's key, never blank.
    pub key: String,
    /// The record.
    pub item: Value,
    /// Every record of the list it is one of, when the subject says: an
    /// editor forgets the edits it keeps for records no longer listed.
    pub keys: Option<Vec<String>>,
}

impl Subject {
    /// The subject `value` names: `{"key", "item"}`; a record with a key of
    /// its own (it is then the item); or a key alone, as a string. `None`
    /// when it names nothing: null, no key, or a blank one.
    pub fn of(value: &Value) -> Option<Self> {
        let (key, item) = match value {
            Value::String(key) => (key.as_str(), Value::Null),
            Value::Object(fields) => {
                let key = fields.get("key").and_then(Value::as_str)?;
                let item = match fields.get("item") {
                    Some(item) => item.clone(),
                    None => value.clone(),
                };
                (key, item)
            }
            _ => return None,
        };
        let key = key.trim();
        (!key.is_empty()).then(|| Self {
            key: key.to_owned(),
            item,
            keys: keys_of(value),
        })
    }

    /// The record's fields: its `fields` member, else none.
    pub fn fields(&self) -> Value {
        match self.item.get("fields") {
            Some(Value::Object(fields)) => Value::Object(fields.clone()),
            _ => Value::Object(Map::new()),
        }
    }
}

/// The `keys` a subject lists, when it lists them.
pub fn keys_of(value: &Value) -> Option<Vec<String>> {
    let keys = value.get("keys")?.as_array()?;
    Some(
        keys.iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
    )
}

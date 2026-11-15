//! A new item's starting fields, made its own among its kind's items.
//!
//! A panel's New button starts an item from its kind's defaults and a
//! numbered name (`Level 1`). Live run 8's New level made `Level 1`, level
//! number 1, beside `Level 1: Pondside Hop`, level number 1: two items
//! nobody could tell apart. So, against the kind's other items:
//!
//! - **A numbered name** (`<words> <n>` in `title` or `name`) is taken when
//!   another item is called it, or called it and more after a mark that is
//!   no letter or digit (`Level 1: Pondside Hop`, `Level 1 - Intro`, but not
//!   `Level 10`): the new one takes the first number free.
//! - **An ordinal** (an integer field whose name says it numbers or orders
//!   the items: `level_number`, `index`, `order`, `position`, ...) still at
//!   its schema's default takes the first number from that default, within
//!   its `minimum` and `maximum`, that no other item has; with none free it
//!   keeps the default. Two items with one ordinal are ambiguous (which is
//!   level 1?), while two with one speed are fine: any other field keeps its
//!   default.
//! - **Both**: a numbered name and the kind's first such ordinal agree.
//!   Live run 9's New level beside `Pondside Hop` was `Level 1` (free)
//!   with level number 2, so they take the first number free for both.
//!
//! A name or ordinal the user or an agent chose is kept: only a numbered
//! name and a value equal to the default are what a New button fills in.

use serde_json::{Map, Value};

/// The fields that name an item, first found first.
pub const NAME_FIELDS: [&str; 2] = ["title", "name"];

/// The words in a field's name that say it numbers or orders the items.
const ORDINAL_WORDS: [&str; 9] = [
    "number", "num", "no", "index", "order", "position", "rank", "seq", "sequence",
];

/// The words in a field's name that say it counts or bounds something
/// (`number_of_lives`, `max_index`), which no ordinal does.
const AMOUNT_WORDS: [&str; 6] = ["of", "count", "total", "max", "min", "per"];

/// Whether `field` names an ordinal: one of its words (split at `_`, `-`,
/// spaces and lower-to-upper case changes) numbers or orders (`number`,
/// `index`, `order`, `position`, ...) and none counts or bounds (`of`,
/// `count`, `max`, ...).
pub fn ordinal(field: &str) -> bool {
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut lower = false;
    for ch in field.chars() {
        let split = !ch.is_alphanumeric() || (lower && ch.is_uppercase());
        if split && !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
        if ch.is_alphanumeric() {
            word.push(ch.to_ascii_lowercase());
        }
        lower = ch.is_lowercase();
    }
    words.push(word);
    let has = |list: &[&str]| words.iter().any(|word| list.contains(&word.as_str()));
    has(&ORDINAL_WORDS) && !has(&AMOUNT_WORDS)
}

/// Whether `name` is taken by one of `labels`: one is called it, or called
/// it and more after a mark that is no letter or digit, ignoring case.
pub fn name_taken(name: &str, labels: &[String]) -> bool {
    let name = name.to_lowercase();
    labels.iter().any(|label| {
        let label = label.to_lowercase();
        label.strip_prefix(&name).is_some_and(|rest| {
            rest.chars()
                .next()
                .is_none_or(|next| !next.is_alphanumeric())
        })
    })
}

/// `name` as a numbered name: its words before the number, and the
/// number, when it ends in one after a space.
fn numbered(name: &str) -> Option<(&str, i64)> {
    let (base, number) = name.rsplit_once(' ')?;
    let digits = !number.is_empty() && number.chars().all(|ch| ch.is_ascii_digit());
    let number = number.parse().ok().filter(|_| digits)?;
    (!base.trim().is_empty()).then_some((base, number))
}

/// What an item is called, by its `fields`: its first name field.
fn label(fields: &Map<String, Value>) -> Option<String> {
    NAME_FIELDS
        .iter()
        .find_map(|field| fields.get(*field)?.as_str().map(str::to_owned))
}

/// An ordinal a New button filled in: an integer ordinal field still at
/// its schema's default.
struct Ordinal {
    /// The field.
    field: String,
    /// Its default, where the numbers start.
    default: i64,
    /// The least and most it may be.
    range: (i64, i64),
    /// The numbers the kind's other items have.
    used: Vec<i64>,
}

impl Ordinal {
    /// The ordinals of `schema` that `fields` holds at their default, with
    /// the numbers `others` use.
    fn all(
        schema: &Value,
        fields: &Map<String, Value>,
        others: &[&Map<String, Value>],
    ) -> Vec<Self> {
        let properties = schema["properties"].as_object().into_iter().flatten();
        properties
            .filter_map(|(field, property)| {
                let default = property["default"].as_i64()?;
                let filled = property["type"] == "integer"
                    && ordinal(field)
                    && fields.get(field) == Some(&Value::from(default));
                filled.then(|| Self {
                    field: field.clone(),
                    default,
                    range: (
                        property["minimum"]
                            .as_i64()
                            .unwrap_or(i64::MIN)
                            .max(default),
                        property["maximum"].as_i64().unwrap_or(i64::MAX),
                    ),
                    used: others
                        .iter()
                        .filter_map(|other| other.get(field)?.as_i64())
                        .collect(),
                })
            })
            .collect()
    }

    /// The first number from its default, within its range, that `free`
    /// says is free, looking no further than `blocked` numbers past what
    /// its items use: past them, every number is.
    fn first(&self, blocked: usize, free: impl Fn(i64) -> bool) -> Option<i64> {
        let (least, most) = self.range;
        (least..=most)
            .take(self.used.len() + blocked + 1)
            .find(|n| !self.used.contains(n) && free(*n))
    }
}

/// Make `fields`, a new item's of a kind whose fields `schema` describes,
/// its own among `others` (the kind's other items' fields): a numbered
/// name taken is renumbered, and an ordinal still at its default another
/// item has takes the first free one. A numbered name and the first
/// ordinal go together: both take the first number free for both, the
/// name keeping its offset from the ordinal's default (live run 9's New
/// level beside `Pondside Hop` was `Level 1`, level number 2). Returns
/// what changed, by field.
pub fn fresh_fields(
    schema: &Value,
    fields: &mut Map<String, Value>,
    others: &[&Map<String, Value>],
) -> Vec<String> {
    let mut changed = Vec::new();
    let labels: Vec<String> = others.iter().filter_map(|other| label(other)).collect();
    let mut ordinals = Ordinal::all(schema, fields, others);
    let named = NAME_FIELDS
        .iter()
        .find(|field| fields.contains_key(**field))
        .and_then(|field| {
            let name = fields[*field].as_str()?;
            let (base, number) = numbered(name)?;
            Some((
                (*field).to_owned(),
                name.to_owned(),
                base.to_owned(),
                number,
            ))
        });
    if let Some((field, name, base, number)) = named {
        let called = |n: i64| format!("{base} {n}");
        // The name's number for each of the ordinal's.
        let paired = ordinals.first().and_then(|first| {
            let offset = number.checked_sub(first.default)?;
            let free = |n: i64| {
                n.checked_add(offset)
                    .is_some_and(|at| !name_taken(&called(at), &labels))
            };
            let n = first.first(labels.len(), free)?;
            Some((n, n + offset))
        });
        let renamed = match paired {
            Some((n, at)) => {
                let first = ordinals.remove(0);
                let moved = (n != first.default).then(|| {
                    fields.insert(first.field.clone(), Value::from(n));
                    first.field
                });
                Some((called(at), moved))
            }
            // Fewer labels than numbers: one is always free.
            None if name_taken(&name, &labels) => (1i64..)
                .map(called)
                .find(|name| !name_taken(name, &labels))
                .map(|to| (to, None)),
            None => None,
        };
        if let Some((to, ordinal)) = renamed {
            if to != name {
                fields.insert(field.clone(), Value::from(to));
                changed.push(field);
            }
            changed.extend(ordinal);
        }
    }
    for ordinal in ordinals {
        if !ordinal.used.contains(&ordinal.default) {
            continue;
        }
        if let Some(free) = ordinal.first(0, |_| true) {
            fields.insert(ordinal.field.clone(), Value::from(free));
            changed.push(ordinal.field);
        }
    }
    changed
}

/// Make `fields`, those of a copy of an item of a kind whose fields
/// `schema` describes, its own among `others` (the kind's other items'
/// fields, the item copied among them when it is of the kind): a name
/// another item is called takes ` copy`, then ` copy 2` and on (`Red Slime
/// copy`), and each ordinal another item has takes the first number free
/// from its own up, within its `maximum`. Unlike a New button's fields
/// ([`fresh_fields`]), a copy's ordinal is never at a default it was left
/// at: it is the copied item's, so it always moves off it. Returns what
/// changed, by field.
pub fn copy_fields(
    schema: &Value,
    fields: &mut Map<String, Value>,
    others: &[&Map<String, Value>],
) -> Vec<String> {
    let mut changed = Vec::new();
    let labels: Vec<String> = others.iter().filter_map(|other| label(other)).collect();
    let named = NAME_FIELDS
        .iter()
        .find_map(|field| Some((*field, fields.get(*field)?.as_str()?.to_owned())))
        .filter(|(_, name)| name_taken(name, &labels));
    if let Some((field, name)) = named {
        let called = |n: usize| match n {
            1 => format!("{name} copy"),
            n => format!("{name} copy {n}"),
        };
        // Fewer labels than numbers: one is always free.
        let to = (1..).map(called).find(|to| !name_taken(to, &labels));
        fields.insert(field.to_owned(), Value::from(to.unwrap_or(name)));
        changed.push(field.to_owned());
    }
    let properties = schema["properties"].as_object().into_iter().flatten();
    for (field, property) in properties {
        let held = fields
            .get(field)
            .and_then(Value::as_i64)
            .filter(|_| property["type"] == "integer" && ordinal(field));
        let Some(held) = held else {
            continue;
        };
        let numbered = Ordinal {
            field: field.clone(),
            default: held,
            range: (held, property["maximum"].as_i64().unwrap_or(i64::MAX)),
            used: others
                .iter()
                .filter_map(|other| other.get(field)?.as_i64())
                .collect(),
        };
        if let Some(free) = numbered.first(0, |_| true).filter(|free| *free != held) {
            fields.insert(numbered.field.clone(), Value::from(free));
            changed.push(numbered.field);
        }
    }
    changed
}

#[cfg(test)]
mod tests;

//! An agent's answer, read for a person: a report PolyWright knows, any
//! other JSON as labelled fields, or plain text. The chat's line for a
//! task ([`crate::conversation::shown_summary`]) and an agent's page both
//! find the JSON in an answer here ([`find`]), so they never disagree.
//!
//! ```mermaid
//! flowchart TD
//!     A[answer] --> C["next place JSON may start: the text's start,<br/>inside a fence, or a later line opening with { [ or a fence"]
//!     C --> P{"one streaming parse"}
//!     P -- "a non-empty object or list,<br/>then nothing it should not have" --> J[Found::Json]
//!     P -- "cut short after something was read,<br/>or broken after a key" --> B[Found::Broken]
//!     P -- "anything else" --> C
//!     C -- "no more places" --> T[Found::Text]
//!     J --> R{a report?}
//!     R -- yes --> AR[Answer::Report]
//!     R -- no --> AF[Answer::Fields]
//!     B --> AU[Answer::Unread]
//!     T --> AT[Answer::Text]
//! ```
//!
//! The rule, in full:
//!
//! 1. JSON may start at the start of the trimmed text, inside a Markdown
//!    fence, or at the start of a later line that opens (unindented) with
//!    `{`, `[` or a fence. The places are tried in order, and the walk stops
//!    at the first that is JSON or broken JSON.
//! 2. It is JSON when one streaming parse from there gives an object or a
//!    list that is not empty, followed by nothing but white space, stray
//!    `}` or `]` and a closing fence; or, after an object only, by a note
//!    that starts on a later line. That note is not shown above Details,
//!    which hold the whole answer as written.
//! 3. It is broken JSON when the parse fails as the text ends early after
//!    something was read, or fails on its syntax after a quoted key and its
//!    colon: an answer cut short never shows raw.
//! 4. Anything else is text as written: `[link](url)`, `[[wiki]]`,
//!    `["quoted", list] and more words`, `[ ] step`.
//!
//! What comes before the JSON is its lead-in ([`Read::lead`]), kept as
//! prose above the fields.

use std::fmt;

use serde::Deserialize;
use serde::de::{MapAccess, Visitor};
use serde_json::Value;
use serde_json::error::Category;

use super::{CheckedReport, CodeReport, TaskReport};

/// What a value with nothing in it reads as.
pub const NOTHING: &str = "None";

/// An agent's answer, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read {
    /// The prose before the JSON, when the answer opened with some.
    pub lead: Option<String>,
    /// The answer itself.
    pub answer: Answer,
}

/// What an answer is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// A report PolyWright reads in fields.
    Report(TaskReport),
    /// Some other JSON object or list, as labelled fields.
    Fields(Shown),
    /// Broken JSON, such as an answer cut short: nothing in it reads as
    /// words.
    Unread,
    /// Plain text, perhaps Markdown, as written.
    Text(String),
}

/// A JSON value in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shown {
    /// A value read as text: a string, a number, yes or no, or [`NOTHING`].
    Text(String),
    /// A list, an entry each.
    List(Vec<Shown>),
    /// An object, a field each.
    Fields(Vec<Field>),
}

/// One field of an object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// Its key, in plain words: `beyond_focus` is "Beyond focus".
    pub label: String,
    /// Its value.
    pub value: Shown,
}

/// Where the JSON in an answer is, if it holds any ([`find`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Found<'a> {
    /// It holds JSON.
    Json {
        /// The text before it, trimmed; empty when there is none.
        lead: &'a str,
        /// The JSON, parsed.
        value: Value,
        /// The JSON's own text.
        json: &'a str,
    },
    /// It is JSON that does not parse, such as one cut short.
    Broken,
    /// It is text.
    Text,
}

/// What one place in an answer turned out to be.
enum Tried<'a> {
    /// JSON, and its own text.
    Json(Value, &'a str),
    /// Broken JSON.
    Broken,
    /// Not JSON: the walk goes on.
    Not,
}

/// Where the JSON in `text` is, by the rule in this module's doc.
pub fn find(text: &str) -> Found<'_> {
    find_tracing(text, &mut |_| {})
}

/// [`find`], telling `tried` the byte offset, in the trimmed text, of each
/// place it parses.
fn find_tracing<'a>(text: &'a str, tried: &mut dyn FnMut(usize)) -> Found<'a> {
    let trimmed = text.trim();
    let starts = std::iter::once(0).chain(trimmed.match_indices('\n').map(|(at, _)| at + 1));
    for start in starts {
        let (before, line) = trimmed.split_at(start);
        let lead = before.trim();
        let (at, rest) = match line.strip_prefix("```") {
            // Inside a fence: from the line after its opening.
            Some(fence) => match fence.split_once('\n') {
                Some((_, inside)) => (trimmed.len() - inside.len(), inside.trim_start()),
                None => continue,
            },
            None => (start, line),
        };
        if !(rest.starts_with('{') || rest.starts_with('[')) {
            continue;
        }
        tried(at);
        match try_at(rest) {
            Tried::Json(value, json) => return Found::Json { lead, value, json },
            Tried::Broken => return Found::Broken,
            Tried::Not => {}
        }
    }
    Found::Text
}

/// What `rest`, which opens with `{` or `[`, is: one streaming parse.
fn try_at(rest: &str) -> Tried<'_> {
    let mut values = serde_json::Deserializer::from_str(rest).into_iter::<Value>();
    match values.next() {
        Some(Ok(value)) => {
            let (json, after) = rest.split_at(values.byte_offset());
            // It opened with `{` or `[`, so it is an object or a list.
            let empty = matches!(&value, Value::Object(fields) if fields.is_empty())
                || matches!(&value, Value::Array(items) if items.is_empty());
            let filled = !empty;
            match filled && follows(after, value.is_object()) {
                true => Tried::Json(value, json),
                false => Tried::Not,
            }
        }
        Some(Err(error)) if broken(rest, &error) => Tried::Broken,
        _ => Tried::Not,
    }
}

/// Whether `after`, what follows a JSON value, leaves it JSON: white
/// space, stray `}` or `]` and a closing fence; or, after an object, a
/// note on a later line.
fn follows(after: &str, object: bool) -> bool {
    let strays = |c: char| c.is_whitespace() || c == '}' || c == ']';
    let rest = after.trim_start_matches(strays);
    let rest = rest.strip_prefix("```").unwrap_or(rest);
    let skipped = after.get(..after.len() - rest.len()).unwrap_or_default();
    rest.trim().is_empty() || (object && skipped.contains('\n'))
}

/// Whether `rest` is plainly JSON that `error` broke: it ended early with
/// something read past its opening, or broke on its syntax after a quoted
/// key and its colon.
fn broken(rest: &str, error: &serde_json::Error) -> bool {
    match error.classify() {
        Category::Eof => !rest.get(1..).unwrap_or_default().trim().is_empty(),
        _ => {
            let line_start: usize = rest
                .split_inclusive('\n')
                .take(error.line().saturating_sub(1))
                .map(str::len)
                .sum();
            let before = rest
                .get(..line_start + error.column().saturating_sub(1))
                .unwrap_or(rest);
            before.contains("\":")
        }
    }
}

/// `answer` read: a [`CheckedReport`] or [`CodeReport`] as a report, any
/// other JSON object or list as fields in the order written, broken JSON
/// as unread, and anything else as text.
pub fn read(answer: &str) -> Read {
    let (lead, answer) = match find(answer) {
        Found::Json { lead, value, json } => {
            let answer = match report(&value) {
                Some(report) => Answer::Report(report),
                None => Answer::Fields(fields(json, &value)),
            };
            (Some(lead).filter(|lead| !lead.is_empty()), answer)
        }
        Found::Broken => (None, Answer::Unread),
        Found::Text => (None, Answer::Text(answer.to_string())),
    };
    Read {
        lead: lead.map(str::to_string),
        answer,
    }
}

/// `value` as a report PolyWright reads, when it is one.
pub fn report(value: &Value) -> Option<TaskReport> {
    if let Ok(report) = CheckedReport::deserialize(value) {
        return Some(TaskReport::Checked(report));
    }
    let code = CodeReport::deserialize(value).ok();
    code.map(|report| TaskReport::Code(Box::new(report)))
}

/// `value`, whose text is `json`, in words: an object's top-level fields
/// in the order written (one more parse of `json`), a list as it is.
fn fields(json: &str, value: &Value) -> Shown {
    match serde_json::from_str::<Ordered>(json) {
        Ok(Ordered(fields)) if value.is_object() => Shown::Fields(
            fields
                .iter()
                .map(|(key, value)| Field {
                    label: label(key),
                    value: shown(value),
                })
                .collect(),
        ),
        _ => shown(value),
    }
}

/// A JSON object's top-level fields in the order written: serde_json's
/// own map keeps its keys sorted.
struct Ordered(Vec<(String, Value)>);

impl<'de> Deserialize<'de> for Ordered {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(OrderedVisitor)
    }
}

/// Reads an [`Ordered`] map, a field at a time.
struct OrderedVisitor;

impl<'de> Visitor<'de> for OrderedVisitor {
    type Value = Ordered;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Ordered, A::Error> {
        // The text was read whole as JSON before, so every entry reads.
        let mut fields = Vec::new();
        while let Ok(Some(field)) = map.next_entry::<String, Value>() {
            fields.push(field);
        }
        Ok(Ordered(fields))
    }
}

/// `value` in words. An object nested in the answer has its fields in key
/// order, the reader having sorted them, with the keys in [`LEAD`] first.
pub fn shown(value: &Value) -> Shown {
    match value {
        Value::Null => Shown::Text(NOTHING.to_string()),
        Value::Bool(true) => Shown::Text("Yes".to_string()),
        Value::Bool(false) => Shown::Text("No".to_string()),
        Value::Number(number) => Shown::Text(number.to_string()),
        Value::String(text) if text.trim().is_empty() => Shown::Text(NOTHING.to_string()),
        Value::String(text) => Shown::Text(text.trim().to_string()),
        Value::Array(items) if items.is_empty() => Shown::Text(NOTHING.to_string()),
        Value::Array(items) => Shown::List(items.iter().map(shown).collect()),
        Value::Object(fields) if fields.is_empty() => Shown::Text(NOTHING.to_string()),
        Value::Object(fields) => {
            let mut fields: Vec<(&String, &Value)> = fields.iter().collect();
            fields.sort_by_key(|(key, _)| lead(key));
            Shown::Fields(
                fields
                    .into_iter()
                    .map(|(key, value)| Field {
                        label: label(key),
                        value: shown(value),
                    })
                    .collect(),
            )
        }
    }
}

/// The keys that say what a nested object is about, which lead its fields
/// in this order; the rest follow in key order.
pub const LEAD: [&str; 7] = [
    "summary",
    "title",
    "name",
    "outcome",
    "result",
    "status",
    "description",
];

/// Where `key` stands among a nested object's fields: its place in
/// [`LEAD`], or after them all.
fn lead(key: &str) -> usize {
    let key = key.to_lowercase();
    LEAD.iter()
        .position(|lead| *lead == key)
        .unwrap_or(LEAD.len())
}

/// A key in plain words: its words split at `_`, `-`, `.`, spaces and
/// where a lower-case letter meets a capital, the first capitalised and
/// the rest in lower case, but for words all in capitals. `beyond_focus`
/// and `beyondFocus` are "Beyond focus"; `issue_URL` is "Issue URL".
pub fn label(key: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut previous: Option<char> = None;
    for c in key.chars() {
        let splits = matches!(c, '_' | '-' | ' ' | '.');
        let camel = c.is_uppercase() && previous.is_some_and(char::is_lowercase);
        if (splits || camel) && !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
        if !splits {
            word.push(c);
        }
        previous = Some(c);
    }
    if !word.is_empty() {
        words.push(word);
    }
    let words: Vec<String> = words
        .into_iter()
        .enumerate()
        .map(|(at, word)| {
            let capitals = word.chars().count() > 1 && word.chars().all(|c| !c.is_lowercase());
            match (at, capitals) {
                (_, true) => word,
                (0, false) => capitalised(&word.to_lowercase()),
                _ => word.to_lowercase(),
            }
        })
        .collect();
    words.join(" ")
}

/// `word` with its first letter a capital.
fn capitalised(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

#[cfg(test)]
mod tests;

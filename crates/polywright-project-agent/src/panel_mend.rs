//! A built panel whose file isn't JSON is mended, not dropped.
//!
//! A builder writes a large panel document, and a model slips a brace or a
//! comma now and then; one that ended its turn never fixes it, and its panel
//! was dropped. So before PolyWright checks a builder's panel, a file that
//! doesn't parse goes to Muse with the exact parse error, where it is (the
//! line and column, an excerpt with a caret) and the text around it, for a
//! few exact edits ([`Edit`]). They are applied, and the file parsed again:
//! up to [`ROUNDS`] rounds, each with the error the last one left. A mended
//! file is written back for the check to read; one still broken is refused
//! as before, with its error.

use std::sync::Arc;

use polywright_backend::{CancelToken, TurnItem, TurnRequest};
use serde::Deserialize;

use crate::json_error;
use crate::panels::PanelAt;
use crate::service::Service;

/// The most rounds of edits a broken panel file gets.
pub(crate) const ROUNDS: usize = 2;

/// The most tokens Muse may spend on a round of edits, its reasoning
/// included: it reasons at length over a long document before it answers,
/// and a budget it spends thinking leaves no edits.
pub(crate) const MEND_TOKENS: u32 = 16_000;

/// How many characters of the file around the error Muse is shown.
pub(crate) const AROUND: usize = 1_500;

/// What Muse is told.
pub(crate) const MEND: &str = "You fix a JSON document that does not parse. You are given the \
parser's exact error, where it is, and the text around that spot. Answer with one JSON array \
of edits and nothing else: [{\"old\": \"...\", \"new\": \"...\"}]. Each old is copied exactly \
from the text, long enough to occur exactly once in the whole document, and new is what \
replaces it. Fix only what keeps the document from parsing (a missing or extra brace, bracket, \
comma or quote); never change what it says.";

/// One exact edit.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct Edit {
    /// Text copied exactly from the document.
    pub(crate) old: String,
    /// What replaces it.
    pub(crate) new: String,
}

/// `text` with `edits` applied in order; `None` when one's `old` doesn't
/// occur exactly once.
pub(crate) fn apply(text: &str, edits: &[Edit]) -> Option<String> {
    let mut text = text.to_owned();
    for edit in edits {
        if edit.old.is_empty() || text.matches(edit.old.as_str()).count() != 1 {
            return None;
        }
        text = text.replacen(&edit.old, &edit.new, 1);
    }
    Some(text)
}

/// The edits in Muse's reply `reply`: its first JSON array.
pub(crate) fn edits_of(reply: &str) -> Option<Vec<Edit>> {
    let start = reply.find('[')?;
    let end = reply.rfind(']')?;
    serde_json::from_str(reply.get(start..=end)?).ok()
}

/// What Muse is asked about `text`, whose parse failed with `error`: the
/// error explained, and the text around it.
pub(crate) fn asking(text: &str, error: &serde_json::Error) -> String {
    let explained = json_error::explain(text, error);
    let at = offset(text, error);
    let from = text.floor_char_boundary(at.saturating_sub(AROUND));
    let to = text.ceil_char_boundary((at + AROUND).min(text.len()));
    let around = text.get(from..to).unwrap_or_default();
    format!(
        "The parser's error: {explained}\n\nThe document is {} characters long. The text around \
         the error (characters {from} to {to}):\n{around}",
        text.len()
    )
}

/// The most single-character fixes [`mend_locally`] makes in a row.
pub(crate) const LOCAL_FIXES: usize = 6;

/// How far before a parse error [`mend_locally`] looks for a closing
/// brace or bracket too many.
pub(crate) const LOOK_BACK: usize = 48;

/// Where in `text` the parse error `error` is, as a byte offset.
fn offset(text: &str, error: &serde_json::Error) -> usize {
    let line: usize = text
        .split_inclusive('\n')
        .take(error.line().saturating_sub(1))
        .map(str::len)
        .sum();
    text.floor_char_boundary(line + error.column().saturating_sub(1))
}

/// Whether `text` parses as JSON.
fn parses(text: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(text).is_ok()
}

/// The most parse errors [`mend_locally`] looks at, across every path it
/// tries, so a hopeless file costs little.
pub(crate) const SEARCH_BUDGET: usize = 256;

/// The keys a panel document has at its top, and the answer that wraps
/// one (`id`, `title`, `description`, `pipeui`).
pub(crate) const DOCUMENT_KEYS: [&str; 12] = [
    "pipeui",
    "id",
    "title",
    "description",
    "edits",
    "schemas",
    "ui",
    "sources",
    "transforms",
    "commands",
    "sinks",
    "pipes",
];

/// `text` mended without a model, for the slips a model makes most: a
/// closing brace or bracket too many or too few, or a missing comma. At
/// each parse error it tries, in turn, removing a `}` or `]` at the error
/// or just before it, nearest first, or adding a `,`, `}` or `]` there,
/// following each that parses or moves the error further on, up to
/// [`LOCAL_FIXES`] edits deep and [`SEARCH_BUDGET`] errors in all. Only a
/// whole document that keeps a panel's shape is taken ([`kept_shape`]): a
/// closer removed at the end of a file can close `ui` early and hoist its
/// keys to the top, which parses but is no panel. `None` when no such
/// mend is found.
pub(crate) fn mend_locally(text: &str) -> Option<String> {
    let mut budget = SEARCH_BUDGET;
    search(text.to_owned(), LOCAL_FIXES, &mut budget)
}

/// [`mend_locally`] from `text`, with `depth` edits and `budget` errors
/// left.
fn search(text: String, depth: usize, budget: &mut usize) -> Option<String> {
    let error = match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(doc) => return kept_shape(&doc).then_some(text),
        Err(error) => error,
    };
    if depth == 0 || *budget == 0 {
        return None;
    }
    *budget -= 1;
    if error.is_eof() {
        // Cut short: close what is still open, innermost first.
        let closed = format!("{text}{}", unclosed(&text));
        return search(closed, depth - 1, budget);
    }
    let at = offset(&text, &error);
    let bytes = text.as_bytes();
    // Each candidate edits ASCII bytes at character boundaries, so it
    // stays text.
    let edit = |cut: usize, add: &[u8], skip: usize| {
        let (head, tail) = bytes.split_at(cut.min(bytes.len()));
        let tail = tail.get(skip..).unwrap_or_default();
        String::from_utf8([head, add, tail].concat()).unwrap_or_default()
    };
    let closers = (at.saturating_sub(LOOK_BACK)..=at)
        .rev()
        .filter(|&i| matches!(bytes.get(i), Some(b'}' | b']')))
        .map(|i| edit(i, b"", 1));
    let added = [b",", b"}", b"]"].into_iter().map(|add| edit(at, add, 0));
    let further = |candidate: &String| match serde_json::from_str::<serde_json::Value>(candidate) {
        Ok(_) => true,
        Err(next) => offset(candidate, &next) > at + 1,
    };
    let candidates: Vec<String> = closers.chain(added).filter(further).collect();
    candidates
        .into_iter()
        .find_map(|candidate| search(candidate, depth - 1, budget))
}

/// Whether `doc` keeps a panel's shape, as far as a mend can tell: a
/// document that has a `ui` or a `pipeui` has only a document's keys at its
/// top ([`DOCUMENT_KEYS`]), and every `children` in it holds only
/// elements. Any other JSON keeps its shape.
pub(crate) fn kept_shape(doc: &serde_json::Value) -> bool {
    let top = doc.as_object();
    let panel = top.is_some_and(|top| top.contains_key("ui") || top.contains_key("pipeui"));
    let keys_kept = !panel
        || top
            .into_iter()
            .flat_map(|top| top.keys())
            .all(|key| DOCUMENT_KEYS.contains(&key.as_str()));
    // A document (not an answer wrapping one) keeps its `ui` at its top.
    let document = doc.get("pipeui").is_some_and(serde_json::Value::is_number);
    let ui_kept = !document || doc.get("ui").is_some_and(serde_json::Value::is_object);
    keys_kept && ui_kept && children_kept(doc)
}

/// Whether every `children` in `value` holds only objects.
fn children_kept(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(fields) => fields.iter().all(|(key, field)| {
            let elements = key != "children"
                || field
                    .as_array()
                    .is_some_and(|items| items.iter().all(serde_json::Value::is_object));
            elements && children_kept(field)
        }),
        serde_json::Value::Array(items) => items.iter().all(children_kept),
        _ => true,
    }
}

/// The closing brackets and braces `text` still needs, innermost first
/// (a string still open is closed first).
fn unclosed(text: &str) -> String {
    let mut open = Vec::new();
    let (mut quoted, mut escaped) = (false, false);
    for c in text.chars() {
        match (quoted, escaped, c) {
            (true, true, _) => escaped = false,
            (true, false, '\\') => escaped = true,
            (true, false, '"') | (false, _, '"') => quoted = !quoted,
            (false, _, '{') => open.push('}'),
            (false, _, '[') => open.push(']'),
            (false, _, '}' | ']') => {
                open.pop();
            }
            _ => {}
        }
    }
    let string = if quoted { "\"" } else { "" };
    format!("{string}{}", open.iter().rev().collect::<String>())
}

/// Mend `text` without a model when that is enough ([`mend_locally`]),
/// else with `ask` (what Muse answers a request, or `None`), up to
/// [`ROUNDS`] rounds; the text once it parses, or `None`.
pub(crate) fn mend(text: &str, ask: &dyn Fn(String) -> Option<String>) -> Option<String> {
    if let Some(mended) = mend_locally(text) {
        return Some(mended);
    }
    let mut text = text.to_owned();
    for _ in 0..ROUNDS {
        let Err(error) = serde_json::from_str::<serde_json::Value>(&text) else {
            return Some(text);
        };
        let edits = ask(asking(&text, &error)).and_then(|reply| edits_of(&reply))?;
        text = apply(&text, &edits)?;
    }
    parses(&text).then_some(text)
}

/// Mend the slips in `doc`'s shape a model makes most, whose fix is plain:
/// a container that names no kind ([`mend_kinds`]), a test value that
/// isn't a literal ([`mend_tests`]), a transform that names no engine and
/// a command run in `.` ([`mend_nodes`]). What was mended, by where.
pub(crate) fn mend_shape(doc: &mut serde_json::Value) -> Vec<String> {
    let mut mended = mend_kinds(doc);
    mended.extend(mend_tests(doc));
    mended.extend(mend_nodes(doc));
    mended
}

/// Give each transform of `doc` that names no `kind` the engine its fields
/// say it runs on (`js` or `wasm` by its `src`, `builtin` by its `name`),
/// and drop a command's `cwd` of `.`, the project root it runs in anyway.
/// What was mended, by where.
pub(crate) fn mend_nodes(doc: &mut serde_json::Value) -> Vec<String> {
    let mut mended = Vec::new();
    let transforms = doc
        .get_mut("transforms")
        .and_then(serde_json::Value::as_object_mut);
    for (id, transform) in transforms.into_iter().flatten() {
        let Some(fields) = transform.as_object_mut() else {
            continue;
        };
        if fields.contains_key("kind") {
            continue;
        }
        let src = fields.get("src").and_then(serde_json::Value::as_str);
        let engine = match (src, fields.contains_key("name")) {
            (Some(src), _) if src.ends_with(".wasm") => "wasm",
            (Some(_), _) => "js",
            (None, true) => "builtin",
            (None, false) => continue,
        };
        fields.insert("kind".to_owned(), serde_json::Value::from(engine));
        mended.push(format!("/transforms/{id}: {engine}"));
    }
    let commands = doc
        .get_mut("commands")
        .and_then(serde_json::Value::as_object_mut);
    for (id, command) in commands.into_iter().flatten() {
        let here = command
            .get("cwd")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|cwd| matches!(cwd.trim(), "." | "./" | ""));
        if let (true, Some(fields)) = (here, command.as_object_mut()) {
            fields.remove("cwd");
            mended.push(format!("/commands/{id}/cwd"));
        }
    }
    mended
}

/// Give each element of `doc`'s `ui` that names no kind the one its fields
/// say it is: a container with a `ratio` is a `split`, one with a `title` a
/// `card`, any other container
/// a `column`; the elements given one, by where they are.
pub(crate) fn mend_kinds(doc: &mut serde_json::Value) -> Vec<String> {
    let mut given = Vec::new();
    if let Some(ui) = doc.get_mut("ui") {
        kinds_in(ui, "/ui", &mut given);
    }
    given
}

/// Wrap each value of `doc`'s transform tests that isn't a literal
/// (`{"json": ...}`, `{"text": "..."}` or `{"lines": [...]}`) as the JSON
/// it is meant to be: what a model writes as `"items": {"kind": ...}`. The
/// values wrapped, by where they are.
pub(crate) fn mend_tests(doc: &mut serde_json::Value) -> Vec<String> {
    let mut wrapped = Vec::new();
    let transforms = doc
        .get_mut("transforms")
        .and_then(serde_json::Value::as_object_mut);
    for (id, transform) in transforms.into_iter().flatten() {
        let tests = transform
            .get_mut("tests")
            .and_then(serde_json::Value::as_array_mut);
        for (index, test) in tests.into_iter().flatten().enumerate() {
            for part in ["inputs", "expect"] {
                let values = test
                    .get_mut(part)
                    .and_then(serde_json::Value::as_object_mut);
                for (port, value) in values.into_iter().flatten() {
                    if !literal(value) {
                        *value = serde_json::json!({"json": value.take()});
                        wrapped.push(format!("/transforms/{id}/tests/{index}/{part}/{port}"));
                    }
                }
            }
        }
    }
    wrapped
}

/// Whether `value` is a test literal: an object of exactly one of `json`,
/// `text` or `lines`.
fn literal(value: &serde_json::Value) -> bool {
    value.as_object().is_some_and(|fields| {
        fields.len() == 1
            && fields
                .keys()
                .all(|key| matches!(key.as_str(), "json" | "text" | "lines"))
    })
}

/// [`mend_kinds`] on `element`, at `at`, into `given`.
fn kinds_in(element: &mut serde_json::Value, at: &str, given: &mut Vec<String>) {
    let Some(fields) = element.as_object_mut() else {
        return;
    };
    if !fields.contains_key("kind") && fields.contains_key("children") {
        let kind = match (fields.contains_key("ratio"), fields.contains_key("title")) {
            (true, _) => "split",
            (false, true) => "card",
            (false, false) => "column",
        };
        fields.insert("kind".to_owned(), serde_json::Value::from(kind));
        given.push(format!("{at}: {kind}"));
    }
    if let Some(serde_json::Value::Array(children)) = fields.get_mut("children") {
        for (index, child) in children.iter_mut().enumerate() {
            kinds_in(child, &format!("{at}/children/{index}"), given);
        }
    }
}

impl Service {
    /// Mend the panel `id`'s file at `at` when it isn't JSON, or its shape
    /// slips ([`mend_shape`]), writing it back once it is whole: whether it
    /// was mended.
    pub(crate) fn mend_panel(&self, at: &PanelAt<'_>, id: &str) -> bool {
        let Some(text) = at.text(id) else {
            return false;
        };
        if let Ok(mut doc) = serde_json::from_str::<serde_json::Value>(&text) {
            let given = mend_shape(&mut doc);
            if given.is_empty() {
                return false;
            }
            tracing::info!(panel = %id, ?given, "a built panel's shape was mended");
            return self.write_mended(at, id, &doc.to_string());
        }
        let model = self.user_settings().model;
        let reasoner = Arc::clone(&self.reasoner);
        let ask = |request: String| {
            let turn = TurnRequest {
                instructions: MEND.to_owned(),
                context: Vec::new(),
                history: vec![TurnItem::user(request)],
                tools: Vec::new(),
                model: model.clone(),
                input_types: Vec::new(),
                blobs: Default::default(),
                effort: Some("low".to_owned()),
                max_output_tokens: Some(MEND_TOKENS),
                cancel: CancelToken::new(),
            };
            let outcome = self.runtime.block_on(reasoner.turn(turn, Arc::new(|_| {})));
            let items = outcome.ok()?.items;
            let reply: String = items
                .iter()
                .filter_map(|item| match item {
                    TurnItem::Agent { text } => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            Some(reply)
        };
        let Some(mended) = mend(&text, &ask) else {
            tracing::info!(panel = %id, "a built panel's file couldn't be mended");
            return false;
        };
        // A mended file parses, so its shape is mended too.
        let mut doc: serde_json::Value = serde_json::from_str(&mended).unwrap_or_default();
        let mended = match mend_shape(&mut doc).is_empty() {
            true => mended,
            false => doc.to_string(),
        };
        self.write_mended(at, id, &mended)
    }

    /// Write `mended` as the panel `id`'s file at `at`: whether it was.
    fn write_mended(&self, at: &PanelAt<'_>, id: &str, mended: &str) -> bool {
        let written = std::fs::write(at.work.join(at.file(id)), mended);
        match written {
            Ok(()) => {
                tracing::info!(panel = %id, "a built panel's file was mended");
                true
            }
            Err(error) => {
                tracing::warn!(panel = %id, %error, "a mended panel's file couldn't be written");
                false
            }
        }
    }
}

#[cfg(test)]
mod tests;

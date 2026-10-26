//! The check's errors in the panel's own words.
//!
//! The format checker points at JSON places: `/pipes/12/to`,
//! `/ui/children/3/children/0/text`. Those places shift as a builder edits
//! (a pipe added above moves every later one), so an error that only says
//! `/pipes/12` sends the builder to count. [`by_id`] rewrites each pointer
//! to the thing it points at, by id (`pipe "row.select" -> "open.select"`,
//! `element "save" (button) at /text`), and adds the patch to make when the
//! error has one that needs no judgment.

use pipeui_core::{Code, Diagnostic, Report};
use serde_json::Value;

/// `report`, with each pointer into `document` said by node and port ids,
/// and a patch added to what has one.
pub(crate) fn by_id(report: &mut Report, document: &Value) {
    for diagnostic in report.errors.iter_mut().chain(report.warnings.iter_mut()) {
        explain(diagnostic, document);
    }
}

/// Rewrite `diagnostic`'s pointer and hint.
fn explain(diagnostic: &mut Diagnostic, document: &Value) {
    let pointer = diagnostic.pointer.clone();
    if let Some(rest) = pointer.strip_prefix("/pipes/") {
        let (index, field) = rest.split_once('/').unwrap_or((rest, ""));
        if let Some(pipe) = index
            .parse::<usize>()
            .ok()
            .and_then(|at| document["pipes"].get(at))
        {
            let patch = pipe_patch(diagnostic, field);
            diagnostic.pointer = pipe_name(pipe);
            add_hint(diagnostic, patch);
        }
    } else if pointer.starts_with("/ui")
        && let Some(name) = element_name(document, &pointer)
    {
        diagnostic.pointer = name;
    }
}

/// `hint` after what the diagnostic already says.
fn add_hint(diagnostic: &mut Diagnostic, patch: Option<String>) {
    let Some(patch) = patch else {
        return;
    };
    diagnostic.hint = Some(match diagnostic.hint.take() {
        Some(hint) => format!("{hint}. {patch}"),
        None => patch,
    });
}

/// A pipe by its ends.
fn pipe_name(pipe: &Value) -> String {
    let end = |key: &str| pipe[key].as_str().unwrap_or("?").to_owned();
    let via: Vec<&str> = pipe["via"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let through = match via.is_empty() {
        true => String::new(),
        false => format!(" via {}", via.join(", ")),
    };
    format!("pipe \"{}\" -> \"{}\"{through}", end("from"), end("to"))
}

/// The patch for a problem in `field` of a pipe ("from", "to", "via/N", or
/// the whole pipe). It is the same for every pipe with the same problem, so
/// the problems still group; the pointer says which pipe.
fn pipe_patch(diagnostic: &Diagnostic, field: &str) -> Option<String> {
    let key = field.split('/').next().unwrap_or_default();
    match (diagnostic.code, key) {
        (Code::UnknownNode | Code::UnknownPort | Code::BadPortRef, "from" | "to") => Some(format!(
            "Patch: change this pipe's \"{key}\" to an end that exists"
        )),
        (Code::UnknownNode | Code::BadVia, "via") => {
            Some("Patch: fix or remove the bad entry of this pipe's \"via\"".to_owned())
        }
        (Code::MimeMismatch, _) => Some(
            "Patch: add to this pipe's \"via\" a transform whose \"in\" and \"out\" declare \
             these types in full (a builtin, when the hint names one)"
                .to_owned(),
        ),
        (Code::NotByUser, _) => Some(
            "Patch: remove this pipe, and start it from a button's click: polywright__panel_block \
             {\"block\": \"generate\"} builds Generate and Regenerate wired that way"
                .to_owned(),
        ),
        _ => None,
    }
}

/// The element a pointer under `/ui` points into, by its id: the deepest
/// element with one, and where in it the pointer goes on.
fn element_name(document: &Value, pointer: &str) -> Option<String> {
    let mut at = &document["ui"];
    let mut found: Option<(String, usize)> = None;
    let parts: Vec<&str> = pointer.split('/').skip(2).collect();
    let mut used = 0;
    let mut steps = parts.iter();
    loop {
        if let Some(id) = at.get("id").and_then(Value::as_str) {
            let kind = at.get("kind").and_then(Value::as_str).unwrap_or("?");
            found = Some((format!("element \"{id}\" ({kind})"), used));
        }
        let (Some(&"children"), Some(index)) = (steps.next(), steps.next()) else {
            break;
        };
        used += 2;
        match index
            .parse::<usize>()
            .ok()
            .and_then(|index| at["children"].get(index))
        {
            Some(child) => at = child,
            None => break,
        }
    }
    let (name, used) = found?;
    let rest: Vec<&str> = parts.iter().skip(used).copied().collect();
    Some(match rest.is_empty() {
        true => name,
        false => format!("{name} at /{}", rest.join("/")),
    })
}

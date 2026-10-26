//! The rule about what a template reads from the open item: a name no
//! item ever has, where the items have it under another.
//!
//! A live run's Story Chapters said "Introduces (characters): none linked
//! yet" of a chapter with two characters: its template read
//! `{{#refs.characters}}`, but `refs` is a list of `{"name", "key"}`, so
//! that name is never there; the item has them as `links.characters`.
//! The smoke test's items are the project's own, so a name that is never
//! there in any of them, while some have a value under a name that ends
//! the same, is the template's mistake, never the items'.

use pipeui_core::compile::Compiled;
use pipeui_core::diag::Report;
use pipeui_core::doc::{Source, TransformEngine};
use serde_json::Value;

use super::{Rule, World, problem};

/// Each template fed the open item by a selection over an `items`
/// source, checked against that kind's items in `world`: every name it
/// reads outside a section that no item has, where one of them has a
/// value under a name that ends the same.
pub(super) fn template_rules(compiled: &Compiled, world: &World, report: &mut Report) {
    let doc = &compiled.doc;
    for (id, transform) in &doc.transforms {
        let template =
            matches!(&transform.engine, TransformEngine::Builtin { name } if name == "template");
        let text = transform
            .config
            .as_ref()
            .and_then(|config| config.get("template"));
        let (true, Some(text)) = (template, text.and_then(Value::as_str)) else {
            continue;
        };
        let Some((kind, prefix)) = fed_item(compiled, id) else {
            continue;
        };
        let items = world.items_of(&kind);
        if items.is_empty() {
            continue;
        }
        for name in outer_names(text) {
            let Some(path) = name.strip_prefix(prefix) else {
                continue;
            };
            if items.iter().any(|item| lookup(item, path).is_some()) {
                continue;
            }
            let Some(there) = items.iter().find_map(|item| elsewhere(item, path)) else {
                continue;
            };
            let there = format!("{prefix}{there}");
            report.error(problem(
                Rule::NeverThere,
                &format!("/transforms/{id}/config/template"),
                format!(
                    "{id} reads {name}, which none of the project's {kind} items has: they have \
                     it as {there}"
                ),
                &format!(
                    "Read {there} in its place, as {{{{#{there}}}}}{{{{.}}}} {{{{/{there}}}}}: \
                     an item's refs is a list of {{\"name\", \"key\"}}, and its links holds \
                     them by name."
                ),
            ));
        }
    }
}

/// The kind of the items whose open one feeds the template `id`'s input,
/// and what its names start with to reach into the item: a selection's
/// `item` is the item, its `subject` holds it as `item`. `None` when it is
/// fed anything else.
fn fed_item(compiled: &Compiled, id: &str) -> Option<(String, &'static str)> {
    let doc = &compiled.doc;
    let into = |node: &str, port: &str| {
        let mut edges = compiled.edges.iter();
        edges.find(|edge| edge.to.node == node && edge.to.port == port)
    };
    let fed = into(id, "in")?;
    let prefix = match fed.from.port.as_str() {
        "item" => "",
        "subject" => "item.",
        _ => return None,
    };
    let selection = doc.transforms.get(&fed.from.node)?;
    let picks =
        matches!(&selection.engine, TransformEngine::Builtin { name } if name == "selection");
    let items = into(&fed.from.node, "items").filter(|_| picks)?;
    match doc.sources.get(&items.from.node)? {
        Source::Host(host) if host.kind == "items" && items.from.port == "value" => {
            let kind = host.config.get("of").and_then(Value::as_str)?;
            Some((kind.to_owned(), prefix))
        }
        _ => None,
    }
}

/// The names `text` reads outside any section: `{{name}}`, and the name
/// of each outermost `{{#name}}` and `{{^name}}`, never `.`.
fn outer_names(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut depth = 0usize;
    let mut rest = text;
    while let Some((_, after)) = rest.split_once("{{") {
        let Some((tag, after)) = after.split_once("}}") else {
            break;
        };
        rest = after;
        let tag = tag.trim();
        let (sigil, name) = match tag.chars().next() {
            Some(c @ ('#' | '^' | '/' | '!')) => (Some(c), tag.get(1..).unwrap_or_default().trim()),
            _ => (None, tag),
        };
        let outer = depth == 0 && name != "." && !name.is_empty();
        match sigil {
            Some('!') => {}
            Some('/') => depth = depth.saturating_sub(1),
            Some(_) => {
                if outer {
                    names.push(name.to_owned());
                }
                depth += 1;
            }
            None => {
                if outer {
                    names.push(name.to_owned());
                }
            }
        }
    }
    names.dedup();
    names
}

/// The value at the dotted `path` in `value`, by key or index, as the
/// template looks it up; `None` when it isn't there or is `null`.
fn lookup<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    let found = path.split('.').try_fold(value, |here, key| match here {
        Value::Object(map) => map.get(key),
        Value::Array(list) => key.parse::<usize>().ok().and_then(|at| list.get(at)),
        _ => None,
    });
    found.filter(|value| !value.is_null())
}

/// Where in `item` a value is that a template reading `path` meant: a
/// name of it, or of one of its objects, that is `path`'s last, holding
/// something; `None` when it has none.
fn elsewhere(item: &Value, path: &str) -> Option<String> {
    let last = path.rsplit('.').next()?;
    let full = |value: &Value| match value {
        Value::Null | Value::Bool(false) => false,
        Value::String(text) => !text.is_empty(),
        Value::Array(list) => !list.is_empty(),
        Value::Object(map) => !map.is_empty(),
        _ => true,
    };
    let map = item.as_object()?;
    if map.get(last).is_some_and(full) && last != path {
        return Some(last.to_owned());
    }
    map.iter()
        .filter_map(|(name, inner)| Some((name, inner.as_object()?.get(last)?)))
        .find(|(_, value)| full(value))
        .map(|(name, _)| format!("{name}.{last}"))
        .filter(|there| there != path)
}

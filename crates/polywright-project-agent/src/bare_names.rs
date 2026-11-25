//! A design's models, each by its bare name.
//!
//! PolyWright picks models; Leviath picks the provider that serves one, in
//! the user's order. So a stage's model list names each model alone
//! (`{"model": "gpt-audio"}`), never with a provider before it: live run
//! 8's Sound Designer named `openrouter/openai/gpt-audio`, which pins one
//! gateway whatever the user's order says. Every entry of every stage's
//! list is written as its bare name ([`bare_id`]): a `provider` beside it
//! is dropped, and so is a provider or gateway before its id. A name
//! listed twice once bare is kept once, where it first stood.

use polywright_core::capability::resolve::bare_id;
use serde_json::{Value, json};

/// Write every model `graph`'s stages list by its bare name. Returns each
/// name changed, as it was and as it is now, in order and once.
pub(crate) fn bare_models(graph: &mut Value) -> Vec<(String, String)> {
    let mut changed = Vec::new();
    // Read without indexing in: a graph, or a stage, without a model list
    // (or naming its model as a string) is left exactly as it is.
    let stages = graph.get_mut("stages").and_then(Value::as_array_mut);
    for stage in stages.into_iter().flatten() {
        let list = stage
            .get_mut("model")
            .and_then(|model| model.get_mut("models"));
        let Some(list) = list.and_then(Value::as_array_mut) else {
            continue;
        };
        let mut kept: Vec<Value> = Vec::new();
        for entry in list.drain(..) {
            let Some(model) = entry["model"].as_str() else {
                kept.push(entry);
                continue;
            };
            let named = match entry["provider"].as_str() {
                Some(provider) => format!("{provider}/{model}"),
                None => model.to_owned(),
            };
            let bare = bare_id(model).to_owned();
            // An entry with a model's name is a map.
            let mut entry = entry;
            entry
                .as_object_mut()
                .map(|fields| fields.remove("provider"));
            entry["model"] = json!(bare);
            let change = (named, bare.clone());
            if change.0 != change.1 && !changed.contains(&change) {
                changed.push(change);
            }
            if !kept.iter().any(|other| other["model"] == bare.as_str()) {
                kept.push(entry);
            }
        }
        *list = kept;
    }
    changed
}

/// What a design's `model_reason` says of the names `changed` made bare,
/// or nothing when none were.
pub(crate) fn said(changed: &[(String, String)]) -> Option<String> {
    let names: Vec<String> = changed
        .iter()
        .map(|(was, bare)| format!("{was} as {bare}"))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    (!names.is_empty()).then(|| {
        format!(
            "PolyWright named {} by bare name: Leviath picks the provider, in your order.",
            join(&names)
        )
    })
}

/// `items`, at least one, in a sentence: "A", "A and B", "A, B and C".
fn join(items: &[&str]) -> String {
    match items.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => items.concat(),
    }
}

#[cfg(test)]
mod tests;

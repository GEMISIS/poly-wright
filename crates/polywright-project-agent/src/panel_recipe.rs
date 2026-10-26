//! `panel_from_recipe`: a recipe made into a builder's panel by
//! PolyWright, wired exactly as the recipe is, with the values its
//! parameters take ([`pipeui_core::recipes::params`]) and its assets in
//! the panel's folder. It replaces reading a recipe whole and copying it
//! by hand.
//!
//! On its own a recipe is the panel. Into a section, everything the recipe
//! names is namespaced by the section (`<section>-...`), its elements go
//! under the section's element, and an asset of the same path but other
//! content is kept beside the panel's own under a namespaced name.

use pipeui_core::recipes::{Recipe, params};
use serde_json::{Map, Value, json};

use crate::panel_doc::{self, Addition};

/// What a recipe made into a panel or a section brings: the document and
/// the assets to write, by path in the panel's folder.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Made {
    /// The panel, or the section's part of it as a document of its own.
    pub(crate) doc: Value,
    /// (path, content).
    pub(crate) assets: Vec<(String, &'static str)>,
}

/// The recipe `name` with `values`, made for the panel `panel`; or why
/// not, saying the recipes there are.
pub(crate) fn made(name: &str, values: &Value, panel: &str) -> Result<Made, String> {
    let recipe = recipe(name)?;
    let mut doc = params::instantiate(recipe, values)?;
    doc["id"] = json!(panel);
    let assets = recipe
        .assets
        .iter()
        .map(|(path, content)| ((*path).to_string(), *content))
        .collect();
    Ok(Made { doc, assets })
}

/// The recipe `name` PolyWright has, or which it has.
fn recipe(name: &str) -> Result<&'static Recipe, String> {
    polywright_core::pipe_recipes::get(name).ok_or_else(|| {
        let names: Vec<&str> = polywright_core::pipe_recipes::recipes()
            .iter()
            .map(|recipe| recipe.name)
            .collect();
        format!(
            "there is no recipe {name:?}; the recipes are: {}",
            names.join(", ")
        )
    })
}

/// What the recipe `name` takes, as JSON Schema, for a builder choosing.
pub(crate) fn takes(name: &str) -> Result<Value, String> {
    recipe(name).map(params::schema_of)
}

/// `made` namespaced by `section`: every element, node and schema it
/// names, and every reference to one, renamed `<section>-<id>` (an id
/// that is the section's already stays).
pub(crate) fn namespaced(made: Made, section: &str) -> Made {
    let Made { mut doc, assets } = made;
    let rename = |id: &str| match id
        .strip_prefix(section)
        .is_some_and(|rest| rest.starts_with('-'))
    {
        true => id.to_string(),
        false => format!("{section}-{id}"),
    };
    let schemas: Vec<(String, String)> = doc["schemas"]
        .as_object()
        .into_iter()
        .flat_map(Map::keys)
        .map(|name| (name.clone(), rename(name)))
        .filter(|(name, renamed)| name != renamed)
        .collect();
    rename_elements(&mut doc["ui"], &rename);
    for map in ["sources", "transforms", "commands", "sinks", "schemas"] {
        if let Some(nodes) = doc.get_mut(map).and_then(Value::as_object_mut) {
            let renamed: Map<String, Value> = std::mem::take(nodes)
                .into_iter()
                .map(|(id, node)| (rename(&id), node))
                .collect();
            *nodes = renamed;
        }
    }
    let port = |end: &Value| -> Value {
        // A recipe's ends are all `node.port`: a test holds them to compile.
        let (node, port) = end
            .as_str()
            .unwrap_or_default()
            .split_once('.')
            .unwrap_or_default();
        json!(format!("{}.{port}", rename(node)))
    };
    for pipe in doc
        .get_mut("pipes")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        pipe["from"] = port(&pipe["from"]);
        pipe["to"] = port(&pipe["to"]);
        for via in pipe
            .get_mut("via")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            *via = json!(rename(via.as_str().unwrap_or_default()));
        }
    }
    let commands = doc
        .get_mut("commands")
        .and_then(Value::as_object_mut)
        .into_iter()
        .flat_map(|c| c.values_mut());
    for command in commands {
        let params = command
            .get_mut("params")
            .and_then(Value::as_object_mut)
            .into_iter()
            .flat_map(|p| p.values_mut());
        for param in params {
            param["from"] = port(&param["from"]);
        }
    }
    rename_schemas(&mut doc, &schemas);
    Made { doc, assets }
}

/// The elements under `ui` with their ids renamed by `rename`, and a
/// live view's `src` (the command it shows).
fn rename_elements(ui: &mut Value, rename: &dyn Fn(&str) -> String) {
    if let Some(id) = ui["id"].as_str() {
        ui["id"] = json!(rename(id));
    }
    if ui["kind"] == "live_view"
        && let Some(src) = ui["src"].as_str()
    {
        ui["src"] = json!(rename(src));
    }
    for child in ui
        .get_mut("children")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        rename_elements(child, rename);
    }
}

/// Every reference in `value` to a schema of `renamed` (old, new) made to
/// its new name: a `schema` prop (a form's, a state's) and a media type's
/// `schema=` parameter.
fn rename_schemas(value: &mut Value, renamed: &[(String, String)]) {
    match value {
        Value::Object(fields) => {
            for (key, field) in fields.iter_mut() {
                let new = renamed
                    .iter()
                    .find(|(old, _)| key == "schema" && *field == **old);
                match new {
                    Some((_, new)) => *field = json!(new),
                    None => rename_schemas(field, renamed),
                }
            }
        }
        Value::Array(items) => items
            .iter_mut()
            .for_each(|item| rename_schemas(item, renamed)),
        Value::String(text) => {
            for (old, new) in renamed {
                let from = format!("schema={old}");
                if text.ends_with(&from) || text.contains(&format!("{from};")) {
                    *text = text.replace(&from, &format!("schema={new}"));
                }
            }
        }
        _ => {}
    }
}

/// What [`merge`]'s answer `said` adds to making the section: the labels
/// it took the place of, or nothing.
pub(crate) fn beyond(said: &str) -> &str {
    said.find(", in place of")
        .and_then(|at| said.get(at..))
        .unwrap_or_default()
}

/// Merge `part`, a recipe namespaced by `section`, into `doc` as that
/// section: its root element becomes the section's (in place of an empty
/// one the panel declared, or added under `parent`), with its nodes,
/// schemas, pipes and edits. Nothing changes when one of its ids is taken.
///
/// A root that holds only labels (texts with no id, which nothing can
/// feed) counts as empty, and the answer says they went: a skeleton laid
/// out tabs, each tab's column with its name in a text, and every item
/// editor meant for a tab was refused.
pub(crate) fn merge(
    doc: &mut Value,
    part: &Value,
    section: &str,
    parent: Option<&str>,
) -> Result<String, String> {
    let mut merged = doc.clone();
    let mut root = part["ui"].clone();
    root["id"] = json!(section);
    let mut labels = 0;
    match panel_doc::find(&merged, section, false) {
        Some(panel_doc::Place::Element(at)) => {
            let held = merged.pointer(&at).map(|held| held["children"].clone());
            let held: Vec<Value> = held
                .and_then(|held| held.as_array().cloned())
                .unwrap_or_default();
            let label = |child: &Value| child["kind"] == "text" && child["id"].is_null();
            if !held.iter().all(label) {
                return Err(format!(
                    "the section {section} holds elements already: make the recipe a section of its own"
                ));
            }
            labels = held.len();
            let taken: Vec<String> = panel_doc::all_ids(&merged)
                .into_iter()
                .filter(|id| id != section)
                .collect();
            let ids = panel_doc::element_ids(&root);
            if let Some(clash) = ids.iter().find(|id| taken.contains(id)) {
                return Err(format!("the panel has an element or node {clash} already"));
            }
            // `find` said where it is, so it is there.
            let mut spare = Value::Null;
            *merged.pointer_mut(&at).unwrap_or(&mut spare) = root;
        }
        Some(panel_doc::Place::Node(_)) => {
            return Err(format!(
                "{section} is a node of the panel already: pick another section id"
            ));
        }
        None => {
            let addition = Addition {
                role: "element",
                id: section,
                node: root,
                parent,
                index: None,
            };
            panel_doc::add(&mut merged, addition)?;
        }
    }
    for (role, map) in panel_doc::ROLES {
        for (id, node) in part[map].as_object().into_iter().flatten() {
            let addition = Addition {
                role,
                id,
                node: node.clone(),
                parent: None,
                index: None,
            };
            panel_doc::add(&mut merged, addition)?;
        }
    }
    for pipe in part["pipes"].as_array().into_iter().flatten() {
        let options = pipe.as_object().cloned().unwrap_or_default();
        let (from, to) = (pipe["from"].as_str(), pipe["to"].as_str());
        panel_doc::connect(
            &mut merged,
            from.unwrap_or_default(),
            to.unwrap_or_default(),
            &options,
        )?;
    }
    for edit in part["edits"].as_array().into_iter().flatten() {
        let list = merged
            .as_object_mut()
            .map(|fields| fields.entry("edits").or_insert(json!([])));
        if let Some(list) = list.and_then(Value::as_array_mut)
            && !list.contains(edit)
        {
            list.push(edit.clone());
        }
    }
    *doc = merged;
    let said = format!("made the recipe the section {section}");
    Ok(match labels {
        0 => said,
        1 => format!("{said}, in place of the label its root held"),
        many => format!("{said}, in place of the {many} labels its root held"),
    })
}

#[cfg(test)]
mod tests;

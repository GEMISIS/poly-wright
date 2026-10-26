//! What a parameter does to a recipe's panel beyond setting values in
//! place ([`Shape`]): a value that is a list makes one part per entry.
//!
//! The docs viewer's tabs were fixed (README, Architecture, All docs), so a
//! live run's planner, asked for a project's README, posting checklist and
//! brand assets, had no way to say so: its tabs stayed the recipe's, one
//! over a file the project never had, and the builder that tried to change
//! them left two empty. Its `docs` parameter now makes a tab per doc.

use serde_json::{Map, Value, json};

/// How a parameter's value reshapes its recipe's panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// The docs viewer's tabs: one per doc of the value (`[{"label",
    /// "path"}]`), each a Markdown view of its file, before the table of
    /// every doc.
    DocTabs,
}

/// The JSON Schema of [`Shape::DocTabs`]' value.
pub const DOC_TABS_SCHEMA: &str = r#"{"type": "array", "minItems": 1, "maxItems": 8, "items": {"type": "object", "properties": {"label": {"type": "string", "minLength": 1}, "path": {"type": "string", "minLength": 1}}, "required": ["label", "path"], "additionalProperties": false}}"#;

/// The label of the docs viewer's tab that lists every doc.
pub const ALL_DOCS: &str = "All docs";

/// The globs the docs viewer's table lists, besides each doc it shows.
const DOC_GLOBS: [&str; 2] = ["README.md", "docs/**/*.md"];

impl Shape {
    /// Reshape `doc`, a recipe's panel, for `value`.
    pub fn apply(self, doc: &mut Value, value: &Value) {
        match self {
            Self::DocTabs => doc_tabs(doc, value),
        }
    }
}

/// The docs viewer `doc` with a tab per doc of `docs`, then its table.
fn doc_tabs(doc: &mut Value, docs: &Value) {
    let docs: Vec<(&str, &str)> = docs
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|doc| Some((doc["label"].as_str()?, doc["path"].as_str()?)))
        .collect();
    let views = views(&doc["ui"]);
    let table = doc["ui"]["children"]
        .as_array()
        .and_then(|children| children.iter().find(|child| child["kind"] == "table"))
        .cloned();
    // What the recipe showed goes: its views, their files and their pipes.
    let files: Vec<String> = doc["sources"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, source)| source["kind"] == "file")
        .map(|(id, _)| id.clone())
        .collect();
    if let Some(sources) = doc["sources"].as_object_mut() {
        files.iter().for_each(|id| {
            sources.remove(id);
        });
    }
    let gone: Vec<String> = views.into_iter().chain(files).collect();
    let mut pipes: Vec<Value> = doc["pipes"].as_array().cloned().unwrap_or_default();
    pipes.retain(|pipe| {
        let ends = [&pipe["from"], &pipe["to"]].map(|end| node_of(end).to_string());
        !ends.iter().any(|end| gone.contains(end))
    });
    let mut labels = Vec::new();
    let mut children = Vec::new();
    let mut ids: Vec<String> = Vec::new();
    let mut globs: Vec<String> = DOC_GLOBS.iter().map(|glob| (*glob).to_string()).collect();
    for (label, path) in docs {
        let id = unique(&format!("doc-{}", slug(path)), &ids);
        ids.push(id.clone());
        let source = format!("{id}-file");
        labels.push(json!(label));
        children.push(json!({"kind": "scroll", "children": [
            {"kind": "markdown", "id": id, "files": ["docs/**"]}
        ]}));
        doc["sources"][source.as_str()] = json!({
            "kind": "file",
            "path": path,
            "default": format!("{path} has not been written yet.")
        });
        pipes.push(json!({"from": format!("{source}.value"), "to": format!("{id}.value")}));
        pipes.push(json!({"from": format!("{id}.link"), "to": "open-doc.open"}));
        if !path.starts_with("docs/") && !globs.iter().any(|glob| glob == path) {
            globs.push(path.to_string());
        }
    }
    if let Some(table) = table {
        labels.push(json!(ALL_DOCS));
        children.push(table);
    }
    doc["ui"]["labels"] = Value::Array(labels);
    doc["ui"]["children"] = Value::Array(children);
    doc["pipes"] = Value::Array(pipes);
    let listing = doc["sources"]
        .as_object_mut()
        .into_iter()
        .flat_map(Map::values_mut);
    for source in listing.filter(|source| source["kind"] == "files") {
        source["globs"] = json!(globs);
    }
}

/// The ids of the Markdown views under `ui`.
fn views(ui: &Value) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    if ui["kind"] == "markdown" {
        found.extend(ui["id"].as_str().map(str::to_string));
    }
    for child in ui["children"].as_array().into_iter().flatten() {
        found.extend(views(child));
    }
    found
}

/// The node a pipe end `node.port` names.
fn node_of(end: &Value) -> &str {
    let end = end.as_str().unwrap_or_default();
    end.split_once('.').map_or(end, |(node, _)| node)
}

/// `path`'s file name without its extension, as an id's words: lowercase
/// letters and digits, each run of anything else one `-`.
fn slug(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let mut slug = String::new();
    for c in stem.chars().flat_map(char::to_lowercase) {
        match c.is_ascii_alphanumeric() {
            true => slug.push(c),
            false if !slug.ends_with('-') && !slug.is_empty() => slug.push('-'),
            false => {}
        }
    }
    match slug.trim_end_matches('-') {
        "" => "doc".to_string(),
        slug => slug.to_string(),
    }
}

/// `id`, or `id-2`, `id-3`... when `taken` has it.
fn unique(id: &str, taken: &[String]) -> String {
    let mut n = 1;
    let mut candidate = id.to_string();
    while taken.contains(&candidate) {
        n += 1;
        candidate = format!("{id}-{n}");
    }
    candidate
}

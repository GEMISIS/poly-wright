//! `panel_item_editor`: one operation that builds a panel's whole editor
//! of one kind of the project's items, wired as PolyWright's own recipes
//! wire it, so a builder never wires a selection by hand.
//!
//! It makes the items source, the selection builtin that keeps which item
//! is open (by key, so each item keeps its own edits and undo), the list
//! that picks one (a table, or a dropdown), and each editor asked for:
//! a `form` of the kind's fields saved through `item_update`, a `raster`
//! for its picture, a `tile_grid` for its map, `lanes` for its edit list
//! and an `animation` for its animated part (states, frames and preview),
//! each saved through an `item_part` of its own slot, with their
//! tool rows, history buttons and saved badge. With the agent that makes
//! the kind, it adds Generate new and Regenerate: Regenerate sends the open
//! item as the dispatch's target (its output fills that item, never a new
//! one), with the items it links to, and is disabled while nothing is
//! open or the agent isn't ready.
//!
//! Everything it adds is named after its section (`<section>-...`), so it
//! fits a section of a panel built in sections, or is one of its own.

use polywright_core::kind::{KindCatalog, KindDef, PartSlot};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

/// The editors it builds.
pub(crate) const EDITORS: [&str; 5] = ["form", "raster", "tile_grid", "lanes", "animation"];

/// What a builder asks for.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct Asked {
    /// The kind, by id.
    pub(crate) kind: String,
    /// The section, which names everything it adds.
    pub(crate) section: String,
    /// The editors, of [`EDITORS`].
    pub(crate) editors: Vec<String>,
    /// The agent that makes the kind's items, for Generate new and
    /// Regenerate; none adds neither.
    #[serde(default)]
    pub(crate) agent: Option<String>,
    /// `table` (the default) or `select`: how an item is picked.
    #[serde(default)]
    pub(crate) list: Option<String>,
    /// The table's columns: the kind's fields by key, with a label.
    #[serde(default)]
    pub(crate) columns: Option<Value>,
}

/// What it built, to add to the panel: its elements (under the section's
/// element), its nodes by role, its pipes and the assets they read.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Built {
    /// The elements, in order.
    pub(crate) elements: Vec<Value>,
    /// (role, id, node).
    pub(crate) nodes: Vec<(&'static str, String, Value)>,
    /// (from, to, via).
    pub(crate) pipes: Vec<(String, String, Vec<String>)>,
    /// (path in the panel's folder, content).
    pub(crate) assets: Vec<(&'static str, &'static str)>,
}

impl Built {
    /// What it built as a section's part of a panel, editing `kind`: its
    /// elements in one column (which becomes the section's element), its
    /// nodes and schemas, its pipes and its edits.
    pub(crate) fn part(&self, kind: &str) -> Value {
        let mut part = json!({
            "ui": {"kind": "column", "gap": 8, "children": self.elements},
            "edits": [kind],
            "pipes": []
        });
        for (role, id, node) in &self.nodes {
            let map = crate::panel_doc::role_map(role).unwrap_or_default();
            part[map][id] = node.clone();
        }
        let pipes: Vec<Value> = self
            .pipes
            .iter()
            .map(|(from, to, via)| match via.is_empty() {
                true => json!({"from": from, "to": to}),
                false => json!({"from": from, "to": to, "via": via}),
            })
            .collect();
        part["pipes"] = json!(pipes);
        part
    }

    /// Pipe `from` to `to`.
    pub(crate) fn pipe(&mut self, from: String, to: String) {
        self.pipes.push((from, to, Vec::new()));
    }

    /// Add the node `id` of `role`.
    pub(crate) fn node(&mut self, role: &'static str, id: String, node: Value) {
        self.nodes.push((role, id, node));
    }

    /// Add the asset `path` of PolyWright's recipe `recipe`.
    pub(crate) fn asset(&mut self, recipe: &str, path: &'static str) {
        let found = polywright_core::pipe_recipes::get(recipe)
            .into_iter()
            .flat_map(|recipe| recipe.assets)
            .find(|(name, _)| *name == path);
        if let Some(asset) = found.filter(|asset| !self.assets.contains(asset)) {
            self.assets.push(*asset);
        }
    }
}

/// The ids of a kind's items, by the kind's id: what a form's pickers of
/// linked items list.
pub(crate) type Ids<'a> = dyn Fn(&str) -> Vec<String> + 'a;

/// The editor `asked` for, of a kind `kinds` has (its linked items' ids
/// from `ids`), or why not.
pub(crate) fn build(kinds: &KindCatalog, ids: &Ids<'_>, asked: &Asked) -> Result<Built, String> {
    let Some(kind) = kinds.get(&asked.kind) else {
        let known: Vec<&str> = kinds.kinds().iter().map(|k| k.id.as_str()).collect();
        return Err(format!(
            "the project has no kind {:?}; its kinds are: {}",
            asked.kind,
            known.join(", ")
        ));
    };
    if asked.editors.is_empty() {
        return Err(format!("name at least one editor: {}", EDITORS.join(", ")));
    }
    if let Some(odd) = asked
        .editors
        .iter()
        .find(|e| !EDITORS.contains(&e.as_str()))
    {
        return Err(format!(
            "there is no editor {odd:?}: they are {}",
            EDITORS.join(", ")
        ));
    }
    let list = asked.list.as_deref().unwrap_or("table");
    if !["table", "select"].contains(&list) {
        return Err(format!("list is \"table\" or \"select\", not {list:?}"));
    }
    let s = asked.section.as_str();
    let picture = match asked.editors.iter().any(|e| e == "raster") {
        true => Some(slot(kind, "raster", &|accepts| {
            accepts.starts_with("image/")
        })?),
        false => None,
    };
    let mut built = Built::default();
    let mut editors = Vec::new();
    let mut config = json!({"first": true});
    if let Some(columns) = &asked.columns {
        config["columns"] = slotted(kind, columns);
    }
    if let Some(picture) = picture {
        config["slot"] = json!(picture.name);
    }
    built.node(
        "source",
        format!("{s}-items"),
        json!({"kind": "items", "of": kind.id.as_str()}),
    );
    built.node(
        "transform",
        format!("{s}-open"),
        json!({"kind": "builtin", "name": "selection", "config": config}),
    );
    built.pipe(format!("{s}-items.value"), format!("{s}-open.items"));
    let name = kind.name.to_lowercase();
    let picker = match list {
        "table" => {
            built.pipe(format!("{s}-list.select"), format!("{s}-open.select"));
            built.pipe(format!("{s}-open.rows"), format!("{s}-list.value"));
            json!({"kind": "table", "id": format!("{s}-list"),
                   "empty": format!("No {name} items yet.")})
        }
        _ => {
            built.pipe(format!("{s}-open.options"), format!("{s}-list.options"));
            built.pipe(format!("{s}-list.value"), format!("{s}-open.key"));
            built.pipe(format!("{s}-open.key"), format!("{s}-list.value"));
            json!({"kind": "select", "id": format!("{s}-list"), "label": kind.name})
        }
    };
    for editor in &asked.editors {
        let block = match editor.as_str() {
            "form" => form(&mut built, s, (kinds, kind), ids),
            "raster" => raster(&mut built, s, kind, picture),
            "tile_grid" => document(&mut built, s, kind, "tile_grid")?,
            "animation" => animation(&mut built, s, kind)?,
            _ => document(&mut built, s, kind, "lanes")?,
        };
        editors.push(block);
    }
    let mut bar = vec![json!({"kind": "text", "text": kind.name, "style": "heading"})];
    let open = format!("{s}-open");
    let status = format!("{s}-status");
    let area = format!("{s}-raster.selection");
    let on = On {
        open: Some(&open),
        status: &status,
        area: picture.is_some().then_some(area.as_str()),
    };
    match &asked.agent {
        Some(agent) => bar.extend(actions(&mut built, s, on, &name, agent)),
        None => bar.push(new_item(&mut built, s, kind)),
    }
    built
        .elements
        .push(json!({"kind": "row", "gap": 8, "children": bar}));
    built.elements.push(
        json!({"kind": "text", "id": format!("{s}-status"), "style": "caption",
        "text": format!("Pick a {name} to edit it.")}),
    );
    built.node(
        "transform",
        format!("{s}-editing"),
        json!({
            "kind": "builtin", "name": "template",
            "in": {"in": "application/json"}, "out": {"out": "text/plain"},
            "config": {"template": "Editing {{key}}"}
        }),
    );
    let editing = vec![format!("{s}-editing")];
    built.pipes.push((
        format!("{s}-open.item"),
        format!("{s}-status.value"),
        editing,
    ));
    built
        .elements
        .push(json!({"kind": "split", "ratio": 0.3, "children": [
            {"kind": "card", "title": kind.name, "children": [picker]},
            {"kind": "column", "gap": 8, "children": editors}
        ]}));
    Ok(built)
}

/// `columns` with each one that names a part slot of `kind` rather than a
/// field showing whether that part is made: a builder lists a part as it
/// lists a field (`{"key": "sprite", "label": "Sprite made?"}`), and a
/// column without its `slot` reads a field there is none of, so its cells
/// were empty.
fn slotted(kind: &KindDef, columns: &Value) -> Value {
    let field = |key: &str| {
        kind.fields
            .as_ref()
            .and_then(|fields| fields.get("properties"))
            .is_some_and(|properties| properties.get(key).is_some())
    };
    let mut columns = columns.clone();
    for column in columns.as_array_mut().into_iter().flatten() {
        let key = column["key"].as_str().unwrap_or_default().to_owned();
        let part = kind.parts.iter().any(|slot| slot.name == key);
        if let Some(column) = column.as_object_mut()
            && part
            && !field(&key)
            && !column.contains_key("slot")
        {
            column.insert("slot".to_owned(), json!(key));
        }
    }
    columns
}

/// The first slot of `kind` whose types `fits`, for the editor `editor`.
fn slot<'a>(
    kind: &'a KindDef,
    editor: &str,
    fits: &dyn Fn(&str) -> bool,
) -> Result<&'a PartSlot, String> {
    let found = kind
        .parts
        .iter()
        .find(|slot| slot.accepts.iter().any(|a| fits(a)));
    found.ok_or_else(|| {
        format!(
            "the kind {} has no part a {editor} edits; its parts are: {}",
            kind.id.as_str(),
            kind.parts
                .iter()
                .map(|p| format!("{} ({})", p.name, p.accepts.join(", ")))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })
}

/// A form of `kind`'s fields, saved through `item_update`.
fn form(
    built: &mut Built,
    s: &str,
    (kinds, kind): (&KindCatalog, &KindDef),
    ids: &Ids<'_>,
) -> Value {
    let fields = kind.fields.clone().unwrap_or(json!({"type": "object"}));
    built.node("schema", format!("{s}-fields"), fields);
    built.node(
        "sink",
        format!("{s}-update"),
        json!({"kind": "item_update", "of": kind.id.as_str()}),
    );
    built.pipe(format!("{s}-open.subject"), format!("{s}-form.subject"));
    built.pipe(format!("{s}-form.submit"), format!("{s}-update.update"));
    built.pipe(format!("{s}-open.subject"), format!("{s}-update.subject"));
    let mut form = json!({"kind": "form", "id": format!("{s}-form"), "schema": format!("{s}-fields"), "submit_label": "Save"});
    let mut linked_kinds = BTreeSet::new();
    ref_kinds(&kind.fields.clone().unwrap_or_default(), &mut linked_kinds);
    // The pickers follow the linked kinds' items live; the ids known now
    // are there before the first of them arrives.
    for linked in linked_kinds
        .iter()
        .filter(|linked| kinds.get(linked).is_some())
    {
        let source = format!("{s}-ref-{linked}");
        built.node(
            "source",
            source.clone(),
            json!({"kind": "items", "of": linked}),
        );
        built.pipe(format!("{source}.value"), format!("{s}-form.items"));
    }
    if !linked_kinds.is_empty() {
        let items: Map<String, Value> = linked_kinds
            .into_iter()
            .map(|linked| {
                let ids = ids(&linked);
                (linked, json!(ids))
            })
            .collect();
        form["items"] = Value::Object(items);
    }
    json!({"kind": "card", "title": "Details", "children": [form]})
}

/// Every kind a field of `schema` links to (a `format` of `ref:<kind>`,
/// on a field or a list's items), into `kinds`.
fn ref_kinds(schema: &Value, kinds: &mut BTreeSet<String>) {
    match schema {
        Value::Object(fields) => {
            let linked = fields.get("format").and_then(Value::as_str);
            kinds.extend(
                linked
                    .and_then(|f| f.strip_prefix("ref:"))
                    .map(str::to_string),
            );
            fields.values().for_each(|value| ref_kinds(value, kinds));
        }
        Value::Array(values) => values.iter().for_each(|value| ref_kinds(value, kinds)),
        _ => {}
    }
}

/// The history buttons and saved badge of the editor `editor`, piped.
fn history(built: &mut Built, s: &str, editor: &str, mut tools: Vec<Value>) -> Value {
    let id = |name: &str| format!("{s}-{editor}-{name}");
    let target = format!("{s}-{editor}");
    tools.extend([
        json!({"kind": "button", "id": id("undo"), "label": "Undo", "disabled": true}),
        json!({"kind": "button", "id": id("redo"), "label": "Redo", "disabled": true}),
        json!({"kind": "button", "id": id("save"), "label": "Save"}),
        json!({"kind": "badge", "id": id("saved"), "text": "Saved", "level": "ok"}),
    ]);
    for name in ["undo", "redo", "save"] {
        built.pipe(format!("{}.click", id(name)), format!("{target}.{name}"));
    }
    built.pipe(
        format!("{target}.can_undo"),
        format!("{}.enabled", id("undo")),
    );
    built.pipe(
        format!("{target}.can_redo"),
        format!("{}.enabled", id("redo")),
    );
    built.node(
        "transform",
        id("dirty"),
        json!({
            "kind": "js", "src": "transforms/saved.js",
            "in": {"dirty": "application/json"},
            "out": {"status": "application/vnd.pipeui.status+json"}
        }),
    );
    built.asset("item-sprite-editor", "transforms/saved.js");
    built.pipe(format!("{target}.dirty"), format!("{}.dirty", id("dirty")));
    built.pipe(
        format!("{}.status", id("dirty")),
        format!("{}.value", id("saved")),
    );
    json!({"kind": "row", "gap": 8, "children": tools})
}

/// A raster of the open item's picture in `slot`, saved through its part.
fn raster(built: &mut Built, s: &str, kind: &KindDef, slot: Option<&PartSlot>) -> Value {
    let slot = slot.map(|slot| {
        (
            slot.name.clone(),
            slot.image.as_ref().and_then(|i| i.size.clone()),
        )
    });
    let (name, size) = slot.unwrap_or_default();
    let tools = vec![
        json!({"kind": "segmented", "id": format!("{s}-raster-tool"), "label": "Tool", "options": [
            {"value": "pencil", "label": "Pencil", "key": "B"},
            {"value": "eraser", "label": "Eraser", "key": "E"},
            {"value": "fill", "label": "Fill", "key": "G"},
            {"value": "line", "label": "Line", "key": "L"},
            {"value": {"tool": "rect", "fill": true}, "label": "Box", "key": "R"},
            {"value": "picker", "label": "Picker", "key": "I"},
            {"value": "select", "label": "Select", "key": "M"}
        ]}),
    ];
    let row = history(built, s, "raster", tools);
    let part = format!("{s}-raster-part");
    built.node(
        "sink",
        part.clone(),
        json!({"kind": "item_part", "of": kind.id.as_str(), "slot": name}),
    );
    for (from, to) in [
        ("open.subject", "raster.subject"),
        ("open.part", "raster.src"),
        ("open.target", "raster-part.target"),
        ("raster-tool.value", "raster.tool"),
        ("raster-colors.value", "raster.color"),
        ("raster.color", "raster-colors.value"),
        ("raster.save", "raster-part.write"),
    ] {
        built.pipe(format!("{s}-{from}"), format!("{s}-{to}"));
    }
    json!({"kind": "column", "gap": 8, "children": [
        row,
        {"kind": "swatches", "id": format!("{s}-raster-colors"), "label": "Colors", "editable": true,
         "items": ["#1b1b24", "#f4f1e8", "#d94a4a", "#f0c83c", "#5da14a", "#3f7fc8", "#8a5cc8", "#9a6b3f"]},
        {"kind": "raster", "id": format!("{s}-raster"), "label": format!("The {}'s {name}", kind.name.to_lowercase()),
         "size": size.unwrap_or("32x32".to_string()), "height": 360}
    ]})
}

/// A `tile_grid` or `lanes` editor of the open item's JSON part, read and
/// saved through an `item_part` of its slot.
fn document(built: &mut Built, s: &str, kind: &KindDef, editor: &str) -> Result<Value, String> {
    let slot = slot(kind, editor, &|accepts| accepts == "application/json")?;
    let target = format!("{s}-{editor}");
    let tools = match editor {
        "tile_grid" => vec![
            json!({"kind": "segmented", "id": format!("{target}-tool"), "label": "Tool", "options": [
                {"value": "paint", "label": "Paint", "key": "B"},
                {"value": "erase", "label": "Erase", "key": "E"},
                {"value": "fill", "label": "Fill", "key": "G"},
                {"value": "rect", "label": "Box", "key": "R"},
                {"value": "pick", "label": "Pick", "key": "I"}
            ]}),
        ],
        _ => ["play", "split", "delete"]
            .iter()
            .map(|name| {
                built.pipe(format!("{target}-{name}.click"), format!("{target}.{name}"));
                json!({"kind": "button", "id": format!("{target}-{name}"), "label": capital(name)})
            })
            .collect(),
    };
    if editor == "tile_grid" {
        built.pipe(format!("{target}-tool.value"), format!("{target}.tool"));
    }
    let row = history(built, s, editor, tools);
    let part = format!("{target}-part");
    built.node(
        "sink",
        part.clone(),
        json!({"kind": "item_part", "of": kind.id.as_str(), "slot": slot.name}),
    );
    built.pipe(format!("{s}-open.subject"), format!("{target}.subject"));
    built.pipe(format!("{s}-open.subject"), format!("{part}.target"));
    built.pipe(format!("{part}.content"), format!("{target}.value"));
    built.pipe(format!("{target}.save"), format!("{part}.write"));
    let label = format!("The {}'s {}", kind.name.to_lowercase(), slot.name);
    Ok(json!({"kind": "column", "gap": 8, "children": [
        row,
        {"kind": editor, "id": target, "label": label, "height": 360}
    ]}))
}

/// An `animation` editor of the open item's animated part: its states,
/// frame strip and preview, each frame painted with the tools beside it,
/// read and saved through an `item_part` of its slot (which lays the frames
/// out as the part keeps them).
fn animation(built: &mut Built, s: &str, kind: &KindDef) -> Result<Value, String> {
    let slot = kind
        .parts
        .iter()
        .find(|slot| slot.animation.is_some())
        .ok_or_else(|| {
            format!(
                "the kind {} has no animated part (one with animation states) for an animation \
                 editor",
                kind.id.as_str()
            )
        })?;
    let target = format!("{s}-animation");
    let tools = vec![
        json!({"kind": "segmented", "id": format!("{target}-tool"), "label": "Tool", "options": [
            {"value": "pencil", "label": "Pencil", "key": "B"},
            {"value": "eraser", "label": "Eraser", "key": "E"},
            {"value": "fill", "label": "Fill", "key": "G"},
            {"value": "line", "label": "Line", "key": "L"},
            {"value": "picker", "label": "Picker", "key": "I"}
        ]}),
        json!({"kind": "button", "id": format!("{target}-play"), "label": "Play"}),
        json!({"kind": "toggle", "id": format!("{target}-onion"), "label": "Onion skin"}),
    ];
    let row = history(built, s, "animation", tools);
    let part = format!("{target}-part");
    built.node(
        "sink",
        part.clone(),
        json!({"kind": "item_part", "of": kind.id.as_str(), "slot": slot.name}),
    );
    for (from, to) in [
        ("open.subject", "animation.subject"),
        ("open.subject", "animation-part.target"),
        ("animation-part.content", "animation.value"),
        ("animation.save", "animation-part.write"),
        ("animation-tool.value", "animation.tool"),
        ("animation-play.click", "animation.play"),
        ("animation-onion.value", "animation.onion"),
        ("animation-colors.value", "animation.color"),
        ("animation.color", "animation-colors.value"),
    ] {
        built.pipe(format!("{s}-{from}"), format!("{s}-{to}"));
    }
    let spec = slot.animation.as_ref().expect("found by its animation");
    let states: Vec<&str> = spec
        .states
        .iter()
        .map(|state| state.name.as_str())
        .collect();
    let label = format!("The {}'s {}", kind.name.to_lowercase(), slot.name);
    Ok(json!({"kind": "column", "gap": 8, "children": [
        row,
        {"kind": "swatches", "id": format!("{target}-colors"), "label": "Colors", "editable": true,
         "items": ["#1b1b24", "#f4f1e8", "#d94a4a", "#f0c83c", "#5da14a", "#3f7fc8", "#8a5cc8", "#9a6b3f"]},
        {"kind": "animation", "id": target, "label": label, "frame_size": spec.frame_size,
         "fps": spec.fps, "states": states, "height": 420}
    ]}))
}

/// `word` with a capital first letter.
fn capital(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// A New button that makes an empty item of `kind` and opens it: the
/// first action of an editor with no agent to make its items.
fn new_item(built: &mut Built, s: &str, kind: &KindDef) -> Value {
    built.node(
        "transform",
        format!("{s}-blank"),
        json!({"kind": "js", "src": "transforms/blank.js",
        "in": {"click": {"mime": "application/vnd.pipeui.event+json", "mode": "event"}},
        "out": {"create": {"mime": "application/json", "mode": "event"}}}),
    );
    built.node(
        "sink",
        format!("{s}-create"),
        json!({"kind": "item_create", "of": kind.id.as_str()}),
    );
    built.asset("item-editor", "transforms/blank.js");
    built.pipe(format!("{s}-new.click"), format!("{s}-blank.click"));
    built.pipe(format!("{s}-blank.create"), format!("{s}-create.create"));
    built.pipe(format!("{s}-create.created"), format!("{s}-open.key"));
    json!({"kind": "button", "id": format!("{s}-new"), "label": format!("New {}", kind.name.to_lowercase()), "style": "primary"})
}

/// What Generate new and Regenerate are bound to.
#[derive(Debug, Clone, Copy)]
pub(crate) struct On<'a> {
    /// The selection that keeps which item is open, by id: Regenerate asks
    /// for it again. None has no Regenerate.
    pub(crate) open: Option<&'a str>,
    /// The caption that says what was started, or why not, by id.
    pub(crate) status: &'a str,
    /// The port of the open picture's selected area, which Regenerate sends
    /// along, when it has one.
    pub(crate) area: Option<&'a str>,
}

/// Generate new and Regenerate, bound to the agent `agent` and the item
/// `on` keeps open, each named after `s`: the toolbar's controls.
pub(crate) fn actions(
    built: &mut Built,
    s: &str,
    on: On<'_>,
    name: &str,
    agent: &str,
) -> Vec<Value> {
    let id = |what: &str| format!("{s}-{what}");
    let status = format!("{}.value", on.status);
    built.node(
        "source",
        id("agent"),
        json!({"kind": "agent_status", "agent": agent}),
    );
    built.node(
        "sink",
        id("make-new"),
        json!({"kind": "dispatch", "agent": agent,
        "title": format!("Make a new {name}"), "prompt": format!("Make one new {name}.")}),
    );
    if on.open.is_some() {
        built.node("sink", id("make-again"), json!({"kind": "dispatch", "agent": agent,
            "title": format!("Make the {name} again"),
            "prompt": format!("Make this {name} again, keeping what it is, its style and what it links to.")}));
    }
    let optional = |mime: &str| json!({"mime": mime, "optional": true});
    let click = json!({"mime": "application/vnd.pipeui.event+json", "mode": "event"});
    let request = json!({"request": {"mime": "application/json", "mode": "event"}});
    built.node("transform", id("fresh"), json!({"kind": "js", "src": "transforms/fresh.js",
        "in": {"click": click, "typed": optional("text/plain")}, "out": request, "fire": ["click"]}));
    if on.open.is_some() {
        built.node(
            "transform",
            id("again"),
            json!({"kind": "js", "src": "transforms/again.js",
            "in": {"click": click, "item": optional("application/json"),
                   "selection": optional("application/json"), "typed": optional("text/plain")},
            "out": request, "fire": ["click"]}),
        );
        built.node(
            "transform",
            id("ready"),
            json!({"kind": "js", "src": "transforms/ready.js",
            "in": {"blocked": optional("application/json"), "item": optional("application/json")},
            "out": {"disabled": "application/json"}}),
        );
    }
    built.node(
        "transform",
        id("started"),
        json!({"kind": "builtin", "name": "template",
        "in": {"in": "application/json"}, "out": {"out": "text/plain"},
        "config": {"template": "Started {{title}}: it shows here when it lands"}}),
    );
    built.asset("item-sprite-editor", "transforms/fresh.js");
    if on.open.is_some() {
        built.asset("item-sprite-editor", "transforms/again.js");
        built.asset("item-sprite-editor", "transforms/ready.js");
    }
    let mut pipes = vec![
        (id("generate.click"), id("fresh.click")),
        (id("describe.draft"), id("fresh.typed")),
        (id("fresh.request"), id("make-new.dispatch")),
    ];
    if let Some(open) = on.open {
        pipes.extend([
            (id("regenerate.click"), id("again.click")),
            (format!("{open}.item"), id("again.item")),
            (id("describe.draft"), id("again.typed")),
            (id("again.request"), id("make-again.dispatch")),
            (id("agent.disabled"), id("ready.blocked")),
            (format!("{open}.item"), id("ready.item")),
            (id("ready.disabled"), id("regenerate.disabled")),
        ]);
    }
    pipes.extend([
        (id("agent.status"), id("agent-state.value")),
        (id("agent.busy"), id("generate.busy")),
    ]);
    if on.open.is_some() {
        pipes.push((id("agent.busy"), id("regenerate.busy")));
    }
    pipes.extend([
        (id("agent.disabled"), id("generate.disabled")),
        (id("make-new.error"), status.clone()),
    ]);
    if on.open.is_some() {
        pipes.push((id("make-again.error"), status.clone()));
    }
    for (from, to) in pipes {
        built.pipe(from, to);
    }
    if let Some(area) = on.area.filter(|_| on.open.is_some()) {
        built.pipe(area.to_string(), id("again.selection"));
    }
    let sinks = match on.open {
        Some(_) => vec!["make-new", "make-again"],
        None => vec!["make-new"],
    };
    for sink in sinks {
        built.pipes.push((
            format!("{}.started", id(sink)),
            status.clone(),
            vec![id("started")],
        ));
    }
    let mut controls = vec![
        json!({"kind": "button", "id": id("generate"), "label": "Generate new", "style": "primary"}),
    ];
    if on.open.is_some() {
        controls.push(
            json!({"kind": "button", "id": id("regenerate"), "label": "Regenerate", "disabled": true}),
        );
    }
    controls.extend([
        json!({"kind": "text_input", "id": id("describe"), "label": "Describe it",
               "placeholder": format!("What should the {name} be? Leave it empty to let the agent choose.")}),
        json!({"kind": "badge", "id": id("agent-state"), "text": "Checking the agent", "level": "unknown"}),
    ]);
    controls
}

#[cfg(test)]
pub(crate) mod tests;

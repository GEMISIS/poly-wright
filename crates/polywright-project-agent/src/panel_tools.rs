//! The panel builders' structured tools, served beside `check_panel` on
//! PolyWright's MCP server ([`crate::panel_check`]).
//!
//! A builder never writes a panel's JSON by hand. It makes the panel from
//! a recipe with values ([`FROM_RECIPE`]), or an item kind's editor in one
//! call ([`ITEM_EDITOR`]), adds the common parts as blocks built by code
//! ([`BLOCK`]: an agent's status, a command's button, Generate and
//! Regenerate, a media preview, an Open button), and changes it by id: adds and removes nodes,
//! pipes and unpipes ports by `node.port`, and sets props ([`ADD`],
//! [`REMOVE`], [`CONNECT`], [`DISCONNECT`], [`PATCH`]). A panel too big
//! for one builder is split into sections ([`SECTIONS`]), each built by a
//! builder of its own within its section, then joined ([`ASSEMBLE`]).
//! Every edit is checked before it is written (`panel_edit`) and
//! answered with the panel's outline, which stands in for reading the
//! file ([`OUTLINE`], [`NODE`]). A section builder's submission is judged
//! by [`VALIDATE_SECTION`] before Leviath records it.

use polywright_core::kind::KindCatalog;
use polywright_core::store::{FsStateStore, ItemStore};
use serde_json::{Map, Value, json};

use crate::PanelValidator;
use crate::json_error;
use crate::panel_blocks;
use crate::panel_check::CheckSite;
use crate::panel_doc::{self, Addition};
use crate::panel_edit;
use crate::panel_edit::{Allow, Change, Site, answer, in_section, said, scoped, with_left};
use crate::panel_item_editor;
use crate::panel_parts;
use crate::panel_recipe;
use crate::panel_sections::{self, Declared};

/// The panel's outline and problems.
pub const OUTLINE: &str = "panel_outline";
/// One node whole.
pub const NODE: &str = "panel_node";
/// Add an element, node or schema.
pub const ADD: &str = "panel_add_node";
/// Remove one, with its pipes.
pub const REMOVE: &str = "panel_remove_node";
/// Pipe two ports.
pub const CONNECT: &str = "panel_connect";
/// Unpipe two ports.
pub const DISCONNECT: &str = "panel_disconnect";
/// Set a node's props.
pub const PATCH: &str = "panel_patch";
/// Make the panel, or a section, from a recipe.
pub const FROM_RECIPE: &str = "panel_from_recipe";
/// Build an item kind's editor.
pub const ITEM_EDITOR: &str = "panel_item_editor";
/// Add a common part, built and wired by code.
pub const BLOCK: &str = "panel_block";
/// Split the panel into sections.
pub const SECTIONS: &str = "panel_sections";
/// Join the sections.
pub const ASSEMBLE: &str = "panel_assemble";
/// Judge a section builder's submission.
pub const VALIDATE_SECTION: &str = "validate_section";

/// The tools that change a panel, which every building stage is given.
pub const EDITING: [&str; 7] = [OUTLINE, NODE, ADD, REMOVE, CONNECT, DISCONNECT, PATCH];

/// The tools that build a part whole, wired: listed before the tools that
/// edit by id, since a builder reaches for what it sees first.
pub const PARTS: [&str; 3] = [ITEM_EDITOR, BLOCK, FROM_RECIPE];

/// Every tool served here, the parts' first.
pub const TOOLS: [&str; 13] = [
    ITEM_EDITOR,
    BLOCK,
    FROM_RECIPE,
    OUTLINE,
    NODE,
    ADD,
    REMOVE,
    CONNECT,
    DISCONNECT,
    PATCH,
    SECTIONS,
    ASSEMBLE,
    VALIDATE_SECTION,
];

/// The stage that plans a panel: picks a recipe, or splits it into
/// sections.
pub const PLAN_STAGE: &str = "plan_panel";

/// The stage a section's builder runs.
pub const SECTION_STAGE: &str = "build_section";

/// The region the sections' plan goes to, for the stage that fans them
/// out.
pub const PLAN_REGION: &str = "sections_plan";

/// Whether `name` is a tool served here.
pub fn serves(name: &str) -> bool {
    TOOLS.contains(&name)
}

/// Every tool's name as a stage lists it, behind `server`.
pub fn tool_names(server: &str) -> Vec<String> {
    TOOLS
        .iter()
        .map(|tool| format!("{server}__{tool}"))
        .collect()
}

/// `panel` and `section`, the arguments every tool takes.
fn common(described: &str) -> Map<String, Value> {
    let mut properties = Map::new();
    properties.insert(
        "panel".into(),
        json!({"type": "string", "description": "The panel's id, as your brief gives it."}),
    );
    properties.insert(
        "section".into(),
        json!({"type": "string", "description": described}),
    );
    properties
}

/// What `section` means on an editing tool.
const IN_SECTION: &str = "Your section, when you build one: you change only it.";

/// A tool's spec: `name`, `description`, and its `properties` beyond
/// `panel` and `section`, of which `required` must be given.
fn spec(name: &str, description: &str, extra: Value, required: &[&str]) -> Value {
    let mut properties = common(IN_SECTION);
    properties.extend(extra.as_object().cloned().unwrap_or_default());
    let mut needed = vec!["panel"];
    needed.extend(required);
    json!({
        "name": name,
        "description": description,
        "inputSchema": {"type": "object", "properties": properties, "required": needed}
    })
}

/// Every tool as `tools/list` describes it.
pub fn specs() -> Vec<Value> {
    let mut specs = described();
    specs.sort_by_key(|spec| TOOLS.iter().position(|tool| spec["name"] == *tool));
    specs
}

/// Every tool's spec, in no order.
fn described() -> Vec<Value> {
    let port = |what: &str| json!({"type": "string", "description": what});
    vec![
        spec(
            OUTLINE,
            "The panel in brief: one line per element and node, each with the pipes that leave it, then its errors and warnings by id. Read this, never the panel's file.",
            json!({}),
            &[],
        ),
        spec(
            NODE,
            "One element, node or schema of the panel whole, as JSON, to see its props before you patch them.",
            json!({"id": port(ID_OR_POINTER)}),
            &["id"],
        ),
        spec(
            ADD,
            &format!(
                "Add an element (under its parent, by id), or a source, transform, command, sink or schema, checked before it is written. Answers with the outline. A container needs its children at once: {}",
                panel_edit::CONTAINER_HINT.trim_start_matches("Hint: ")
            ),
            json!({
                "role": {"enum": ["element", "source", "transform", "command", "sink", "schema"]},
                "id": port("Its id: lowercase letters, digits, - and _ (in a section, <section>-...)."),
                "node": {"type": "object", "description": "A JSON object, never a string or its id. element, source, transform, sink: \"kind\" plus props (an element's children too). command: no kind; title, argv (required), category (required), cwd, env, ... A schema: the JSON Schema itself."},
                "parent": port("For an element: the element it goes in, by id, or by its JSON Pointer when it has none (/ui/children/0); the root when left out. Added to a tabs, it is labelled too."),
                "index": {"type": "integer", "minimum": 0, "description": "For an element: its place among its parent's children (the end when left out)."}
            }),
            &["role", "id", "node"],
        ),
        spec(
            REMOVE,
            "Remove an element (with what it holds), node or schema by id, and every pipe that touches it; a tab goes with its label.",
            json!({"id": port(ID_OR_POINTER)}),
            &["id"],
        ),
        spec(
            CONNECT,
            "Pipe one port to another, by node.port; refused when the ports or types don't meet.",
            json!({
                "from": port("The emitting end, node.port."),
                "to": port("The accepting end, node.port."),
                "via": {"type": "array", "items": {"type": "string"}, "description": "Transforms in between, by id."},
                "collect": {"type": "boolean"},
                "debounce_ms": {"type": "integer", "minimum": 0}
            }),
            &["from", "to"],
        ),
        spec(
            DISCONNECT,
            "Remove the pipe from one port to another.",
            json!({"from": port("node.port"), "to": port("node.port")}),
            &["from", "to"],
        ),
        spec(
            PATCH,
            "Set props on an element, node or schema by id: each key a prop, or a path into one (config/slot); null removes it.",
            json!({
                "id": port(ID_OR_POINTER),
                "set": {"type": "object", "description": "The props to set."}
            }),
            &["id", "set"],
        ),
        spec(
            FROM_RECIPE,
            "Make the panel from a recipe with your values, wired as the recipe is, its assets in the panel's folder; with a section, make the recipe that section. Your brief lists each recipe's params.",
            json!({
                "recipe": port("The recipe's id."),
                "params": {"type": "object", "description": "The recipe's params: title, description and its own."},
                "parent": port("With a section the panel doesn't have yet: the element it goes in (the root when left out).")
            }),
            &["recipe"],
        ),
        spec(
            ITEM_EDITOR,
            "Build an editor of one kind of the project's items in one call: the items source, the selection that keeps which item is open, the list that picks one, and each editor (form, raster, tile_grid, lanes, animation for an animated part) bound to the open item and saved through it; with the agent that makes the kind, Generate new and Regenerate on the open item. A form's pickers of linked items (ref fields) list the project's items of that kind.",
            json!({
                "kind": port("The kind, by id."),
                "section": port("The section it is (and the name of everything it adds); in a panel with sections, your section."),
                "editors": {"type": "array", "items": {"enum": panel_item_editor::EDITORS}, "minItems": 1},
                "agent": port("The agent that makes the kind's items, by id."),
                "list": {"enum": ["table", "select"]},
                "columns": {"type": "array", "items": {"type": "object"}, "description": "The table's columns: [{\"key\": field, \"label\"}]."},
                "parent": port("The element it goes in when the section has none yet (the root when left out).")
            }),
            &["kind", "section", "editors"],
        ),
        spec(
            BLOCK,
            "Add a common part of a panel, built and wired by PolyWright so it passes the check and works when used: use one in place of wiring the same by hand. agent_status: an agent's status badge (agent). command: a button that runs a command, busy while it runs, with a badge of its state (command; log for its output). generate: Generate new for the agent that makes a kind, and Regenerate on the open item with open (kind, agent, open). media_preview: the picture, sound or clip in a part of the open item (kind, open, slot). open: a button that opens a project file (path) or another panel (to_panel). Its id names everything it adds. With replace, it takes the place of an element wired by hand, such as a badge the check calls static.",
            json!({
                "block": {"enum": panel_blocks::BLOCKS},
                "id": port("Its id: its element's, and the prefix of what it adds (in a section, <section>-...); replace's when left out."),
                "replace": port("An element it takes the place of, by id: it goes, with its pipes, and the block stands where it stood."),
                "label": port("Its button's or heading's words."),
                "agent": port("The agent, by id."),
                "kind": port("The kind, by id."),
                "open": port("The selection that keeps which item is open, by id: <section>-open from panel_item_editor."),
                "slot": port("media_preview: the part slot (the kind's first picture, sound or clip by default)."),
                "command": {"type": "object", "description": "command: {\"title\", \"argv\", \"category\", ...}, the argv your brief gives."},
                "log": {"type": "boolean", "description": "command: show its output in a log."},
                "path": port("open: the project file, by path."),
                "to_panel": port("open: the panel it opens, by id."),
                "parent": port("The element it goes in (the root when left out).")
            }),
            &["block"],
        ),
        spec(
            SECTIONS,
            "Split the panel into sections for builders of their own, each with its purpose, its parts and its interface; PolyWright builds each section's parts in it at once, wired, and answers with the fan-out items to build the rest. Declare two to five.",
            json!({
                "sections": {"type": "array", "minItems": 2, "maxItems": 5, "items": {"type": "object", "properties": {
                    "id": port("Its id: its root element's, and the prefix of everything in it."),
                    "purpose": port("What it shows and does beyond its parts, for its builder."),
                    "parts": {"type": "array", "items": {"type": "object"}, "description": "The parts PolyWright builds in it now, in order, each as its tool takes it: first, for a list of one kind's items with its form or editor, {\"block\": \"item_editor\", \"kind\", \"editors\", \"agent\"} (as polywright__panel_item_editor, its selection <id>-open); then any of {\"block\": \"agent_status\" | \"command\" | \"generate\" | \"media_preview\" | \"open\", ...} (as polywright__panel_block; its id is named <id>-..., and generate and media_preview follow the item editor's selection). [] when no part fits."},
                    "container": port("Its root element's kind (column by default)."),
                    "parent": port("The element its root goes in (the root by default)."),
                    "exports": {"type": "array", "items": {"type": "string"}, "description": "Its own ports others read: <id>-node.port."},
                    "inputs": {"type": "array", "items": {"type": "string"}, "description": "Its own ports others drive."},
                    "uses": {"type": "array", "items": {"type": "string"}, "description": "Other sections' exports it reads and inputs it drives."}
                }, "required": ["id", "purpose", "parts"]}}
            }),
            &["sections"],
        ),
        spec(
            ASSEMBLE,
            "Join the panel's sections once their builders are done: checks every interface was joined, lifts the sections' scope and answers with the outline and what is left to fix.",
            json!({}),
            &[],
        ),
        json!({
            "name": VALIDATE_SECTION,
            "description": "PolyWright's check of a section builder's submission, which Leviath runs on each one before it is recorded: never call it yourself.",
            "inputSchema": {"type": "object", "properties": {"submission": {"type": "string"}}, "required": ["submission"]}
        }),
    ]
}

/// How a tool's `id` names what it acts on.
const ID_OR_POINTER: &str = "Its id; an element with none, by its JSON Pointer, as the check names it (/ui is the root, /ui/children/0 its first child).";

/// The answer to the tool `name` with `args`: its text and whether it is
/// an error; `None` for a tool not served here. Every tool works under the
/// panel's lock, which refuses a name that isn't a panel id.
pub fn call(
    validate: &PanelValidator,
    check: &CheckSite,
    runner: Option<&dyn pipeui_core::host::TransformRunner>,
    name: &str,
    args: &Value,
) -> Option<(String, bool)> {
    let site = Site {
        check,
        validate,
        runner,
    };
    let panel = args["panel"].as_str().unwrap_or_default();
    let section = args["section"].as_str();
    let answered = match name {
        OUTLINE => outline(&site, panel, section),
        NODE => node(&site, panel, args["id"].as_str().unwrap_or_default()),
        ADD => add(&site, panel, section, args),
        REMOVE => edit_by(&site, panel, section, args, &|doc, id, _| {
            panel_doc::remove(doc, id).map(Change::from)
        }),
        CONNECT => pipe(&site, panel, section, args, &|doc, from, to, options| {
            panel_doc::connect(doc, from, to, options)
        }),
        DISCONNECT => pipe(&site, panel, section, args, &|doc, from, to, _| {
            panel_doc::disconnect(doc, from, to)
        }),
        PATCH => edit_by(&site, panel, section, args, &|doc, id, args| {
            let set = args["set"].as_object().cloned().unwrap_or_default();
            panel_doc::patch(doc, id, &set).map(Change::terse)
        }),
        FROM_RECIPE => from_recipe(&site, panel, section, args),
        ITEM_EDITOR => item_editor(&site, panel, args),
        BLOCK => block(&site, panel, section, args),
        SECTIONS => sections(&site, panel, args),
        ASSEMBLE => assemble(&site, panel),
        VALIDATE_SECTION => return Some((validate_section(&site, args).to_string(), false)),
        _ => return None,
    };
    Some(match answered {
        Ok(text) => (text, false),
        Err(why) => (why, true),
    })
}

/// The outline of `panel` (within `section`) and its problems.
fn outline(site: &Site<'_>, panel: &str, section: Option<&str>) -> Result<String, String> {
    let _lock = site.lock(panel)?;
    let doc = site.read(panel)?.ok_or_else(|| no_file(panel))?;
    let plan = panel_sections::load(&site.check.work, panel);
    let scope = scoped(plan.as_ref(), section)?;
    let report = site.report(panel, &doc);
    let left = site.left(panel, &doc, scope);
    let text = answer(&doc, &report, section);
    Ok(with_left(text, (&doc, &report), &left, section))
}

/// What a tool says of a panel with no file.
fn no_file(panel: &str) -> String {
    format!(
        "the panel {panel} has no file yet: make it with polywright__panel_from_recipe, \
         polywright__panel_item_editor or polywright__panel_add_node"
    )
}

/// The node `id` of `panel`, whole.
fn node(site: &Site<'_>, panel: &str, id: &str) -> Result<String, String> {
    let _lock = site.lock(panel)?;
    let doc = site.read(panel)?.ok_or_else(|| no_file(panel))?;
    let found = match panel_doc::find(&doc, id, true) {
        Some(panel_doc::Place::Element(at)) => doc.pointer(&at).cloned(),
        Some(panel_doc::Place::Node(map)) => doc[map].get(id).cloned(),
        None => None,
    };
    let found = found.ok_or_else(|| format!("{panel} has no element, node or schema {id}"))?;
    Ok(serde_json::to_string_pretty(&found).unwrap_or_default())
}

/// Edit `panel` by the id `args` names, within `section`, with `op`.
fn edit_by(
    site: &Site<'_>,
    panel: &str,
    section: Option<&str>,
    args: &Value,
    op: &dyn Fn(&mut Value, &str, &Value) -> Result<Change, String>,
) -> Result<String, String> {
    let id = args["id"].as_str().unwrap_or_default();
    site.edit(panel, section, Allow::default(), &mut |doc, editing| {
        if let Some(scope) = editing.scope {
            scope.may_change(id)?;
            if id == scope.section.id && args.get("set").is_none() {
                return Err(format!("{id} is your section's own element: it stays"));
            }
        }
        op(doc, id, args)
    })
}

/// Add what `args` describes to `panel`.
fn add(
    site: &Site<'_>,
    panel: &str,
    section: Option<&str>,
    args: &Value,
) -> Result<String, String> {
    let role = args["role"].as_str().unwrap_or_default();
    let id = args["id"].as_str().unwrap_or_default();
    let parent = args["parent"].as_str();
    let index = args["index"]
        .as_u64()
        .and_then(|index| usize::try_from(index).ok());
    site.edit(panel, section, Allow::default(), &mut |doc, editing| {
        let node = match &args["node"] {
            Value::String(text) => json_error::parse::<Value>(text).map_err(|why| {
                format!("{id}: the node is not JSON ({why})\nnode is a JSON object, not a string")
            })?,
            node => node.clone(),
        };
        if let Some(scope) = editing.scope {
            match role {
                "element" => {
                    let mut ids = panel_doc::element_ids(&node);
                    ids.push(id.to_string());
                    scope.may_add_element(&ids, parent)?;
                }
                _ => scope.may_change(id)?,
            }
        }
        let addition = Addition {
            role,
            id,
            node,
            parent,
            index,
        };
        panel_doc::add(doc, addition).map(Change::from)
    })
}

/// A pipe edit: the document, its ends and its options.
type PipeEdit = dyn Fn(&mut Value, &str, &str, &Map<String, Value>) -> Result<String, String>;

/// Pipe or unpipe (`op`) the ports `args` names in `panel`, within
/// `section`: its ends and every transform it runs through.
fn pipe(
    site: &Site<'_>,
    panel: &str,
    section: Option<&str>,
    args: &Value,
    op: &PipeEdit,
) -> Result<String, String> {
    let from = args["from"].as_str().unwrap_or_default();
    let to = args["to"].as_str().unwrap_or_default();
    let via = args["via"].as_array().into_iter().flatten();
    let via: Vec<&str> = via.filter_map(Value::as_str).collect();
    let options = args.as_object().cloned().unwrap_or_default();
    site.edit(panel, section, Allow::default(), &mut |doc, editing| {
        if let Some(scope) = editing.scope {
            scope.may_pipe(from, to, &via)?;
        }
        op(doc, from, to, &options).map(Change::terse)
    })
}

/// `assets` placed in the panel `panel`'s folder beside what it holds: one
/// whose path holds other content is kept as `<prefix>-<file>` instead,
/// and `doc`'s references to it follow.
fn placed(
    site: &Site<'_>,
    panel: &str,
    prefix: &str,
    doc: &mut Value,
    assets: &[(String, &str)],
) -> Vec<(String, String)> {
    let mut placed = Vec::new();
    for (path, content) in assets {
        let path = match site.asset(panel, path) {
            Some(kept) if kept != *content => {
                let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
                let renamed = format!("{dir}/{prefix}-{file}");
                rename_string(doc, path, &renamed);
                renamed
            }
            _ => path.clone(),
        };
        placed.push((path, (*content).to_string()));
    }
    placed
}

/// Make `panel` (or its `section`) from the recipe `args` names. Made
/// whole, it replaces a plan of sections none of which is built.
fn from_recipe(
    site: &Site<'_>,
    panel: &str,
    section: Option<&str>,
    args: &Value,
) -> Result<String, String> {
    let name = args["recipe"].as_str().unwrap_or_default();
    let made = panel_recipe::made(name, &args["params"], panel)?;
    let parent = args["parent"].as_str();
    let allow = Allow {
        while_building: section.is_none(),
        over_broken: section.is_none(),
    };
    let scope = scope_while_building(site, panel, section);
    site.edit(panel, scope, allow, &mut |doc, editing| {
        let Some(section) = section else {
            if editing.plan.is_some_and(|plan| plan.building() && plan.sections.iter().any(|s| s.done)) {
                return Err(crate::panel_edit::BUILDING.to_string());
            }
            let empty = doc["ui"]["children"].as_array().is_none_or(Vec::is_empty)
                && panel_doc::all_ids(doc).len() <= 1;
            if !editing.new && !empty {
                return Err(format!(
                    "the panel {panel} has its parts already: pass a section to add the recipe as one, \
                     or patch what it has"
                ));
            }
            let mut whole = made.doc.clone();
            let assets = placed(site, panel, name, &mut whole, &made.assets);
            *doc = whole;
            return Ok(Change {
                said: format!("made {panel} from the recipe {name}"),
                assets,
                plan: editing.plan.map(|_| panel_sections::Plan::default()),
                ..Change::default()
            });
        };
        let mut part = panel_recipe::namespaced(made.clone(), section);
        let assets = placed(site, panel, section, &mut part.doc, &part.assets);
        let said = panel_recipe::merge(doc, &part.doc, section, parent)?;
        Ok(Change {
            said,
            assets,
            ..Change::default()
        })
    })
}

/// Every string in `value` that is `old` made `new`.
fn rename_string(value: &mut Value, old: &str, new: &str) {
    match value {
        Value::String(text) if text == old => *text = new.to_string(),
        Value::Array(items) => items
            .iter_mut()
            .for_each(|item| rename_string(item, old, new)),
        Value::Object(fields) => fields
            .values_mut()
            .for_each(|field| rename_string(field, old, new)),
        _ => {}
    }
}

/// The project's kinds, and its items, which the parts that edit items
/// are built from.
pub(crate) struct Project {
    /// Where its items are kept.
    store: FsStateStore,
    /// Its kinds, the core ones among them.
    pub(crate) kinds: KindCatalog,
}

impl Project {
    /// The project `site` checks panels for.
    pub(crate) fn of(site: &Site<'_>) -> Self {
        let store = FsStateStore::new(&site.check.project);
        let kinds = KindCatalog::with_project(store.load_kinds().unwrap_or_default()).0;
        Self { store, kinds }
    }

    /// The ids of the project's items of `kind`, as it holds them now: a
    /// form's pickers of linked items list them (its `items` is a prop, not
    /// a port).
    pub(crate) fn ids(&self, kind: &str) -> Vec<String> {
        let kind = polywright_core::kind::KindId::new(kind).ok();
        let items = kind.and_then(|kind| self.store.load_items(&kind).ok());
        let items = items.into_iter().flatten();
        items.map(|item| item.id.0).collect()
    }

    /// The item editor `asked` for, or why not.
    pub(crate) fn item_editor(
        &self,
        asked: &panel_item_editor::Asked,
    ) -> Result<panel_item_editor::Built, String> {
        panel_item_editor::build(&self.kinds, &|kind| self.ids(kind), asked)
    }
}

/// `assets` to write in the panel `panel`'s folder, or why not: a file
/// there with other content is never overwritten.
pub(crate) fn fresh_assets<'a>(
    site: &Site<'_>,
    panel: &str,
    assets: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<Vec<(String, String)>, String> {
    let mut fresh: Vec<(String, String)> = Vec::new();
    for (path, content) in assets {
        if site.asset(panel, path).is_some_and(|kept| kept != content) {
            return Err(format!(
                "{path} is in the panel's folder already with other content: rename or remove it first"
            ));
        }
        if !fresh.iter().any(|(kept, _)| kept == path) {
            fresh.push((path.to_string(), content.to_string()));
        }
    }
    Ok(fresh)
}

/// What a part put in a panel did, in words, and the assets it brings.
pub(crate) type Put = (String, Vec<(String, String)>);

/// Put the item editor `asked` for, `built`, in `doc` as its section (added
/// under `parent` when the panel has no element of that name yet).
pub(crate) fn put_item_editor(
    site: &Site<'_>,
    panel: &str,
    doc: &mut Value,
    (asked, built): (&panel_item_editor::Asked, &panel_item_editor::Built),
    parent: Option<&str>,
) -> Result<Put, String> {
    let assets = fresh_assets(site, panel, built.assets.iter().copied())?;
    let s = asked.section.as_str();
    let merged = panel_recipe::merge(doc, &built.part(&asked.kind), s, parent)?;
    let said = format!(
        "built the {} editor {s}{}",
        asked.kind,
        panel_recipe::beyond(&merged)
    );
    Ok((said, assets))
}

/// Put the block `asked` for, `made`, in `doc` under `parent`.
pub(crate) fn put_block(
    site: &Site<'_>,
    panel: &str,
    doc: &mut Value,
    (asked, made): (&panel_blocks::Asked, &panel_blocks::Block),
    parent: Option<&str>,
) -> Result<Put, String> {
    panel_blocks::opened_by(doc, asked.open.as_deref())?;
    let assets = made.assets.iter().map(|(p, c)| (p.as_str(), c.as_str()));
    let assets = fresh_assets(site, panel, assets)?;
    panel_recipe::merge(doc, &made.part, &asked.id, parent)?;
    Ok((
        format!("added the {} block {}", asked.block, asked.id),
        assets,
    ))
}

/// Build the item editor `args` asks for in `panel`, as its section.
fn item_editor(site: &Site<'_>, panel: &str, args: &Value) -> Result<String, String> {
    let asked: panel_item_editor::Asked =
        serde_json::from_value(args.clone()).map_err(|error| format!("{ITEM_EDITOR}: {error}"))?;
    let built = Project::of(site).item_editor(&asked)?;
    let s = asked.section.as_str();
    let parent = args["parent"].as_str();
    site.edit(
        panel,
        scope_while_building(site, panel, Some(s)),
        Allow::default(),
        &mut |doc, _| {
            let (said, assets) = put_item_editor(site, panel, doc, (&asked, &built), parent)?;
            Ok(Change {
                said,
                assets,
                ..Change::default()
            })
        },
    )
}

/// Add the block `args` asks for to `panel`, within `section` while its
/// sections are built; with `replace`, in place of that element.
fn block(
    site: &Site<'_>,
    panel: &str,
    section: Option<&str>,
    args: &Value,
) -> Result<String, String> {
    let mut asked: panel_blocks::Asked =
        serde_json::from_value(args.clone()).map_err(|error| format!("{BLOCK}: {error}"))?;
    if asked.id.is_empty() {
        asked.id = asked.replace.clone().unwrap_or_default();
    }
    let made = panel_blocks::build(&Project::of(site).kinds, &asked)?;
    let id = asked.id.as_str();
    let replace = asked.replace.as_deref();
    let parent = args["parent"].as_str().filter(|_| replace.is_none());
    // A block is named by its id, so a section is a scope only while the
    // panel's sections are built: a whole-panel builder that names one is
    // never refused (the live run's first five blocks were).
    let section = scope_while_building(site, panel, section);
    site.edit(panel, section, Allow::default(), &mut |doc, editing| {
        let mut ids = panel_doc::element_ids(&made.part["ui"]);
        ids.push(id.to_string());
        match (editing.scope, replace) {
            // In place of one of its own, wherever that is in it.
            (Some(scope), Some(old)) => {
                if old == scope.section.id {
                    return Err(format!("{old} is your section's own element: it stays"));
                }
                std::iter::once(old)
                    .chain(ids.iter().map(String::as_str))
                    .try_for_each(|id| scope.may_change(id))?;
            }
            (Some(scope), None) => scope.may_add_element(&ids, parent)?,
            (None, _) => {}
        }
        let cleared = match replace {
            Some(old) => format!(
                " in place of {old}: {}",
                panel_doc::clear_for(doc, old, id)?
            ),
            None => String::new(),
        };
        let (said, assets) = put_block(site, panel, doc, (&asked, &made), parent)?;
        Ok(Change {
            said: format!("{said}{cleared}"),
            assets,
            ..Change::default()
        })
    })
}

/// The scope a tool that names everything it adds by `section` works in:
/// that section while the panel's sections are being built, the whole
/// panel otherwise (the section is then only a name).
fn scope_while_building<'a>(
    site: &Site<'_>,
    panel: &str,
    section: Option<&'a str>,
) -> Option<&'a str> {
    let building =
        panel_sections::load(&site.check.work, panel).is_some_and(|plan| plan.building());
    section.filter(|_| building)
}

/// Split `panel` into the sections `args` declares, write each one's brief,
/// and answer with the fan-out items. A plan being built, with a section
/// built already, stays; any other is replaced, and the empty roots of the
/// sections it drops go.
fn sections(site: &Site<'_>, panel: &str, args: &Value) -> Result<String, String> {
    let declared: Vec<Declared> =
        serde_json::from_value(args["sections"].clone()).map_err(|error| {
            format!("{SECTIONS}: sections is a list of {{id, purpose, ...}}: {error}")
        })?;
    let mut planned = None;
    let allow = Allow {
        while_building: true,
        over_broken: false,
    };
    let project = Project::of(site);
    let done = site.edit(panel, None, allow, &mut |doc, editing| {
        let old = editing.plan.cloned().unwrap_or_default();
        if old.building() && old.sections.iter().any(|s| s.done) {
            return Err(
                "a section of this panel is built already: its sections stay as they are"
                    .to_string(),
            );
        }
        let mut declared = declared.clone();
        let adopted = panel_sections::adopt(doc, &mut declared);
        let mut plan = panel_sections::declare(doc, &declared)?;
        // Each section's parts, built now, in it.
        let mut assets: Vec<(String, String)> = Vec::new();
        let mut wrong = Vec::new();
        let mut parts = Vec::new();
        for (section, declared) in plan.sections.iter_mut().zip(&declared) {
            match panel_parts::build((site, panel, &project), doc, declared) {
                Ok(built) => {
                    if !built.said.is_empty() {
                        parts.push(format!("{} in {}", built.said.len(), section.id));
                    }
                    section.parts = built.said;
                    let new: Vec<_> = built
                        .assets
                        .into_iter()
                        .filter(|a| !assets.contains(a))
                        .collect();
                    assets.extend(new);
                }
                Err(why) => wrong.push(why),
            }
        }
        if !wrong.is_empty() {
            return Err(format!(
                "Refused: the panel is as it was, and no section is declared. A part can't be \
                 built:\n- {}",
                wrong.join("\n- ")
            ));
        }
        let dropped = old.sections.iter().filter(|s| plan.section(&s.id).is_err());
        for gone in dropped {
            let at = panel_doc::find(doc, &gone.id, false);
            let empty = |at: &str| {
                doc.pointer(at)
                    .is_some_and(|root| root["children"].as_array().is_none_or(Vec::is_empty))
            };
            if matches!(&at, Some(panel_doc::Place::Element(at)) if empty(at)) {
                // A root it found, never the panel's own, so it goes.
                panel_doc::remove(doc, &gone.id).ok();
            }
        }
        let outline = panel_doc::outline(doc, &|_| true);
        let files = plan
            .sections
            .iter()
            .map(|section| {
                let brief = panel_sections::brief(panel, &plan, section, &outline);
                (panel_sections::brief_file(panel, &section.id), brief)
            })
            .collect();
        let ids: Vec<&str> = plan.sections.iter().map(|s| s.id.as_str()).collect();
        let mut said = format!("split the panel into the sections {}", ids.join(", "));
        if !adopted.is_empty() {
            let moves: Vec<String> = adopted
                .iter()
                .map(|(old, new)| format!("{old} to {new}"))
                .collect();
            said.push_str(&format!(
                ", and renamed what their roots held into them: {}",
                moves.join(", ")
            ));
        }
        if !parts.is_empty() {
            said.push_str(&format!(
                ", and built their parts ({}): each section's brief lists them",
                parts.join(", ")
            ));
        }
        planned = Some(plan.clone());
        Ok(Change {
            said,
            assets: assets.clone(),
            plan: Some(plan),
            files,
            ..Change::default()
        })
    })?;
    let plan = planned.unwrap_or_default();
    let items =
        serde_json::to_string_pretty(&panel_sections::items(panel, &plan)).unwrap_or_default();
    Ok(format!(
        "{done}\n\nThe sections' fan-out items, to pass to fan_out exactly as they are:\n{items}"
    ))
}

/// Join `panel`'s sections, and answer with what is left to fix.
fn assemble(site: &Site<'_>, panel: &str) -> Result<String, String> {
    let _lock = site.lock(panel)?;
    let doc = site.read(panel)?.ok_or_else(|| no_file(panel))?;
    let report = site.report(panel, &doc);
    let used = site.left(panel, &doc, None);
    let answered = with_left(answer(&doc, &report, None), (&doc, &report), &used, None);
    let Some(plan) = panel_sections::load(&site.check.work, panel) else {
        return Ok(format!(
            "The panel has no sections: nothing to join.\n{answered}"
        ));
    };
    let (joined, left) = panel_sections::assemble(&doc, &plan);
    panel_sections::save(&site.check.work, panel, &joined)
        .map_err(|error| format!("the sections' plan can't be kept: {error}"))?;
    let left = match left.is_empty() {
        true => "Every section is joined.".to_string(),
        false => format!(
            "Left to fix where the sections meet:\n- {}",
            left.join("\n- ")
        ),
    };
    Ok(format!("{left}\n{answered}"))
}

/// The verdict on a section builder's submission `args`: `{"ok": true}`
/// when its section is joined to its interface and brings no error of its
/// own, nor one the smoke test reads from the document (a badge nothing
/// feeds), which marks it done; otherwise `{"ok": false, "reason"}`.
fn validate_section(site: &Site<'_>, args: &Value) -> Value {
    let submitted = args["submission"].as_str().unwrap_or_default();
    let answer: Value = serde_json::from_str(submitted).unwrap_or_default();
    let (Some(panel), Some(section)) = (answer["panel"].as_str(), answer["section"].as_str())
    else {
        return json!({"ok": false, "reason": SECTION_ANSWER});
    };
    let judged = (|| -> Result<(), String> {
        let _lock = site.lock(panel)?;
        let doc = site.read(panel)?.ok_or_else(|| no_file(panel))?;
        let mut plan = panel_sections::load(&site.check.work, panel)
            .ok_or_else(|| format!("the panel {panel} has no sections"))?;
        let own = plan.section(section)?.clone();
        // What its answers listed as left: its interface, and what the
        // smoke test reads from the document alone, in its section.
        let scope = panel_sections::Scope {
            section: &own,
            plan: &plan,
        };
        let mut wrong = site.left(panel, &doc, Some(scope));
        let report = site.report(panel, &doc);
        let mine = report
            .errors
            .iter()
            .filter(|d| in_section(&doc, d, Some(section)))
            .map(|d| said(&doc, d).trim_start_matches("- ").to_string());
        wrong.extend(mine);
        if !wrong.is_empty() {
            return Err(format!(
                "Not done yet: fix these in your section, then submit again:\n- {}",
                wrong.join("\n- ")
            ));
        }
        plan.sections
            .iter_mut()
            .filter(|s| s.id == section)
            .for_each(|s| s.done = true);
        panel_sections::save(&site.check.work, panel, &plan).map_err(|error| error.to_string())
    })();
    // Each refusal is counted, so a builder refused every time is told
    // plainly when it ends ([`crate::refusals`]).
    let work = &site.check.work;
    match judged {
        Ok(()) => {
            crate::refusals::clear(work, panel, Some(section));
            json!({"ok": true})
        }
        Err(reason) => {
            crate::refusals::record(work, panel, Some(section), &reason);
            json!({"ok": false, "reason": reason})
        }
    }
}

/// What a section builder submits.
pub const SECTION_ANSWER: &str = "Submit one JSON object: {\"panel\", \"section\", \"notes\"}.";

/// `graph`, a panel builder's, with these tools behind `server` on the
/// stages that build: allowed without asking (they write only the
/// panel's own file and folder), the sections' plan routed where the
/// stage that fans them out reads it, and each section builder's
/// submission judged by [`VALIDATE_SECTION`].
pub fn with_panel_tools(graph: &mut Value, server: &str) {
    let name = |tool: &str| format!("{server}__{tool}");
    for tool in TOOLS {
        graph["tool_permissions"][name(tool)] = json!("allow");
    }
    let builder = polywright_backend::tools::PANEL_BUILDER_STAGE;
    let stages = graph["stages"].as_array_mut().into_iter().flatten();
    for stage in stages {
        // The parts first: a builder reaches for what it sees first.
        let (parts, last) = match stage["name"].as_str().unwrap_or_default() {
            PLAN_STAGE => (&PARTS[..], SECTIONS),
            SECTION_STAGE => (&PARTS[..], VALIDATE_SECTION),
            stage_name if stage_name == builder => (&PARTS[..2], ASSEMBLE),
            _ => continue,
        };
        let own: Vec<&str> = parts
            .iter()
            .chain(&EDITING)
            .copied()
            .chain([last])
            .collect();
        // The finisher is given the panel format's topics with the check;
        // the planner and section builders read them too.
        let guide = crate::panel_check::guide_tool_name(server);
        let reads_guide = !own.contains(&ASSEMBLE);
        if let Some(tools) = stage.get_mut("tools").and_then(Value::as_array_mut) {
            tools.extend(own.iter().map(|tool| json!(name(tool))));
            tools.extend(reads_guide.then_some(json!(guide)));
        }
        if reads_guide {
            stage["tool_routing"]["tool_regions"][&guide] =
                json!(crate::panel_check::GUIDES_REGION);
        }
        if own.contains(&SECTIONS) {
            stage["tool_routing"]["tool_regions"][name(SECTIONS)] = json!(PLAN_REGION);
        }
        if own.contains(&VALIDATE_SECTION) {
            stage["output"]["validator_tool"] =
                json!({"tool": name(VALIDATE_SECTION), "content_arg": "submission"});
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;

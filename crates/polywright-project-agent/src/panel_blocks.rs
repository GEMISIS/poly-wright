//! `panel_block`: the common parts of a panel, built whole by code and
//! wired as PolyWright's recipes wire them, so each passes the panel check
//! and the smoke test as it comes. A builder chooses blocks and configures
//! them; it wires by hand only what no block covers.
//!
//! Every way a builder's panel still failed was wiring it made by hand: a
//! badge nothing fed, a button that sent a value its sink can't take, a
//! button whose transform waited for an input nothing sent, an image bound
//! to the wrong part. Each block is one of those parts, made the one way
//! that works:
//!
//! - `agent_status`: an agent's status badge, fed by its `agent_status`
//!   source;
//! - `command`: a button that runs a command, busy while it runs, with a
//!   badge of its state, and its output in a log when asked;
//! - `generate`: Generate new for the agent that makes a kind, and, on the
//!   item a selection keeps open, Regenerate, with what was started or
//!   went wrong in a caption ([`panel_item_editor::actions`]);
//! - `media_preview`: the picture, sound or clip in one part slot of the
//!   item a selection keeps open;
//! - `open`: a button that opens a project file or another panel.
//!
//! An item list with its editors is [`panel_item_editor`]'s. Everything a
//! block adds is named after its id (`<id>-...`), and its root element is
//! the block's id, so it goes in a panel, or a section of one, as an item
//! editor does.

use polywright_core::kind::{KindCatalog, KindDef};
use polywright_core::panel::valid_panel_id;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::panel_item_editor::{self, Built, On};

/// The blocks it builds.
pub(crate) const BLOCKS: [&str; 5] = [
    "agent_status",
    "command",
    "generate",
    "media_preview",
    "open",
];

/// What a builder asks for.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub(crate) struct Asked {
    /// The block, of [`BLOCKS`].
    pub(crate) block: String,
    /// Its id: its root element's, and the prefix of everything it adds;
    /// `replace`'s when left out.
    #[serde(default)]
    pub(crate) id: String,
    /// The element it takes the place of, by id: a badge or button wired by
    /// hand, which goes with its pipes.
    #[serde(default)]
    pub(crate) replace: Option<String>,
    /// What its button or heading says, where it has one.
    #[serde(default)]
    pub(crate) label: Option<String>,
    /// The agent, by id: whose status `agent_status` shows, and who makes
    /// the kind for `generate`.
    #[serde(default)]
    pub(crate) agent: Option<String>,
    /// The kind, by id, for `generate` and `media_preview`.
    #[serde(default)]
    pub(crate) kind: Option<String>,
    /// The selection that keeps which item is open, by id (such as
    /// `<section>-open`, which panel_item_editor makes), for
    /// `media_preview` and `generate`'s Regenerate.
    #[serde(default)]
    pub(crate) open: Option<String>,
    /// The part slot `media_preview` shows; the kind's first picture,
    /// sound or clip when left out.
    #[serde(default)]
    pub(crate) slot: Option<String>,
    /// The command `command` runs: {title, argv, category, ...}.
    #[serde(default)]
    pub(crate) command: Option<Value>,
    /// Whether `command` shows its output in a log.
    #[serde(default)]
    pub(crate) log: bool,
    /// The project file `open` opens, by path.
    #[serde(default)]
    pub(crate) path: Option<String>,
    /// The panel `open` opens, by id (`panel` names the panel the block
    /// goes in).
    #[serde(default)]
    pub(crate) to_panel: Option<String>,
}

/// A block as it goes in the panel: a part like a recipe's, its root
/// element the block's id, and the assets it brings (path in the panel's
/// folder, content).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Block {
    /// Its part: `ui`, the nodes by role, `pipes` and `edits`.
    pub(crate) part: Value,
    /// Its assets.
    pub(crate) assets: Vec<(String, String)>,
}

/// The block `asked` names, with the kinds the project has, or why not.
pub(crate) fn build(kinds: &KindCatalog, asked: &Asked) -> Result<Block, String> {
    if !valid_panel_id(&asked.id) {
        return Err(format!(
            "{:?} isn't an id: lowercase letters, digits, - and _",
            asked.id
        ));
    }
    let mut built = Built::default();
    let mut assets = Vec::new();
    let s = asked.id.as_str();
    let root = match asked.block.as_str() {
        "agent_status" => agent_status(&mut built, s, asked)?,
        "command" => command(&mut built, s, asked)?,
        "generate" => generate(&mut built, s, kinds, asked)?,
        "media_preview" => media_preview(&mut built, s, kinds, asked)?,
        "open" => {
            let (root, asset) = open(&mut built, s, asked)?;
            assets.push(asset);
            root
        }
        other => {
            return Err(format!(
                "there is no block {other:?}: they are {}",
                BLOCKS.join(", ")
            ));
        }
    };
    assets.extend(
        built
            .assets
            .iter()
            .map(|(path, content)| ((*path).to_string(), (*content).to_string())),
    );
    let mut part = built.part("");
    part["ui"] = root;
    part["edits"] = json!([]);
    Ok(Block { part, assets })
}

/// Why `doc` can't take a block that reads the open item from `open`,
/// when it can't: `open` must be a selection the panel has.
pub(crate) fn opened_by(doc: &Value, open: Option<&str>) -> Result<(), String> {
    let Some(open) = open else {
        return Ok(());
    };
    let node = &doc["transforms"][open];
    match node["name"].as_str() == Some("selection") {
        true => Ok(()),
        false => Err(format!(
            "open names the selection that keeps which item is open, such as the <section>-open \
             panel_item_editor makes; the panel has no selection {open}"
        )),
    }
}

/// The value `field` of `asked`, or why the block needs it.
fn needs<'a>(field: Option<&'a String>, block: &str, name: &str) -> Result<&'a str, String> {
    field
        .map(String::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("a {block} block needs its {name}"))
}

/// The kind `asked` names, of `kinds`.
fn kind_of<'a>(kinds: &'a KindCatalog, asked: &Asked) -> Result<&'a KindDef, String> {
    let id = needs(asked.kind.as_ref(), &asked.block, "kind")?;
    kinds.get(id).ok_or_else(|| {
        let known: Vec<&str> = kinds.kinds().iter().map(|k| k.id.as_str()).collect();
        format!(
            "the project has no kind {id:?}; its kinds are: {}",
            known.join(", ")
        )
    })
}

/// An agent's status badge, fed by its status, after its label when one
/// is asked for. The status names the agent ("sprite-artist: ready"), so
/// a label of its name by default showed it twice: a live run's look
/// review said to drop the names, and its builder dropped the whole block
/// and wired a static badge in its place.
fn agent_status(built: &mut Built, s: &str, asked: &Asked) -> Result<Value, String> {
    let agent = needs(asked.agent.as_ref(), "agent_status", "agent")?;
    built.node(
        "source",
        format!("{s}-agent"),
        json!({"kind": "agent_status", "agent": agent}),
    );
    built.pipe(format!("{s}-agent.status"), format!("{s}-badge.value"));
    let label = asked
        .label
        .iter()
        .map(|label| json!({"kind": "text", "text": label}));
    let badge = json!({"kind": "badge", "id": format!("{s}-badge"), "text": "Checking the agent", "level": "unknown"});
    let children: Vec<Value> = label.chain([badge]).collect();
    Ok(json!({"kind": "row", "gap": 8, "children": children}))
}

/// A button that runs a command, busy while it runs, with its state on a
/// badge and, with `log`, its output in a log.
fn command(built: &mut Built, s: &str, asked: &Asked) -> Result<Value, String> {
    let command = asked
        .command
        .clone()
        .filter(Value::is_object)
        .ok_or("a command block needs its command: {\"title\", \"argv\", \"category\", ...}")?;
    let title = command["title"].as_str().unwrap_or_default().to_string();
    let label = asked.label.clone().unwrap_or(title);
    let label = match label.is_empty() {
        true => "Run".to_string(),
        false => label,
    };
    built.node("command", format!("{s}-command"), command);
    for (from, to) in [
        ("button.click", "command.run"),
        ("command.state", "button.busy"),
        ("command.state", "state.value"),
    ] {
        built.pipe(format!("{s}-{from}"), format!("{s}-{to}"));
    }
    let mut children = vec![json!({"kind": "row", "gap": 8, "children": [
        {"kind": "button", "id": format!("{s}-button"), "label": label, "style": "primary"},
        {"kind": "badge", "id": format!("{s}-state"), "text": "Not run", "level": "unknown"}
    ]})];
    if asked.log {
        built.pipe(format!("{s}-command.output"), format!("{s}-log.append"));
        children.push(json!({"kind": "log", "id": format!("{s}-log"), "height": 200}));
    }
    Ok(json!({"kind": "column", "gap": 8, "children": children}))
}

/// Generate new, and Regenerate on the item `open` keeps open, for the
/// agent that makes the kind, with a caption of what was started.
fn generate(
    built: &mut Built,
    s: &str,
    kinds: &KindCatalog,
    asked: &Asked,
) -> Result<Value, String> {
    let kind = kind_of(kinds, asked)?;
    let agent = needs(asked.agent.as_ref(), "generate", "agent")?;
    let name = kind.name.to_lowercase();
    let status = format!("{s}-status");
    let on = On {
        open: asked.open.as_deref(),
        status: &status,
        area: None,
    };
    let controls = panel_item_editor::actions(built, s, on, &name, agent);
    Ok(json!({"kind": "column", "gap": 8, "children": [
        {"kind": "row", "gap": 8, "children": controls},
        {"kind": "text", "id": status, "style": "caption",
         "text": format!("Generate a {name} with the agent that makes them.")}
    ]}))
}

/// The element that shows a part of type `accepts`: a picture, a sound or
/// a clip.
fn viewer(accepts: &str) -> Option<&'static str> {
    [
        ("image/", "image"),
        ("audio/", "audio"),
        ("video/", "video"),
    ]
    .into_iter()
    .find(|(prefix, _)| accepts.starts_with(prefix))
    .map(|(_, element)| element)
}

/// The picture, sound or clip in a part slot of the item `open` keeps
/// open, followed by a selection of its own.
fn media_preview(
    built: &mut Built,
    s: &str,
    kinds: &KindCatalog,
    asked: &Asked,
) -> Result<Value, String> {
    let kind = kind_of(kinds, asked)?;
    let open = needs(asked.open.as_ref(), "media_preview", "open")?;
    let shown = |slot: &&polywright_core::kind::PartSlot| {
        let wanted = asked.slot.as_ref().is_none_or(|name| *name == slot.name);
        wanted && slot.accepts.iter().any(|accepts| viewer(accepts).is_some())
    };
    let Some(slot) = kind.parts.iter().find(shown) else {
        let parts: Vec<String> = kind
            .parts
            .iter()
            .map(|p| format!("{} ({})", p.name, p.accepts.join(", ")))
            .collect();
        return Err(format!(
            "the kind {} has no picture, sound or clip part{}; its parts are: {}",
            kind.id.as_str(),
            asked
                .slot
                .as_ref()
                .map_or(String::new(), |slot| format!(" called {slot}")),
            parts.join("; ")
        ));
    };
    let element = slot
        .accepts
        .iter()
        .find_map(|accepts| viewer(accepts))
        .unwrap_or("image");
    built.node(
        "source",
        format!("{s}-items"),
        json!({"kind": "items", "of": kind.id.as_str()}),
    );
    built.node(
        "transform",
        format!("{s}-open"),
        json!({"kind": "builtin", "name": "selection", "config": {"slot": slot.name, "first": true}}),
    );
    built.pipe(format!("{s}-items.value"), format!("{s}-open.items"));
    built.pipe(format!("{open}.key"), format!("{s}-open.key"));
    built.pipe(format!("{s}-open.part"), format!("{s}-view.src"));
    let label = asked
        .label
        .clone()
        .unwrap_or_else(|| format!("The {}'s {}", kind.name.to_lowercase(), slot.name));
    let mut view = json!({"kind": element, "id": format!("{s}-view"), "height": 240});
    if element == "image" {
        view["alt"] = json!(label);
        view["fit"] = json!("contain");
    }
    Ok(json!({"kind": "column", "gap": 4, "children": [
        {"kind": "text", "text": label, "style": "caption"},
        view
    ]}))
}

/// A button that opens a project file or another panel, through a small
/// transform of its own (the asset it brings).
fn open(built: &mut Built, s: &str, asked: &Asked) -> Result<(Value, (String, String)), String> {
    let target = match (&asked.path, &asked.to_panel) {
        (Some(path), None) if inside(path) => json!({"target": "file", "path": path}),
        (Some(path), None) => {
            return Err(format!(
                "{path} is not a project path: give it relative to the project, inside it"
            ));
        }
        (None, Some(panel)) if valid_panel_id(panel) => json!({"target": "panel", "id": panel}),
        (None, Some(panel)) => return Err(format!("{panel:?} isn't a panel's id")),
        _ => {
            return Err("an open block opens one thing: give its path or its to_panel".to_string());
        }
    };
    let label = asked.label.clone().unwrap_or_else(|| "Open".to_string());
    let src = format!("transforms/{s}.js");
    let script = format!(
        "// Opens {target} when its button is pressed.\n\
         export function run(inputs) {{\n  \
         if (inputs.click === undefined || inputs.click === null) return {{}};\n  \
         return {{ request: {{ json: {target} }} }};\n}}\n"
    );
    built.node(
        "transform",
        format!("{s}-go"),
        json!({
            "kind": "js", "src": src,
            "in": {"click": {"mime": "application/vnd.pipeui.event+json", "mode": "event"}},
            "out": {"request": {"mime": "application/vnd.pipeui.open+json", "mode": "event"}},
            "fire": ["click"],
            "tests": [{
                "name": "a press opens it",
                "inputs": {"click": {"json": {"type": "click"}}},
                "expect": {"request": {"json": target}}
            }]
        }),
    );
    built.node("sink", format!("{s}-sink"), json!({"kind": "open"}));
    built.pipe(format!("{s}-button.click"), format!("{s}-go.click"));
    built.pipe(format!("{s}-go.request"), format!("{s}-sink.open"));
    let row = json!({"kind": "row", "gap": 8, "children": [
        {"kind": "button", "id": format!("{s}-button"), "label": label}
    ]});
    Ok((row, (src, script)))
}

/// Whether `path` is a relative path that stays inside the project.
fn inside(path: &str) -> bool {
    let path = std::path::Path::new(path);
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
}

#[cfg(test)]
mod tests;

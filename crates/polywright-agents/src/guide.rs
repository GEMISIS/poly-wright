//! The panel format, as every panel author is told it: the pipeui catalog's
//! guide (PolyWright's catalog: the baseline, opening PolyWright's files,
//! panels, tasks, pages and settings, and reading and changing the
//! project's items), then what PolyWright adds: where panels and their assets are kept, how commands
//! are approved, that controls never route through chat, when a live view
//! fits and what its client costs, how a panel edits the project's items,
//! the web surfaces' guide, and the recipes to start from.

use polywright_core::{pipe_catalog, pipe_recipes};

/// What PolyWright adds after the catalog's guide.
const APPENDIX: &str = r#"# Panels in PolyWright

## Where a panel is kept
- A committed panel is `.polywright/panels/<id>.json`, kept with the project; a local one is `.polywright/local/panels/<id>.json`, on this machine only. The id names the file: 1-64 lowercase letters, digits and dashes.
- Its assets live in its own folder beside the file, `.polywright/panels/<id>/` (or `.polywright/local/panels/<id>/`): JS transforms in `transforms/`, web pages and their scripts and styles in `web/`, JSON Schemas in `schemas/`. A document names them relative to that folder, such as `transforms/summarize.js`.
- Never write under `.polywright/pipeui/` or `.polywright/local/`: that is the panels' stored state, which PolyWright keeps.

## How commands are approved
A command's `category` decides, under the user's autonomy:
- check (verify or test anything), make (build, render, export or convert locally), edit (change the project's files) and run (run something locally) are two-way doors. Under Autonomous they run silently. Under Balanced and Guide me every run asks first, and the user may choose "Always allow in this panel"; any edit to the command asks again.
- external, spending and destructive are one-way doors: every run always asks, whatever the autonomy, and can never be always allowed. Deploying, publishing, pushing or sending anything off the machine is external; spending money is spending; deleting or overwriting work is destructive.
Declare each command's real category: never a milder one to skip a question.

## Controls do real work
Buttons and other controls run declared commands or transforms, or write declared files and state, through pipes. Never route an action through chat: the `agent` sink is the one explicit exception, for a message the user means to send to the Project Agent.

## Live views
- A live_view is a live view of something the project runs that draws its own picture: a game, a simulation, a renderer, a visualiser, a plotter, an editor viewport. Choose one when the project's files show such a program (a game in Godot, a physics simulation, a generative-art sketch, a music visualiser, a CAD or scene viewport), the user wants to watch or drive it, and the picture changes all the time or answers input, so a still image would not do.
- Otherwise: image for a picture or rendered file that changes now and then, model3d for a model file, video for a clip, table, chart, graph, tree or log for data, a webview with serve for a web page or web game, a native editor composed from the catalog's primitives for what the user edits that the project does not draw itself (pictures, tile maps, clips in order: start from item-sprite-editor, item-map-editor or item-clip-timeline for an item's file, else sprite-editor, tile-map or clip-timeline), a webview editor (see "Web surfaces") only for a canvas nothing native fits, and the app-mock recipe for a picture of an interface that need not run. A project that runs nothing that draws, or whose user declined the client, gets no live view.
- The program needs a client: a little code in its own language, written from PolyWright's live view protocol, that does nothing unless `PIPEUI_VIEW` is set, so normal runs are unchanged. PolyWright ships no library, plugin or adapter for it. Adding it changes the user's project: you may propose a live view, but ask the user before the client is added, every time. A panel author never writes it: a coder task does, and checks it with `polywright surface-test`.
- Start from the live-preview recipe (Run and Stop, the view and a log) or level-editor (the program's data ports wired to a tree and a form). The command that runs it is category run, with on_busy restart.

## Panels that edit the project's items
A project keeps typed items, each of a kind with fields, parts (files) and refs (links to other items), and a panel is an editor of kinds. The core kinds are file, collection, panel, agent, task, decision, conversation and attachment; a project's own are `.polywright/kinds/<id>.toml`.
- PolyWright's panel builders build what follows in one call each, wired the one way that passes the check: polywright__panel_item_editor for each kind a panel lists or edits (its items source, selection, list, form or editor, Generate new, Regenerate and the agent's badge), and polywright__panel_block for an agent's status, a command's button, Generate and Regenerate, the open item's media and an Open button. The rest of this section is how those parts are wired, for what no part covers.
- Say which kinds it edits in the document's `edits`, by kind id, such as `"edits": ["shot"]`. Every kind it names there, and the `of` of each `items` source and item sink, must be one of the project's kinds, or the panel is refused.
- Read them with an `items` source (`{"kind": "items", "of": "<kind>"}`, optionally with a `query` of field values). Its `value` is application/vnd.polywright.items+json: `{"kind", "items": [{"key": "<kind>/<id>", "id", "fields", "parts", "refs", "links", "provenance"}]}`, by id, sent again whenever a record or a part's file changes. Each part is a file ref with its `slot`, `mime`, `size`, `sha256` and `status` (present, changed or missing), so pipe one straight to an image, video, audio or model3d element's `src`. `refs` is a list of `{"name", "key"}`; `links` holds the same links by ref name, `{"characters": ["character/lyra", ...]}`, and is what to read them by: a template lists a chapter's characters with `{{#links.characters}}{{.}} {{/links.characters}}{{^links.characters}}none yet{{/links.characters}}` (`refs.characters` is never there). A ref with no links is left out of `links`. The selection builtin's `item` and `subject` carry the same item.
- Change them with sinks, never by writing their records as files: `item_update` (`{"key", "fields", "refs"}`; fields merge, null removes one), `item_create` (`{"id"?, "fields", "refs"}` for its `of` kind) and `item_delete` (`{"key"}`; a one-way door that always asks). Each change is checked against the kind; one that doesn't fit is refused with why, on the sink.
- Show each agent the panel starts live with an `agent_status` source (`{"kind": "agent_status", "agent": "<agent id>"}`): pipe its `status` to a badge, and its `busy` and `disabled` to the busy and disabled ports of the buttons that start it. Never write an agent's state ("being set up", "ready") as static text.
- Have the project's agents make or remake items with a `dispatch` sink (`{"kind": "dispatch", "agent": "<agent id>", "title", "prompt"}`): send it `{"items": ["<kind>/<id>", ...]}`, or a bare click for none, and `"target": "<kind>/<id>"` to have its output fill (remake) that item. Only what the user does may start it: pipe a button's click to it, straight (New) or through a transform that fires only on the click (`"fire": ["click"]`) and reads the open item from the selection's `item` on another input (Regenerate). Never pipe a selection's `item` or an `items` value to it: they arrive whenever the list loads or changes, so the agent would start on its own, again and again; the check refuses such a pipe, and PolyWright stops what one sends. The generate block builds New and Regenerate wired this way. The items' files are attached for the agent. It starts the agent as a task, asking first as the user's autonomy says (under Autonomous it runs at once, even when its model costs money), and what the agent makes lands as items the panel's `items` source then shows. While a run of the same agent on the same items is going, another is refused: the sink says why on its `error` port (pipe it to a caption) and its `state` (a status for a badge). Name only agents the project has or is setting up, as the `media` input says who makes each kind; a panel naming another is refused. New dispatches with no items; Make again, on its click, sends the selected item as items and target. The agent's model makes the item's files: a panel never writes a picture, clip or sound as text, and never asks the Project Agent for one.
- Which item is open is the runtime's, never a script's: a `selection` builtin (`{"kind": "builtin", "name": "selection", "config": {"slot", "columns"}}`) takes the `items` source's value on `items` and keeps the open item by key, following it when the items refresh or reorder and dropping it when it goes. Pipe its `rows` to the table's `value` and the table's `select` to its `select` (a keyed row sends `{"key"}`, never its place), or its `options` to a select's `options` and the select's `value` to its `key`.
- Bind every editor of an item (a form, raster, tile_grid or lanes) to the open item: pipe the selection's `subject` to the editor's `subject`. The editor keeps each item's own edits, undo and drafts, and a form's `submit` is then `{"key", "fields"}` for the item it was opened with: pipe it straight to `item_update`'s `update`, and the selection's `subject` to the sink's `subject` (it refuses a save for any other item). Write no script that picks an item by its row or pairs a save with "the selected item": the panel check refuses an editor of items with no subject, an item sink fed through such a script, and a table's pick sent to a script that reads the items.
- An editor of an item's file (a picture, a map, an edit list) loads and saves it through an `item_part` sink: pipe the selection's `target` (`{"key", "slot"}`) to its `target`, and its `part` to a raster's `src`; a JSON file comes back on `content`, and each save sent to `write` is written and recorded on the item.
- Recipes are starting points to adapt, never templates: item-board, item-editor and timeline fit a kind's items; item-sprite-editor, item-map-editor and item-clip-timeline edit an item's picture, map or edit list in place, with Generate and Regenerate. Compose from the catalog when none fits.

## A panel's user flow
Every panel is built around what the user does in it:
- Its primary job, which its primary button does.
- Its empty state says what to do first, and that first action works with zero items (New creates an item or dispatches the agent that makes them).
- Its main loop: select, edit, save, generate or regenerate. The selected row drives the detail: the selection builtin's open item (its `item`, `fields`, `part` and `subject`), never a transform that indexes the items by a row, and never `pick` of a fixed `/items/0`.
- One control does one thing: no click both creates an item and dispatches (pipe item_create's `created` to the dispatch instead), and no two buttons send the same request.
- Busy, error and empty states are bound to live sources (`agent_status`, a dispatch's `state` and `error`, a command's state), never static text.

## Layout
- The root is a column with a gap of 8 to 12.
- One toolbar row at the top: a heading, then the primary button (style primary), the other buttons, and a badge bound to the agent's live status. Nothing else goes in it.
- A status line or progress bar sits on a line of its own under the toolbar, never inside a row with other controls.
- Sections are cards with short titles; a list beside its detail is a split (the list in the first pane), and the detail is a column of cards.
- The primary action and the list show without scrolling at 1200x800; give tall elements (images, editors, logs) a height.

## How a panel is checked
`polywright__check_panel`, and PolyWright when the panel lands, check its document and transforms' tests, then use it headless with the project's items and with none (every button clicked, first row picked, form submitted): engine errors, controls that never reach their sinks, values a sink can't take, the rules above and an agent the project lacks are errors. Then PolyWright draws it and judges its screenshot for layout, hierarchy and empty-state guidance, before it is accepted: a look that needs work is not clean, and the check says what to change.

## Opening things
An `open` sink takes the user to what a panel shows: a file at a line, another panel, a task in the drawer, a History entry, a decision, the Agents page, a Settings section or the project's start page (the open targets above). Pipe a markdown `link`, a table's `select`, a graph's or a tree's `open` or a button's `click` (through a transform that builds the request) to it. It opens only when the user clicked, and never asks for approval.
"#;

/// The panel format and PolyWright's rules for it, for every agent that
/// writes panels.
pub(crate) fn panel_guide() -> String {
    format!(
        "{}\n\n{APPENDIX}\n{}\n\n# Recipes\nStarting points to adapt, by the kinds of project they suit; a builder reads one whole with read_recipe:\n{}",
        pipe_catalog::catalog().guide().trim_end(),
        pipeui_web::WEBVIEW_GUIDE.trim_end(),
        pipe_recipes::recipe_index("").trim_end(),
    )
}

/// The core of the panel format, which a panel builder carries on every
/// turn ([`crate::guide_topics`]); the rest is read on demand.
pub(crate) fn panel_guide_core() -> String {
    crate::guide_topics::core_of(&panel_guide())
}

/// The panel guide's topic `name` (the `read_guide` tool's answer), or why
/// there is none and which there are.
///
/// # Errors
///
/// `name` is no topic of the guide.
pub fn read_guide(name: &str) -> Result<String, String> {
    crate::guide_topics::topic_of(&panel_guide(), name)
}

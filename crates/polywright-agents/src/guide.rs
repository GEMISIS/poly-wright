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
- Otherwise: image for a picture or rendered file that changes now and then, model3d for a model file, video for a clip, table, chart, graph, tree or log for data, a webview with serve for a web page or web game, the native editors for what the user edits that the project does not draw itself (pixel_canvas for pixel art and pictures, tile_map for levels and tile maps, timeline for clips in order), a webview editor (see "Web surfaces") only for a canvas none of them fits, and the app-mock recipe for a picture of an interface that need not run. A project that runs nothing that draws, or whose user declined the client, gets no live view.
- The program needs a client: a little code in its own language, written from PolyWright's live view protocol, that does nothing unless `PIPEUI_VIEW` is set, so normal runs are unchanged. PolyWright ships no library, plugin or adapter for it. Adding it changes the user's project: you may propose a live view, but ask the user before the client is added, every time. A panel author never writes it: a coder task does, and checks it with `polywright surface-test`.
- Start from the live-preview recipe (Run and Stop, the view and a log) or level-editor (the program's data ports wired to a tree and a form). The command that runs it is category run, with on_busy restart.

## Panels that edit the project's items
A project keeps typed items, each of a kind with fields, parts (files) and refs (links to other items), and a panel is an editor of kinds. The core kinds are file, collection, panel, agent, task, decision, conversation and attachment; a project's own are `.polywright/kinds/<id>.toml`.
- Say which kinds it edits in the document's `edits`, by kind id, such as `"edits": ["shot"]`. Every kind it names there, and the `of` of each `items` source and item sink, must be one of the project's kinds, or the panel is refused.
- Read them with an `items` source (`{"kind": "items", "of": "<kind>"}`, optionally with a `query` of field values). Its `value` is application/vnd.polywright.items+json: `{"kind", "items": [{"key": "<kind>/<id>", "id", "fields", "parts", "refs", "provenance"}]}`, by id, sent again whenever a record or a part's file changes. Each part is a file ref with its `slot`, `mime`, `size`, `sha256` and `status` (present, changed or missing), so pipe one straight to an image, video, audio or model3d element's `src`.
- Change them with sinks, never by writing their records as files: `item_update` (`{"key", "fields", "refs"}`; fields merge, null removes one), `item_create` (`{"id"?, "fields", "refs"}` for its `of` kind) and `item_delete` (`{"key"}`; a one-way door that always asks). Each change is checked against the kind; one that doesn't fit is refused with why, on the sink.
- Show each agent the panel starts live with an `agent_status` source (`{"kind": "agent_status", "agent": "<agent id>"}`): pipe its `status` to a badge, and its `busy` and `disabled` to the busy and disabled ports of the buttons that start it. Never write an agent's state ("being set up", "ready") as static text.
- Have the project's agents make or remake items with a `dispatch` sink (`{"kind": "dispatch", "agent": "<agent id>", "title", "prompt"}`): send it `{"items": ["<kind>/<id>", ...]}` (an items value or one item fits too) or a click for none, and `"target": "<kind>/<id>"` to have its output fill (remake) that item. The items' files are attached for the agent. It starts the agent as a task, asking first as the user's autonomy says (under Autonomous it runs at once, even when its model costs money), and what the agent makes lands as items the panel's `items` source then shows. While a run of the same agent on the same items is going, another is refused: the sink says why on its `error` port (pipe it to a caption) and its `state` (a status for a badge). Name only agents the project has or is setting up, as the `capabilities` input says who makes each kind; a panel naming another is refused. New dispatches with no items; Make again sends the selected item as items and target. The agent's model makes the item's files: a panel never writes a picture, clip or sound as text, and never asks the Project Agent for one.
- Start from the item-board (a kind's items with previews and generate or regenerate), item-editor (one item's fields and files), timeline (an ordered sequence of clips that plays through), sprite-editor or map-editor recipe (when the recipes list them), and set its kind, agent and fields schema.

## A panel's user flow
Every panel is built around what the user does in it:
- Its primary job: the one thing the user comes to do, which its primary button does.
- Its empty state: with no items, the panel says what to do first (in the table's `empty` text or a caption), and that first action works with zero items: New creates an item or dispatches the agent that makes them.
- Its main loop: select an item, edit it, save it, generate or regenerate it. The selected row drives the detail: feed the table's (or tree's) `select` event and the items to a small transform that returns the selected item; never `pick` a fixed `/items/0`. A table's `select` is `{"type": "select", "hit": {"row": n}}`, never an item or a path: turn it into what the next node takes.
- One control does one thing: a click never both creates an item and dispatches an agent (pipe item_create's `created` to the dispatch when the agent should fill the new item), and no two buttons send the same request.
- Its states: busy (the agent's run going), error (a refused dispatch or save) and empty, each bound to a live source: an `agent_status` source, a dispatch's `state` and `error`, a command's state. No status is static text.

## Layout
- The root is a column with a gap of 8 to 12.
- One toolbar row at the top: a heading, then the primary button (style primary), the other buttons, and a badge bound to the agent's live status. Nothing else goes in it.
- A status line or progress bar sits on a line of its own under the toolbar, never inside a row with other controls.
- Sections are cards with short titles; a list beside its detail is a split (the list in the first pane), and the detail is a column of cards.
- The primary action and the list show without scrolling at 1200x800; give tall elements (images, editors, logs) a height.

## How a panel is checked
`polywright__check_panel`, and PolyWright when the panel lands, check its document and run its transforms' tests, then use it headless with the project's items (or sample items) and with none: every button is clicked, every table's first row picked, every form submitted. A control that reaches a sink but never fires it, a value a sink can't take, an engine error, one event that both creates and dispatches, two controls sending the same request, a panel with nothing to do when empty, a fixed `/items/0` pick beside a selection, a badge nothing feeds and an agent the project lacks are errors to fix. Once it lands, its screenshot (empty and with items) is reviewed against its brief for layout, hierarchy, the primary action above the fold, nothing stretched or clipped, empty-state guidance and clear labels; a panel that needs work is built again once.

## Opening things
An `open` sink takes the user to what a panel shows: a file at a line, another panel, a task in the drawer, a History entry, a decision, the Agents page, a Settings section or the project's start page (the open targets above). Pipe a markdown `link`, a table's `select`, a graph's or a tree's `open` or a button's `click` (through a transform that builds the request) to it. It opens only when the user clicked, and never asks for approval.
"#;

/// The panel format and PolyWright's rules for it, for every agent that
/// writes panels.
pub(crate) fn panel_guide() -> String {
    format!(
        "{}\n\n{APPENDIX}\n{}\n\n# Recipes\nComplete, checked panels to start from and adapt:\n{}",
        pipe_catalog::catalog().guide().trim_end(),
        pipeui_web::WEBVIEW_GUIDE.trim_end(),
        pipe_recipes::recipe_brief().trim_end(),
    )
}

//! The panel format, as the panel designer is told it: what a spec is, the
//! exact layout, selection and button syntax with whole examples, then the catalog
//! in brief and the presets, both made from panel-spec itself
//! ([`panel_spec::catalog::Catalog::builtin`],
//! [`panel_spec::presets::PresetLayers::builtin`]), so the guide never
//! drifts from what the check holds a spec to. A writer reads a
//! component's or pack's whole props with `describe_catalog`.

use panel_spec::catalog::Catalog;
use panel_spec::presets::PresetLayers;
use serde_json::Value;

/// What a spec is, before the catalog.
const FORMAT: &str = r#"# Panel specs
A panel is one YAML spec: `panel_id` (1-64 lowercase letters, digits and dashes), `title`, `description`, a `layout` (below), named `selections`, and `components`, each in a slot of its own: a catalog `component`, what it is bound to (`bind`: `{item: kind/id}`, `{item: $selection}`, `{items: [kind]}`, `{linked: [$selection, link]}`; add `asset: <part>` to show an item's file), its `props`, and the controller packs that make it editable (`controllers`; none is view-only). `header` holds entries with no slot: an agent's status, or controller-only entries such as a New button.
- Quote every string that holds `: ` (a colon then a space): `description: "Levels: pick one to edit"`. Unquoted, it doesn't parse.
- Bind to the project's real kinds and items, never sample rows.
- A list of some of a kind's items filters by field: `{items: [person, {role: [reviewer, lead]}]}` keeps those whose field has the value or one of those listed (a list field: holds one). Or by a link to the picked item: `{items: [frame, {beat: $beat}]}` keeps the frames whose `beat` is the picked beat, and `{pack: ctl.create, kind: frame, links: {beat: $beat}}` on it makes one that points at it.
- A table of items shows what each is first: its `columns` start with the kind's title (or its identity field), then its status and other columns, as in `columns: [title, part_status:music]`. A table of status columns alone names no row.
- A table sizes its columns itself (number and size columns narrow and right-aligned): show sizes in one unit. No component has a title of its own: the panel's `title` heads it, or a tab's `title` where it shares the panel. Say what the panel could not include in your report (left_out), never as text on the panel: no `caption` or `description` about a limit or a gap.
- A kind is editable where a component bound to it carries an editing pack (ctl.field_edit, ctl.text_edit, ctl.pixel_edit, ctl.tile_paint, ctl.arrange, ...).
- A kind with several items, or asked for several (three levels), gets a New button (ctl.create) where its items are listed.
- Long text is a view.text_doc on its field with ctl.text_edit. Its field's name heads it and, empty, it says the field's hint: add no title or note. A screenplay takes `format: screenplay`.
- An item is duplicated, or its values, files or links put on another, by a copy button (ctl.copy; Buttons, below): never by an agent button or a New button.
- Tune only the values the project's code reads: `jobs` lists, for each real item, the values the code reads and those it doesn't. A slider or field on a value no code reads changes nothing; leave it out, or show it read-only.
- A value the code reads, through its item's values file or a bound constant, reaches the code as it is edited. Never add an agent button that applies, syncs or pushes such values (`Apply tuning`): it starts a paid run for what the edit already did. Agent buttons do what an edit can't: make a part, change what the code does.
- Bind a sprite's animation or sheet to the item that owns it, by its part (`bind: {item: character/frog, asset: sprite}`), never to its bare file (`file/art/frog.png`): the item knows its frames. Show any animated part with the sprite-viewer preset: its raw sheet (view.image_canvas) beside one view.animation (transport, state tabs), both on the same item and part. A view.sprite_sheet strip may join them, with no ctl.transport (two transports play it twice).
- A sound or clip made in segments and joined (items__media_join) is one file, the part: show it as any part (view.audio or view.video with `asset: <slot>`, `part_status:<slot>`, a Regenerate). No component shows its segments: say so in your report (left_out), not on the panel.
- A list of the project's files for its code (view.table or view.tree bound to `{items: [file]}`) keeps only the code's types with the `extensions` prop (the code's own: `extensions: [py]`): pictures and sounds have panels of their own.
- Tile maps: view.tile_grid on the level (`part:` its tile_map@1 part) with ctl.tile_paint. Its cells name the linked tile set's tiles (its tile_sheet@1 spec's `tiles`), cut from the set's sheet by the spec's grid; nothing else is read. A level's links (`tileset`) named in a field_grid's `fields` are pickers.
- A part's spec values are item fields (`tile_size`, `frame_size`, `width`): put those a user tunes in a field_grid, beside the agent button (ctl.invoke) that remakes the part (Regenerate), whose required `prompt` is a Mustache template over the item (`prompt: "Redraw {{item.title}}'s sheet"`; Buttons, below).
- The work (a map, canvas, code) gets the most room; a list to pick from is narrow (`ratio` 0.25-0.3); a map wider than tall spans the width.
- An agent is started from a panel with ctl.invoke (Buttons, below); view.agent_status bound to it shows its state.
- Tasks, agents, panels, decisions and conversations are PolyWright's own, read-only, and shown by PolyWright already: give them no table or tab unless asked, never ctl.create or edit them. A task is made by an agent button.
- The check (check_panel_spec) answers with every problem, each with where, what was expected and `suggestions`: the exact edit that fixes it. Make that edit."#;

/// The layout and selection syntax, exactly as the check reads it, with a
/// whole spec that passes it.
pub(crate) const LAYOUT: &str = r#"# Layout
`layout` is exactly one of these:
- a template: `{template: browser, list: assets, detail: [preview, details]}`. Its other keys are the template's own slot names (listed under Layout templates), each filled with one component slot or a list of them, which the template stacks.
- one slot: `layout: canvas`.
- a split: `{split: {direction: horizontal, ratio: 0.6, a: <layout>, b: <layout>}}`. `direction` is `horizontal` (a left, b right) or `vertical` (a above, b below); `ratio` is a's share (0 to 1, default 0.5); `a` and `b` are layouts: a slot name or another split, tabs or grid. There is no `first`, `second` or `children`, and no `row` or `column`.
- tabs: `{tabs: [{title: Frames, content: frames}, {title: Notes, content: notes}]}`; each `content` is a layout.
- a grid: `{grid: {rows: 2, cols: 2, cells: [a, b, c, d]}}`; each cell is a layout.
A layout map other than a template has exactly one key: `split`, `tabs`, `grid` or `single`.

A slot holds one component. Every component's `slot` is a name of its own that the layout places once. Two components in one place: give each its own slot and list both where they go (`side: [tiles, card]` in a template), or put them in `tabs`.

# Selections
Declare one under `selections`: `asset: {kind: brand_asset, default: first}` (`default` is `none`, `first` or `last_used`, never an item key). A pack that writes it names it bare: `{pack: ctl.select, into: asset}`, `{pack: ctl.create, kind: brand_asset, select: asset}`. Everything that reads it writes `$asset`: `bind: {item: $asset}`, `bind: {linked: [$asset, tileset]}`, `{pack: ctl.invoke, agent: maker, item: $asset}`. A part that shows what the picked item links to follows it through the link: `bind: {item: $asset.tileset}` is the one item `$asset` links to by `tileset` (the first of several), and says there is none yet when the picked item links to nothing. Give that part `{pack: ctl.create, kind: tileset, link: $asset.tileset}` and it offers, only then, a button that makes one and links it. Use it to put a picked item's own records beside the list (a system's tuning numbers), not a fixed item that never changes with the pick. A `$name` with no `selections` entry is an error.

# Example: master-detail
Pick a row on the left; the picture and fields on the right follow it.
```yaml
panel_id: brand-assets
title: Brand Assets
description: Pick an asset on the left, then see, edit and remake it on the right.
layout: {template: browser, list: assets, detail: [preview, details]}
selections:
  asset: {kind: brand_asset, default: first}
header:
  - component: view.agent_status
    bind: {item: agent/brand-asset-maker}
  - controllers: [{pack: ctl.create, kind: brand_asset, select: asset}]
  - controllers: [{pack: ctl.invoke, agent: brand-asset-maker, item: $asset, slot: content, prompt: "Make {{item.title}}'s content again", label: Remake}]
components:
  - slot: assets
    component: view.table
    bind: {items: [brand_asset]}
    props: {columns: [title, type]}
    controllers: [{pack: ctl.select, into: asset}]
  - slot: preview
    component: view.image_canvas
    bind: {item: $asset, asset: content}
    controllers: [ctl.navigate]
  - slot: details
    component: view.field_grid
    bind: {item: $asset}
    controllers: [ctl.field_edit]
```"#;

/// The two buttons, exactly as the check reads them, with a whole spec
/// that passes it.
pub(crate) const BUTTONS: &str = r#"# Buttons
Two buttons start work, and each shows its own state (starting, waiting for approval, running with a Stop beside it, then done or failed with why): add no status line for them.
- A Run button runs a command item (`command/<id>`; `workflow` lists the project's). In the header: `{pack: ctl.run, command: command/test, label: Run tests}`. Or a `view.command` card bound to the item with `ctl.run`, which shows the end of its output (the check-runner preset). One Run button per command; no `view.log` of a command unless asked (it lists the item's changes, not its output). The user's press runs it, behind their approvals.
- An agent button starts an agent on a fixed context: `{pack: ctl.invoke, agent: sprite-artist, item: sprite/frog, slot: sheet, prompt: "Redraw {{item.title}}'s sheet", label: Regenerate}`. `item` is a key, or `$sprite` to follow a selection. With `slot` (one of its kind's parts) the button remakes that part of that item and changes nothing else; without `slot` the item is what the agent works from, and the prompt says what it changes (a script fix asked from a level: `{pack: ctl.invoke, agent: developer, item: $level, prompt: "Fix the player script's jumps for {{item.title}}"}`). A button in a view bound to one item is about that item, as if it named it, so the view's button and the header's for the same item and slot do the same work. A button whose selection is empty is off until one is picked. One press starts it; the button never asks the user anything first. `input` gives it a request box above it, for a request the user words each time: `{pack: ctl.invoke, agent: coder, input: {placeholder: "Describe the change you want"}, prompt: "{{input}}", label: Send}` on a view.agent_status bound to the agent (a component in a slot, never the header). What they type goes where the prompt says `{{input}}`; the button is off until something is typed (`optional: true` lets it go empty), and `multiline: false` is one line. `copy` (a key or a `$selection`) hands the agent an item to place elsewhere as its prompt says (`copy: $enemy`, `prompt: "Make a boss of {{selection.enemy.title}}"`): the run reads it and never changes it. With no agent of the project's for it, name the built-in `item-writer`, which turns an item into one of another kind.
- `prompt` is required: a Mustache template rendered at the press. Three tags only: `{{name}}` inserts a value, `{{#name}}...{{/name}}` renders when it is set (non-empty), `{{^name}}...{{/name}}` renders when it is empty; no else, comments or helpers. Four roots: `item` (the button's item: `item.key`, `item.kind`, `item.id` and its kind's fields, `item.title`, `item.description`), `items` (a list of such), `selection.<name>` (a declared selection's item; a list for `cardinality: many`) and `slot.<slot>` (another component's bound item); a button with `input` has a fifth, `input`, the text the user typed, and its prompt must use it. A name the panel can't provide (a field the kind lacks, an undeclared selection) fails the press. Inside `{ }` flow YAML a template must be quoted: `prompt: "Redraw {{item.title}}"`.
- Fallback for an optional field: `{{#item.description}} They look like: {{item.description}}.{{/item.description}}{{^item.description}} Keep the current look.{{/item.description}}`.
When to add them: one for each thing the panel's user starts, and no more. Where the user decides what to ask each time (a change to the game, a new feature), give the agent one request box (`input`), never a row of buttons with prompts you guessed. Never two buttons on one panel with the same pack and settings, whatever their labels: the check refuses the second. A job that runs a command gets its Run button, one per command; an agent that makes items gets a button in the panel where those items are edited.
A third button copies, and starts nothing: `{pack: ctl.copy, item: $sprite, select: sprite, label: Duplicate}` makes a new item like the selected one (its fields and links, its parts' files as its own, named `Frog copy`) and selects it; name the selection the panel's list picks into for both. `onto` (a key or a `$selection`) copies onto an item that is there instead; `kind` makes the copy of another kind; `fields`, `parts` and `links` carry only what they name; `map` gives their names on the target (`map: {parts: {sprite: body}}`). What the target's kind does not take is left out and said at the press. Making something new from an item (a sprite redrawn) is an agent button's.

# Example: buttons
```yaml
panel_id: sprites
title: Sprites
description: Run the game's tests, and redraw a sprite's sheet.
layout: {template: browser, list: list, detail: [sheet]}
selections:
  sprite: {kind: sprite, default: first}
header:
  - controllers: [{pack: ctl.run, command: command/test, label: Run tests}]
  - controllers: [{pack: ctl.invoke, agent: sprite-artist, item: $sprite, slot: sheet, prompt: "Redraw {{item.title}}'s sheet", label: Regenerate}]
  - controllers: [{pack: ctl.copy, item: $sprite, select: sprite, label: Duplicate}]
components:
  - slot: list
    component: view.gallery
    bind: {items: [sprite]}
    props: {asset: sheet}
    controllers: [{pack: ctl.select, into: sprite}]
  - slot: sheet
    component: view.image_canvas
    bind: {item: $sprite, asset: sheet}
    controllers: [ctl.navigate, {pack: ctl.invoke, agent: sprite-artist, slot: sheet, prompt: "Change {{item.title}}'s sheet{{#item.description}} to match: {{item.description}}{{/item.description}}", label: Change it}]
```"#;

/// How a diagram is made: its source written as a document, the view bound
/// to it, the room it takes, and what its look must find.
pub(crate) const DIAGRAMS: &str = r#"# Diagrams
When what is drawn is items the project keeps and how they link (its systems and what each depends on), use view.graph over them, never a written diagram that repeats them: `{component: view.graph, bind: {items: [system]}, controllers: [{pack: ctl.select, into: system}]}` is drawn from the items, so it changes when they do, and a click on a node picks that item for the parts beside it.
A diagram of anything else (a program's modules, a book's plot threads, a team's hand-offs) is view.diagram, which draws Mermaid from a document under `docs/`:
1. Write it with items__write_doc {"path": "docs/<name>.md", "panel": "<this panel's id>", "text": "<Markdown>"}: a line on what it shows, then one fenced `mermaid` block, the file's text as below, nothing around it. It is parsed first: the answer counts the nodes and edges drawn, and a refusal gives the line, column and what would be right. Name it after the panel: another panel's document is not yours to write.
2. Bind view.diagram to it (the diagram preset): `bind: {item: file/docs/<name>.md, asset: content}`.
3. Its look must find nodes and edges drawn, never a blank or "This diagram can't be drawn": fix the document, write it and look again.
4. The diagram takes the width its chart needs; what sits beside it gets what is left. A wide chart goes in its own full-width row, the rest under it: `{split: {direction: vertical, ratio: 0.6, a: diagram, b: <the rest>}}`. A chart that opens partly hidden behind "Show all" is cut off: its look sends the panel back. Which way it flows is the canvas's. So is its height: a tall chart takes what it needs, the rest of the panel following below as the page scrolls. That is right, never a fix; but what a person must reach first (the panel's main buttons, its picker) goes above or beside a diagram, never under it.
The subset: `flowchart TD` (or `LR`), nodes `a[Label]`, edges `a --> b` or `a -->|label| b`, groups `subgraph name[Title]` ... `end`. Show only what the sources say, a dozen or two nodes in a few groups. A document's whole text:

# How the app fits together
```mermaid
flowchart TD
  subgraph ui[Interface]
    shell[Shell] --> views[Views]
  end
  views --> store[Store]
```"#;

/// The panel format: what a spec is, its layout and selection syntax, every
/// component, pack and transform in a line, and the presets to start from,
/// each with its params and the spec it makes.
pub fn panel_guide() -> String {
    let catalog = Catalog::builtin();
    let mut guide = format!("{FORMAT}\n\n{LAYOUT}\n\n{BUTTONS}\n\n{DIAGRAMS}\n\n# Components\n");
    for component in catalog.components.values() {
        guide.push_str(&format!("- {}: {}\n", component.id, component.summary));
    }
    guide.push_str("\n# Controller packs\n");
    for pack in catalog.packs.values() {
        guide.push_str(&format!("- {}: {}\n", pack.id, pack.summary));
    }
    guide.push_str("\n# Transforms\n");
    for transform in catalog.transforms.values() {
        let heavy = match transform.heavy {
            true => " (heavy: runs when the user presses Refresh)",
            false => "",
        };
        guide.push_str(&format!(
            "- {}: {}{heavy}\n",
            transform.id, transform.summary
        ));
    }
    let presets = PresetLayers::builtin();
    let described = presets.describe();
    guide.push_str(
        "\n# Layout templates\nEach with its slot names, and how a list in a slot is stacked.\n",
    );
    for template in described["templates"].as_array().into_iter().flatten() {
        let slots: Vec<String> = template["slots"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, slot)| template_slot(name, slot))
            .collect();
        guide.push_str(&format!(
            "- {} ({}): {}\n",
            template["id"].as_str().unwrap_or_default(),
            slots.join("; "),
            template["summary"].as_str().unwrap_or_default()
        ));
    }
    guide.push_str("\n# Presets\nStart a panel from the one closest to it, its params filled from the brief. A preset is where a panel starts, never all it may hold: add what the brief asks for beyond it, and leave out a part the project lacks.\n");
    for template in described["bundles"].as_array().into_iter().flatten() {
        let id = template["id"].as_str().unwrap_or_default();
        let bundle = presets.bundle(id).expect("a described bundle is there");
        guide.push_str(&format!(
            "\n## {id}\n{}\nParams: {}\n{}",
            bundle.summary,
            bundle.params["properties"],
            panel_spec::yaml::to_yaml(&bundle.spec)
        ));
    }
    guide
}

/// A template's slot `name` as the guide lists it: `main: required, a list
/// stacked vertical`.
fn template_slot(name: &str, slot: &Value) -> String {
    let stack = slot["stack"].as_str().unwrap_or("vertical");
    match slot["required"].as_bool() == Some(true) {
        true => format!("{name}: required, a list stacked {stack}"),
        false => format!("{name}: a list stacked {stack}"),
    }
}

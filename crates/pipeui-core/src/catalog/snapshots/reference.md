# pipeui reference

## Elements

| Kind | Summary | Accepts | Emits | Props |
|---|---|---|---|---|
| `column` | Stacks its children top to bottom. | none | click (event event) | `gap`, `align` |
| `row` | Lays its children out left to right. | none | click (event event) | `gap`, `align`, `wrap` |
| `grid` | Lays its children out in equal columns, row by row. | none | click (event event) | `columns`*, `gap` |
| `card` | Groups its children in a framed box with an optional title. | none | click (event event) | `title`, `collapsible`, `collapsed` |
| `split` | Two panes side by side or stacked, with a draggable divider. | none | click (event event) | `direction`, `ratio` |
| `scroll` | Scrolls its children when they are taller than the space; never holds a web surface. | none | click (event event) | `max_height` |
| `tabs` | Shows one child at a time, chosen by a row of tabs. | selected (json) | selected (json), click (event event) | `labels`* |
| `divider` | A thin line between sections. | none | click (event event) | none |
| `text` | A line or paragraph of plain text. | value (text/plain, json) | click (event event) | `text`, `style`, `wrap` |
| `markdown` | Rendered Markdown; images via ![alt](path) from the panel folder or declared project files (png, jpeg, gif, webp, svg). | value (text/markdown, text/plain) | link (event event), click (event event) | `text`, `files` |
| `code` | Source code or JSON in a monospace block, highlighted by language. | value (text/*, json) | click (event event) | `text`, `language`, `line_numbers`, `wrap`, `height` |
| `image` | A picture. | src (image/png, image/jpeg, image/gif, image/webp, file-ref) | click (event event) | `src`, `alt`, `fit`, `height` |
| `video` | A video surface with no controls of its own; drive it from buttons through its ports. | src (video/*, file-ref), play (event any), pause (event any), seek (event json), rate (json), muted (json) | time (json), state (json), duration (json), click (event event) | `src`, `height`, `fill`, `fit`, `loop`, `autoplay`, `muted` |
| `audio` | An audio player (mp3, wav, flac, ogg, aac, m4a, webm) with an optional level meter; drive it through its ports. | src (audio/mpeg, audio/wav, audio/x-wav, audio/flac, audio/ogg, audio/aac, audio/mp4, audio/webm, file-ref), play (event any), pause (event any), seek (event json), volume (json), muted (json), loop (json) | time (json), state (json), duration (json), level (json), click (event event) | `src`, `meter`, `height`, `fill`, `autoplay` |
| `model3d` | A 3D model viewer (glb, gltf, obj, stl). | src (model/gltf-binary, model/gltf+json, model/obj, model/stl, file-ref), select (json) | select (event event), click (event event) | `src`, `height`, `fill`, `toolbar`, `details` |
| `table` | Rows and columns. | value (table, json, text/csv) | select (event event), click (event event) | `columns`, `sortable`, `empty`, `height` |
| `chart` | A line, bar or area chart of named series. | value (series) | select (event event), click (event event) | `type`, `stacked`, `title`, `height` |
| `graph` | Nodes and edges, laid out and drawn: an architecture, a flow, a dependency map; editable where the panel allows it. | value (graph, text/vnd.mermaid, text/plain), select (json), focus (event text/plain, json) | select (json), click (event event), action (event json), open (event open), moved (event json), connect (event json), create (event json), delete (event json), rename (event json) | `source`, `edit`, `fit`, `height` |
| `tree` | Collapsible rows of folders and items: a file explorer, an outline, a table of contents, any hierarchy. Use it, not a webview, for these. | value (tree, files), select (text/plain, json) | select (event event), open (event open), toggle (event json), click (event event) | `source`, `expand`, `root`, `empty`, `height` |
| `log` | Streaming text output, ANSI colors kept, following the end. | append (stream text/plain, text/x-ansi), clear (event any) | click (event event) | `height`, `fill`, `max_lines`, `follow`, `wrap` |
| `progress` | A progress bar, or a spinner while indeterminate. | value (progress, run) | click (event event) | `label` |
| `badge` | A short colored status label. | value (status, run, text/plain) | click (event event) | `text`, `level` |
| `button` | A button; wire its click to a command's run to make it do something. | busy (json, run), label (text/plain), disabled (json), enabled (json) | click (event event) | `label`*, `style`, `confirm`, `icon`, `disabled`, `value` |
| `text_input` | A one-line or multi-line text field. | value (text/plain) | value (text/plain), draft (text/plain) | `label`*, `placeholder`, `multiline`, `secret`, `max_length` |
| `number` | A number field, or a slider. | value (json) | value (json) | `label`*, `min`, `max`, `step`, `slider`, `unit` |
| `toggle` | An on/off switch. | value (json) | value (json) | `label`* |
| `select` | A dropdown of options. | options (json), value (json) | value (json) | `label`*, `options` |
| `form` | Fields generated from a JSON Schema, validated before submit; bind it to a file source and sink to edit a real file. | value (json), subject (subject, json), items (json), errors (error), conflict (any) | submit (event json), draft (json), dirty (json) | `schema`*, `submit_label`, `fields`, `items` |
| `webview` | A web page, only when no element fits: the panel's own page with declared ports, or a project site served live. | none | ready (event event) | `src`, `serve`, `note`, `capabilities`, `height`, `fill` |
| `live_view` | A live view of something the panel runs that draws its own picture (a game, a simulation, a renderer, a visualiser, an editor viewport), to watch or drive; never for still pictures, charts or pages. | src (surface), focus (event any), capture (event any) | input (stream surface-input), size (surface-size), focus (json), snapshot (image/png), state (surface-state) | `src`, `fit`, `resolution`, `focus_on`, `placeholder`, `height`, `fill`, `interactive` |
| `raster` | Edits a picture's pixels (sprites, icons, textures), optionally animation frames, with zoom, grid and onion skin. Gestures apply the tool natively. | src (image/png, image/jpeg, image/gif, image/webp, file-ref), tool (json), color (json), subject (subject, json), ops (event json), undo (event any), redo (event any), save (event any), play (event any), onion (json) | change (event image/png), save (event image/png), dirty (json), can_undo (json), can_redo (json), selection (json), color (json), pointer (event event) | `src`, `size`, `frames`, `fps`, `strip`, `onion`, `grid`, `tool`, `color`, `label`, `height` |
| `animation` | Edits a sprite animation: named states (idle, walk, ...), each a run of equal frames at its fps, with a looping preview, a frame strip and the frame shown painted as on a raster. One undo covers pixels and structure. | value (json), subject (subject, json), tool (json), color (json), ops (event json), undo (event any), redo (event any), save (event any), play (event any), onion (json) | change (event json), save (event json), dirty (json), can_undo (json), can_redo (json), state (json), selection (json), color (json), pointer (event event) | `frame_size`, `fps`, `states`, `tool`, `color`, `onion`, `grid`, `label`, `height` |
| `tile_grid` | Edits layers of cells drawn from an atlas picture (levels, boards, floor plans), with typed objects on top. Gestures apply the tool natively. | value (json), subject (subject, json), tileset (image/png, image/jpeg, image/gif, image/webp, file-ref, files), tool (json), tile (json), layer (json), ops (event json), object (event json), undo (event any), redo (event any), save (event any) | change (event json), save (event json), dirty (json), can_undo (json), can_redo (json), select (event json), layers (json), tile (json), pointer (event event) | `tileset`, `tile_size`, `size`, `layers`, `tool`, `label`, `height` |
| `lanes` | Edits spans in time on lanes (clips, shots, tasks): move, trim, split, snap, zoom, scrub and play a playhead. It previews nothing: pipe cue to video, audio or image elements. | value (json), subject (subject, json), ops (event json), undo (event any), redo (event any), save (event any), play (event any), seek (event json), split (event any), delete (event any), snap (json) | change (event json), save (event json), dirty (json), can_undo (json), can_redo (json), select (event json), time (json), cue (event json) | `snap`, `label`, `height` |
| `swatches` | A palette of colors, or of an atlas picture's cells. Emits its first pick when shown. | items (json), value (json), atlas (image/png, image/jpeg, image/gif, image/webp, file-ref, files), cell (json) | value (json), change (json) | `label`*, `items`, `atlas`, `cell`, `count`, `editable`, `value` |
| `segmented` | One of a few choices (a tool, a mode) as buttons with optional icon and one-key shortcut (while no text field has focus). Emits its first choice when shown. | value (json) | value (json) | `label`*, `options`*, `value` |
| `layer_list` | Layers in order: show, lock, rename (double-click, F2), reorder, add, remove. Emits each edit as a layer op for tile_grid's ops. | value (json) | select (json), change (event json) | `label`*, `items`, `editable`, `locks` |

## Nodes

| Section | Kind | Summary |
|---|---|---|
| sources | `file` | One project file, re-read when it changes. Emits value, exists, changed. |
| sources | `files` | A listing of project files matching globs. Emits value (files+json), changed. |
| sources | `state` | A persisted JSON value, written by a state sink with the same key. Emits value. |
| sources | `timer` | A periodic tick. Emits tick. |
| sources | `panel` | The panel itself. Emits open (when its engine starts) and visible. |
| transforms | `js` | JavaScript in the bundled sandboxed engine: export function run(inputs), or onLines(lines, emit, state) in lines mode. |
| transforms | `wasm` | A precompiled pipeui:transform@0.1.0 WebAssembly component. |
| transforms | `builtin` | One of the core's builtin transforms (see Builtin transforms). |
| sinks | `file` | Writes a project file (accepts write): validated, conflict-checked, JSON pretty-printed. Emits written, conflict, error. |
| sinks | `state` | Stores a JSON value (accepts set) for the state source with the same key. |
| sinks | `agent` | Sends a message to the project's agent (accepts send): the one explicit escape hatch to chat. |
| sinks | `notify` | Shows a desktop notification (accepts send). |
| sinks | `open` | Opens a file or another part of the app (accepts open) when the user asks for it; see Open targets. |

## Builtin transforms

| Name | Summary | Config |
|---|---|---|
| `pick` | The value at a JSON Pointer in its input; a string output gets text. | {"pointer": "/stack/0/name", "default": ...}: the pointer (required) and the value when nothing is there (else an error). |
| `template` | Renders a Mustache-subset template over its inputs to text or Markdown. | {"template": "# {{title}}\n{{#items}}- {{name}}\n{{/items}}"}: {{a.b}} values, {{#x}}...{{/x}} sections (lists repeat), {{^x}}...{{/x}} when empty, {{.}} the current item, {{! comments}}. One input is the root; several are keyed by port name. |
| `lines` | Keeps the last lines of a stream as one value: a JSON array, or text for a text output. | {"max": 1000}: how many lines to keep (1 to 100000, default 1000). |
| `latest` | The last line of each batch of a stream; for a JSON output, the last line that parses as JSON. | none. |
| `debounce` | Passes its input on unchanged once it has been quiet for a while. | {"ms": 300}: the quiet time (default 300). |
| `merge` | Passes on whichever input changed last, unchanged. | none; declare as many optional inputs as you need. |
| `csv` | Parses CSV into a table (table) and an array of objects keyed by header (json). | {"delimiter": ","}: the separator (one character, default ","). The first row is the header. |
| `to-series` | Turns an array of objects into chart series: one series per numeric field (numbers, or text that reads as one, such as the csv builtin's cells). | {"label": "date", "series": ["passed", "failed"]}: the field for x labels (else 1, 2, 3...) and the fields to plot (else every numeric one). |
| `mermaid-to-graph` | Reads a Mermaid flowchart as graph+json, so pipes and transforms can edit it as data. | none. Declare "in" as text/plain to read plain text as Mermaid. |
| `to-open` | Turns JSON naming something to open into an open request for an open sink: {"path": ...} (with line and column) or {"href": ...} opens a file, a string is a project path, and a request with a target passes as is. | none. |
| `selection` | Which record of a list is open, kept by key: pipe an items source to items, and a table's select (its value from rows) or a select's value to key. It follows its record when the list refreshes or reorders, drops it when it goes, and gives editors their subject. Never pick records by row index in a script. | {"columns": [{"key": "name", "label": "Name"}, {"key": "sprite", "label": "Sprite", "slot": "sprite"}], "label": "name", "slot": "sprite", "first": true}: the rows' columns (a field, where name falls back to what names the record; id; or with slot whether that file is made; one Name column by default), the field a record is named by (its first text field by default), the slot part and target name, and whether the first record opens while none is picked (default true). Outputs: subject ({key, item}, for editors' subject), item, key, fields, rows (keyed rows for a table's value), options (for a select), part (the slot's file ref; {"path": ""} while not made) and target ({key, slot}, for item_part's target). |

## Open targets

| Target | Summary | Fields |
|---|---|---|
| `file` | A project file, scrolled to a line and column when given. | `path`*, `line`, `column` |

## Well-known types

- `application/vnd.pipeui.table+json`
- `application/vnd.pipeui.series+json`
- `application/vnd.pipeui.status+json`
- `application/vnd.pipeui.progress+json`
- `application/vnd.pipeui.run+json`
- `application/vnd.pipeui.exit+json`
- `application/vnd.pipeui.event+json`
- `application/vnd.pipeui.files+json`
- `application/vnd.pipeui.file-ref+json`
- `application/vnd.pipeui.error+json`
- `application/vnd.pipeui.open+json`
- `application/vnd.pipeui.graph+json`
- `application/vnd.pipeui.tree+json`
- `application/vnd.pipeui.subject+json`
- `application/vnd.pipeui.surface+json`
- `application/vnd.pipeui.surface-input+json`
- `application/vnd.pipeui.surface-size+json`
- `application/vnd.pipeui.surface-state+json`

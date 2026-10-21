# pipeui reference

## Elements

| Kind | Summary | Accepts | Emits | Props |
|---|---|---|---|---|
| `column` | Stacks its children top to bottom. | none | click (event: application/vnd.pipeui.event+json) | `gap`, `align` |
| `row` | Lays its children out left to right. | none | click (event: application/vnd.pipeui.event+json) | `gap`, `align`, `wrap` |
| `grid` | Lays its children out in equal columns, row by row. | none | click (event: application/vnd.pipeui.event+json) | `columns`*, `gap` |
| `card` | Groups its children in a framed box with an optional title. | none | click (event: application/vnd.pipeui.event+json) | `title`, `collapsible`, `collapsed` |
| `split` | Two panes side by side or stacked, with a draggable divider. | none | click (event: application/vnd.pipeui.event+json) | `direction`, `ratio` |
| `scroll` | Scrolls its children when they are taller than the space; never holds a web surface. | none | click (event: application/vnd.pipeui.event+json) | `max_height` |
| `tabs` | Shows one child at a time, chosen by a row of tabs. | selected (value: application/json) | selected (value: application/json), click (event: application/vnd.pipeui.event+json) | `labels`* |
| `divider` | A thin line between sections. | none | click (event: application/vnd.pipeui.event+json) | none |
| `text` | A line or paragraph of plain text. | value (value: text/plain, application/json) | click (event: application/vnd.pipeui.event+json) | `text`, `style`, `wrap` |
| `markdown` | Rendered Markdown; images via ![alt](path) from the panel folder or declared project files (png, jpeg, gif, webp, svg). | value (value: text/markdown, text/plain) | link (event: application/vnd.pipeui.event+json), click (event: application/vnd.pipeui.event+json) | `text`, `files` |
| `code` | Source code or JSON in a monospace block, highlighted by language. | value (value: text/*, application/json) | click (event: application/vnd.pipeui.event+json) | `text`, `language`, `line_numbers`, `wrap`, `height` |
| `image` | A picture. | src (value: image/png, image/jpeg, image/gif, image/webp, application/vnd.pipeui.file-ref+json) | click (event: application/vnd.pipeui.event+json) | `src`, `alt`, `fit`, `height` |
| `video` | A video surface with no controls of its own; drive it from buttons through its ports. | src (value: video/*, application/vnd.pipeui.file-ref+json), play (event: */*), pause (event: */*), seek (event: application/json), rate (value: application/json), muted (value: application/json) | time (value: application/json), state (value: application/json), duration (value: application/json), click (event: application/vnd.pipeui.event+json) | `src`, `height`, `fill`, `fit`, `loop`, `autoplay`, `muted` |
| `audio` | An audio player (mp3, wav, flac, ogg, aac, m4a, webm) with an optional level meter; drive it through its ports. | src (value: audio/mpeg, audio/wav, audio/x-wav, audio/flac, audio/ogg, audio/aac, audio/mp4, audio/webm, application/vnd.pipeui.file-ref+json), play (event: */*), pause (event: */*), seek (event: application/json), volume (value: application/json), muted (value: application/json), loop (value: application/json) | time (value: application/json), state (value: application/json), duration (value: application/json), level (value: application/json), click (event: application/vnd.pipeui.event+json) | `src`, `meter`, `height`, `fill`, `autoplay` |
| `model3d` | A 3D model viewer (glb, gltf, obj, stl). | src (value: model/gltf-binary, model/gltf+json, model/obj, model/stl, application/vnd.pipeui.file-ref+json), select (value: application/json) | select (event: application/vnd.pipeui.event+json), click (event: application/vnd.pipeui.event+json) | `src`, `height`, `fill`, `toolbar`, `details` |
| `table` | Rows and columns. | value (value: application/vnd.pipeui.table+json, application/json, text/csv) | select (event: application/vnd.pipeui.event+json), click (event: application/vnd.pipeui.event+json) | `columns`, `sortable`, `empty`, `height` |
| `chart` | A line, bar or area chart of named series. | value (value: application/vnd.pipeui.series+json) | select (event: application/vnd.pipeui.event+json), click (event: application/vnd.pipeui.event+json) | `type`, `stacked`, `title`, `height` |
| `graph` | Nodes and edges, laid out and drawn: an architecture, a flow, a dependency map; editable where the panel allows it. | value (value: application/vnd.pipeui.graph+json, text/vnd.mermaid, text/plain), select (value: application/json), focus (event: text/plain, application/json) | select (value: application/json), click (event: application/vnd.pipeui.event+json), action (event: application/json), open (event: application/vnd.pipeui.open+json), moved (event: application/json), connect (event: application/json), create (event: application/json), delete (event: application/json), rename (event: application/json) | `source`, `edit`, `fit`, `height` |
| `tree` | Collapsible rows of folders and items: a file explorer, an outline, a table of contents, any hierarchy. Use it, not a webview, for these. | value (value: application/vnd.pipeui.tree+json, application/vnd.pipeui.files+json), select (value: text/plain, application/json) | select (event: application/vnd.pipeui.event+json), open (event: application/vnd.pipeui.open+json), toggle (event: application/json), click (event: application/vnd.pipeui.event+json) | `source`, `expand`, `root`, `height` |
| `log` | Streaming text output, ANSI colors kept, following the end. | append (stream: text/plain, text/x-ansi), clear (event: */*) | click (event: application/vnd.pipeui.event+json) | `height`, `fill`, `max_lines`, `follow`, `wrap` |
| `progress` | A progress bar, or a spinner while indeterminate. | value (value: application/vnd.pipeui.progress+json, application/vnd.pipeui.run+json) | click (event: application/vnd.pipeui.event+json) | `label` |
| `badge` | A short colored status label. | value (value: application/vnd.pipeui.status+json, application/vnd.pipeui.run+json, text/plain) | click (event: application/vnd.pipeui.event+json) | `text`, `level` |
| `button` | A button; wire its click to a command's run to make it do something. | busy (value: application/json, application/vnd.pipeui.run+json), label (value: text/plain), disabled (value: application/json) | click (event: application/vnd.pipeui.event+json) | `label`*, `style`, `confirm`, `icon`, `disabled` |
| `text_input` | A one-line or multi-line text field. | value (value: text/plain) | value (value: text/plain), draft (value: text/plain) | `label`*, `placeholder`, `multiline`, `secret`, `max_length` |
| `number` | A number field, or a slider. | value (value: application/json) | value (value: application/json) | `label`*, `min`, `max`, `step`, `slider`, `unit` |
| `toggle` | An on/off switch. | value (value: application/json) | value (value: application/json) | `label`* |
| `select` | A dropdown of options. | options (value: application/json), value (value: application/json) | value (value: application/json) | `label`*, `options` |
| `form` | Fields generated from a JSON Schema, validated before submit; bind it to a file source and sink to edit a real file. | value (value: application/json), errors (value: application/vnd.pipeui.error+json), conflict (value: */*) | submit (event: application/json), draft (value: application/json), dirty (value: application/json) | `schema`*, `submit_label`, `fields` |
| `webview` | A web page, only when no element fits: the panel's own page with declared ports, or a project site served live. | none | ready (event: application/vnd.pipeui.event+json) | `src`, `serve`, `note`, `capabilities`, `height`, `fill` |
| `live_view` | A live view of something the panel runs that draws its own picture (a game, a simulation, a renderer, a visualiser, an editor viewport), to watch or drive; never for still pictures, charts or pages. | src (value: application/vnd.pipeui.surface+json), focus (event: */*), capture (event: */*) | input (stream: application/vnd.pipeui.surface-input+json), size (value: application/vnd.pipeui.surface-size+json), focus (value: application/json), snapshot (value: image/png), state (value: application/vnd.pipeui.surface-state+json) | `src`, `fit`, `resolution`, `focus_on`, `placeholder`, `height`, `fill`, `interactive` |
| `pixel_canvas` | A pixel editor for small pictures (sprites, icons, textures, tiles): pencil, eraser, fill, picker, line, rectangle, selection, palette, zoom, undo; optional animation frames with onion skin and a play preview. Use it, not a webview, to draw or touch up a picture. | src (value: image/png, image/jpeg, image/gif, image/webp, application/vnd.pipeui.file-ref+json), palette (value: application/json) | change (event: image/png), save (event: image/png), selection (value: application/json), dirty (value: application/json) | `src`, `size`, `frames`, `fps`, `palette`, `grid`, `label`, `height` |
| `tile_map` | A tile map editor over a tileset picture: layers, paint, erase, fill, rectangle, a tile picker, objects (points with a type and properties), zoom, undo. Use it, not a webview, for any grid of tiles: a level, a board, a floor plan. | value (value: application/json), tileset (value: image/png, image/jpeg, image/gif, image/webp, application/vnd.pipeui.file-ref+json), object (event: application/json) | change (event: application/json), save (event: application/json), select (event: application/json), dirty (value: application/json) | `tileset`, `tile_size`, `size`, `layers`, `object_types`, `label`, `height` |
| `timeline` | A timeline editor: tracks of clips (video, audio, pictures, any item) to move, trim, split and reorder across tracks, with snapping, a playhead and a play preview. Use it, not a webview, to assemble a sequence. | value (value: application/json), add (event: application/json), seek (event: application/json) | change (event: application/json), save (event: application/json), select (event: application/json), time (value: application/json), dirty (value: application/json) | `snap`, `preview`, `label`, `height` |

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
- `application/vnd.pipeui.surface+json`
- `application/vnd.pipeui.surface-input+json`
- `application/vnd.pipeui.surface-size+json`
- `application/vnd.pipeui.surface-state+json`

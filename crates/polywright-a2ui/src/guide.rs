//! The authoring guide; see [`crate::authoring_guide`].
//!
//! It is plain ASCII, so it reads the same in every model's instructions,
//! and ends with an example that its own tests parse and render. The
//! Mermaid subset it names is the one PolyWright's diagram view draws; keep
//! them in step.

/// The guide.
pub(crate) const GUIDE: &str = r##"Views are A2UI v0.9 documents limited to a small catalog:
{"components": [...], "data": {...}}.
- components is a flat list. Each item is {"id": "...", "component": "<Type>", ...properties}.
  Ids are unique and contain no "#". Exactly one component has the id "root".
  Containers name their children by id; each component sits in one parent only
  (root in none), so a second copy needs its own id.
- Types and properties (all required except variant, primary, action, details, Progress's
  label, tone, capabilities, toolbar, height and aspect):
  Text      text, variant ("h1" | "h2" | "body" | "caption"; default "body")
  Button    label, primary (bool; default false), action {"event": {"name": "...", "context": {...}}}
  Row, Column, List   children: ["id", ...] or {"path": "/array", "componentId": "template-id"}
  Card      child: "id"
  Divider   (no properties)
  CheckBox  label, value (bool)
  TextField label, value (string)
  Markdown  text: Markdown with headings, lists, emphasis, code, links, quotes and tables;
            a ```mermaid fence draws as a diagram
  Diagram   source: a Mermaid flowchart; details {"<node id>": {"text": "...", "file": "src/a.ts",
            "panel": "<panel id>"}} shown when a node is selected
  Table     columns [{"key": "name", "label": "Name"}, ...], rows: an array of objects
  Chart     kind ("bar" | "line"), labels: an array, series [{"name": "Passed", "values": [12, 15]}]
            (at most 8 series; a null value is a gap)
  Progress  value (a number from 0 to 1), label
  Badge     text, tone ("neutral" | "accent" | "success" | "warning" | "danger"; default "neutral")
  Tabs      tabs [{"label": "Overview", "child": "id"}, ...]: one child shown at a time
  Model3D   file: a .glb, .gltf, .obj or .stl in the project, shown with orbit, zoom and pan;
            toolbar (bool; default true); details {"<mesh or node name>": {"text": "...",
            "file": "src/a.ts", "panel": "<panel id>"}} shown when a part is clicked
  WebView   src: an .html page in the panel's own folder, .polywright/panels/<panel id>/;
            note: why nothing native fits; capabilities {"network": ["https://origin"],
            "files": ["data/x.json", "models/**/*.glb"]} (globs allowed; the page reads them
            with window.polywright.readFile/listFiles, or loads polywright://project/<path>)
  Model3D and WebView take height (120-2000 pixels; default 360) or aspect ("16:9" | "4:3" |
  "1:1"), not both; their width is their container's. They may sit anywhere, several per panel.
- Any text, label, value, source, rows, labels, a series' values and context values may
  be literals, or {"path": "/json/pointer"} into data (RFC 6901: "~1" is "/", "~0" is "~").
  Inside a template, a path without a leading slash is relative to the current item, and
  "" is the item itself.
- They may also bind a project file, which stays current as the file changes:
  {"file": "docs/architecture.md"} is the file's text, and
  {"file": "data/roadmap.json", "path": "/items"} the value at that pointer in the file read
  as JSON ("" for the whole file); rows, labels and values always read their file as JSON.
  A file path is relative to the project root, uses "/", has no "." or ".." parts and no
  leading "/", and is never inside .git/ or .polywright/worktrees/. Until the file exists,
  a Markdown, Diagram, Table or Chart bound to it shows "Waiting for <file>".
- Choose the visualization by what the project is: any kind of work, not only code. Start
  from a panel recipe when one fits: for any project pipeline, calendar, assets, checklist,
  metrics, roadmap, decisions and model-viewer; for software only architecture, test-health,
  api-surface and dependencies. Otherwise:
  structure or flow                -> Diagram (a Mermaid flowchart)
  prose with diagrams              -> Markdown bound to a docs file
  items with attributes            -> Table
  numbers over categories or time  -> Chart ("bar" across categories, "line" over time)
  status                           -> Badge or Progress
  alternatives                     -> Tabs
  a 3D model file                  -> Model3D
  Prefer the native components. Use WebView only when nothing native fits (a map, a custom
  canvas), always with a note saying why: the note asks for a native component.
  Prefer binding the files the project keeps (docs/, data/) to copying their content into data.
- Mermaid (Diagram source and ```mermaid fences) is drawn for this flowchart subset:
  flowchart or graph with TD, TB, BT, LR or RL; nodes A, A[text], A(text), A([text]),
  A((text)), A{text}, A[[text]], A[(text)], A>text] and A["text with (parens)"], with <br/>
  starting a second, smaller line; edges -->, ---, -.->, -.-, ==> and ===, labelled
  -->|text| or -- text -->; chains A --> B --> C and A & B --> C; subgraph id [title] ... end,
  nested; classDef, class and style (only fill and stroke are used); click A "src/a.ts"
  "tooltip" to link a node to a project file; %% comments.
- Limits: at most 500 components, nested at most 32 deep, no cycles, and at most
  10000 nodes drawn once templates repeat.
A panel bound to docs/architecture.md, the project's architecture in prose with a flowchart:
{"components": [
  {"id": "root", "component": "Column", "children": ["status", "doc"]},
  {"id": "status", "component": "Badge", "text": "Kept current by the coder", "tone": "success"},
  {"id": "doc", "component": "Markdown", "text": {"file": "docs/architecture.md"}}
 ]}
with docs/architecture.md holding, for example:
# Architecture
The web client calls the API, which keeps its data in DynamoDB.
```mermaid
flowchart LR
  web[Web client<br/>React + Vite] --> api[API<br/>Lambda]
  api --> db[(Table<br/>DynamoDB)]
  click api "src/api/handler.ts" "The API handler"
```
Example:
{"components": [
  {"id": "root", "component": "Column", "children": ["title", "items"]},
  {"id": "title", "component": "Text", "text": "Open todos", "variant": "h2"},
  {"id": "items", "component": "List", "children": {"path": "/todos", "componentId": "todo"}},
  {"id": "todo", "component": "CheckBox", "label": {"path": "title"}, "value": {"path": "done"}}
 ],
 "data": {"todos": [{"title": "Write tests", "done": false}]}}"##;

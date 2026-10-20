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
  label, tone, caption, fit, step, Slider's label, capabilities, toolbar, poster, controls,
  muted, trim, bind, height and aspect):
  Text      text, variant ("h1" | "h2" | "body" | "caption"; default "body")
  Button    label, primary (bool; default false), action: {"event": {"name": "...", "context":
            {...}}} asks the Project Agent; {"set": {"path": "/x", "value": 1}},
            {"set": {"path": "/in", "from": "/time"}} and {"toggle": "/playing"} write the
            panel's data at once, with no model call
  Row, Column, List   children: ["id", ...] or {"path": "/array", "componentId": "template-id"};
            add "file": "data/x.json" to repeat over an array in a project file
  Card      child: "id"
  Divider   (no properties)
  CheckBox  label, value (bool)
  TextField label, value (string)
  Slider    value (a number bound where it is written), min, max (numbers or bindings), step,
            label; dragging it writes the value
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
  Image     src: a .png, .jpg, .jpeg, .gif or .webp in the project ("art/cover.png" or
            {"file": "art/cover.png"}), or a binding that reads one's path ({"path": "where"});
            alt (what it shows), caption, fit ("contain" | "cover"; default "contain"),
            height (24-2000 pixels; without it, the image's own shape at full width). Images
            with a height sit side by side in a Row, as a gallery
  Video     file: a .mp4, .m4v, .mov or .webm in the project; poster (an image file shown
            before it plays), controls (bool; default true), muted (bool; default false),
            trim (bool: trim handles), bind {"time", "playing", "in", "out", "rate", "muted"}:
            each a place it reads and writes, so Sliders and Buttons can drive it (it writes
            time and playing as it plays; in and out limit playback)
  Model3D   file: a .glb, .gltf, .obj or .stl in the project, shown with orbit, zoom and pan;
            toolbar (bool; default true); details {"<mesh or node name>": {"text": "...",
            "file": "src/a.ts", "panel": "<panel id>"}} shown when a part is clicked
  WebView   src: an .html page in the panel's own folder, .polywright/panels/<panel id>/;
            note: why nothing native fits; capabilities {"network": ["https://origin"],
            "files": ["data/x.json", "models/**/*.glb"]} (globs allowed; the page reads them
            with window.polywright.readFile/listFiles, or loads polywright://project/<path>)
  Model3D, Video and WebView take height (120-2000 pixels; default 360) or aspect ("16:9" |
  "4:3" | "1:1"), not both; their width is their container's. They may sit anywhere, several
  per panel.
- Any text, label, value, source, rows, labels, a series' values and context values may
  be literals, or {"path": "/json/pointer"} into data (RFC 6901: "~1" is "/", "~0" is "~").
  Inside a template, a path without a leading slash is relative to the current item, and
  "" is the item itself.
- A place a control writes (a Slider's value, a set or toggle path, a Video's bind) is a data
  path ("/time"), or the panel's own state file with a pointer:
  {"file": ".polywright/panels/<panel id>/state.json", "path": "/time"}, which PolyWright
  writes back to disk, so it survives a restart.
- They may also bind a project file, which stays current as the file changes:
  {"file": "docs/architecture.md"} is the file's text, and
  {"file": "data/roadmap.json", "path": "/items"} the value at that pointer in the file read
  as JSON ("" for the whole file); rows, labels and values always read their file as JSON.
  A file path is relative to the project root, uses "/", has no "." or ".." parts and no
  leading "/", and is never inside .git/ or .polywright/worktrees/. Until the file exists,
  a Markdown, Diagram, Table or Chart bound to it shows "Waiting for <file>". Inside a
  template over a file's array, a path without a leading slash reads the file's item.
- Choose the visualization by what the project is: any kind of work, not only code. Start
  from a panel recipe when one fits (pipeline, calendar, assets, checklist, metrics, roadmap,
  decisions, overview, model-viewer and media-editor, each fitting any kind of project);
  otherwise compose one from the components:
  structure or flow                -> Diagram (a Mermaid flowchart)
  prose with diagrams              -> Markdown bound to a docs file
  items with attributes            -> Table
  numbers over categories or time  -> Chart ("bar" across categories, "line" over time)
  status                           -> Badge or Progress
  alternatives                     -> Tabs
  pictures                         -> Image (a Row of them, each with a height, as a gallery)
  a video file                     -> Video (an editor: the media-editor recipe)
  a number to pick                 -> Slider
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
A panel bound to docs/overview.md, how the work fits together in prose with a flowchart:
{"components": [
  {"id": "root", "component": "Column", "children": ["status", "doc"]},
  {"id": "status", "component": "Badge", "text": "Kept current as the work changes", "tone": "success"},
  {"id": "doc", "component": "Markdown", "text": {"file": "docs/overview.md"}}
 ]}
with docs/overview.md holding, for example:
# How it fits together
Each episode is shot, edited in DaVinci Resolve, then scheduled on YouTube.
```mermaid
flowchart LR
  shoot[Shoot<br/>Sony FX3] --> edit[Edit<br/>DaVinci Resolve]
  edit -->|master| publish[(Publish<br/>YouTube)]
  click edit "episodes/" "The episode folders"
```
Example:
{"components": [
  {"id": "root", "component": "Column", "children": ["title", "items"]},
  {"id": "title", "component": "Text", "text": "Open todos", "variant": "h2"},
  {"id": "items", "component": "List", "children": {"path": "/todos", "componentId": "todo"}},
  {"id": "todo", "component": "CheckBox", "label": {"path": "title"}, "value": {"path": "done"}}
 ],
 "data": {"todos": [{"title": "Write tests", "done": false}]}}"##;

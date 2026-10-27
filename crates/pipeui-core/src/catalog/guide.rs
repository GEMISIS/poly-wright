//! The agent guide and the Markdown reference, generated from the catalog,
//! the shape tables, the builtins and the well-known types. Plain ASCII,
//! so it reads the same in every model's instructions.

use std::fmt::Write as _;

use super::shape::{self, Field, Key, Ty, Variant};
use super::{
    Catalog, ElementSpec, HostKind, PortSpec, PropType, Surface, baseline, compact, editors, nodes,
};
use crate::builtins::{self, Builtin};
use crate::doc::TransformMode;
use crate::wellknown;

/// The format, before the generated sections.
const FORMAT: &str = "\
A panel is one JSON file, .polywright/panels/<id>.json, starting {\"pipeui\": 1, ...}. Its \
scripts, pages and schema files live in .polywright/panels/<id>/ (transforms/, web/, \
schemas/).

A panel is a graph. Elements draw; sources read files, state, timers and the panel itself; \
transforms reshape values; commands run processes; sinks write files, state, notifications \
or (only on purpose) messages to the agent. Pipes connect an emitted port to an accepted \
port: {\"from\": \"node.port\", \"to\": \"node.port\"}. Every port is typed by a media type \
and a mode, and the panel is checked before it runs: a pipe whose types can never fit is an \
error with a pointer to it.

Only elements that a pipe or param names need an \"id\". Ids are 1-64 lowercase letters, \
digits, \"-\" and \"_\", starting with a letter, and are shared by elements, sources, \
transforms, commands and sinks.

A panel lays out to its width, which may be a phone's: rows wrap and tables cut long cells \
short, so never rely on fixed widths.

Layout:
- The root is a column.
- At the top, one toolbar row (default align): the panel's buttons, primary action first, and \
a badge for its status.
- Status text and progress go on a line of their own; a progress inside a row is kept short.
- Group each section in a card with a title.
- Master-detail is a split: the list or tree on one side, the picked item's editor or details \
on the other.
- Tiles and figures (KPIs) go in a grid.
- Visual editing composes the native primitives (raster for pixels, tile_grid for cells, lanes \
for spans in time, with swatches, segmented and layer_list around them; see Editor \
documents). A webview is only the fallback, for an editor they can't make.
";

/// How the element entries read.
const ELEMENTS: &str = "\
Port types: json is application/json, any is */*, a bare name (event, file-ref, status...) is \
application/vnd.pipeui.<name>+json (Well-known types); spell types in full in a transform's \
in and out. A port is a value unless marked event or stream. An element with no events of \
its own emits click (event): modifiers and, where meaningful, what was hit. * marks a \
required prop. A port or prop already described above is only named.
";

/// The rules for pipes, after the generated sections.
const PIPES: &str = "\
# Pipes and types

- Modes: value ports are hot (the latest value is replayed to late subscribers), stream \
ports send chunks then an end, event ports send discrete signals.
- A stream reaches a value or event port only with \"collect\": true on the pipe (the whole \
stream as one value, up to 16 MB) or through a lines-mode transform. collect on a non-stream \
is an error. A collected text stream may feed a JSON port: it is parsed as JSON.
- Types: an accepted application/json also takes every +json type; text/* takes any text \
type; */* takes anything. A file source's value has the type of its \"mime\" (or its \
extension).
- A command's state (vnd.pipeui.run+json) pipes straight into a badge (running, succeeded, or \
failed with its exit status), a progress or a button's busy. An open sink takes an open \
request, a file ref, a path or an element event: pipe other JSON that names a file \
({\"path\": ...} or {\"href\": ...}) through the to-open builtin. When types don't fit, the \
check's hint names a builtin that converts them, when there is one.
- \"application/json; schema=<name>\" names a schema in \"schemas\". When both ends name a \
schema (or the producer is a well-known type), the producer's must be at least as strict as \
the consumer's. Otherwise values are checked when they arrive; file sinks always validate.
- \"via\": [\"t1\", \"t2\"] runs a pipe through transforms that each have one input and one \
output. \"debounce_ms\" waits for quiet before passing a value on.
- Cycles are allowed only through storage: a state or file sink and the source that reads it \
back. Anything else that feeds itself is an error.
- Only the user starts work or changes things. A port marked user only (a file sink's write, \
an agent or notify sink's send, a host sink's action such as a dispatch, an edit, external, \
spending or destructive command's run) takes only what the user does: an element's event or \
value, straight or through transforms whose \"fire\" inputs (all of them, when it names \
none) are fed only so, or the event a host sink answers such an action with (item_create's \
created). A pipe into one from anything that sends on its own is an error: a source, a \
selection's item or rows (they follow every refresh of the list), a timer, a command's \
output, a debounced pipe, or a transform any of them fires. It would act whenever the panel \
opens or its data changes. Pipe the button's click to it, through a transform that fires \
only on the click (\"fire\": [\"click\"]) and reads the open item from another input.
- Buttons do things by piping click to a command's run; never route actions through chat. \
The agent sink is the one explicit way to message the agent. Its mode says what the message \
is: ask (the default), a message for chat; change, a change for the agent to make to the \
project, such as an \"Apply to project\" button sending a mock's edits as JSON saying what \
should differ.
";

/// The rules for commands.
const COMMANDS: &str = "\
# Commands

- Arguments and env values may hold {param} placeholders ({{ and }} are literal braces); \
env names are literal. Every placeholder needs a param: {\"from\": \"node.port\", \
\"pointer\": \"/field\", \"pattern\": \"[a-z0-9-]+\"} or {..., \"enum\": [\"a\", \"b\"]}. A \
value that doesn't fully match is refused, and the command doesn't run.
- category decides approval. check (verify or test anything), make (build, render, export \
or convert locally), edit (change the project's files) and run (run something locally) follow \
the project's autonomy (the user may \"always allow\" them); external (anything that leaves \
the machine: publish, upload, deploy, send), spending and destructive always ask.
- A check, make or run command can run from anything: a click, a trigger (a file change, a \
timer, another command's exit, the panel opening). Triggers from anything but an element wait \
min_interval_ms (default 1000) between runs, so a command that rewrites the files that \
trigger it can't loop. An edit, external, spending or destructive command runs only from \
what the user does (see Pipes and types): a trigger or pipe that sends on its own is an \
error.
- Ports: run and cancel in; stdout, stderr, output (text streams), exit and state out. Pipe \
state to a button's busy or a progress element.
- With \"surface\" (see Live views) it also emits surface, title and cursor, accepts \
input and size, and takes its app's own \"ports\": {\"in\": {...}, \"out\": {...}}, declared \
like a webview's. ports without surface is an error.
";

/// When and how to show something running live.
const LIVE_VIEWS: &str = "\
# Live views

- A live_view is a live view of something the project runs that draws its own picture: a \
game, a simulation, a renderer, a visualiser, a plotter, an editor viewport. Use it when the \
user wants to watch or drive that picture as it changes. For a still picture use image, for \
a model model3d, for a clip video, for data table, chart, graph or tree, for a web page a \
webview with serve, and for an editor the project doesn't draw itself the editing \
primitives (raster, tile_grid, lanes).
- Declare \"surface\": {} on the command that runs it (category run, on_busy restart, a \
panel.open trigger to start it with the panel), and show it with {\"kind\": \"live_view\", \
\"id\": \"view\", \"src\": \"<command>\", \"fill\": true}: src pipes the command's surface to \
the view and the view's input and size back. Declare the program's data ports in the \
command's \"ports\" and pipe tree, form or select values in and its emits out like any port. \
Pipe the command's output to a log.
- The program needs a small client, written in its own language from the PolyWright live view \
protocol spec you are given, that does nothing unless PolyWright launches it. It is a change \
to the user's project: ask the user before adding it, and never offer a live view to a \
project that runs nothing that draws its own picture.
- Start from the live-preview recipe, or level-editor for a view wired to the panel's data.
";

/// The open targets section, before the generated targets.
const OPEN_TARGETS: &str = "\
# Open targets

An open sink opens {\"target\": <name>, ...the target's fields} \
(application/vnd.pipeui.open+json). A file ref, a project path (\"chapters/02.md#L12C3\" \
for line 12, column 3) or an event's href or hit opens a file, so a markdown link, a graph's \
open or a tree's open pipes straight in. It opens only in answer to the user (an element event, directly or \
through transforms); an open caused by a timer, a file change or a command is dropped. The \
targets PolyWright opens:
";

/// The webview section.
const WEBVIEWS: &str = "\
# Webviews

- Use a webview when no catalog element fits, and always include a \"note\" saying why.
- Pixel or sprite art, a tile map or level, and spans in time are composed from native \
primitives (raster, tile_grid, lanes), never webviews. Only an editor they can't make is a \
webview: vector drawing, a node canvas, image annotation, waveform editing. Draw its canvas \
in a page in web/ with typed ports (the document in, each edit or save out), and use native \
elements around it for the forms, tables and buttons. Never approximate a canvas with number \
inputs.
- To save what an editor makes (a PNG sprite sheet, a WAV), emit the bytes (a Uint8Array) on \
a port typed with the file's media type (\"image/png\") and pipe it to a file sink for that \
file. A binary file takes only its own type, and bytes that start as its files do: at most \
2 MB from a page, 16 MB in all.
- To preview a site, use \"serve\": {\"dir\": \"site\", \"page\": \"index.html\", \"live\": \
true}.
- For a custom renderer, put the page in the panel folder's web/, declare its \"ports\", call \
pipeui.on(port, callback) then pipeui.ready(), and send results with pipeui.emit(port, value).
- Style with the --pw-* variables.
- Inline <script> blocks run; inline on*= handlers and javascript: URLs are blocked (use \
addEventListener). The page's errors are reported back on the element.
- To preview something with a visual interface and no web UI (a desktop app, a device \
screen, a plugin's window), draw a faithful mock of it from its source with the app-mock \
recipe, with ports for its interactive parts; never reduce it to a text summary. To apply the \
mock's edits to the real thing, pipe them to an agent sink with mode change: the agent \
changes the source, and the mock is redrawn from it.
- Use bundled libraries by name; there's no network unless declared in \"capabilities\" and \
the user allows it.
- Give it a \"height\" or \"fill\"; a web surface never sits inside a scroll.
";

/// The agent guide.
pub(super) fn guide(catalog: &Catalog) -> String {
    let mut out = String::new();
    out.push_str("# Panel format\n\n");
    out.push_str(FORMAT);
    out.push_str("\nTop-level keys:\n");
    for field in shape::DOCUMENT {
        let star = if field.required { "*" } else { "" };
        let _ = writeln!(
            out,
            "- {}{star} ({}): {}",
            field.name,
            ty_name(field.ty),
            field.doc
        );
    }
    out.push_str("\nAn example (the json-table recipe):\n");
    out.push_str(crate::recipes::get("json-table").map_or("", |recipe| recipe.panel));
    out.push_str("\n# Elements\n");
    out.push_str(ELEMENTS);
    let mut seen = Vec::new();
    for spec in catalog.specs() {
        element(&mut out, spec, &mut seen);
    }
    out.push('\n');
    out.push_str(editors::DOCUMENTS);
    out.push_str("\n# Sources\n");
    variants(
        &mut out,
        &catalog.source_variants(),
        &|variant| match host_kind(catalog.host_sources(), variant.kind) {
            Some(host) => port_list(host.emits),
            None => port_list(nodes::source_emits(&source_for(variant.kind))),
        },
    );
    out.push_str("\n# Transforms\n");
    variants(&mut out, shape::TRANSFORMS, &|_| String::new());
    out.push_str(
        "Ports are declared in \"in\" and \"out\". JS: export function run(inputs) where each \
         input has .mime, .text, .json and .bytes, returning {port: {json|text|bytes}}; in lines \
         mode, onLines(lines, emit, state). \"fire\" lists the inputs that run it (others are \
         sampled). Inline \"tests\" run when the panel is checked.\n",
    );
    out.push_str("\n# Builtin transforms\n");
    for builtin in builtins::BUILTINS {
        builtin_entry(&mut out, builtin);
    }
    out.push('\n');
    out.push_str(COMMANDS);
    out.push_str("\nCommand fields:\n");
    field_lines(&mut out, shape::COMMAND, "");
    out.push_str("\n# Sinks\n");
    variants(&mut out, &catalog.sink_variants(), &|variant| {
        let (accepts, emits, category) = match host_kind(catalog.host_sinks(), variant.kind) {
            Some(host) => (host.accepts, host.emits, host.category),
            None => {
                let sink = sink_for(variant.kind);
                (nodes::sink_accepts(&sink), nodes::sink_emits(&sink), None)
            }
        };
        let mut text = format!("accepts {}", port_list(accepts));
        if !emits.is_empty() {
            let _ = write!(text, "; emits {}", port_list(emits));
        }
        if let Some(category) = category {
            let _ = write!(
                text,
                "; a {} action, so it asks first as a {0} command does",
                category.as_str()
            );
        }
        text
    });
    out.push('\n');
    out.push_str(OPEN_TARGETS);
    for target in catalog.open_targets() {
        let _ = writeln!(out, "\n## {}\n{}", target.name, target.summary);
        field_lines(&mut out, target.fields, "");
    }
    out.push_str("\n# Pipe fields\n");
    field_lines(&mut out, shape::PIPE, "");
    out.push('\n');
    out.push_str(PIPES);
    out.push_str("\n# Well-known types\n");
    out.push_str(
        "Each is application/vnd.pipeui.<name>+json; a field marked ? may be absent, a|b is \
         one of them, [T] a list.\n",
    );
    for mime in wellknown::ALL {
        let schema = wellknown::schema(mime).unwrap_or_default();
        let _ = writeln!(out, "- {}: {}", short_mime(mime), compact::shape(&schema));
    }
    out.push('\n');
    out.push_str(WEBVIEWS);
    out.push('\n');
    out.push_str(LIVE_VIEWS);
    out
}

/// One element's entry; a port or prop line in `seen` (described for an
/// earlier element) is only named.
fn element(out: &mut String, spec: &ElementSpec, seen: &mut Vec<String>) {
    let _ = writeln!(out, "\n## {}\n{}", spec.kind, spec.summary);
    if let Surface::Web(_) = spec.surface {
        out.push_str("A web surface: give it height or fill; never inside a scroll.\n");
    } else if spec.kind == "live_view" {
        out.push_str("A live surface: give it height or fill; never inside a scroll.\n");
    }
    for (side, ports) in [("accepts", spec.accepts), ("emits", spec.emits)] {
        let ports: Vec<&PortSpec> = ports
            .iter()
            .filter(|port| **port != baseline::CLICK)
            .collect();
        if ports.is_empty() {
            continue;
        }
        let _ = writeln!(out, "{side}:");
        for port in ports {
            line(out, seen, port_name(port), port.doc);
        }
    }
    if !spec.props.is_empty() {
        out.push_str("props:\n");
        for prop in spec.props {
            let star = if prop.required { "*" } else { "" };
            let name = format!("{}{star} ({})", prop.name, prop_type(prop.ty));
            line(out, seen, name, prop.doc);
        }
    }
    let _ = writeln!(out, "example: {}", spec.example);
}

/// `  name: doc`, or only `  name` when that line was written before.
fn line(out: &mut String, seen: &mut Vec<String>, name: String, doc: &str) {
    let full = format!("  {name}: {doc}");
    if seen.contains(&full) {
        let _ = writeln!(out, "  {name}");
    } else {
        let _ = writeln!(out, "{full}");
        seen.push(full);
    }
}

/// A media type as the guide writes it: json, any, a well-known type's
/// bare name, or in full.
pub(super) fn short_mime(mime: &str) -> &str {
    match mime {
        "application/json" => "json",
        "*/*" => "any",
        _ => mime
            .strip_prefix("application/vnd.pipeui.")
            .and_then(|rest| rest.strip_suffix("+json"))
            .unwrap_or(mime),
    }
}

/// `name (types)`, with its mode before the types unless it is a value,
/// and `user only` after them for a port only the user may send to.
fn port_name(port: &PortSpec) -> String {
    let mut types: Vec<&str> = port.mimes.iter().map(|mime| short_mime(mime)).collect();
    let last = types.pop().unwrap_or_default();
    let last = match port.user_only {
        true => format!("{last}, user only"),
        false => last.to_owned(),
    };
    types.push(&last);
    match port.mode {
        crate::payload::PortMode::Value => format!("{} ({})", port.name, types.join(", ")),
        mode => format!("{} ({} {})", port.name, mode.as_str(), types.join(", ")),
    }
}

/// How a prop's type reads.
fn prop_type(ty: PropType) -> String {
    match ty {
        PropType::String => "string".to_owned(),
        PropType::Bool => "bool".to_owned(),
        PropType::Integer { min, max } => format!("integer {min}-{max}"),
        PropType::Number => "number".to_owned(),
        PropType::Enum(allowed) => allowed.join(" | "),
        PropType::Path => "path".to_owned(),
        PropType::Globs => "list of paths or globs".to_owned(),
        PropType::Schema => "schema name".to_owned(),
        PropType::Strings => "list of strings".to_owned(),
        PropType::Json => "json".to_owned(),
    }
}

/// `name (types)` for each port, or `none`.
pub(super) fn port_list(ports: &[PortSpec]) -> String {
    if ports.is_empty() {
        return "none".to_owned();
    }
    ports.iter().map(port_name).collect::<Vec<_>>().join(", ")
}

/// One line per field, `prefix` before each, with the fields of nested
/// objects indented below their field.
fn field_lines(out: &mut String, fields: &[Field], prefix: &str) {
    for field in fields {
        let star = if field.required { "*" } else { "" };
        let _ = writeln!(
            out,
            "{prefix}- {}{star} ({}): {}",
            field.name,
            ty_name(field.ty),
            field.doc
        );
        let nested = match field.ty {
            Ty::Shape(inner) => Some(inner),
            Ty::List(Ty::Shape(inner)) | Ty::Map(_, Ty::Shape(inner)) => Some(*inner),
            _ => None,
        };
        if let Some(inner) = nested {
            field_lines(out, inner, &format!("{prefix}  "));
        }
    }
}

/// How a field's type reads.
fn ty_name(ty: Ty) -> String {
    match ty {
        Ty::Str => "string".to_owned(),
        Ty::Text => "non-empty string".to_owned(),
        Ty::Bool => "bool".to_owned(),
        Ty::UInt { min, max } => format!("integer {min}-{max}"),
        Ty::Version => "1".to_owned(),
        Ty::PanelId => "panel id".to_owned(),
        Ty::Id => "id".to_owned(),
        Ty::Path => "project path".to_owned(),
        Ty::Asset => "panel-folder path".to_owned(),
        Ty::Glob => "path or glob".to_owned(),
        Ty::Mime => "media type".to_owned(),
        Ty::PortRef => "node.port".to_owned(),
        Ty::Pointer => "JSON Pointer".to_owned(),
        Ty::Pattern => "regex".to_owned(),
        Ty::Schema => "JSON Schema".to_owned(),
        Ty::Json => "json".to_owned(),
        Ty::Enum(allowed) | Ty::Renamed(allowed, _) => allowed.join(" | "),
        Ty::List(item) => format!("list of {}", ty_name(*item)),
        Ty::Map(Key::Id, item) => format!("id -> {}", ty_name(*item)),
        Ty::Map(Key::Env, item) => format!("NAME -> {}", ty_name(*item)),
        Ty::Shape(_) => "object".to_owned(),
        Ty::Tagged(_) | Ty::Source | Ty::Sink => "object by kind".to_owned(),
        Ty::PortDecl => "port".to_owned(),
        Ty::TestValue => "{json|text|lines}".to_owned(),
        Ty::Element => "element".to_owned(),
    }
}

/// Each kind of a tagged node with its fields, and `ports(variant)` when
/// it says something. A field just as an earlier kind's is named, not
/// described again.
fn variants(out: &mut String, list: &[Variant], ports: &dyn Fn(&Variant) -> String) {
    let mut seen: Vec<&Field> = Vec::new();
    for variant in list {
        let _ = writeln!(out, "\n## {}\n{}", variant.kind, variant.doc);
        let extra = ports(variant);
        if !extra.is_empty() {
            let _ = writeln!(out, "ports: {extra}");
        }
        let (again, new): (Vec<&Field>, Vec<&Field>) = variant
            .fields
            .iter()
            .partition(|field| seen.iter().any(|had| same(had, field)));
        let new: Vec<Field> = new.into_iter().copied().collect();
        field_lines(out, &new, "");
        if !again.is_empty() {
            let names: Vec<&str> = again.iter().map(|field| field.name).collect();
            let _ = writeln!(out, "- {}: as above", names.join(", "));
        }
        seen.extend(variant.fields);
    }
}

/// Whether two fields read the same.
fn same(a: &Field, b: &Field) -> bool {
    (a.name, a.required, a.doc) == (b.name, b.required, b.doc) && ty_name(a.ty) == ty_name(b.ty)
}

/// One builtin's entry.
fn builtin_entry(out: &mut String, builtin: &Builtin) {
    let mode = match builtin.mode {
        TransformMode::Value => "value",
        TransformMode::Lines => "lines",
    };
    let ins: Vec<String> = builtin
        .inputs
        .iter()
        .map(|(name, mime, _, optional)| {
            let optional = if *optional { "?" } else { "" };
            format!("{name}{optional} ({})", short_mime(mime))
        })
        .collect();
    let outs: Vec<String> = builtin
        .outputs
        .iter()
        .map(|(name, mime)| format!("{name} ({})", short_mime(mime)))
        .collect();
    let _ = writeln!(
        out,
        "- {} [{mode}]: {} in: {}; out: {}. config: {}",
        builtin.name,
        builtin.summary,
        ins.join(", "),
        outs.join(", "),
        builtin.config
    );
}

/// The host's source or sink of `kind` in `list`, if it is one.
fn host_kind<'a>(list: &'a [HostKind], kind: &str) -> Option<&'a HostKind> {
    list.iter().find(|host| host.kind == kind)
}

/// A source of `kind` with default fields, for its ports.
fn source_for(kind: &str) -> crate::doc::Source {
    serde_json::from_value(source_example(kind)).unwrap_or(crate::doc::Source::Panel {})
}

/// The smallest JSON of a source of `kind`.
fn source_example(kind: &str) -> serde_json::Value {
    match kind {
        "file" => serde_json::json!({"kind": "file", "path": "a"}),
        "files" => serde_json::json!({"kind": "files", "globs": []}),
        "state" => serde_json::json!({"kind": "state"}),
        "timer" => serde_json::json!({"kind": "timer", "every_ms": 1000}),
        _ => serde_json::json!({"kind": "panel"}),
    }
}

/// A sink of `kind` with default fields, for its ports.
fn sink_for(kind: &str) -> crate::doc::Sink {
    let json = match kind {
        "file" => serde_json::json!({"kind": "file", "path": "a"}),
        "state" => serde_json::json!({"kind": "state"}),
        "agent" => serde_json::json!({"kind": "agent"}),
        "open" => serde_json::json!({"kind": "open"}),
        _ => serde_json::json!({"kind": "notify"}),
    };
    serde_json::from_value(json).unwrap_or(crate::doc::Sink::Notify { title: None })
}

/// The Markdown reference.
pub(super) fn markdown(catalog: &Catalog) -> String {
    let mut out = String::from("# pipeui reference\n\n## Elements\n\n");
    out.push_str("| Kind | Summary | Accepts | Emits | Props |\n|---|---|---|---|---|\n");
    for spec in catalog.specs() {
        let props: Vec<String> = spec
            .props
            .iter()
            .map(|p| format!("`{}`{}", p.name, if p.required { "*" } else { "" }))
            .collect();
        let _ = writeln!(
            out,
            "| `{}` | {} | {} | {} | {} |",
            spec.kind,
            cell(spec.summary),
            cell(&port_list(spec.accepts)),
            cell(&port_list(spec.emits)),
            if props.is_empty() {
                "none".to_owned()
            } else {
                props.join(", ")
            }
        );
    }
    out.push_str("\n## Nodes\n\n| Section | Kind | Summary |\n|---|---|---|\n");
    for (section, list) in [
        ("sources", catalog.source_variants()),
        ("transforms", shape::TRANSFORMS.to_vec()),
        ("sinks", catalog.sink_variants()),
    ] {
        for variant in list {
            let _ = writeln!(
                out,
                "| {section} | `{}` | {} |",
                variant.kind,
                cell(variant.doc)
            );
        }
    }
    out.push_str("\n## Builtin transforms\n\n| Name | Summary | Config |\n|---|---|---|\n");
    for builtin in builtins::BUILTINS {
        let _ = writeln!(
            out,
            "| `{}` | {} | {} |",
            builtin.name,
            cell(builtin.summary),
            cell(builtin.config)
        );
    }
    out.push_str("\n## Open targets\n\n| Target | Summary | Fields |\n|---|---|---|\n");
    for target in catalog.open_targets() {
        let fields: Vec<String> = target
            .fields
            .iter()
            .map(|f| format!("`{}`{}", f.name, if f.required { "*" } else { "" }))
            .collect();
        let _ = writeln!(
            out,
            "| `{}` | {} | {} |",
            target.name,
            cell(target.summary),
            if fields.is_empty() {
                "none".to_owned()
            } else {
                fields.join(", ")
            }
        );
    }
    out.push_str("\n## Well-known types\n\n");
    for mime in wellknown::ALL {
        let _ = writeln!(out, "- `{mime}`");
    }
    out
}

/// Text safe in a table cell.
fn cell(text: &str) -> String {
    text.replace('|', "\\|")
}

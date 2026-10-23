//! Tests for the catalog: the baseline is complete and well formed.

use std::collections::BTreeSet;

use super::*;
use crate::doc::{AgentMode, Sink, Source};
use crate::host::Storage;
use crate::mime::{Mime, MimePattern};
use crate::path::{ProjectPath, is_node_id};

/// Every kind in the plan's table, in order.
const PLAN_KINDS: [&str; 37] = [
    "column",
    "row",
    "grid",
    "card",
    "split",
    "scroll",
    "tabs",
    "divider",
    "text",
    "markdown",
    "code",
    "image",
    "video",
    "audio",
    "model3d",
    "table",
    "chart",
    "graph",
    "tree",
    "log",
    "progress",
    "badge",
    "button",
    "text_input",
    "number",
    "toggle",
    "select",
    "form",
    "webview",
    "live_view",
    "raster",
    "animation",
    "tile_grid",
    "lanes",
    "swatches",
    "segmented",
    "layer_list",
];

#[test]
fn the_baseline_has_every_planned_kind_once() {
    let catalog = Catalog::baseline();
    let kinds = catalog.kinds();
    assert_eq!(kinds, PLAN_KINDS);
    let unique: BTreeSet<_> = kinds.iter().collect();
    assert_eq!(unique.len(), kinds.len());
}

#[test]
fn every_port_and_prop_is_well_formed() {
    for spec in Catalog::baseline().specs() {
        assert!(!spec.summary.is_empty(), "{}", spec.kind);
        for (direction, ports) in [("accepts", spec.accepts), ("emits", spec.emits)] {
            let names: BTreeSet<_> = ports.iter().map(|p| p.name).collect();
            assert_eq!(
                names.len(),
                ports.len(),
                "{} {direction} repeats a name",
                spec.kind
            );
            for port in ports {
                assert!(is_node_id(port.name), "{}.{}", spec.kind, port.name);
                assert!(
                    !port.mimes.is_empty() && !port.doc.is_empty(),
                    "{}.{}",
                    spec.kind,
                    port.name
                );
                for mime in port.mimes {
                    assert!(
                        MimePattern::parse(mime).is_ok(),
                        "{}.{}: {mime}",
                        spec.kind,
                        port.name
                    );
                }
            }
        }
        let props: BTreeSet<_> = spec.props.iter().map(|p| p.name).collect();
        assert_eq!(
            props.len(),
            spec.props.len(),
            "{} repeats a prop",
            spec.kind
        );
        for reserved in ["kind", "id", "children", "ports"] {
            assert!(
                spec.prop(reserved).is_none(),
                "{} uses {reserved}",
                spec.kind
            );
        }
        let example: serde_json::Value = serde_json::from_str(spec.example).unwrap();
        assert_eq!(example["kind"], spec.kind);
    }
}

#[test]
fn every_non_input_element_emits_click() {
    for spec in Catalog::baseline().specs() {
        let input = INPUT_KINDS.contains(&spec.kind);
        let click = spec.emit("click");
        if input && spec.kind != "button" {
            assert!(click.is_none(), "{} is an input", spec.kind);
        } else {
            let click = click.unwrap_or_else(|| unreachable!("{} has no click", spec.kind));
            assert_eq!(click.mimes, &[crate::wellknown::EVENT]);
            assert_eq!(click.mode, PortMode::Event);
        }
    }
}

#[test]
fn audio_plays_every_promised_format() {
    let audio = Catalog::baseline().get("audio").copied().unwrap();
    let src = audio.accept("src").unwrap();
    let patterns: Vec<MimePattern> = src
        .mimes
        .iter()
        .map(|m| MimePattern::parse(m).unwrap())
        .collect();
    for file in ["a.mp3", "a.wav", "a.flac", "a.ogg", "a.aac", "a.m4a"] {
        let mime = Mime::for_path(file);
        assert!(crate::mime::matches(&patterns, &mime), "{file} ({mime})");
    }
    assert!(crate::mime::matches(
        &patterns,
        &Mime::parse("audio/webm").unwrap()
    ));
    for port in ["play", "pause", "seek", "volume", "muted", "loop"] {
        assert!(audio.accept(port).is_some(), "audio accepts {port}");
    }
    for port in ["time", "state", "duration", "level", "click"] {
        assert!(audio.emit(port).is_some(), "audio emits {port}");
    }
    assert_eq!(audio.surface, Surface::Web("audio"));
}

#[test]
fn web_surfaces_and_containers() {
    let catalog = Catalog::baseline();
    let web: Vec<&str> = catalog
        .specs()
        .iter()
        .filter(|s| matches!(s.surface, Surface::Web(_)))
        .map(|s| s.kind)
        .collect();
    assert_eq!(web, ["video", "audio", "model3d", "webview"]);
    for kind in web {
        let spec = catalog.get(kind).unwrap();
        assert!(
            spec.prop("height").is_some() && spec.prop("fill").is_some(),
            "{kind}"
        );
    }
    assert_eq!(catalog.get("split").unwrap().children, Children::Exactly(2));
    assert!(catalog.get("tabs").unwrap().is_container());
    assert!(!catalog.get("text").unwrap().is_container());
    assert_eq!(
        catalog.get("markdown").unwrap().emit("link").unwrap().mode,
        PortMode::Event
    );
    assert!(catalog.get("nope").is_none());
}

#[test]
fn live_view_is_a_native_input_sized_like_a_web_surface() {
    let catalog = Catalog::baseline();
    let view = catalog.get("live_view").unwrap();
    assert_eq!(view.surface, Surface::Native);
    assert!(INPUT_KINDS.contains(&view.kind) && view.emit("click").is_none());
    assert!(view.prop("height").is_some() && view.prop("fill").is_some());
    assert_eq!(
        view.accept("src").unwrap().mimes,
        [crate::wellknown::SURFACE]
    );
    let names = |ports: &[PortSpec]| ports.iter().map(|p| p.name).collect::<Vec<_>>();
    assert_eq!(names(nodes::SURFACE_ACCEPTS), ["input", "size"]);
    assert_eq!(names(nodes::SURFACE_EMITS), ["surface", "title", "cursor"]);
}

#[test]
fn hosts_extend_and_override() {
    const DIAGRAM: ElementSpec = ElementSpec {
        kind: "diagram",
        summary: "A Mermaid flowchart.",
        accepts: &[],
        emits: &[],
        props: &[],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "diagram"}"#,
    };
    const TEXT: ElementSpec = ElementSpec {
        summary: "Overridden.",
        ..DIAGRAM
    };
    let mut catalog = Catalog::baseline();
    let before = catalog.specs().len();
    catalog.extend(&[
        DIAGRAM,
        ElementSpec {
            kind: "text",
            ..TEXT
        },
    ]);
    assert_eq!(catalog.specs().len(), before + 1);
    assert_eq!(catalog.get("diagram"), Some(&DIAGRAM));
    assert_eq!(catalog.get("text").unwrap().summary, "Overridden.");
    assert_eq!(catalog.kinds().last(), Some(&"diagram"));
}

/// Compare `actual` with the snapshot `name` in `snapshots/`, or rewrite
/// the snapshot when `PIPEUI_UPDATE_SNAPSHOTS` is set.
fn snapshot(name: &str, actual: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/catalog/snapshots")
        .join(name);
    if std::env::var_os("PIPEUI_UPDATE_SNAPSHOTS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        expected == actual,
        "{name} changed; rerun with PIPEUI_UPDATE_SNAPSHOTS=1 and review the diff"
    );
}

#[test]
fn the_generated_schema_guide_and_reference_are_pinned() {
    let catalog = Catalog::baseline();
    let schema = catalog.json_schema();
    snapshot(
        "schema.json",
        &format!("{}\n", serde_json::to_string_pretty(&schema).unwrap()),
    );
    snapshot("guide.txt", &catalog.guide());
    snapshot("reference.md", &catalog.markdown());
}

#[test]
fn generated_outputs_name_every_kind() {
    let catalog = Catalog::baseline();
    let schema = catalog.json_schema();
    assert_eq!(crate::schema::check(&schema), Ok(()));
    assert_eq!(
        schema["$defs"]["element"]["oneOf"]
            .as_array()
            .unwrap()
            .len(),
        37
    );
    let guide = catalog.guide();
    let markdown = catalog.markdown();
    for kind in catalog.kinds() {
        assert!(guide.contains(&format!("## {kind}\n")), "{kind}");
        assert!(markdown.contains(&format!("| `{kind}` |")), "{kind}");
        assert!(
            schema["$defs"][format!("element-{kind}")].is_object(),
            "{kind}"
        );
    }
    assert!(!guide.contains("accepts: none") && !guide.contains("props: none"));
    assert!(guide.contains("* marks a required prop."));
    assert!(guide.contains("label* (string)"));
    assert!(guide.is_ascii(), "the guide is plain ASCII");
    for builtin in crate::builtins::BUILTINS {
        assert!(
            guide.contains(&format!("- {} [", builtin.name)),
            "{}",
            builtin.name
        );
    }
    for mime in crate::wellknown::ALL {
        let name = mime
            .trim_start_matches("application/vnd.pipeui.")
            .trim_end_matches("+json");
        assert!(guide.contains(&format!("- {name}: {{")), "{mime}");
    }
    for line in [
        "Use a webview when no catalog element fits, and always include a \"note\" saying why.",
        "are composed from native primitives (raster, tile_grid, lanes), never webviews",
        "Never approximate a canvas with number inputs.",
        "a port typed with the file's media type",
        "targets PolyWright opens:",
        "Style with the --pw-* variables.",
        "a file explorer, an outline, a table of contents, any hierarchy. Use it, not a webview, for these.",
        "ask the user before adding it",
        "live view protocol spec",
        "Start from the live-preview recipe, or level-editor for a view wired to the panel's data.",
        "A live surface: give it height or fill; never inside a scroll.",
    ] {
        assert!(guide.contains(line), "{line}");
    }
}

#[test]
fn a_host_adds_open_targets_and_the_generated_outputs_list_them() {
    use crate::catalog::shape::{Ty, req};
    use crate::open::{FILE, OpenTarget};
    const PANEL: OpenTarget = OpenTarget {
        name: "panel",
        summary: "One of the project's panels.",
        fields: &[req("id", Ty::PanelId, "The panel.")],
    };
    const START: OpenTarget = OpenTarget {
        name: "start",
        summary: "The start page.",
        fields: &[],
    };
    const FILE_TOO: OpenTarget = OpenTarget {
        summary: "A file, the host's way.",
        ..FILE
    };
    let mut catalog = Catalog::baseline();
    assert_eq!(catalog.open_targets(), [FILE]);
    catalog.add_open_targets(&[PANEL, START, FILE_TOO]);
    let names: Vec<&str> = catalog.open_targets().iter().map(|t| t.name).collect();
    assert_eq!(names, ["file", "panel", "start"]);
    assert_eq!(catalog.open_targets()[0].summary, FILE_TOO.summary);
    let guide = catalog.guide();
    assert!(
        guide.contains("\n## panel\nOne of the project's panels.\n- id* (panel id): The panel.\n")
    );
    let markdown = catalog.markdown();
    assert!(markdown.contains("| `panel` | One of the project's panels. | `id`* |"));
    assert!(markdown.contains("| `start` | The start page. | none |"));
    let schema = catalog.json_schema();
    let targets = schema["$defs"]["open-request"]["oneOf"].as_array().unwrap();
    assert_eq!(targets.len(), 3);
    assert_eq!(
        targets[1]["properties"]["target"],
        serde_json::json!({"const": "panel"})
    );
    let request = serde_json::json!({"target": "panel", "id": "tests"});
    let fits = serde_json::json!({"$defs": schema["$defs"], "$ref": "#/$defs/open-request"});
    assert_eq!(crate::schema::validate(&fits, &request), vec![]);
}

#[test]
fn a_host_adds_sources_and_sinks_and_the_generated_outputs_list_them() {
    use crate::engine::tests::hosted::{RECORDS, REMOVE, SAVE, host_catalog, hosted_doc};
    let mut catalog = Catalog::baseline();
    assert!(catalog.host_sources().is_empty() && catalog.host_sinks().is_empty());
    let taken = HostKind {
        kind: "file",
        ..RECORDS
    };
    let renamed = HostKind {
        summary: "The host's records, renamed.",
        ..RECORDS
    };
    catalog.add_host_sources(&[RECORDS, taken, renamed]);
    catalog.add_host_sinks(&[SAVE, REMOVE]);
    assert_eq!(catalog.host_sources(), [renamed]);
    assert_eq!(catalog.host_sinks(), [SAVE, REMOVE]);
    let kinds: Vec<&str> = catalog.source_variants().iter().map(|v| v.kind).collect();
    assert_eq!(
        kinds,
        ["file", "files", "state", "timer", "panel", "records"]
    );
    assert_eq!(catalog.sink_variants().last(), Some(&REMOVE.variant()));
    let guide = host_catalog().guide();
    assert!(guide.contains(
        "\n## records\nThe host's records of one kind.\nports: value \
         (application/vnd.test.records+json), changed (event event), log (stream \
         text/plain)\n- of* (non-empty string): Which kind.\n"
    ));
    assert!(guide.contains(
        "\n## remove\nRemoves a record.\nports: accepts remove (event any), open (any); a \
         destructive action, so it asks first as a destructive command does\n"
    ));
    assert!(guide.contains("ports: accepts save (event json); emits saved"));
    let markdown = host_catalog().markdown();
    assert!(markdown.contains("| sources | `records` | The host's records of one kind. |"));
    assert!(markdown.contains("| sinks | `remove` | Removes a record. |"));
    let schema = host_catalog().json_schema();
    let sinks = schema["$defs"]["sink"]["oneOf"].as_array().unwrap();
    assert_eq!(
        sinks.last().unwrap()["properties"]["kind"],
        serde_json::json!({"const": "remove"})
    );
    assert_eq!(crate::schema::validate(&schema, &hosted_doc()), vec![]);
    let mut unknown = hosted_doc();
    unknown["sources"]["rows"]["kind"] = serde_json::json!("nope");
    assert!(!crate::schema::validate(&schema, &unknown).is_empty());
}

#[test]
fn every_example_and_a_full_graph_fit_the_generated_schemas() {
    use serde_json::json;
    let schema = Catalog::baseline().json_schema();
    for spec in Catalog::baseline().specs() {
        let example: serde_json::Value = serde_json::from_str(spec.example).unwrap();
        let element = json!({"$defs": schema["$defs"], "$ref": "#/$defs/element"});
        let problems = crate::schema::validate(&element, &example);
        assert!(problems.is_empty(), "{}: {problems:?}", spec.kind);
    }
    let graph = json!({
        "direction": "LR",
        "nodes": [
            {"id": "ui", "label": "UI", "text": "egui", "group": "app", "shape": "round",
             "style": {"fill": "#eef", "stroke": "#336"}, "position": {"x": 10, "y": 20},
             "data": {"crate": "pipeui-egui"}, "actions": [{"id": "test", "label": "Run tests"}],
             "open": {"target": "file", "path": "crates/pipeui-egui/src/lib.rs", "line": 1},
             "locked": true, "deletable": false},
            {"id": "core", "label": "Core"}
        ],
        "edges": [{"id": "e1", "from": "ui", "to": "core", "label": "uses",
                   "style": {"line": "dashed", "arrows": "end"}, "data": 1, "deletable": true}],
        "groups": [{"id": "app", "label": "App", "parent": "root"}]
    });
    let fits = crate::wellknown::schema(crate::wellknown::GRAPH).unwrap();
    assert_eq!(crate::schema::check(&fits), Ok(()));
    assert_eq!(crate::schema::validate(&fits, &graph), vec![]);
    let bad = json!({"nodes": [{"id": "a", "label": "A", "shape": "blob"}]});
    assert!(!crate::schema::validate(&fits, &bad).is_empty());
}

#[test]
fn a_nested_tree_fits_its_schema() {
    use serde_json::json;
    let tree = json!({"items": [
        {"id": "docs", "label": "docs", "icon": "folder", "expanded": true, "children": [
            {"id": "docs/guide", "label": "Guide", "detail": "3 pages", "badge": "new",
             "children": [
                {"id": "docs/guide/start.md", "label": "Getting started", "icon": "file-text",
                 "open": {"target": "file", "path": "docs/guide/start.md", "line": 1}}
             ]}
        ]},
        {"id": "empty", "label": "Empty", "children": []}
    ]});
    let fits = crate::wellknown::schema(crate::wellknown::TREE).unwrap();
    assert_eq!(crate::schema::check(&fits), Ok(()));
    assert_eq!(crate::schema::validate(&fits, &tree), vec![]);
    let deep = json!({"items": [{"id": "a", "label": "A", "children": [
        {"id": "b", "label": "B", "icon": "spaceship"}
    ]}]});
    let problems = crate::schema::validate(&fits, &deep);
    assert_eq!(problems[0].pointer, "/items/0/children/0/icon");
}

#[test]
fn the_schema_refuses_what_the_checker_refuses() {
    let schema = Catalog::baseline().json_schema();
    let doc = serde_json::json!({
        "pipeui": 1, "id": "x", "title": "x",
        "ui": {"kind": "column", "children": [{"kind": "text", "bogus": 1}]},
        "sources": {"t": {"kind": "timer", "every_ms": 5}}
    });
    let problems = crate::schema::validate(&schema, &doc);
    assert!(!problems.is_empty());
}

#[test]
fn node_ports_follow_their_kind() {
    let path = ProjectPath::new("a.json").unwrap();
    let sources = [
        (
            Source::File {
                path: path.clone(),
                mime: None,
                default: None,
            },
            "exists",
        ),
        (Source::Files { globs: vec![] }, "changed"),
        (
            Source::State {
                key: None,
                storage: Storage::Local,
                attach: None,
                initial: None,
                schema: None,
            },
            "value",
        ),
        (
            Source::Timer {
                every_ms: 1,
                immediate: false,
            },
            "tick",
        ),
        (Source::Panel {}, "visible"),
    ];
    for (source, port) in sources {
        assert!(
            nodes::source_emits(&source).iter().any(|p| p.name == port),
            "{source:?}"
        );
    }
    let sinks = [
        (
            Sink::File {
                path,
                mime: None,
                create: false,
            },
            "write",
            3,
        ),
        (
            Sink::State {
                key: None,
                storage: Storage::Local,
                attach: None,
            },
            "set",
            0,
        ),
        (
            Sink::Agent {
                label: None,
                mode: AgentMode::Ask,
            },
            "send",
            0,
        ),
        (Sink::Notify { title: None }, "send", 0),
        (Sink::Open {}, "open", 0),
    ];
    for (sink, port, emits) in sinks {
        assert_eq!(nodes::sink_accepts(&sink)[0].name, port);
        assert_eq!(nodes::sink_emits(&sink).len(), emits);
    }
    let emits: Vec<&str> = nodes::COMMAND_EMITS.iter().map(|p| p.name).collect();
    assert_eq!(emits, ["stdout", "stderr", "output", "exit", "state"]);
    let accepts: Vec<&str> = nodes::COMMAND_ACCEPTS.iter().map(|p| p.name).collect();
    assert_eq!(accepts, ["run", "cancel"]);
}

#[test]
fn the_table_helpers_build_what_they_say() {
    use super::{baseline, shape};
    let port = baseline::port("p", &["text/plain"], PortMode::Value, "d");
    assert_eq!((port.name, port.mode), ("p", PortMode::Value));
    assert!(!baseline::prop("a", PropType::Bool, "d").required);
    assert!(baseline::required("a", PropType::Bool, "d").required);
    let layout = baseline::layout("k", "s", &[], "{}");
    assert_eq!((layout.kind, layout.children), ("k", Children::Any));
    assert_eq!(nodes::port("q", &[], PortMode::Event, "d").name, "q");
    assert!(!shape::opt("o", shape::Ty::Str, "d").required);
    assert!(shape::req("r", shape::Ty::Str, "d").required);
}

#[test]
fn the_category_field_lists_every_category_and_reads_the_old_names() {
    let field = shape::COMMAND
        .iter()
        .find(|field| field.name == "category")
        .unwrap();
    let shape::Ty::Renamed(current, old) = field.ty else {
        unreachable!("category is renamed")
    };
    let names: Vec<_> = crate::host::CommandCategory::ALL
        .iter()
        .map(|category| category.as_str())
        .collect();
    assert_eq!(current, names.as_slice());
    let old_names: Vec<_> = crate::host::OldCategory::ALL
        .iter()
        .map(|category| category.as_str())
        .collect();
    assert_eq!(old, old_names.as_slice());
    let schema = Catalog::baseline().json_schema().to_string();
    assert!(
        !schema.contains("\"testing\""),
        "the schema teaches only today's names"
    );
}

#[test]
fn the_editing_primitives_are_inputs_and_documents_share_their_ports() {
    let catalog = Catalog::baseline();
    for kind in ["swatches", "segmented", "layer_list"] {
        let spec = catalog.get(kind).unwrap();
        assert!(INPUT_KINDS.contains(&kind) && spec.emit("click").is_none());
    }
    for kind in ["raster", "animation", "tile_grid", "lanes"] {
        let spec = catalog.get(kind).unwrap();
        assert!(INPUT_KINDS.contains(&kind) && spec.emit("click").is_none());
        for port in ["change", "save", "dirty", "can_undo", "can_redo"] {
            assert!(spec.emit(port).is_some(), "{kind} emits {port}");
        }
        for port in ["ops", "undo", "redo", "save"] {
            assert!(spec.accept(port).is_some(), "{kind} accepts {port}");
        }
        assert_eq!(spec.emit("save").unwrap().mode, PortMode::Event);
        assert_eq!(spec.accept("undo").unwrap().mimes, ["*/*"]);
    }
    let png = catalog.get("raster").unwrap().emit("save").unwrap();
    assert_eq!(png.mimes, ["image/png"]);
    let button = catalog.get("button").unwrap();
    assert!(button.accept("enabled").is_some() && button.prop("value").is_some());
    let guide = catalog.guide();
    assert!(guide.contains("# Editor documents"));
    assert!(guide.contains("- The root is a column."));
    for gone in [
        "pixel_canvas",
        "tile_map",
        "## timeline",
        "Visual editors are webviews",
    ] {
        assert!(!guide.contains(gone), "{gone}");
    }
}

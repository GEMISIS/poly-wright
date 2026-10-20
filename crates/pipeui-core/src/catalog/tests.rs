//! Tests for the catalog: the baseline is complete and well formed.

use std::collections::BTreeSet;

use super::*;
use crate::doc::{Sink, Source};
use crate::host::Storage;
use crate::mime::{Mime, MimePattern};
use crate::path::{ProjectPath, is_node_id};

/// Every kind in the plan's table, in order.
const PLAN_KINDS: [&str; 27] = [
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
        27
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
    assert!(guide.contains("accepts: none") && guide.contains("props: none"));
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
        assert!(guide.contains(mime), "{mime}");
    }
    for line in [
        "Use a webview only when no catalog element fits, and always include a \"note\" saying why.",
        "Style with the --pw-* variables.",
    ] {
        assert!(guide.contains(line), "{line}");
    }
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
        (Sink::Agent { label: None }, "send", 0),
        (Sink::Notify { title: None }, "send", 0),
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

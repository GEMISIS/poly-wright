//! `file`, `files` and `state` sources, the watcher, attached state.

use super::*;
use crate::host::{ChangeKind, FileChange, PortErrorKind};
use crate::wellknown::FileRef;

/// A read result of `text`.
fn read(node: &str, file: &str, text: Option<&str>) -> Input {
    Input::FileRead {
        node: node.to_owned(),
        path: path(file),
        result: Ok(text.map(|t| Arc::from(t.as_bytes()))),
    }
}

/// A change to `file`.
fn change(file: &str, kind: ChangeKind) -> FileChange {
    FileChange {
        path: path(file),
        kind,
    }
}

/// A file source with probes on every port.
fn file_graph(source: Value) -> Compiled {
    graph()
        .source("cfg", source)
        .element("out", &[])
        .edge("cfg.value", "out.value")
        .edge("cfg.exists", "out.exists")
        .edge("cfg.changed", "out.changed")
        .build()
}

#[test]
fn a_file_source_emits_its_content_and_rereads_on_change() {
    let (mut engine, _) = open(file_graph(json!({"kind": "file", "path": "cfg.json"})));
    let effects = engine.input(read("cfg", "cfg.json", Some("{\"a\":1}")));
    assert_eq!(json_at(&effects, "out.value"), vec![json!({"a": 1})]);
    assert_eq!(json_at(&effects, "out.exists"), vec![json!(true)]);
    assert_eq!(json_at(&effects, "out.changed"), Vec::<Value>::new());
    assert_eq!(states(&effects), vec![("cfg".to_owned(), NodeState::Ok)]);
    let effects = engine.input(Input::FilesChanged(vec![change(
        "cfg.json",
        ChangeKind::Modified,
    )]));
    assert_eq!(
        effects,
        vec![Effect::ReadFile {
            node: "cfg".to_owned(),
            path: path("cfg.json")
        }]
    );
    // Same content: nothing.
    assert_eq!(
        engine.input(read("cfg", "cfg.json", Some("{\"a\":1}"))),
        vec![]
    );
    engine.input(Input::FilesChanged(vec![change(
        "cfg.json",
        ChangeKind::Modified,
    )]));
    let effects = engine.input(read("cfg", "cfg.json", Some("{\"a\":2}")));
    assert_eq!(json_at(&effects, "out.value"), vec![json!({"a": 2})]);
    assert_eq!(
        json_at(&effects, "out.changed"),
        vec![json!({"path": "cfg.json", "change": "modified"})]
    );
    // Gone: no default, so only `exists` and `changed`.
    let gone = change(
        "cfg.json",
        ChangeKind::Renamed {
            from: path("cfg.json"),
        },
    );
    engine.input(Input::FilesChanged(vec![
        change("other.json", ChangeKind::Created),
        gone,
    ]));
    let effects = engine.input(read("cfg", "cfg.json", None));
    assert_eq!(json_at(&effects, "out.value"), Vec::<Value>::new());
    assert_eq!(json_at(&effects, "out.exists"), vec![json!(false)]);
    assert_eq!(
        json_at(&effects, "out.changed"),
        vec![json!({"path": "cfg.json", "change": "renamed"})]
    );
}

#[test]
fn a_missing_file_carries_the_default() {
    let source = json!({"kind": "file", "path": "notes.txt", "default": "empty"});
    let (mut engine, _) = open(file_graph(source));
    let effects = engine.input(read("cfg", "notes.txt", None));
    assert_eq!(text_at(&effects, "out.value"), "empty");
    let source = json!({"kind": "file", "path": "cfg.json", "default": {"region": "us"}});
    let (mut engine, _) = open(file_graph(source));
    let effects = engine.input(read("cfg", "cfg.json", None));
    assert_eq!(
        json_at(&effects, "out.value"),
        vec![json!({"region": "us"})]
    );
    let source =
        json!({"kind": "file", "path": "x.txt", "mime": "application/json", "default": "s"});
    let (mut engine, _) = open(file_graph(source));
    let effects = engine.input(read("cfg", "x.txt", None));
    assert_eq!(json_at(&effects, "out.value"), vec![json!("s")]);
}

#[test]
fn read_failures_show_on_the_node() {
    let (mut engine, _) = open(file_graph(json!({"kind": "file", "path": "cfg.json"})));
    let effects = engine.input(Input::FileRead {
        node: "cfg".to_owned(),
        path: path("cfg.json"),
        result: Err(PortError::new(PortErrorKind::Denied, "denied")),
    });
    assert_eq!(
        issues(&effects),
        vec![("cfg".to_owned(), Some("denied".to_owned()))]
    );
    assert_eq!(
        states(&effects),
        vec![("cfg".to_owned(), NodeState::Failed("denied".to_owned()))]
    );
    let effects = engine.input(read("cfg", "cfg.json", Some("{}")));
    assert_eq!(issues(&effects), vec![("cfg".to_owned(), None)]);
    // A read for a node that isn't a file source is ignored.
    assert_eq!(engine.input(read("out", "cfg.json", Some("{}"))), vec![]);
}

#[test]
fn a_files_source_lists_and_reports_changes() {
    let compiled = graph()
        .source("docs", json!({"kind": "files", "globs": ["docs/*.md"]}))
        .element("out", &[])
        .edge("docs.value", "out.value")
        .edge("docs.changed", "out.changed")
        .build();
    let (mut engine, _) = open(compiled);
    let file = FileRef {
        path: "docs/a.md".to_owned(),
        ..FileRef::default()
    };
    let effects = engine.input(Input::FilesListed {
        node: "docs".to_owned(),
        result: Ok(vec![file]),
    });
    assert_eq!(
        json_at(&effects, "out.value"),
        vec![json!({"files": [{"path": "docs/a.md"}]})]
    );
    let effects = engine.input(Input::FilesChanged(vec![
        change("docs/b.md", ChangeKind::Created),
        change("docs/c.md", ChangeKind::Removed),
        change("src/x.rs", ChangeKind::Modified),
        change(
            "notes/d.md",
            ChangeKind::Renamed {
                from: path("docs/d.md"),
            },
        ),
    ]));
    assert_eq!(
        json_at(&effects, "out.changed"),
        vec![json!({"files": [
            {"path": "docs/b.md", "change": "created"},
            {"path": "docs/c.md", "change": "removed"},
            {"path": "notes/d.md", "change": "renamed", "from": "docs/d.md"},
        ]})]
    );
    assert_eq!(
        asks(&effects),
        vec![Effect::ListFiles {
            node: "docs".to_owned(),
            globs: vec!["docs/*.md".to_owned()]
        }]
    );
    let error = PortError::new(PortErrorKind::Invalid, "bad glob");
    let effects = engine.input(Input::FilesListed {
        node: "docs".to_owned(),
        result: Err(error),
    });
    assert_eq!(
        issues(&effects),
        vec![("docs".to_owned(), Some("bad glob".to_owned()))]
    );
}

#[test]
fn a_state_source_emits_what_is_stored_else_its_initial() {
    let compiled = graph()
        .source("hist", json!({"kind": "state", "initial": []}))
        .source("bare", json!({"kind": "state"}))
        .element("out", &[])
        .edge("hist.value", "out.hist")
        .edge("bare.value", "out.bare")
        .build();
    let (mut engine, _) = open(compiled);
    let loaded = |node: &str, result| Input::StateLoaded {
        node: node.to_owned(),
        result,
    };
    let effects = engine.input(loaded("hist", Ok(None)));
    assert_eq!(json_at(&effects, "out.hist"), vec![json!([])]);
    let effects = engine.input(loaded("hist", Ok(Some(json!([1])))));
    assert_eq!(json_at(&effects, "out.hist"), vec![json!([1])]);
    assert_eq!(engine.input(loaded("bare", Ok(None))), vec![]);
    let effects = engine.input(loaded(
        "bare",
        Err(PortError::new(PortErrorKind::Io, "disk")),
    ));
    assert_eq!(
        issues(&effects),
        vec![("bare".to_owned(), Some("disk".to_owned()))]
    );
    // A load for a node that isn't a state source is ignored.
    assert_eq!(engine.input(loaded("out", Ok(Some(json!(1))))), vec![]);
}

/// A state source and sink attached to `deploy.config.json`.
fn attached() -> Compiled {
    graph()
        .source(
            "last",
            json!({"kind": "state", "attach": "deploy.config.json", "initial": {}}),
        )
        .sink(
            "save",
            json!({"kind": "state", "key": "last", "attach": "deploy.config.json"}),
        )
        .element("input", &[("value", PortMode::Value)])
        .element("out", &[])
        .edge("last.value", "out.value")
        .edge("input.value", "save.set")
        .build()
}

#[test]
fn attached_state_follows_a_rename() {
    let (mut engine, _) = open(attached());
    let moved = change(
        "prod.config.json",
        ChangeKind::Renamed {
            from: path("deploy.config.json"),
        },
    );
    let effects = engine.input(Input::FilesChanged(vec![moved]));
    let watch = |node: &str| Effect::Watch {
        node: node.to_owned(),
        globs: vec!["prod.config.json".to_owned()],
    };
    assert_eq!(
        effects,
        vec![
            Effect::Unwatch {
                node: "last".to_owned()
            },
            watch("last"),
            Effect::Unwatch {
                node: "save".to_owned()
            },
            watch("save"),
            Effect::RenameState {
                from: path("deploy.config.json"),
                to: path("prod.config.json")
            },
        ]
    );
    // Saves now go under the new path, and reach the source.
    let effects = engine.input(element("input", "value", json!({"stack": "a"})));
    let key = StateKey {
        panel: "panel".to_owned(),
        key: "last".to_owned(),
        attach: Some(path("prod.config.json")),
        storage: crate::host::Storage::Local,
    };
    assert_eq!(
        asks(&effects),
        vec![Effect::SaveState {
            key,
            value: json!({"stack": "a"})
        }]
    );
    assert_eq!(json_at(&effects, "out.value"), vec![json!({"stack": "a"})]);
    // A rename of some other file moves nothing.
    let other = change(
        "b.json",
        ChangeKind::Renamed {
            from: path("a.json"),
        },
    );
    assert_eq!(engine.input(Input::FilesChanged(vec![other])), vec![]);
}

#[test]
fn attached_state_is_orphaned_on_delete_and_adopted_on_return() {
    let (mut engine, _) = open(attached());
    let effects = engine.input(Input::FilesChanged(vec![change(
        "deploy.config.json",
        ChangeKind::Removed,
    )]));
    assert_eq!(
        states(&effects),
        vec![
            ("last".to_owned(), NodeState::Orphaned),
            ("save".to_owned(), NodeState::Orphaned),
        ]
    );
    assert_eq!(issues(&effects).len(), 2);
    let effects = engine.input(Input::FilesChanged(vec![change(
        "deploy.config.json",
        ChangeKind::Created,
    )]));
    assert_eq!(
        states(&effects),
        vec![
            ("last".to_owned(), NodeState::Idle),
            ("save".to_owned(), NodeState::Idle)
        ]
    );
    assert_eq!(
        issues(&effects),
        vec![("last".to_owned(), None), ("save".to_owned(), None)]
    );
    // A modification of a file whose state isn't orphaned changes nothing.
    let effects = engine.input(Input::FilesChanged(vec![change(
        "deploy.config.json",
        ChangeKind::Modified,
    )]));
    assert_eq!(effects, vec![]);
}

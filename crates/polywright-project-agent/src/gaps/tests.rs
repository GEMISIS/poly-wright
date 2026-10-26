use serde_json::json;

use super::*;

/// What a game's review checks: an enemy and a level, an artist that makes
/// enemies, a level file and a sprite sheet, and two jobs that need panels.
fn subjects() -> Subjects {
    Subjects {
        kinds: vec![
            "enemy".to_string(),
            "level".to_string(),
            "spell".to_string(),
        ],
        agents: vec!["artist".to_string()],
        files: vec![
            "src/level.js".to_string(),
            "art/sheet.png".to_string(),
            "art/other.png".to_string(),
            "art/other.png".to_string(),
        ],
        jobs: vec![
            ("tune-enemy".to_string(), vec!["artist".to_string()]),
            ("lay-out-level".to_string(), vec!["mapper".to_string()]),
        ],
    }
}

#[test]
fn every_kind_agent_file_and_job_without_a_place_is_a_gap() {
    let docs = vec![
        json!({
            "id": "enemies",
            "edits": ["enemy"],
            "sinks": {
                "make": {"kind": "dispatch", "agent": "artist"},
                "save": {"kind": "item_update", "of": "level"},
                "open": {"kind": "open"}
            },
            "sources": {"sheet": {"kind": "file", "path": "art/sheet.png"}}
        }),
        json!({"pipeui": 1}),
    ];
    let covers = BTreeMap::from([
        ("enemies".to_string(), vec!["tune-enemy".to_string()]),
        ("gone".to_string(), vec!["lay-out-level".to_string()]),
    ]);
    assert_eq!(
        gaps(&subjects(), &docs, &covers),
        [
            "The kind spell is edited in no panel.",
            "The agent mapper can be started from no panel.",
            "The file art/other.png is editable in no panel.",
            "The job lay-out-level has no panel: gone was planned for it, but not added.",
        ]
    );
    assert!(gaps(&Subjects::default(), &[], &BTreeMap::new()).is_empty());
}

#[test]
fn only_a_job_no_panel_was_planned_for_goes_back_to_the_planner() {
    // One job has a panel, one a panel planned that wasn't added: neither
    // goes back, so there is no round.
    let mut covers = BTreeMap::from([
        ("enemies".to_string(), vec!["tune-enemy".to_string()]),
        ("gone".to_string(), vec!["lay-out-level".to_string()]),
    ]);
    assert!(unplanned(&subjects(), &covers).is_empty());
    covers.remove("gone");
    assert_eq!(
        unplanned(&subjects(), &covers),
        ["The job lay-out-level needs a panel and has none."]
    );
    // The gap says the same either way.
    let docs = vec![json!({"id": "enemies"})];
    assert!(
        gaps(&subjects(), &docs, &covers)
            .contains(&"The job lay-out-level needs a panel and has none.".to_string())
    );
}

#[test]
fn the_editor_edits_text_and_the_data_formats_as_text() {
    let registry = MimeRegistry::builtin();
    for path in [
        "src/main.rs",
        "README.md",
        "data/enemies.json",
        "Cargo.toml",
    ] {
        assert!(is_text(path, &registry), "{path}");
    }
    for path in ["art/sheet.png", "music/loop.ogg", "LICENSE"] {
        assert!(!is_text(path, &registry), "{path}");
    }
}

#[test]
fn a_file_the_slice_changed_in_several_pieces_and_a_source_file_need_no_panel() {
    // The live run's gap review said src/main.cpp was editable in no panel
    // three times: three code pieces changed it, and the registry knows no
    // .cpp, though the file is text PolyWright's editor edits.
    let root = tempfile::tempdir().unwrap();
    let put = |path: &str, bytes: &[u8]| {
        let file = root.path().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, bytes).unwrap();
    };
    put("src/main.cpp", b"int main() { return 0; }\n");
    put("art/blob.bin", &[0xff, 0xfe, 0x00, 0x81]);
    let planned = [
        "src/main.cpp",
        "art/blob.bin",
        "src/main.cpp",
        "art/gone.png",
        "README.md",
        "art/blob.bin",
    ];
    assert_eq!(
        needing_a_panel(root.path(), planned.map(str::to_string).to_vec()),
        ["art/blob.bin", "art/gone.png"]
    );
}

#[test]
fn which_jobs_a_panel_covers_is_kept_from_its_brief() {
    let mut covers = BTreeMap::from([("old".to_string(), vec!["a".to_string()])]);
    covered(
        &mut covers,
        &[
            json!({"id": "enemies", "jobs": ["tune-enemy", 3]}),
            json!({"id": "notes", "jobs": []}),
            json!({"jobs": ["orphan"]}),
        ],
    );
    assert_eq!(
        covers,
        BTreeMap::from([
            ("enemies".to_string(), vec!["tune-enemy".to_string()]),
            ("old".to_string(), vec!["a".to_string()]),
        ])
    );
}

#[test]
fn the_offer_names_what_was_added_and_asks_once() {
    let question = offer_question(&["the kind spell".to_string(), "the agent sfx".to_string()]);
    assert!(
        question.prompt.starts_with(
            "Since the panels were planned, the project gained the kind spell and the agent sfx."
        ),
        "{}",
        question.prompt
    );
    let labels: Vec<&str> = question.options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, ["Update the panels", "Not now"]);
    assert!(!question.allow_free_text);
    assert_eq!(plural_gaps(1), "1 gap");
    assert_eq!(plural_gaps(2), "2 gaps");
}

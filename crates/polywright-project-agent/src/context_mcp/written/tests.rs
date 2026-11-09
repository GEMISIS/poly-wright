//! A writer's answer passes only when it names a panel this run wrote, or
//! says honestly that it was not written.

use serde_json::json;

use polywright_backend::tools::LeftOut;

use super::{check_written, mark};

fn verdict(staged: &std::path::Path, answer: serde_json::Value) -> serde_json::Value {
    check_written(staged, &json!({"submission": answer.to_string()}))
}

#[test]
fn an_answer_passes_only_for_a_panel_written_in_this_run_or_one_said_unwritten() {
    let dir = tempfile::tempdir().unwrap();
    let staged = dir.path();
    let named = json!({"id": "sprites", "title": "Sprites"});
    // Never written: refused, saying what to do.
    let refused = verdict(staged, named.clone());
    assert_eq!(refused["ok"], false);
    let reason = refused["reason"].as_str().unwrap();
    assert!(reason.contains("not written in this run"), "{reason}");
    assert!(reason.contains("\"written\": false"), "{reason}");
    // Written: it passes.
    mark(staged, "sprites");
    assert_eq!(verdict(staged, named), json!({"ok": true}));
    // Said unwritten, with why: it passes; without why it is refused.
    let honest =
        json!({"id": "levels", "title": "Levels", "written": false, "why": "no level kind"});
    assert_eq!(verdict(staged, honest), json!({"ok": true}));
    let bare = verdict(
        staged,
        json!({"id": "levels", "written": false, "why": " "}),
    );
    assert!(
        bare["reason"].as_str().unwrap().contains("say why"),
        "{bare}"
    );
    // Not an answer naming a panel: refused.
    for answer in [
        json!("text"),
        json!({"id": "../x"}),
        json!({"title": "No id"}),
    ] {
        assert_eq!(verdict(staged, answer)["ok"], false);
    }
    assert_eq!(check_written(staged, &json!({}))["ok"], false);
}

#[test]
fn a_note_that_cannot_be_kept_is_only_logged() {
    let dir = tempfile::tempdir().unwrap();
    // The staged "folder" is a file: the note can't be written.
    let blocked = dir.path().join("file");
    std::fs::write(&blocked, "").unwrap();
    mark(&blocked, "sprites");
    let answer = json!({"id": "sprites", "title": "Sprites"});
    assert_eq!(verdict(&blocked, answer)["ok"], false);
}

#[test]
fn a_plan_s_reason_for_planning_nothing_and_its_writes_are_read_back_by_run() {
    let root = tempfile::tempdir().unwrap();
    let staged = polywright_context::stage::StagedRun::new(root.path(), "r1");
    let said = json!({"missing_kinds": ["level"], "why": "Levels need it."});
    let answer = super::no_plan(staged.dir(), &said).unwrap();
    assert_eq!(answer["noted"], true);
    assert_eq!(
        super::no_plan_of(root.path(), "r1"),
        Some(super::NoPlan {
            missing_kinds: vec!["level".to_string()],
            why: "Levels need it.".to_string(),
        })
    );
    assert_eq!(super::no_plan_of(root.path(), "r2"), None);
    mark(staged.dir(), "levels");
    assert!(super::was_written(root.path(), "r1", "levels"));
    assert!(!super::was_written(root.path(), "r1", "other"));
    assert!(!super::was_written(root.path(), "r1", "../levels"));
    // A reason that can't be kept is only logged.
    let blocked = root.path().join("file");
    std::fs::write(&blocked, "").unwrap();
    assert_eq!(super::no_plan(&blocked, &said).unwrap()["noted"], true);
}

#[test]
fn what_a_panel_leaves_out_is_kept_on_the_desk_when_its_answer_passes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let run = polywright_context::stage::StagedRun::new(root, "task_1");
    let staged = run.dir();
    assert!(super::left_out_of(root, "task_1").is_empty());
    mark(staged, "sprites");
    let said = json!({
        "id": "sprites",
        "title": "Sprites",
        "left_out": [
            {"what": " type ", "why": " the sprite kind has no type field "},
            {"what": " ", "why": "blank"},
            "a plain line",
            " ",
            {"panel": "elsewhere", "what": "mood", "why": "its panel is named by its file"},
        ],
    });
    assert_eq!(verdict(staged, said), json!({"ok": true}));
    // Refused answers keep nothing; nor does an answer that says nothing.
    let refused = json!({"id": "levels", "title": "Levels", "left_out": ["a map"]});
    assert_eq!(verdict(staged, refused)["ok"], false);
    mark(staged, "music");
    let quiet = json!({"id": "music", "title": "Music", "left_out": "not a list"});
    assert_eq!(verdict(staged, quiet), json!({"ok": true}));
    assert_eq!(
        super::left_out_of(root, "task_1"),
        [
            LeftOut::Entry {
                panel: Some("sprites".to_string()),
                what: "type".to_string(),
                why: "the sprite kind has no type field".to_string(),
            },
            LeftOut::Plain("sprites: a plain line".to_string()),
            LeftOut::Entry {
                panel: Some("sprites".to_string()),
                what: "mood".to_string(),
                why: "its panel is named by its file".to_string(),
            },
        ]
    );
    // A desk the note can't be kept on: only logged, and the answer passes.
    let blocked = root.join("file");
    std::fs::write(&blocked, "").unwrap();
    let honest = json!({"id": "maps", "written": false, "why": "no kind", "left_out": ["a map"]});
    assert_eq!(verdict(&blocked, honest), json!({"ok": true}));
}

#[test]
fn a_missing_kind_that_is_no_kind_id_is_refused_saying_the_id_to_give() {
    let root = tempfile::tempdir().unwrap();
    let staged = polywright_context::stage::StagedRun::new(root.path(), "r1");
    // Live run B2's plan stage, word for word.
    let said = json!({"missing_kinds": ["enemy (fields: name, hit points)"], "why": "No enemies."});
    let refused = super::no_plan(staged.dir(), &said).unwrap_err().to_string();
    assert!(
        refused.contains("\"enemy (fields: name, hit points)\" (say \"enemy\")"),
        "{refused}"
    );
    assert!(refused.contains("in why"), "{refused}");
    assert_eq!(super::no_plan_of(root.path(), "r1"), None, "nothing kept");
}

#[test]
fn what_a_plan_stage_named_is_read_back_as_kind_ids() {
    use super::kind_id_of;
    assert_eq!(kind_id_of("enemy (fields: name, hit points)"), "enemy");
    assert_eq!(kind_id_of("Tile Set kind"), "tile_set");
    assert_eq!(kind_id_of("  Level  "), "level");
    assert_eq!(kind_id_of("sound-effect_bank: sounds"), "sound-effect_bank");
    assert_eq!(kind_id_of("kind"), "kind");
    assert_eq!(kind_id_of("(none)"), "");
    // Kept before it was refused, as an older run kept it: read as ids,
    // each once, none empty.
    let root = tempfile::tempdir().unwrap();
    let staged = polywright_context::stage::StagedRun::new(root.path(), "r1");
    std::fs::create_dir_all(staged.dir()).unwrap();
    let kept =
        json!({"missing_kinds": ["enemy (fields: name, hit points)", "Enemy", "(x)"], "why": "w"});
    std::fs::write(staged.dir().join("no_plan.json"), kept.to_string()).unwrap();
    let said = super::no_plan_of(root.path(), "r1").unwrap();
    assert_eq!(said.missing_kinds, ["enemy"]);
    // A reason that doesn't read is none.
    std::fs::write(staged.dir().join("no_plan.json"), "not json").unwrap();
    assert_eq!(super::no_plan_of(root.path(), "r1"), None);
}

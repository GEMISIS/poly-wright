//! A writer's answer passes only when it names a panel this run wrote, or
//! says honestly that it was not written.

use serde_json::json;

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

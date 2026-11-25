//! A piece written as a run's answer, staged in its copy to land.

use super::*;

/// A slot named `name` that takes `accepts`.
fn slot(name: &str, accepts: &[&str]) -> PartSlot {
    toml::from_str(&format!("name = \"{name}\"\naccepts = {accepts:?}\n")).unwrap()
}

#[test]
fn an_answer_is_kept_as_the_first_type_its_piece_names() {
    assert_eq!(
        mime_for(&slot("map", &["application/json"])),
        "application/json"
    );
    assert_eq!(
        mime_for(&slot("script", &["text/*", "text/markdown"])),
        "text/markdown"
    );
    assert_eq!(mime_for(&slot("notes", &["text/*"])), "text/plain");
    assert_eq!(
        mime_for(&slot("data", &["application/*"])),
        "application/json"
    );
    assert_eq!(mime_for(&slot("any", &["*/*"])), "text/plain");
    assert_eq!(mime_for(&slot("none", &[])), "text/plain");
}

#[test]
fn a_code_fence_around_the_whole_answer_is_taken_off() {
    assert_eq!(unfenced("  {\"a\": 1}\n"), "{\"a\": 1}");
    assert_eq!(unfenced("```json\n{\"a\": 1}\n```"), "{\"a\": 1}");
    assert_eq!(unfenced("```\n# Title\n\nText.\n```\n"), "# Title\n\nText.");
    // A fence inside the text is the text's own.
    assert_eq!(unfenced("Run:\n```\nmake\n```"), "Run:\n```\nmake\n```");
    // An open fence with nothing after its first line is kept as it is.
    assert_eq!(unfenced("```json```"), "```json```");
}

#[test]
fn an_answer_is_written_into_the_copy_and_read_back_from_there() {
    let copy = tempfile::tempdir().unwrap();
    let map = slot("map", &["application/json"]);
    let output = stage(copy.path(), ("answer", &map), "```json\n{\"w\": 3}\n```").unwrap();
    assert_eq!(
        output,
        RunOutput {
            name: "answer".to_owned(),
            path: format!("{ANSWERED}/map"),
            mime: "application/json".to_owned(),
            sha256: None,
            size: Some(8),
            part: false,
        }
    );
    assert_eq!(
        staged(copy.path(), &output),
        Some(Ok(b"{\"w\": 3}".to_vec()))
    );
    // A file the run handed back is fetched, not read from the copy.
    let fetched = RunOutput {
        path: "map.json".to_owned(),
        ..output.clone()
    };
    assert_eq!(staged(copy.path(), &fetched), None);
    // Gone from the copy, it says so.
    {
        let _cleared = Cleared(copy.path());
    }
    assert!(!copy.path().join(ANSWERED).exists());
    let gone = staged(copy.path(), &output).unwrap().unwrap_err();
    assert!(
        gone.starts_with("PolyWright couldn't read the run's answer: "),
        "{gone}"
    );
}

#[test]
fn an_empty_answer_or_one_that_can_t_be_written_lands_nothing_and_says_why() {
    let copy = tempfile::tempdir().unwrap();
    let script = slot("script", &["text/markdown"]);
    assert_eq!(
        stage(copy.path(), ("answer", &script), "  \n"),
        Err("The run's answer was empty, so nothing was written for its script piece.".to_owned())
    );
    // A file where its folder would go.
    std::fs::write(copy.path().join(ANSWERED), "in the way").unwrap();
    let refused = stage(copy.path(), ("answer", &script), "Text.").unwrap_err();
    assert!(
        refused.starts_with("PolyWright couldn't write the run's answer for its script piece: "),
        "{refused}"
    );
}

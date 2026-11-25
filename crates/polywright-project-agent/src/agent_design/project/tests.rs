//! An agent that makes no piece, hooked up by PolyWright itself.

use polywright_core::hookup::SavedAgent;

use super::*;
use crate::agent_design::tests::{asking, studio};

#[test]
fn an_agent_asked_for_by_its_purpose_is_named_from_its_first_words() {
    assert_eq!(
        name_of("review the levels for dead ends, and report"),
        "Review the levels for"
    );
    assert_eq!(
        name_of("  fix: the player's jump  "),
        "Fix the player's jump"
    );
    assert_eq!(name_of("..."), "Project agent");
    assert_eq!(name_of("élan d'or"), "Élan d'or");
}

#[test]
fn its_id_is_its_name_in_kebab_case_numbered_past_any_it_would_take() {
    let none = |_: &str| false;
    assert_eq!(id_of("Review the levels", &none), "review-the-levels");
    assert_eq!(id_of("Élan d'or", &none), "lan-d-or");
    assert_eq!(id_of("!!", &none), "project-agent");
    // At most 40 characters, whole words.
    let long = "Check every single level of the game for problems today";
    let id = id_of(long, &none);
    assert_eq!(id, "check-every-single-level-of-the-game");
    assert!(id.len() <= MAX_ID_CHARS);
    // A word too long to fit ends it.
    assert_eq!(id_of(&"a".repeat(50), &none), "project-agent");
    let taken = |id: &str| ["reviewer", "reviewer-2"].contains(&id);
    assert_eq!(id_of("Reviewer", &taken), "reviewer-3");
}

#[test]
fn its_instructions_are_its_purpose_and_its_focus() {
    assert_eq!(instructions(" Read it. ", None), "Read it.");
    assert_eq!(instructions("Read it.", Some("  ")), "Read it.");
    assert_eq!(
        instructions("Read it.", Some(" the levels ")),
        "Read it.\n\nWhat its work centres on: the levels"
    );
}

#[test]
fn a_reader_and_an_editor_are_hookups_of_the_text_and_code_blocks_for_the_whole_project() {
    let (catalog, registry) = studio();
    let mut asked = asking(&[]);
    asked.purpose = "Review the levels. Report each dead end.".to_owned();
    asked.focus = Some("the first world".to_owned());
    asked.read_only = true;
    let named = ("level-reviewer", "Level reviewer");
    let read = made(&asked, Work::Reads, named, (&catalog, &registry));
    let hookup = &read.hookup;
    assert_eq!(hookup.blueprint, "polywright-make-text");
    assert_eq!(hookup.for_kind, None);
    assert_eq!(hookup.description, "Review the levels.");
    assert_eq!(
        hookup.with[INSTRUCTIONS],
        InputValue::Text(
            "Review the levels. Report each dead end.\n\nWhat its work centres on: the first world"
                .to_owned()
        )
    );
    assert_eq!((hookup.inputs.len(), hookup.outputs.len()), (0, 0));
    assert_eq!(read.manifest, None);
    // It only reads, and reads and makes no piece.
    assert!(read.shown.read_only);
    assert_eq!(read.shown.id, "level-reviewer");
    assert_eq!(
        (read.shown.consumes.len(), read.shown.produces.len()),
        (0, 0)
    );
    // Saved, it reads back as itself.
    let text = hookup.to_toml();
    assert_eq!(
        SavedAgent::parse(&text),
        Ok(SavedAgent::Hooked(hookup.clone()))
    );
    // One that changes files is the code block's, and doesn't only read.
    asked.read_only = false;
    let edit = made(&asked, Work::Edits, named, (&catalog, &registry));
    assert_eq!(edit.hookup.blueprint, "polywright-make-code");
    assert!(!edit.shown.read_only);
}

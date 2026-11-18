//! What a task is handed to copy from.

use polywright_backend::tools::DispatchArgs;
use polywright_core::store::StateStore;

use super::*;
use crate::tests::kinds::*;
use crate::tests::support::*;

/// A dispatch of `specialist` that copies `copy` and names no other item.
fn copying(specialist: &str, copy: &[&str]) -> DispatchArgs {
    DispatchArgs {
        copy: copy.iter().map(|key| (*key).to_owned()).collect(),
        ..handing(specialist, &[], None)
    }
}

/// The story, with its storyboard artist saved.
fn unit() -> Unit {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.store.inner.save_specialist(&artist()).unwrap();
    rig.unit()
}

#[test]
fn copied_items_are_described_in_a_context_of_their_own_with_their_files() {
    let unit = unit();
    let copy = tempfile::tempdir().unwrap();
    let service = &unit.service;
    // A task that copies nothing is handed nothing.
    let none = handing("storyboard-artist", &["shot/opening"], None);
    let handed = service.hand_copied(&none, &artist_graph(), copy.path());
    assert!(handed.context.is_none() && handed.attachments.is_empty());
    // Each item copied is described, with its files; one with no record
    // is said so, and what names no item is passed over.
    let args = copying(
        "storyboard-artist",
        &["character/mira", "shot/gone", "not a key"],
    );
    let handed = service.hand_copied(&args, &artist_graph(), copy.path());
    let (name, text) = handed.context.unwrap();
    assert_eq!(name, COPIED);
    assert!(
        text.starts_with("Copied for this task: what to place where the task says"),
        "{text}"
    );
    assert!(text.contains("\n- character/mira"), "{text}");
    assert!(text.contains("art/mira.png"), "{text}");
    assert!(text.contains("shot/gone, which has no record"), "{text}");
    assert!(!text.contains("not a key"), "{text}");
    assert_eq!(handed.attachments.len(), 1);
}

#[test]
fn a_copy_is_refused_for_what_is_no_item_and_for_an_agent_that_places_none() {
    let unit = unit();
    let service = &unit.service;
    // The artist works on items: it is handed Mira to copy from.
    let fine = copying("storyboard-artist", &["character/mira"]);
    assert_eq!(service.items_problem(&fine), None);
    assert_eq!(
        service.items_problem(&handing("storyboard-artist", &[], None)),
        None
    );
    let gone = copying("storyboard-artist", &["character/zed"]);
    assert_eq!(
        service.items_problem(&gone).unwrap(),
        "There is no item character/zed in this project to copy."
    );
    let unnamed = copying("storyboard-artist", &["zed"]);
    assert!(
        service
            .items_problem(&unnamed)
            .unwrap()
            .contains("doesn't name an item")
    );
    // An item that can't be read is said so, never passed over.
    unit.rig.store.fail.set("load_item");
    let unread = service.items_problem(&fine).unwrap();
    assert!(
        unread.contains("couldn't read the item character/mira"),
        "{unread}"
    );
    unit.rig.store.fail.clear("load_item");
    // The item writer is built in to place copies.
    let writer = copying(polywright_agents::ITEM_WRITER_ID, &["character/mira"]);
    assert_eq!(service.items_problem(&writer), None);
    // The coder works on no items, and has nothing to place a copy with;
    // nor has a project agent that reads and makes none.
    let coder = copying("coder", &["character/mira"]);
    let why = service.items_problem(&coder).unwrap();
    assert!(
        why.starts_with("The coder specialist works on no items"),
        "{why}"
    );
    assert!(why.contains("copy_item"), "{why}");
    assert!(why.contains("(item-writer)"), "{why}");
    let mut idle = artist();
    idle.id = "idler".to_owned();
    idle.consumes.clear();
    idle.produces.clear();
    unit.rig.store.inner.save_specialist(&idle).unwrap();
    let idler = copying("idler", &["character/mira"]);
    assert!(service.items_problem(&idler).is_some());
}

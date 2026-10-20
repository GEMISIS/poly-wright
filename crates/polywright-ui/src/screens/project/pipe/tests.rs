use pipeui_core::payload::ContentHash;

use super::*;

#[test]
fn a_problem_names_its_node_by_its_pointer() {
    for (pointer, node) in [
        ("/sources/src/globs", "src"),
        ("/transforms/sum", "sum"),
        ("/commands/jest/argv/0", "jest"),
        ("/sinks/save", "save"),
        ("/ui/children/0", ""),
        ("/commands", ""),
        ("", ""),
    ] {
        assert_eq!(node_of(pointer), node, "{pointer}");
    }
}

#[test]
fn panels_live_in_their_storage_s_folder() {
    assert_eq!(folder(PanelStorage::Committed, "a"), ".polywright/panels/a");
    assert_eq!(
        folder(PanelStorage::Local, "a"),
        ".polywright/local/panels/a"
    );
}

#[test]
fn pictures_are_keyed_by_path_or_content() {
    assert_eq!(image_key(&ImageKey::Path("a.png".to_owned())), "path:a.png");
    assert_eq!(
        image_key(&ImageKey::Hash(ContentHash(255))),
        "hash:00000000000000ff"
    );
}

#[test]
fn every_node_state_reads_in_words() {
    assert_eq!(
        state_text(&NodeState::Idle),
        ("idle".to_owned(), Tone::Neutral)
    );
    assert_eq!(
        state_text(&NodeState::Failed("exit 1".to_owned())),
        ("failed: exit 1".to_owned(), Tone::Danger)
    );
}

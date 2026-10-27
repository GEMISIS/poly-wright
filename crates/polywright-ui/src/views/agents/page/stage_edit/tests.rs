//! A stage's tools for its switches: which it may be given, and each in
//! plain words.

use super::*;
use crate::tests::fixtures::VIDEO_GRAPH;
use crate::views::agents::flow::stages;

#[test]
fn every_tool_has_words_and_an_unknown_one_says_its_name() {
    for tool in TOOLS {
        assert!(!tool_words(tool).starts_with("Use "), "{tool}");
    }
    assert_eq!(tool_words("bash"), "Run commands (asks you each time)");
    assert_eq!(tool_words("ask_user_choice"), "Ask you to choose");
    assert_eq!(tool_words("ask_user_text"), "Ask you a question");
    assert_eq!(tool_words("ask_user_confirm"), "Ask you to confirm");
    assert_eq!(tool_words("web_fetch"), "Use web_fetch");
}

#[test]
fn a_working_stage_may_have_the_built_in_tools_and_any_it_names() {
    let mut brief = stages(&VIDEO_GRAPH.parse().unwrap()).remove(0);
    brief.tools.push("ask_user_text".to_string());
    let offered = offered(&brief, false);
    assert_eq!(offered.len(), TOOLS.len() + 1);
    assert_eq!(offered[0], ("read_file".to_string(), true));
    assert_eq!(offered[3], ("write_file".to_string(), false));
    assert_eq!(offered[TOOLS.len()], ("ask_user_text".to_string(), true));
    assert_eq!(
        super::offered(&brief, true),
        vec![],
        "a media stage has none"
    );
    let generate = stages(&VIDEO_GRAPH.parse().unwrap()).remove(1);
    assert_eq!(
        super::offered(&generate, false),
        vec![],
        "nor an output one"
    );
}

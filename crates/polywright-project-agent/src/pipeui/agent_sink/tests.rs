use super::*;

#[test]
fn a_change_request_is_framed_apart_from_a_question() {
    assert_eq!(
        sink_text(
            AgentMode::Ask,
            "App Preview",
            "app-preview",
            "tell",
            "Why grey?"
        ),
        "[panel \"App Preview\" · tell] Why grey?"
    );
    assert_eq!(
        sink_text(
            AgentMode::Change,
            "App Preview",
            "app-preview",
            "apply",
            "title: Calc"
        ),
        "[change request from panel \"App Preview\" (app-preview) · apply] title: Calc"
    );
}

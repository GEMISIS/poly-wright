//! `/panel TEXT` asks the panel builder for a panel in the user's words.

use super::*;
use crate::chat::input::parse;
use crate::chat::state::{ChatState, Plan};

/// What a plan sends, and what it says.
fn sent(plan: Plan) -> (Vec<Command>, String) {
    match plan {
        Plan::SendAll { commands, said, .. } => (commands, said),
        Plan::Say(said) => (Vec::new(), said),
        other => panic!("{other:?}"),
    }
}

#[test]
fn panel_needs_its_words_and_sends_them_to_the_panel_builder() {
    let mut state = ChatState::default();
    assert_eq!(
        sent(state.plan(parse("/panel"))),
        (Vec::new(), PANEL_USAGE.to_owned())
    );
    let start = Command::Panel(PanelCommand::Build {
        request: "a place to tune the game".to_owned(),
        panel: None,
    });
    assert_eq!(
        sent(state.plan(parse("/panel  a place to tune the game "))),
        (vec![start], STARTING.to_owned())
    );
}

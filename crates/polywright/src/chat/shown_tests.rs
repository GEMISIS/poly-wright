//! `/decide` and the list it acts on.

use super::*;

fn undecided(kind: &str, name: &str, pieces: &[&str]) -> UndecidedKind {
    UndecidedKind {
        kind: kind.to_string(),
        name: name.to_string(),
        pieces: pieces.iter().map(ToString::to_string).collect(),
        panels: vec![kind.to_string()],
    }
}

fn beat() -> UndecidedKind {
    undecided("beat", "Beat", &["screenplay", "summary"])
}

#[test]
fn the_kinds_are_printed_when_they_change_and_only_then() {
    let mut state = Undecided::default();
    assert_eq!(state.apply(Vec::new()), "");
    let printed = state.apply(vec![beat()]);
    assert_eq!(
        printed,
        format!("{UNDECIDED}\n  Beat (beat): screenplay, summary\n{DECIDE_HOW}\n")
    );
    assert_eq!(state.apply(vec![beat()]), "", "the same list again");
    assert_eq!(state.apply(Vec::new()), "", "nothing left says nothing");
}

#[test]
fn decide_sends_the_kind_named_by_id_or_name_or_the_only_one() {
    let mut state = Undecided::default();
    assert_eq!(state.decide(""), Act::Say(NOTHING_TO_DECIDE.to_string()));
    assert_eq!(
        state.decide("beat"),
        Act::Say(NOTHING_TO_DECIDE.to_string())
    );
    state.apply(vec![beat()]);
    let sent = Act::Send(
        vec![Command::DecideKind("beat".to_string())],
        "Choosing how 2 pieces of Beat are shown.\n".to_string(),
    );
    assert_eq!(state.decide(""), sent);
    assert_eq!(state.decide(" Beat "), sent);
    assert_eq!(state.decide("BEAT"), sent);

    // With several, the kind has to be named; an unknown one lists them.
    state.apply(vec![beat(), undecided("frame", "Frame", &["image"])]);
    let listed = Act::Say(format!(
        "{UNDECIDED}\n  Beat (beat): screenplay, summary\n  Frame (frame): image\n{DECIDE_HOW}\n"
    ));
    assert_eq!(state.decide(""), listed);
    assert_eq!(state.decide("scene"), listed);
    assert_eq!(
        state.decide("frame"),
        Act::Send(
            vec![Command::DecideKind("frame".to_string())],
            "Choosing how 1 piece of Frame is shown.\n".to_string(),
        )
    );
}

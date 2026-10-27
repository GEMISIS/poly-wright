//! A stage's details in words: its models, its limits, where it leads.

use super::*;
use crate::tests::fixtures::VIDEO_GRAPH;
use crate::views::agents::flow::stages;

fn brief() -> Stage {
    stages(&VIDEO_GRAPH.parse().unwrap()).remove(0)
}

#[test]
fn models_read_as_a_first_choice_and_its_fallbacks() {
    assert_eq!(models_words(&[]), "Your default model");
    assert_eq!(models_words(&["a".to_string()]), "a");
    let three = ["a", "b", "c"].map(str::to_string);
    assert_eq!(models_words(&three), "a, then b, then c if it can’t");
}

#[test]
fn limits_read_in_words_and_only_when_set() {
    let mut stage = brief();
    assert_eq!(
        limits_words(&stage).as_deref(),
        Some("Up to 30 turns · comes back at most 2 times")
    );
    (stage.turns, stage.revisits) = (Some(1), Some(1));
    assert_eq!(
        limits_words(&stage).as_deref(),
        Some("Up to 1 turn · comes back at most once")
    );
    stage.turns = None;
    assert_eq!(
        limits_words(&stage).as_deref(),
        Some("Comes back at most once")
    );
    stage.revisits = None;
    assert_eq!(limits_words(&stage), None);
}

#[test]
fn where_a_stage_leads_is_each_way_on_from_it() {
    let graph = VIDEO_GRAPH.parse().unwrap();
    let steps = crate::views::agents::flow::steps(&graph);
    assert_eq!(
        next_words(&brief(), &steps),
        [
            "Generate, once the brief is written",
            "Generate, if it runs out of turns"
        ]
    );
    let last = stages(&graph).remove(1);
    assert_eq!(next_words(&last, &steps), Vec::<String>::new());
}

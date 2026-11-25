//! A design's models by bare name: live run 8's Sound Designer named
//! `openrouter/openai/gpt-audio`.

use super::*;

#[test]
fn every_model_a_design_names_is_written_bare_and_listed_once() {
    let mut graph = json!({"stages": [
        {"name": "brief", "model": {"models": [{"model": "muse-spark-1.3"}]}},
        {"name": "generate", "model": {"effort": "medium", "models": [
            {"model": "openrouter/openai/gpt-audio"},
            {"provider": "openrouter", "model": "openai/gpt-audio-mini"},
            {"model": "gpt-audio"},
            {"model": "lyria-3.5", "provider": "google"},
            {"note": "no model named"},
        ]}},
        {"name": "deliver"},
        {"name": "again", "model": {"models": [{"model": "google/lyria-3.5"}]}},
    ]});
    let changed = bare_models(&mut graph);
    assert_eq!(
        changed,
        [
            (
                "openrouter/openai/gpt-audio".to_owned(),
                "gpt-audio".to_owned()
            ),
            (
                "openrouter/openai/gpt-audio-mini".to_owned(),
                "gpt-audio-mini".to_owned()
            ),
            ("google/lyria-3.5".to_owned(), "lyria-3.5".to_owned()),
        ]
    );
    assert_eq!(
        graph["stages"][1]["model"],
        json!({"effort": "medium", "models": [
            {"model": "gpt-audio"},
            {"model": "gpt-audio-mini"},
            {"model": "lyria-3.5"},
            {"note": "no model named"},
        ]})
    );
    // A bare name is left as it is; a graph without stages has nothing.
    assert_eq!(
        graph["stages"][0]["model"]["models"],
        json!([{"model": "muse-spark-1.3"}])
    );
    assert!(bare_models(&mut json!({})).is_empty());
    assert!(bare_models(&mut graph).is_empty());
}

#[test]
fn the_reason_says_which_names_were_made_bare() {
    assert_eq!(said(&[]), None);
    let changed = [
        (
            "openrouter/openai/gpt-audio".to_owned(),
            "gpt-audio".to_owned(),
        ),
        ("google/lyria-3.5".to_owned(), "lyria-3.5".to_owned()),
    ];
    assert_eq!(
        said(&changed).as_deref(),
        Some(
            "PolyWright named openrouter/openai/gpt-audio as gpt-audio and google/lyria-3.5 as \
             lyria-3.5 by bare name: Leviath picks the provider, in your order."
        )
    );
}

#[test]
fn a_graph_with_no_model_list_is_left_exactly_as_it_is() {
    // Every graph a task sends goes through it: one whose stage names its
    // model as a string, or has none, is not given a model of its own.
    let mut graph = json!({"stages": [
        {"name": "file", "tools": ["context_append"]},
        {"name": "plan", "model": "muse-spark-1.3"},
        {"name": "odd", "model": {"effort": "low"}},
    ]});
    let before = graph.clone();
    assert!(bare_models(&mut graph).is_empty());
    assert_eq!(graph, before);
    let mut nothing = Value::Null;
    assert!(bare_models(&mut nothing).is_empty());
    assert_eq!(nothing, Value::Null);
}

#[test]
fn names_are_joined_in_a_sentence() {
    assert_eq!(join(&["a"]), "a");
    assert_eq!(join(&["a", "b"]), "a and b");
    assert_eq!(join(&["a", "b", "c"]), "a, b and c");
}

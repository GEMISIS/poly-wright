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

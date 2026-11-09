use polywright_core::capability::roles::expand;
use polywright_core::capability::{ModelInfo, ProviderAuth, ProviderInfo};
use polywright_core::worker::Event;
use serde_json::json;

use super::*;
use crate::tests::support::*;

fn text(provider: &str, id: &str) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string()],
        output_types: vec!["text/*".to_string()],
        supports_tools: true,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

/// A unit whose task runner has `provider` set up, serving `models`.
fn unit(provider: &str, models: Vec<ModelInfo>) -> Unit {
    let rig = Rig::new(Vec::new());
    rig.backend.inner.on_models(Ok(models));
    let info = ProviderInfo {
        id: provider.to_string(),
        name: provider.to_string(),
        auth: ProviderAuth::ApiKey,
        configured: true,
    };
    rig.backend
        .inner
        .on_providers(Ok((vec![info], vec![provider.to_string()])));
    rig.unit()
}

/// A plan stage reviewed by a check stage, expanded.
fn reviewed() -> (Value, Vec<StageRole>) {
    let mut graph = json!({"stages": [
        {"name": "plan", "model_role": "open"},
        {"name": "check", "model_role": "review", "reviews": "plan"},
    ]});
    let roles = expand(&mut graph).expect("expands");
    (graph, roles)
}

fn heads(graph: &Value) -> String {
    graph["stages"][1]["model"]["models"][0]["model"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn notices(unit: &Unit) -> Vec<String> {
    unit.events()
        .into_iter()
        .filter_map(|event| match event {
            Event::Notice { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

#[test]
fn a_review_moves_off_the_family_its_author_runs_on() {
    // No Anthropic route: the plan runs on GPT, so the review's head moves
    // off OpenAI.
    let unit = unit(
        "openrouter",
        vec![
            text("openrouter", "openai/gpt-6.1-sol"),
            text("openrouter", "google/gemini-4-argon"),
        ],
    );
    let (mut graph, roles) = reviewed();
    unit.service.partition_reviews(&roles, &mut graph);
    assert_eq!(heads(&graph), "claude-opus-5.5");
    let listed = graph["stages"][1]["model"]["models"].as_array().cloned();
    let last = listed.and_then(|list| list.last().cloned());
    assert_eq!(last, Some(json!({"model": "gpt-6.1-terra"})));
    assert!(notices(&unit).is_empty());
}

#[test]
fn a_review_on_the_authors_family_is_said_once() {
    let unit = unit(
        "openai",
        vec![
            text("openai", "gpt-6.1-sol"),
            text("openai", "gpt-6.1-terra"),
        ],
    );
    let (mut graph, roles) = reviewed();
    unit.service.partition_reviews(&roles, &mut graph);
    assert_eq!(
        notices(&unit),
        [
            "Review of plan runs on the same model family as its author (openai): only that \
          family is connected. Connect another provider for an independent review."
        ]
    );
}

#[test]
fn a_graph_without_reviews_or_a_catalog_is_left_alone() {
    let unit = unit("openai", vec![text("openai", "gpt-6.1-sol")]);
    let (mut graph, roles) = reviewed();
    let before = graph.clone();
    unit.service.partition_reviews(&roles[..1], &mut graph);
    assert_eq!(graph, before);
    drop(unit);
    let rig = Rig::new(Vec::new());
    rig.backend
        .inner
        .on_models(Err(polywright_backend::BackendError::Transport(
            "reset".to_owned(),
        )));
    let unit = rig.unit();
    unit.service.partition_reviews(&roles, &mut graph);
    assert_eq!(graph, before);
}

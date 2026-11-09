use serde_json::json;

use super::*;
use crate::capability::roles::expand;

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

/// A plan stage on the open role, reviewed by a check stage.
fn graph() -> (Value, Vec<StageRole>) {
    let mut graph = json!({"stages": [
        {"name": "plan", "model_role": "open"},
        {"name": "check", "model_role": "review", "reviews": "plan"},
    ]});
    let roles = expand(&mut graph).expect("expands");
    (graph, roles)
}

fn order() -> Vec<String> {
    ["anthropic", "openai", "openrouter", "meta"]
        .map(String::from)
        .to_vec()
}

fn review(graph: &Value) -> Vec<String> {
    listed(&graph["stages"][1])
}

fn run(models: &[ModelInfo]) -> (Value, Vec<SameFamily>) {
    let (mut graph, roles) = graph();
    let order = order();
    let catalog = Catalog {
        models,
        providers: &[],
        order: &order,
    };
    let same = repartition(&mut graph, &roles, &[], &catalog);
    (graph, same)
}

fn families(names: &[String]) -> Vec<String> {
    names
        .iter()
        .map(|name| table().family_of(name).unwrap_or_default().to_string())
        .collect()
}

#[test]
fn with_anthropic_connected_the_review_puts_anthropic_last() {
    let (graph, same) = run(&[
        text("anthropic", "claude-opus-5.5"),
        text("openai", "gpt-6.1-sol"),
    ]);
    let names = review(&graph);
    assert_eq!(names[0], "gpt-6.1-sol");
    assert_eq!(names.last().map(String::as_str), Some("claude-opus-5.5"));
    assert!(same.is_empty());
}

#[test]
fn with_only_openai_connected_the_review_moves_openai_last() {
    // The declared head (Claude) is not served: the author runs on GPT, so
    // the review must not.
    let (graph, same) = run(&[
        text("openai", "gpt-6.1-sol"),
        text("openai", "gpt-6.1-terra"),
        off(text("anthropic", "claude-opus-5.5")),
    ]);
    let names = review(&graph);
    assert_eq!(names[0], "claude-opus-5.5");
    let openai: Vec<usize> = families(&names)
        .iter()
        .enumerate()
        .filter(|(_, family)| *family == "openai")
        .map(|(index, _)| index)
        .collect();
    assert_eq!(openai, vec![names.len() - 2, names.len() - 1]);
    // And only OpenAI is connected, so the review runs on it all the same.
    assert_eq!(
        same,
        vec![SameFamily {
            review: "check".to_string(),
            author: "plan".to_string(),
            family: "openai".to_string(),
        }]
    );
    assert!(same[0].notice().contains("Review of plan"));
    assert!(same[0].notice().contains("(openai)"));
}

fn off(mut model: ModelInfo) -> ModelInfo {
    model.configured = false;
    model
}

#[test]
fn with_only_meta_connected_the_user_is_told() {
    let (graph, same) = run(&[text("meta", "muse-wonder-1.0")]);
    assert_eq!(
        review(&graph).last().map(String::as_str),
        Some("muse-wonder-1.0")
    );
    assert_eq!(same.len(), 1);
    assert_eq!(same[0].family, "meta");
}

#[test]
fn a_gateway_route_is_judged_by_its_vendor() {
    let (graph, same) = run(&[
        text("openrouter", "openai/gpt-6.1-sol"),
        text("openrouter", "x-ai/grok-4.7"),
    ]);
    let names = review(&graph);
    assert_eq!(
        families(&names[names.len() - 2..]),
        vec!["openai", "openai"]
    );
    assert!(same.is_empty());
}

#[test]
fn nothing_served_leaves_the_review_as_expanded() {
    let (before, _) = graph();
    let (graph, same) = run(&[]);
    assert_eq!(graph, before);
    assert!(same.is_empty());
}

#[test]
fn a_model_the_user_asked_for_stays_at_the_head() {
    let (mut graph, roles) = graph();
    let mut models = graph["stages"][1]["model"]["models"]
        .as_array()
        .cloned()
        .expect("models");
    models.insert(0, json!("o3-pro"));
    graph["stages"][1]["model"]["models"] = Value::Array(models);
    let order = order();
    let served = [text("openai", "gpt-6.1-sol"), text("openai", "o3-pro")];
    let catalog = Catalog {
        models: &served,
        providers: &[],
        order: &order,
    };
    let same = repartition(&mut graph, &roles, &[], &catalog);
    assert_eq!(review(&graph)[0], "o3-pro");
    assert_eq!(same.len(), 1);
}

#[test]
fn a_review_the_user_chose_whole_is_left_alone() {
    let (mut graph, roles) = graph();
    graph["stages"][1]["model"]["models"] = json!([{"model": "o3-pro"}]);
    let before = graph.clone();
    let order = order();
    let served = [text("openai", "gpt-6.1-sol")];
    let catalog = Catalog {
        models: &served,
        providers: &[],
        order: &order,
    };
    assert!(repartition(&mut graph, &roles, &[], &catalog).is_empty());
    assert_eq!(graph, before);
}

#[test]
fn roles_that_name_nothing_to_partition_are_passed_over() {
    let (mut graph, _) = graph();
    let before = graph.clone();
    let order = order();
    let served = [text("openai", "gpt-6.1-sol")];
    let catalog = Catalog {
        models: &served,
        providers: &[],
        order: &order,
    };
    let review = |stage: &str, reviews: Option<&str>| StageRole {
        stage: stage.to_string(),
        role: Role::Review,
        reviews: reviews.map(String::from),
    };
    let roles = [
        StageRole {
            stage: "plan".to_string(),
            role: Role::Open,
            reviews: None,
        },
        review("check", None),
        review("check", Some("gone")),
        review("gone", Some("plan")),
    ];
    assert!(repartition(&mut graph, &roles, &[], &catalog).is_empty());
    assert_eq!(graph, before);
    let mut bare = json!({"stages": "none"});
    assert!(repartition(&mut bare, &roles, &[], &catalog).is_empty());
}

#[test]
fn the_effective_head_honours_what_the_stage_reads() {
    let (graph, _) = self::graph();
    let order = order();
    let mut seeing = text("openai", "gpt-6.1-sol");
    seeing.input_types.push("image/*".to_string());
    let served = [text("anthropic", "claude-opus-5.5"), seeing];
    let catalog = Catalog {
        models: &served,
        providers: &[],
        order: &order,
    };
    let looks = StageNeed {
        stage: "plan".to_string(),
        reads: vec!["image/png".to_string()],
        ..StageNeed::default()
    };
    let head = effective_head(&graph["stages"][0], &looks, &catalog).expect("served");
    assert_eq!(head.model, "gpt-6.1-sol");
    let mut moved = graph.clone();
    let roles = self::graph().1;
    repartition(&mut moved, &roles, &[looks], &catalog);
    assert_eq!(
        families(&review(&moved)).last().map(String::as_str),
        Some("openai")
    );
}

#[test]
fn the_route_the_order_puts_first_is_the_one_judged() {
    let one = Catalog {
        models: &[
            text("openrouter", "meta/muse-spark-1.3"),
            text("meta", "muse-spark-1.3"),
        ],
        providers: &[],
        order: &["meta".to_string(), "openrouter".to_string()],
    };
    let stage = json!({"model": {"models": [{"model": "muse-spark"}]}});
    let head = effective_head(&stage, &StageNeed::default(), &one).expect("served");
    assert_eq!(head.provider, "meta");
}

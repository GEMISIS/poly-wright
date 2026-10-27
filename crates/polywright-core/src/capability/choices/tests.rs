//! The models a stage can run on: every type it handles at once, purpose
//! honoured, text stages on any text model that takes their tools.

use leviath_core::mime::MimeRegistry;

use super::*;
use crate::capability::{ProviderAuth, ProviderInfo};

fn model(provider: &str, id: &str, inputs: &[&str], outputs: &[&str]) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: inputs.iter().map(|i| i.to_string()).collect(),
        output_types: outputs.iter().map(|o| o.to_string()).collect(),
        supports_tools: false,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

fn tools(model: ModelInfo) -> ModelInfo {
    ModelInfo {
        supports_tools: true,
        ..model
    }
}

fn unconnected(model: ModelInfo) -> ModelInfo {
    ModelInfo {
        configured: false,
        ..model
    }
}

fn snapshot(models: Vec<ModelInfo>) -> ModelSnapshot {
    let provider = |id: &str| ProviderInfo {
        id: id.to_string(),
        name: id.to_uppercase(),
        auth: ProviderAuth::ApiKey,
        configured: true,
    };
    ModelSnapshot {
        models,
        providers: vec![provider("meta"), provider("openai"), provider("google")],
        order: vec!["meta".to_string(), "openai".to_string()],
        unfit: Vec::new(),
        mime_rows: ModelSnapshot::rows_of(&MimeRegistry::builtin()),
    }
}

fn stage(reads: &[&str], writes: &[&str], tools: bool, purpose: Option<&str>) -> StageNeed {
    StageNeed {
        stage: "make".to_string(),
        reads: reads.iter().map(|r| r.to_string()).collect(),
        writes: writes.iter().map(|w| w.to_string()).collect(),
        tools,
        purpose: purpose.map(str::to_string),
        ..StageNeed::default()
    }
}

fn names(options: &[Candidate]) -> Vec<&str> {
    options.iter().map(|option| option.name.as_str()).collect()
}

fn catalog() -> Vec<ModelInfo> {
    vec![
        tools(model(
            "meta",
            "muse-spark-1.3",
            &["text/*", "image/*"],
            &["text/*"],
        )),
        unconnected(model(
            "openai",
            "sora-2",
            &["text/*", "image/*"],
            &["video/*"],
        )),
        model("google", "veo-3", &["text/*"], &["video/*"]),
        model("google", "lyria-3-pro", &["text/*"], &["audio/*"]),
        model("acme", "foley-gen-1", &["text/*"], &["audio/wav"]),
        tools(unconnected(model(
            "openai",
            "gpt-4o",
            &["text/*"],
            &["text/*"],
        ))),
        model("acme", "plain-text-1", &["text/*"], &["text/*"]),
        tools(model("other", "muse-spark-1.3", &["text/*"], &["text/*"])),
    ]
}

#[test]
fn a_media_stage_runs_only_on_a_model_that_handles_all_it_does() {
    let snap = snapshot(catalog());
    // Making video from a picture: Veo can't take the picture.
    let options = stage_options(&stage(&["image/*"], &["video/*"], false, None), &snap);
    assert_eq!(names(&options), ["sora-2"]);
    let sora = &options[0];
    assert!(!sora.configured);
    assert!(sora.reasons.contains(&"connect openai to use".to_string()));
    // Making it from words alone, either will do.
    let options = stage_options(&stage(&[], &["video/*"], false, None), &snap);
    assert_eq!(names(&options), ["veo-3", "sora-2"]);
}

#[test]
fn a_model_known_not_to_serve_the_purpose_is_never_offered() {
    let snap = snapshot(catalog());
    let options = stage_options(
        &stage(&[], &["audio/*"], false, Some("sound_effect")),
        &snap,
    );
    assert_eq!(names(&options), ["foley-gen-1"]);
    // The purpose is for what it makes, not what it reads.
    let options = stage_options(&stage(&["image/*"], &[], true, Some("sound_effect")), &snap);
    assert_eq!(names(&options), ["muse-spark-1.3"]);
    assert_eq!(options[0].route.provider, "meta", "named once, the best");
}

#[test]
fn a_type_unfit_in_one_answer_rules_the_model_out() {
    let mut models = catalog();
    // Lyria takes pictures too, but can't make sound effects.
    models[3].input_types.push("image/*".to_string());
    models[4].input_types.push("image/*".to_string());
    let snap = snapshot(models);
    let options = stage_options(
        &stage(&["image/*"], &["audio/*"], false, Some("sound_effect")),
        &snap,
    );
    assert_eq!(names(&options), ["foley-gen-1"]);
}

#[test]
fn a_text_stage_runs_on_any_text_model_that_takes_its_tools() {
    let snap = snapshot(catalog());
    let options = stage_options(&stage(&[], &[], true, None), &snap);
    assert_eq!(names(&options), ["muse-spark-1.3", "gpt-4o"]);
    assert_eq!(options[0].reasons, ["connected", "takes tools"]);
    assert_eq!(options[1].reasons, ["connect openai to use", "takes tools"]);
    // Without tools, a plain text model will do too.
    let options = stage_options(&stage(&[], &[], false, None), &snap);
    assert_eq!(
        names(&options),
        ["muse-spark-1.3", "plain-text-1", "gpt-4o"]
    );
    assert_eq!(options[1].reasons, ["connected"]);
}

#[test]
fn a_type_that_is_text_or_unknown_takes_no_model_of_its_own() {
    let snap = snapshot(catalog());
    let toml = stage(&["application/toml"], &[], false, None);
    assert_eq!(
        names(&stage_options(&toml, &snap)),
        ["muse-spark-1.3", "plain-text-1", "gpt-4o"]
    );
    let unknown = stage(&["application/x-nobody-knows"], &[], false, None);
    assert_eq!(stage_options(&unknown, &snap).len(), 3);
}

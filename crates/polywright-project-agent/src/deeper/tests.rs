use polywright_core::ConversationId;
use polywright_core::capability::{ModelInfo, ProviderAuth, ProviderInfo};
use polywright_core::settings::UserSettings;

use super::*;
use crate::tests::support::*;

/// Meta's provider id in Leviath.
const META: &str = "meta";
/// Meta's text model, last in the defined role's list.
const MUSE_SPARK: &str = "muse-spark-1.3";
/// Meta's deeper text model, last in the open role's list.
const MUSE_WONDER: &str = "muse-wonder-1.0";
/// The head of the open role's list.
const OPUS: &str = "claude-opus-5.5";

/// A text model of `provider`, set up, taking tools.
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

/// `provider`, set up, serving `models`.
fn serving(provider: &str, models: Vec<ModelInfo>) -> Snapshot {
    let info = ProviderInfo {
        id: provider.to_string(),
        name: provider.to_string(),
        auth: ProviderAuth::ApiKey,
        configured: true,
    };
    (models, vec![info], vec![provider.to_string()])
}

/// Meta, set up, serving Muse Spark and, when `wonder`, Muse Wonder.
fn muses(wonder: bool) -> Snapshot {
    let mut models = vec![text(META, MUSE_SPARK)];
    if wonder {
        models.push(text(META, MUSE_WONDER));
    }
    serving(META, models)
}

/// A rig whose task runner reports `snapshot` for setup interview selection.
fn rig(snapshot: Snapshot) -> Rig {
    let (models, providers, order) = snapshot;
    let rig = Rig::new(Vec::new());
    rig.backend.inner.on_models(Ok(models));
    rig.backend.inner.on_providers(Ok((providers, order)));
    rig
}

/// A conversation id for an interview.
fn talk(id: &str) -> ConversationId {
    ConversationId(id.to_string())
}

#[test]
fn the_setup_interview_runs_on_the_open_role_and_keeps_its_list() {
    let on = UserSettings::default();
    // Nothing read yet: the catalog is read once, then kept. Only Meta is
    // set up, so the open role's served model is Muse Wonder.
    let unit = rig(muses(true)).unit();
    let chosen = unit.service.interview_models(&talk("a"), &on);
    assert_eq!(chosen, vec![MUSE_WONDER.to_string()]);
    assert!(unit.service.cached_snapshot().is_some());
    // Chosen once per interview: it is kept for the interview even if the
    // catalog changes.
    assert_eq!(unit.service.interview_models(&talk("a"), &on), chosen);
    assert_eq!(unit.service.interview_models(&talk("b"), &on), chosen);
    // A model the user picked leads.
    let picked = UserSettings {
        model: "muse-spark-1.3-contributor".to_string(),
        ..on.clone()
    };
    assert_eq!(
        unit.service.interview_models(&talk("c"), &picked),
        vec![picked.model.clone(), MUSE_WONDER.to_string()]
    );
    drop(unit);
    // Muse Wonder not set up, without tools, or with too small a window:
    // the other roles' served models, Muse Spark.
    let (mut models, providers, order) = muses(false);
    models.push(ModelInfo {
        configured: false,
        ..text(META, MUSE_WONDER)
    });
    models.push(ModelInfo {
        supports_tools: false,
        ..text(META, MUSE_WONDER)
    });
    models.push(ModelInfo {
        context_window: Some(8_000),
        ..text(META, MUSE_WONDER)
    });
    let unit = rig((models, providers, order)).unit();
    assert_eq!(
        unit.service.interview_models(&talk("a"), &on),
        vec![MUSE_SPARK.to_string()]
    );
    drop(unit);
    // What the task runner offers can't be read: the open role's whole list.
    let rig = Rig::new(Vec::new());
    rig.backend
        .inner
        .on_models(Err(polywright_backend::BackendError::Transport(
            "reset".to_owned(),
        )))
        .on_models(Ok(vec![text(META, MUSE_WONDER)]));
    let unit = rig.unit();
    let raw = unit.service.interview_models(&talk("a"), &on);
    assert_eq!(raw.first().map(String::as_str), Some(OPUS));
    assert_eq!(raw.last().map(String::as_str), Some(MUSE_WONDER));
    // That list is not kept: once Leviath can be read, the interview's is.
    assert_eq!(
        unit.service.interview_models(&talk("a"), &on),
        vec![MUSE_WONDER.to_string()]
    );
}

#[test]
fn the_interview_degrades_with_what_is_connected() {
    let on = UserSettings::default();
    let head = |snapshot: Snapshot| {
        let unit = rig(snapshot).unit();
        unit.service.interview_models(&talk("a"), &on)
    };
    // Only OpenRouter: Anthropic's deepest model through it, then GPT.
    let openrouter = serving(
        "openrouter",
        vec![
            text("openrouter", "openai/gpt-6.1-sol"),
            text("openrouter", "anthropic/claude-opus-5.5"),
        ],
    );
    assert_eq!(head(openrouter), [OPUS, "gpt-6.1-sol"]);
    // Only an OpenAI subscription: its open-role models.
    let codex = serving(
        "codex",
        vec![text("codex", "gpt-6.1-terra"), text("codex", "gpt-6.1-sol")],
    );
    assert_eq!(head(codex), ["gpt-6.1-sol", "gpt-6.1-terra"]);
    // Only Meta: Muse Wonder.
    assert_eq!(head(muses(true)), [MUSE_WONDER]);
    // Nothing set up: the open role's whole list, for Leviath to say so.
    let none = head(serving("none", Vec::new()));
    assert_eq!(none.first().map(String::as_str), Some(OPUS));
}

#[test]
fn an_interview_turn_runs_on_the_chosen_models_and_asks_the_head_what_it_reads() {
    let unit = rig(muses(true)).unit();
    let creator = creator_of(&unit);
    let mut text_only = crate::context::request(
        &unit.service,
        creator,
        &[],
        polywright_backend::CancelToken::new(),
    );
    unit.service.interview(&talk("a"), &mut text_only);
    assert_eq!(text_only.model, MUSE_WONDER);
    assert_eq!(text_only.models, vec![MUSE_WONDER.to_string()]);
    assert!(text_only.input_types.is_empty());
    let mut with_media = crate::context::request(
        &unit.service,
        creator,
        &[],
        polywright_backend::CancelToken::new(),
    );
    with_media.input_types = vec!["image/*".to_string()];
    with_media.model = "another".to_string();
    unit.service.interview(&talk("b"), &mut with_media);
    assert_eq!(with_media.model, MUSE_WONDER);
    assert_eq!(with_media.input_types, vec!["text/*".to_string()]);
    // A turn already on the head keeps what it reads.
    let mut kept = crate::context::request(
        &unit.service,
        creator,
        &[],
        polywright_backend::CancelToken::new(),
    );
    kept.model = MUSE_WONDER.to_string();
    kept.input_types = vec!["image/*".to_string()];
    unit.service.interview(&talk("a"), &mut kept);
    assert_eq!(kept.input_types, vec!["image/*".to_string()]);
}

/// The Project Creator `unit` runs.
fn creator_of(unit: &Unit) -> &polywright_backend::AgentDefinition {
    unit.service
        .agent(polywright_core::conversation::ConversationKind::Creator(
            polywright_core::conversation::CreatorMode::NewProject,
        ))
}

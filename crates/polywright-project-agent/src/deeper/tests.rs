use polywright_core::ConversationId;
use polywright_core::capability::resolve::{META, MUSE_SPARK, MUSE_WONDER};
use polywright_core::capability::{ModelInfo, ProviderAuth, ProviderInfo};
use polywright_core::settings::UserSettings;

use super::*;
use crate::tests::support::*;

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

/// Meta, set up, serving Muse Spark and, when `wonder`, Muse Wonder.
fn muses(wonder: bool) -> Snapshot {
    let mut models = vec![text(META, MUSE_SPARK)];
    if wonder {
        models.push(text(META, MUSE_WONDER));
    }
    let meta = ProviderInfo {
        id: META.to_string(),
        name: "Meta".to_string(),
        auth: ProviderAuth::ApiKey,
        configured: true,
    };
    (models, vec![meta], vec![META.to_string()])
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
fn the_setup_interview_runs_on_wonder_when_able_and_keeps_it() {
    let on = UserSettings::default();
    // Nothing read yet: the catalog is read once, then kept.
    let unit = rig(muses(true)).unit();
    assert_eq!(unit.service.interview_model(&talk("a"), &on), MUSE_WONDER);
    assert!(unit.service.cached_snapshot().is_some());
    // Chosen once per interview: it is kept for the interview even if the
    // catalog changes.
    assert_eq!(unit.service.interview_model(&talk("a"), &on), MUSE_WONDER);
    assert_eq!(unit.service.interview_model(&talk("b"), &on), MUSE_WONDER);
    let chosen = UserSettings {
        model: "muse-spark-1.3-contributor".to_string(),
        ..on.clone()
    };
    assert_eq!(
        unit.service.interview_model(&talk("c"), &chosen),
        chosen.model
    );
    drop(unit);
    // Muse Wonder not set up, without tools, or with too small a window:
    // Muse Spark.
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
    assert_eq!(unit.service.interview_model(&talk("a"), &on), MUSE_SPARK);
    drop(unit);
    // What the task runner offers can't be read: Muse Spark.
    let rig = Rig::new(Vec::new());
    rig.backend
        .inner
        .on_models(Err(polywright_backend::BackendError::Transport(
            "reset".to_owned(),
        )));
    let unit = rig.unit();
    assert_eq!(unit.service.interview_model(&talk("a"), &on), MUSE_SPARK);
}

#[test]
fn an_interview_turn_runs_on_the_chosen_model_and_asks_it_what_it_reads() {
    let unit = rig(muses(true)).unit();
    let creator = unit
        .service
        .agent(polywright_core::conversation::ConversationKind::Creator(
            polywright_core::conversation::CreatorMode::NewProject,
        ));
    let mut text_only = crate::context::request(
        &unit.service,
        creator,
        &[],
        polywright_backend::CancelToken::new(),
    );
    unit.service.interview(&talk("a"), &mut text_only);
    assert_eq!(text_only.model, MUSE_WONDER);
    assert!(text_only.input_types.is_empty());
    let mut with_media = crate::context::request(
        &unit.service,
        creator,
        &[],
        polywright_backend::CancelToken::new(),
    );
    with_media.input_types = vec!["image/*".to_string()];
    unit.service.interview(&talk("b"), &mut with_media);
    assert_eq!(with_media.model, MUSE_WONDER);
    assert_eq!(with_media.input_types, vec!["text/*".to_string()]);
    drop(unit);
    // No Muse Wonder to be had: the turn is left as it was built.
    let unit = rig(muses(false)).unit();
    let mut plain = crate::context::request(
        &unit.service,
        creator_of(&unit),
        &[],
        polywright_backend::CancelToken::new(),
    );
    unit.service.interview(&talk("a"), &mut plain);
    assert_eq!(plain.model, MUSE_SPARK);
}

/// The Project Creator `unit` runs.
fn creator_of(unit: &Unit) -> &polywright_backend::AgentDefinition {
    unit.service
        .agent(polywright_core::conversation::ConversationKind::Creator(
            polywright_core::conversation::CreatorMode::NewProject,
        ))
}

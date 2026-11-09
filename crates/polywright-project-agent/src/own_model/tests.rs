use polywright_core::capability::{Direction, ModelInfo, ProviderAuth, ProviderInfo};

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

fn seeing(mut model: ModelInfo) -> ModelInfo {
    model.input_types.push("image/*".to_string());
    model
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(ToString::to_string).collect()
}

fn read(mime: &str) -> ContentNeed {
    ContentNeed {
        mime: mime.to_string(),
        direction: Direction::Read,
        why: String::new(),
        purpose: None,
    }
}

/// A unit whose task runner has `provider` set up, serving `models`, read
/// once so it is kept.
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
    let unit = rig.unit();
    unit.service.snapshot().expect("read");
    unit
}

#[test]
fn a_role_list_keeps_what_is_served_after_the_users_pick() {
    let models = [
        text("openai", "gpt-6.1-sol"),
        text("meta", "muse-wonder-1.0"),
    ];
    assert_eq!(
        role_models(Some("o3-pro"), Role::Open, Some(&models), false),
        names(&["o3-pro", "gpt-6.1-sol", "muse-wonder-1.0"])
    );
    // The user's pick is not named twice.
    assert_eq!(
        role_models(Some("gpt-6.1-sol"), Role::Open, Some(&models), false),
        names(&["gpt-6.1-sol", "muse-wonder-1.0"])
    );
    // No catalog read: the whole list.
    assert_eq!(
        role_models(None, Role::Fast, None, false),
        roles::table().names(Role::Fast)
    );
    // Nothing of any role served: the whole list too.
    let other = [text("local", "llama-5")];
    assert_eq!(
        role_models(None, Role::Vision, Some(&other), false),
        roles::table().names(Role::Vision)
    );
}

#[test]
fn a_browsing_turn_keeps_only_models_that_browse() {
    let mut small = text("anthropic", "claude-opus-5.5");
    small.context_window = Some(8_000);
    let models = [small, text("openai", "gpt-6.1-sol")];
    assert_eq!(
        role_models(None, Role::Open, Some(&models), true),
        names(&["gpt-6.1-sol"])
    );
}

#[test]
fn the_vision_list_keeps_only_models_that_see() {
    // gpt-6.1-sol is on the vision list but reads no pictures here; the
    // cross-role fallback brings none in that can't either.
    let models = [
        text("openai", "gpt-6.1-sol"),
        seeing(text("openai", "gpt-6.1-terra")),
    ];
    assert_eq!(
        role_models(None, Role::Vision, Some(&models), false),
        names(&["gpt-6.1-terra"])
    );
    let blind = [text("meta", "muse-wonder-1.0")];
    assert_eq!(
        role_models(None, Role::Vision, Some(&blind), false),
        roles::table().names(Role::Vision)
    );
    // A model that sees, on another role's list alone, stands in.
    let other = [seeing(text("anthropic", "claude-opus-5.5"))];
    assert_eq!(
        role_models(None, Role::Vision, Some(&other), false),
        names(&["claude-opus-5.5"])
    );
}

#[test]
fn the_chat_runs_on_the_chat_role_once_leviath_is_read() {
    let unit = unit("openai", vec![text("openai", "gpt-6.1-sol")]);
    let settings = UserSettings::default();
    assert_eq!(unit.service.chat_models(&settings), names(&["gpt-6.1-sol"]));
}

#[test]
fn a_turn_reads_leviath_when_nothing_was_read_yet() {
    let rig = Rig::new(Vec::new());
    rig.backend
        .inner
        .on_models(Ok(vec![text("openai", "gpt-6.1-sol")]));
    let unit = rig.unit();
    let settings = UserSettings::default();
    assert_eq!(unit.service.chat_models(&settings), names(&["gpt-6.1-sol"]));
    // Unreadable: the role's whole list.
    let rig = Rig::new(Vec::new());
    rig.backend
        .inner
        .on_models(Err(polywright_backend::BackendError::Transport(
            "reset".to_owned(),
        )));
    let unit = rig.unit();
    assert_eq!(
        unit.service.chat_models(&settings),
        roles::table().names(Role::Chat)
    );
}

#[test]
fn the_project_agent_says_what_its_own_model_can_and_cannot_do() {
    let unit = unit("openai", vec![seeing(text("openai", "gpt-6.1-sol"))]);
    let models = (*unit.service.cached_snapshot().expect("kept")).clone();
    let can = unit.service.own_words(&[read("image/png")], &models);
    assert!(
        can.starts_with("gpt-6.1-sol, which the Project Agent runs on, can "),
        "{can}"
    );
    let cannot = unit.service.own_words(&[read("video/mp4")], &models);
    assert!(
        cannot.starts_with("gpt-6.1-sol, which the Project Agent runs on, can't "),
        "{cannot}"
    );
    assert!(cannot.contains(NO_SPECIALIST_CAN), "{cannot}");
    // Nothing on its list served: named by its list's head, able to do
    // nothing beyond text.
    let none = (Vec::new(), Vec::new(), Vec::new());
    let unread = unit.service.own_words(&[read("image/png")], &none);
    assert!(
        unread.starts_with("gpt-6.1-sol, which the Project Agent runs on, can't "),
        "{unread}"
    );
}

#[test]
fn a_media_reader_runs_on_the_pick_then_the_vision_models_that_read_it() {
    let unit = unit(
        "openai",
        vec![
            seeing(text("openai", "gpt-6.1-sol")),
            text("openai", "gpt-6.1-terra"),
            seeing(text("openai", "gemini-4-argon")),
        ],
    );
    assert_eq!(
        unit.service
            .reader_models("gemini-4-argon".to_string(), &read("image/png")),
        names(&["gemini-4-argon", "gpt-6.1-sol"])
    );
}

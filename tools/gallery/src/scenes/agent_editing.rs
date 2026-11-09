//! Changing an agent on its page: the overview and the picked stage as
//! fields, a stage's models picked from those that fit, a change the
//! design check refused, the agent's kept versions, its whole definition
//! as JSON (and one that doesn't read), and Reset's confirmation.

use eframe::egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use polywright_core::Event;
use polywright_core::agent_page::{AgentPage, AgentPageEvent, StageChoices};
use polywright_core::agent_versions::{AgentChange, AgentVersion};
use polywright_core::capability::lookup::Candidate;
use polywright_core::capability::{ContentNeed, Direction, Fitness, ModelRoute};

use super::agent_page::{agents_page, listed, runs, video_maker};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// The scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("agent-editing", Launch::Project, editing),
        Scene::app("agent-editing-models", Launch::Project, models),
        Scene::app("agent-editing-refused", Launch::Project, refused),
        Scene::app("agent-versions", Launch::Project, versions),
        Scene::app("agent-definition", Launch::Project, definition),
        Scene::app(
            "agent-definition-broken",
            Launch::Project,
            definition_broken,
        ),
        Scene::app("agent-reset", Launch::Project, reset),
    ]
}

fn candidate(provider: &str, name: &str, configured: bool, reasons: &[&str]) -> Candidate {
    Candidate {
        route: ModelRoute {
            provider: provider.to_string(),
            model: name.to_string(),
        },
        name: name.to_string(),
        configured,
        fitness: Fitness::Unverified,
        reasons: reasons.iter().map(|reason| reason.to_string()).collect(),
    }
}

fn version(seq: u64, by: AgentChange, summary: &str, minutes_ago: u64) -> AgentVersion {
    AgentVersion {
        seq,
        at: fixtures::ago(minutes_ago).into(),
        by,
        summary: summary.to_string(),
    }
}

/// The video agent's page, with the models each stage can run on and its
/// kept versions.
fn page() -> AgentPage {
    AgentPage {
        specialist: video_maker(),
        built_in: false,
        summary: listed(),
        stages: vec![
            StageChoices {
                stage: "brief".to_string(),
                needs: Vec::new(),
                models: vec![
                    candidate("openai", "gpt-5", true, &["connected", "takes tools"]),
                    candidate(
                        "meta",
                        "muse-spark-1.3",
                        true,
                        &["connected", "takes tools"],
                    ),
                    candidate(
                        "anthropic",
                        "claude-sonnet-4.5",
                        false,
                        &["connect anthropic to use", "takes tools"],
                    ),
                ],
            },
            StageChoices {
                stage: "generate".to_string(),
                needs: vec![ContentNeed {
                    mime: "video/*".to_string(),
                    direction: Direction::Write,
                    why: "its generate stage makes it".to_string(),
                    purpose: Some("video".to_string()),
                }],
                models: vec![
                    candidate("openai", "sora-2", true, &["made for video", "connected"]),
                    candidate(
                        "openai",
                        "sora-2-pro",
                        true,
                        &["made for video", "connected"],
                    ),
                    candidate(
                        "google",
                        "veo-3",
                        false,
                        &["made for video", "connect google to use"],
                    ),
                ],
            },
        ],
        versions: vec![
            version(
                3,
                AgentChange::You,
                "Changed the brief stage's instructions",
                12,
            ),
            version(2, AgentChange::You, "Renamed it", 40),
            version(1, AgentChange::Designed, "", 60 * 24),
        ],
        installed: None,
        can_save: false,
        saved_as: None,
    }
}

/// The video agent's page, read, with its runs.
fn opened(stage: &mut Stage) {
    agents_page(stage);
    stage.click("Open Campaign video maker");
    stage.emit(Event::Tasks(runs()));
    stage.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(page()))));
    stage.settle();
    stage.harness.run_steps(16);
}

fn editing(stage: &mut Stage) {
    opened(stage);
    stage.click("Edit Campaign video maker");
    stage.type_into(
        Role::MultilineTextInput,
        "Instructions for the Brief stage",
        " Keep the brief under 150 words.",
    );
    stage.settle();
}

fn models(stage: &mut Stage) {
    opened(stage);
    stage.click("Edit Campaign video maker");
    if let Some(node) = stage.harness.query_all_by_label("Generate").next() {
        node.scroll_to_me();
    }
    stage.settle();
    stage.click("Generate");
    stage.settle();
    let add = "Add a model to the Generate stage";
    stage.harness.get_by_label(add).scroll_to_me();
    stage.settle();
    stage.click(add);
}

fn refused(stage: &mut Stage) {
    editing(stage);
    stage.click("Save changes");
    stage.emit(Event::AgentPage(AgentPageEvent::Refused {
        agent: "campaign-video-maker".to_string(),
        problems: vec![
            "The generate stage's models can't handle what it works with. sora-2 can: choose \
             it in the stage's models."
                .to_string(),
        ],
    }));
    stage.settle();
}

fn versions(stage: &mut Stage) {
    opened(stage);
    stage.harness.get_by_label("Version 1").scroll_to_me();
    stage.settle();
}

fn definition(stage: &mut Stage) {
    opened(stage);
    stage.click("Edit Campaign video maker");
    stage.click("Definition");
    stage.settle();
}

fn definition_broken(stage: &mut Stage) {
    definition(stage);
    let field = "The agent's definition";
    stage
        .harness
        .get_by_role_and_label(Role::MultilineTextInput, field)
        .focus();
    stage.harness.key_press(eframe::egui::Key::ArrowDown);
    stage.harness.key_press(eframe::egui::Key::ArrowDown);
    stage
        .harness
        .get_by_role_and_label(Role::MultilineTextInput, field)
        .type_text("  \"stray\",\n");
    stage.settle();
}

fn reset(stage: &mut Stage) {
    opened(stage);
    stage.click("Campaign video maker actions");
    stage.click("Reset to PolyWright's design…");
    stage.settle();
}

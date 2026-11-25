//! Agents installed in Leviath for every project: the Agents page with
//! their section, an installed agent's read-only page, and an installed
//! one removed.

use egui_kittest::kittest::Queryable;
use polywright_core::Event;
use polywright_core::agent_page::{AgentPage, AgentPageEvent};
use polywright_core::saved_agents::LeviathCopy;
use polywright_core::specialist::{AgentSummary, ProjectSpecialist};

use super::agent_page::{agents_page, listed, video_maker};
use super::{Launch, Scene};
use crate::stage::Stage;

/// The scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("agents-installed", Launch::Project, agents),
        Scene::app("agent-page-installed", Launch::Project, installed_page),
        Scene::app("agent-page-removed", Launch::Project, removed),
    ]
}

fn copy(name: &str, saved: bool) -> LeviathCopy {
    LeviathCopy {
        name: name.to_string(),
        digest: "4f1c9a0e2b7d".to_string(),
        version: "3".to_string(),
        saved,
    }
}

/// A brand-voice reviewer saved from another project.
fn reviewer() -> ProjectSpecialist {
    let graph = serde_json::json!({
        "entry": "read",
        "edges": [{"from": "read", "to": "report", "when": "always"}],
        "stages": [
            {"name": "read", "mode": "autonomous",
             "description": "Read the copy and the brand's voice guide.",
             "model": {"effort": "medium", "models": [{"model": "muse-spark-1.3"}]},
             "tools": ["read_file", "list_dir"]},
            {"name": "report", "mode": "output", "description": "Say what to change, line by line.",
             "model": {"models": [{"model": "muse-spark-1.3"}]}, "tools": []}
        ]
    });
    ProjectSpecialist {
        id: "brand-voice-reviewer".to_string(),
        name: "Brand voice reviewer".to_string(),
        description: "Reviews copy against the brand's voice guide and says what to change."
            .to_string(),
        read_only: true,
        focus: None,
        needs: Vec::new(),
        consumes: Vec::new(),
        produces: Vec::new(),
        model_reason: String::new(),
        graph,
        ..video_maker()
    }
}

/// The reviewer as the Agents page lists it.
fn reviewer_listed() -> AgentSummary {
    let agent = reviewer();
    AgentSummary {
        models_note: None,
        update: None,
        id: agent.id,
        name: agent.name,
        description: agent.description,
        built_in: false,
        read_only: true,
        needs: Vec::new(),
        route: None,
        status: None,
        stages: Vec::new(),
        installed: Some(copy("brand-voice-reviewer", true)),
    }
}

fn coder() -> AgentSummary {
    AgentSummary {
        models_note: None,
        update: None,
        id: "coder".to_string(),
        name: "Coder".to_string(),
        description: "Makes one code change with tests, on its own branch.".to_string(),
        built_in: true,
        read_only: false,
        installed: None,
        ..reviewer_listed()
    }
}

/// Scroll to `label` and let the page settle.
fn reveal(stage: &mut Stage, label: &str) {
    if let Some(node) = stage.harness.query_all_by_label(label).next() {
        node.scroll_to_me();
    }
    stage.settle();
}

fn agents(stage: &mut Stage) {
    agents_page(stage);
    stage.emit(Event::Agents(vec![listed(), reviewer_listed(), coder()]));
    stage.settle();
    reveal(stage, "Open Brand voice reviewer");
}

fn installed_page(stage: &mut Stage) {
    agents(stage);
    stage.click("Open Brand voice reviewer");
    let page = AgentPage {
        specialist: reviewer(),
        built_in: false,
        summary: reviewer_listed(),
        installed: Some(copy("brand-voice-reviewer", true)),
    };
    stage.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(page))));
    stage.settle();
    reveal(stage, "Remove brand-voice-reviewer from Leviath");
}

fn removed(stage: &mut Stage) {
    installed_page(stage);
    stage.emit(Event::AgentPage(AgentPageEvent::Removed {
        agent: "brand-voice-reviewer".to_string(),
    }));
    stage.settle();
}

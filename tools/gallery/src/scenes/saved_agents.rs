//! Agents installed in Leviath for every project: the Agents page with
//! their section, an installed agent's read-only page, and a project
//! agent's place in Leviath: offered, saved, its name taken, and an
//! installed one removed.

use egui_kittest::kittest::Queryable;
use polywright_core::Event;
use polywright_core::agent_page::{AgentPage, AgentPageEvent};
use polywright_core::saved_agents::{LeviathCopy, NameTaken};
use polywright_core::specialist::{AgentSummary, ProjectSpecialist};

use super::agent_page::{agents_page, listed, runs, video_maker};
use super::{Launch, Scene};
use crate::stage::Stage;

/// The scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("agents-installed", Launch::Project, agents),
        Scene::app("agent-page-installed", Launch::Project, installed_page),
        Scene::app("agent-page-save", Launch::Project, save),
        Scene::app("agent-page-saved", Launch::Project, saved),
        Scene::app("agent-page-name-taken", Launch::Project, taken),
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
        stages: Vec::new(),
        versions: Vec::new(),
        installed: Some(copy("brand-voice-reviewer", true)),
        can_save: false,
        saved_as: None,
    };
    stage.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(page))));
    stage.settle();
    reveal(stage, "Remove brand-voice-reviewer from Leviath");
}

/// The video agent's page, which can be saved into Leviath, as `page`
/// leaves it.
fn project_page(stage: &mut Stage, saved_as: Option<LeviathCopy>) {
    agents_page(stage);
    stage.click("Open Campaign video maker");
    stage.emit(Event::Tasks(runs()));
    let page = AgentPage {
        specialist: video_maker(),
        built_in: false,
        summary: listed(),
        stages: Vec::new(),
        versions: Vec::new(),
        installed: None,
        can_save: true,
        saved_as,
    };
    stage.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(page))));
    stage.settle();
}

fn save(stage: &mut Stage) {
    project_page(stage, None);
    reveal(stage, "Save to Leviath");
}

fn saved(stage: &mut Stage) {
    project_page(stage, Some(copy("campaign-video-maker", true)));
    reveal(stage, "Remove campaign-video-maker from Leviath");
}

fn taken(stage: &mut Stage) {
    project_page(stage, None);
    stage.emit(Event::AgentPage(AgentPageEvent::NameTaken {
        agent: "campaign-video-maker".to_string(),
        taken: NameTaken {
            name: "campaign-video-maker".to_string(),
            digest: "9b2e".to_string(),
            saved: false,
        },
    }));
    stage.settle();
    reveal(stage, "Save under this name");
}

fn removed(stage: &mut Stage) {
    installed_page(stage);
    stage.emit(Event::AgentPage(AgentPageEvent::Removed {
        agent: "brand-voice-reviewer".to_string(),
    }));
    stage.settle();
}

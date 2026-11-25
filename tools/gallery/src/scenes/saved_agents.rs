//! Agents for every project: the Agents page with their section, an
//! installed agent's read-only page, one removed, a preset saved from
//! another project with the kinds it can be used for here, and a project
//! agent's place in every project: offered, saved and changed since, and
//! its name taken.

use egui_kittest::kittest::Queryable;
use polywright_core::Event;
use polywright_core::agent_page::{AgentPage, AgentPageEvent, Fit, Share};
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
        Scene::app("agent-page-removed", Launch::Project, removed),
        Scene::app("agent-page-preset", Launch::Project, preset_page),
        Scene::app("agent-page-save", Launch::Project, save),
        Scene::app("agent-page-saved", Launch::Project, saved),
        Scene::app("agent-page-name-taken", Launch::Project, taken),
    ]
}

fn copy(name: &str, saved: bool) -> LeviathCopy {
    LeviathCopy {
        name: name.to_string(),
        digest: "4f1c9a0e2b7d".to_string(),
        version: "3".to_string(),
        saved,
        preset: false,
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
        share: None,
        fits: Vec::new(),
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

/// The reviewer as a preset saved from another project: one of
/// PolyWright's blocks with its instructions.
fn preset() -> LeviathCopy {
    LeviathCopy {
        preset: true,
        version: String::new(),
        ..copy("brand-voice-reviewer", true)
    }
}

/// A preset's page: where it comes from, and the kinds of this project it
/// can be used for, with what it lacks on the others.
fn preset_page(stage: &mut Stage) {
    agents(stage);
    stage.click("Open Brand voice reviewer");
    let summary = AgentSummary {
        installed: Some(preset()),
        ..reviewer_listed()
    };
    let lacks = |why: &str| vec![why.to_string()];
    let fits = vec![
        Fit {
            kind: Some("post".to_string()),
            problems: Vec::new(),
        },
        Fit {
            kind: Some("campaign".to_string()),
            problems: Vec::new(),
        },
        Fit {
            kind: Some("asset".to_string()),
            problems: lacks(
                "what it makes as `answer` landed on `notes` where it was made, and `asset` has no piece that takes it",
            ),
        },
    ];
    let page = AgentPage {
        specialist: reviewer(),
        built_in: false,
        summary,
        installed: Some(preset()),
        share: None,
        fits,
    };
    stage.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(page))));
    stage.settle();
    reveal(stage, "Use for campaign items");
}

/// The video agent's page, standing as `share` for every project.
fn project_page(stage: &mut Stage, share: Share) {
    agents_page(stage);
    stage.click("Open Campaign video maker");
    stage.emit(Event::Tasks(runs()));
    let page = AgentPage {
        specialist: video_maker(),
        built_in: false,
        summary: listed(),
        installed: None,
        share: Some(share),
        fits: Vec::new(),
    };
    stage.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(page))));
    stage.settle();
}

fn save(stage: &mut Stage) {
    let share = Share::Unsaved {
        name: "campaign-video-maker".to_string(),
    };
    project_page(stage, share);
    reveal(stage, "Save for every project");
}

fn saved(stage: &mut Stage) {
    let share = Share::Saved {
        copy: LeviathCopy {
            preset: true,
            ..copy("campaign-video-maker", true)
        },
        current: false,
    };
    project_page(stage, share);
    reveal(stage, "Remove campaign-video-maker from every project");
}

fn taken(stage: &mut Stage) {
    let share = Share::Unsaved {
        name: "campaign-video-maker".to_string(),
    };
    project_page(stage, share);
    stage.emit(Event::AgentPage(AgentPageEvent::NameTaken {
        agent: "campaign-video-maker".to_string(),
        taken: NameTaken {
            name: "campaign-video-maker".to_string(),
            digest: "9b2e".to_string(),
            saved: true,
        },
    }));
    stage.settle();
    reveal(stage, "Keep it");
}

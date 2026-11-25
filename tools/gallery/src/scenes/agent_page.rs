//! An agent's own page: a project agent opened from its card (its overview,
//! flow, first stage and runs), another stage picked in its flow, a
//! built-in agent's page, one on its way, and one that can't be read.

use polywright_core::agent_page::{AgentPage, AgentPageEvent};
use polywright_core::capability::{CapabilityStatus, ContentNeed, Direction, ModelRoute};
use polywright_core::kind::{KindId, KindRef};
use polywright_core::specialist::{AgentSummary, ProjectSpecialist, SPECIALIST_SCHEMA};
use polywright_core::task::TaskResult;
use polywright_core::{Event, TaskStatus};

use egui_kittest::kittest::Queryable as _;

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// The scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("agent-page", Launch::Project, page),
        Scene::app("agent-page-stage", Launch::Project, page_stage),
        Scene::app("agent-page-built-in", Launch::Project, built_in),
        Scene::app("agent-page-media-editor", Launch::Project, media_editor),
        Scene::app("agent-page-loading", Launch::Project, loading),
        Scene::app("agent-page-missing", Launch::Project, missing),
    ]
}

/// A campaign's video agent: it briefs the cut from the post and the
/// brand's references, then makes the video, with a way on if briefing
/// runs out of turns.
const GRAPH: &str = r#"{
  "description": "Brief the cut from the post and the brand, then make one vertical video.",
  "entry": "brief",
  "tool_permissions": {"read_file": "allow", "read_files": "allow", "list_dir": "allow",
                       "write_file": "deny", "edit_file": "deny", "shell": "deny"},
  "edges": [
    {"name": "to_generate", "from": "brief", "to": "generate",
     "gate": {"require_regions": ["brief"], "message": "Write the brief before generating."}},
    {"name": "generate_on_seed", "from": "brief", "to": "generate", "when": "max_iterations"}
  ],
  "stages": [
    {"name": "brief",
     "description": "Read the post's concept, the deal's facts and the brand references, and write the video brief.",
     "max_iterations": 30, "max_revisits": 2,
     "model": {"effort": "medium", "models": [{"model": "muse-spark-1.3"}]},
     "system_prompt": "You work for PolyWright on the Seattle to Hawaii deals campaign. Read the post's concept, caption and linked flight deal, and the brand references. Write a shot-by-shot brief to the brief region: the hook, two to four scenes, on-screen text, the call to action, 9:16 vertical, and a checklist. State only the deal facts the post links; never invent prices, dates or routes. You are done when the brief is written.",
     "tools": ["read_file", "read_files", "list_dir", "context_write", "context_append", "context_read"]},
    {"name": "generate", "description": "Make the one short vertical video from the brief.",
     "max_iterations": 3, "mode": "output", "require_output": true,
     "model": {"effort": "low", "models": [{"model": "sora-2"}, {"model": "sora-2-pro"}]},
     "system_prompt": "You work for PolyWright. Make exactly one short vertical video from the brief alone: 9:16, the hook up front, the on-screen text and call to action from the brief, the brand's look. Hand back the one video file.",
     "tools": ["submit_output"]}
  ]
}"#;

fn sora() -> ModelRoute {
    ModelRoute {
        provider: "openai".to_string(),
        model: "sora-2".to_string(),
    }
}

fn kind(kind: &str, slot: Option<&str>) -> KindRef {
    KindRef {
        kind: KindId::new(kind).expect("a kind id"),
        slot: slot.map(str::to_string),
    }
}

/// The video agent, made for the project.
pub(super) fn video_maker() -> ProjectSpecialist {
    ProjectSpecialist {
        schema: SPECIALIST_SCHEMA,
        id: "campaign-video-maker".to_string(),
        name: "Campaign video maker".to_string(),
        description: "Makes one short vertical video for a social post from its concept, \
                      caption and linked deal, in the brand's look. It never publishes."
            .to_string(),
        read_only: true,
        focus: Some("the campaign's short vertical videos for TikTok, Reels and Facebook".into()),
        needs: vec![ContentNeed {
            mime: "video/*".to_string(),
            direction: Direction::Write,
            why: "its generate stage makes it".to_string(),
            purpose: Some("video".to_string()),
        }],
        consumes: vec![
            kind("social_post", None),
            kind("brand_asset", Some("content")),
        ],
        produces: vec![kind("social_post", Some("video"))],
        regions: Vec::new(),
        route: None,
        model_reason: "Briefing reads text, pictures, video and PDF brand references with \
                       tools, so the defined role's models at medium effort; making the video takes a \
                       video model, so sora-2 first and sora-2-pro if it can't."
            .to_string(),
        graph: GRAPH.parse().expect("a JSON graph"),
        stages: Vec::new(),
        roles: Vec::new(),
        created_at: fixtures::ago(60 * 24).into(),
    }
}

/// The video agent as the Agents page lists it: ready on sora-2.
pub(super) fn listed() -> AgentSummary {
    let agent = video_maker();
    AgentSummary {
        models_note: None,
        update: None,
        id: agent.id,
        name: agent.name,
        description: agent.description,
        built_in: false,
        read_only: true,
        needs: agent.needs,
        route: Some(sora()),
        status: Some(CapabilityStatus::Available { route: sora() }),
        stages: Vec::new(),
        installed: None,
    }
}

/// Open the project on the Agents page, listing the video agent.
pub(super) fn agents_page(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    stage.harness.run_steps(16);
    stage.click("Agents");
    stage.emit(Event::Agents(vec![listed()]));
    stage.settle();
}

/// Two of the agent's runs: one done that cost $1.84, one still working.
pub(super) fn runs() -> Vec<polywright_core::task::TaskRecord> {
    let mut done = fixtures::task(
        "t1",
        "Make the Maui deal video",
        "campaign-video-maker",
        TaskStatus::Succeeded,
        90,
    );
    done.result = Some(TaskResult {
        cost_micros: Some(1_840_000),
        ..TaskResult::default()
    });
    let working = fixtures::task(
        "t2",
        "Make the Kauai weekend video",
        "campaign-video-maker",
        TaskStatus::Running { stage: None },
        4,
    );
    vec![done, working]
}

fn page(stage: &mut Stage) {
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
        can_save: false,
        saved_as: None,
    };
    stage.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(page))));
    stage.settle();
    stage.harness.run_steps(16);
}

fn page_stage(stage: &mut Stage) {
    page(stage);
    stage.click("Generate");
    stage.settle();
}

/// The built-in Coder, listed with the project's agent and opened from the
/// Agents page.
fn built_in(stage: &mut Stage) {
    agents_page(stage);
    let graph = serde_json::json!({
        "entry": "work",
        "tool_permissions": {"read_file": "allow", "write_file": "allow", "edit_file": "allow",
                             "shell": "ask"},
        "edges": [{"name": "report", "from": "work", "to": "report"},
                  {"name": "failed", "from": "work", "to": "report", "when": "error"}],
        "stages": [
            {"name": "work", "description": "Make the change, with tests.",
             "model": {"effort": "high", "models": [{"model": "muse-spark-1.3"}]},
             "max_iterations": 80,
             "system_prompt": "You work for PolyWright. Make the one change the task asks for, with tests, in your copy of the project.",
             "tools": ["read_file", "read_files", "list_dir", "write_file", "edit_file", "shell"]},
            {"name": "report", "mode": "output", "description": "Say what changed and why.",
             "model": {"effort": "low", "models": [{"model": "muse-spark-1.3"}]},
             "system_prompt": "Report what changed, file by file, and how it was tested.",
             "tools": ["submit_output"]}
        ]
    });
    let coder = ProjectSpecialist {
        id: "coder".to_string(),
        name: "Coder".to_string(),
        description: "Makes one code change with tests, on its own branch.".to_string(),
        read_only: false,
        focus: None,
        needs: Vec::new(),
        consumes: Vec::new(),
        produces: Vec::new(),
        model_reason: String::new(),
        graph,
        ..video_maker()
    };
    let summary = AgentSummary {
        models_note: None,
        update: None,
        id: "coder".to_string(),
        name: "Coder".to_string(),
        description: coder.description.clone(),
        built_in: true,
        read_only: false,
        needs: Vec::new(),
        route: None,
        status: None,
        stages: Vec::new(),
        installed: None,
    };
    stage.emit(Event::Agents(vec![listed(), summary.clone()]));
    stage.settle();
    // Its card is under the project's: brought into view before it opens.
    if let Some(node) = stage.harness.query_all_by_label("Open Coder").next() {
        node.scroll_to_me();
    }
    stage.settle();
    stage.click("Open Coder");
    let page = AgentPage {
        specialist: coder,
        built_in: true,
        summary,
        stages: Vec::new(),
        versions: Vec::new(),
        installed: None,
        can_save: false,
        saved_as: None,
    };
    stage.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(page))));
    stage.settle();
    stage.harness.run_steps(16);
}

fn loading(stage: &mut Stage) {
    agents_page(stage);
    stage.click("Open Campaign video maker");
}

fn missing(stage: &mut Stage) {
    agents_page(stage);
    stage.click("Open Campaign video maker");
    stage.emit(Event::AgentPage(AgentPageEvent::Refused {
        agent: "campaign-video-maker".to_string(),
        problems: vec![
            "There's no agent called \"campaign-video-maker\" in this project any more."
                .to_string(),
        ],
    }));
    stage.settle();
}

/// The Media editor's page: one stage whose models are picked for each
/// file, as its graph ships.
fn media_editor(stage: &mut Stage) {
    agents_page(stage);
    stage.emit(Event::Agents(vec![listed(), super::agents::media_editor()]));
    stage.settle();
    // Its card is the last: brought into view before it opens.
    if let Some(node) = stage
        .harness
        .query_all_by_label(super::agents::PICKED)
        .next()
    {
        node.scroll_to_me();
    }
    stage.settle();
    stage.click("Open Media editor");
    let graph = serde_json::json!({
        "entry": "edit",
        "tool_permissions": {"read_file": "deny", "write_file": "deny", "edit_file": "deny",
                             "shell": "deny"},
        "edges": [],
        "stages": [
            {"name": "edit",
             "description": "Change the attached file as the task asks, and hand the changed file back",
             "model": {"effort": "low", "models": [], "allow_user_default": false},
             "mode": "output", "max_iterations": 2,
             "system_prompt": "You are PolyWright's media editor. Change what the task asks and only that.",
             "tools": ["submit_output"]}
        ]
    });
    let summary = super::agents::media_editor();
    let editor = ProjectSpecialist {
        id: summary.id.clone(),
        name: summary.name.clone(),
        description: summary.description.clone(),
        read_only: false,
        focus: None,
        needs: Vec::new(),
        consumes: Vec::new(),
        produces: Vec::new(),
        model_reason: super::agents::PICKED.to_string(),
        graph,
        ..video_maker()
    };
    let page = AgentPage {
        specialist: editor,
        built_in: true,
        summary,
        stages: Vec::new(),
        versions: Vec::new(),
        installed: None,
        can_save: false,
        saved_as: None,
    };
    stage.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(page))));
    stage.settle();
    stage.harness.run_steps(16);
}

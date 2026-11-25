//! The agent creator and capability-aware models: the Agents page (full,
//! project specialists only built in, loading, failed), the "New
//! specialist" card in each state, and the model request card in each
//! state, from a quiet "available" line to a provider script under review.

use eframe::egui::accesskit::Role as A11y;
use egui_kittest::kittest::Queryable;
use polywright_core::capability::{
    CapabilityStatus, ConnectHow, ContentNeed, Direction, ModelInfo, ModelRoute, ProviderAuth,
    ProviderInfo, ProviderOffer, ScoutFinding,
};
use polywright_core::conversation::Role;
use polywright_core::specialist::{AgentSummary, ProjectSpecialist};
use polywright_core::{
    ActivityId, ActivityKind, CapabilityRequestId, Event, SpecialistProposalId, Subject,
};

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures::{self, text};
use crate::stage::Stage;

/// The scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("specialists-page", Launch::Project, page),
        Scene::app("specialists-page-empty", Launch::Project, page_empty),
        Scene::app(
            "specialists-page-media-editor",
            Launch::Project,
            page_media_editor,
        ),
        Scene::app(
            "specialists-page-many-panels",
            Launch::Project,
            page_many_panels,
        ),
        Scene::app("specialists-page-loading", Launch::Project, page_loading),
        Scene::app("specialists-page-error", Launch::Project, page_error),
        Scene::app("specialists-page-remove", Launch::Project, page_remove),
        Scene::app("specialists-proposal", Launch::Project, proposal),
        Scene::app(
            "specialists-proposal-issues",
            Launch::Project,
            proposal_issues,
        ),
        Scene::app(
            "specialists-proposal-accepting",
            Launch::Project,
            proposal_accepting,
        ),
        Scene::app(
            "specialists-proposal-decided",
            Launch::Project,
            proposal_decided,
        ),
        Scene::app("capability-available", Launch::Project, available),
        Scene::app("capability-connect", Launch::Project, connect),
        Scene::app("capability-checking", Launch::Project, checking),
        Scene::app("capability-sign-in", Launch::Project, sign_in_offer),
        Scene::app("capability-signing-in", Launch::Project, signing_in),
        Scene::app("capability-research", Launch::Project, research),
        Scene::app("capability-scouting", Launch::Project, scouting),
        Scene::app("capability-found", Launch::Project, found),
        Scene::app("capability-script", Launch::Project, script),
        Scene::app("capability-connected", Launch::Project, connected),
        Scene::app("capability-failed", Launch::Project, failed),
        Scene::app("capability-nothing-found", Launch::Project, nothing_found),
        Scene::app("capability-set-aside", Launch::Project, set_aside),
    ]
}

fn obj() -> ContentNeed {
    ContentNeed {
        purpose: None,
        mime: "model/obj".to_string(),
        direction: Direction::Read,
        why: "it reads the exported meshes".to_string(),
    }
}

fn route() -> ModelRoute {
    ModelRoute {
        provider: "openai".to_string(),
        model: "gpt-4o".to_string(),
    }
}

/// PolyWright's own specialists.
fn built_in() -> Vec<AgentSummary> {
    let agent = |id: &str, name: &str, description: &str, read_only: bool| AgentSummary {
        models_note: None,
        update: None,
        stages: Vec::new(),
        id: id.to_string(),
        name: name.to_string(),
        description: description.to_string(),
        built_in: true,
        read_only,
        needs: Vec::new(),
        route: None,
        status: None,
        installed: None,
    };
    vec![
        agent(
            "coder",
            "Coder",
            "Makes one code change with tests, on its own branch.",
            false,
        ),
        agent(
            "investigator",
            "Investigator",
            "Answers a question about the code from its files, with references.",
            true,
        ),
        agent(
            "scaffolder",
            "Project setup",
            "Creates a new project's starting setup, for any kind of project.",
            false,
        ),
        media_editor(),
    ]
}

/// What the Media editor's card says where a model would be.
pub(super) const PICKED: &str = "Picked for each file from the models you set up that take its \
    type in and give it back";

/// The Media editor, as the Agents page lists it: its models picked for
/// each file.
pub(super) fn media_editor() -> AgentSummary {
    AgentSummary {
        models_note: Some(PICKED.to_string()),
        update: None,
        stages: Vec::new(),
        id: "media-editor".to_string(),
        name: "Media editor".to_string(),
        description: "Changes one picture, sound or video in place and keeps the rest, an \
                      item's part included, as the task asks: give it the file (its path) and \
                      what to change. Making a part again from its item's fields is the work of \
                      the agent that makes it. It never makes a new file: the result lands over \
                      the file, kept in History so it can be undone."
            .to_string(),
        built_in: true,
        read_only: false,
        needs: Vec::new(),
        route: None,
        status: None,
        installed: None,
    }
}

/// Specialists made for Northstar.
fn made() -> Vec<AgentSummary> {
    vec![
        AgentSummary {
            models_note: None,
            update: None,
            stages: Vec::new(),
            id: "mesh-checker".to_string(),
            name: "Mesh checker".to_string(),
            description: "Checks exported 3D models for holes, flipped faces and stray \
                          vertices before a release."
                .to_string(),
            built_in: false,
            read_only: true,
            needs: vec![obj()],
            route: Some(route()),
            status: Some(CapabilityStatus::Available { route: route() }),
            installed: None,
        },
        AgentSummary {
            models_note: None,
            update: None,
            stages: Vec::new(),
            id: "thumbnailer".to_string(),
            name: "Thumbnail maker".to_string(),
            description: "Renders preview images for each plan template.".to_string(),
            built_in: false,
            read_only: false,
            needs: vec![ContentNeed {
                purpose: None,
                mime: "image/png".to_string(),
                direction: Direction::Write,
                why: String::new(),
            }],
            route: None,
            status: Some(CapabilityStatus::NeedsProvider { offer: offer() }),
            installed: None,
        },
    ]
}

/// Open the project and show the Agents page.
fn agents_page(stage: &mut Stage) {
    agents_page_with(stage, fixtures::workspace());
}

/// Open the project with `workspace`'s panels and show the Agents page,
/// with one click on its tab.
fn agents_page_with(stage: &mut Stage, workspace: polywright_core::workspace::WorkspaceManifest) {
    common::answer(
        stage,
        Startup {
            workspace,
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    stage.harness.run_steps(16);
    stage.click("Agents");
}

/// The Agents page in a project with twelve panels: the panels scroll in
/// their own room, and the tabs under them stay whole.
fn page_many_panels(stage: &mut Stage) {
    agents_page_with(stage, fixtures::many_panels());
    let mut list = built_in();
    list.extend(made());
    stage.emit(Event::Agents(list));
    stage.settle();
}

fn page(stage: &mut Stage) {
    agents_page(stage);
    let mut list = built_in();
    list.extend(made());
    stage.emit(Event::Agents(list));
    stage.settle();
}

/// The built-in agents with the Media editor's card in view.
fn page_media_editor(stage: &mut Stage) {
    agents_page(stage);
    stage.emit(Event::Agents(built_in()));
    stage.settle();
    // Down to the card's last line, so the whole card shows.
    if let Some(node) = stage.harness.query_all_by_label(PICKED).next() {
        node.scroll_to_me();
    }
    stage.settle();
}

fn page_empty(stage: &mut Stage) {
    agents_page(stage);
    stage.emit(Event::Agents(built_in()));
    stage.settle();
}

fn page_loading(stage: &mut Stage) {
    agents_page(stage);
}

fn page_error(stage: &mut Stage) {
    agents_page(stage);
    stage.emit(Event::Refused {
        subject: Subject::Settings,
        message: "The task runner isn’t answering, so the agents couldn’t be listed. Check \
                  that it’s running, then try again."
            .to_string(),
    });
    stage.settle();
}

fn page_remove(stage: &mut Stage) {
    page(stage);
    stage.click("Remove Mesh checker");
}

/// The conversation the cards follow.
fn opening(stage: &mut Stage) {
    let messages = vec![
        text(
            Role::User,
            "Before each release, check the exported meshes in assets/models for holes.",
            6,
        ),
        text(
            Role::Agent,
            "None of the specialists reads 3D models yet, so I asked the agent creator to \
             design one for Northstar. Here it is.",
            5,
        ),
    ];
    common::answer(
        stage,
        Startup {
            messages,
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
}

fn specialist() -> ProjectSpecialist {
    ProjectSpecialist {
        focus: None,
        schema: 1,
        id: "mesh-checker".to_string(),
        name: "Mesh checker".to_string(),
        description: "Checks exported 3D models for holes, flipped faces and stray vertices \
                      before a release."
            .to_string(),
        read_only: false,
        needs: vec![obj()],
        consumes: Vec::new(),
        produces: Vec::new(),
        regions: Vec::new(),
        model_reason: String::new(),
        route: Some(route()),
        graph: serde_json::json!({
            "entry": "inspect",
            "tool_permissions": {"read_file": "allow", "list_dir": "allow", "edit_file": "ask",
                                 "shell": "ask"},
            "stages": [
                {"name": "inspect", "tools": ["read_file", "list_dir", "context_write"]},
                {"name": "repair", "tools": ["edit_file", "shell", "submit_output"]}
            ]
        }),
        stages: Vec::new(),
        roles: Vec::new(),
        created_at: polywright_core::clock::Timestamp::now(),
    }
}

fn propose(stage: &mut Stage, issues: Vec<String>) {
    opening(stage);
    stage.emit(Event::SpecialistProposed {
        proposal: SpecialistProposalId("prop_mesh".to_string()),
        specialist: specialist(),
        issues,
    });
    stage.settle();
}

fn proposal(stage: &mut Stage) {
    propose(stage, Vec::new());
}

fn proposal_issues(stage: &mut Stage) {
    propose(
        stage,
        vec![
            "stage `repair`: edge to `report` names a stage that does not exist".to_string(),
            "region `meshes`: budget 70% leaves less than 10% for the conversation".to_string(),
        ],
    );
    stage.click("Details");
}

fn proposal_accepting(stage: &mut Stage) {
    propose(stage, Vec::new());
    stage.click("Accept Mesh checker");
}

fn proposal_decided(stage: &mut Stage) {
    propose(stage, Vec::new());
    stage.click("Accept Mesh checker");
    let mut list = built_in();
    list.extend(made());
    stage.emit(Event::Agents(list));
    stage.emit(Event::SpecialistProposed {
        proposal: SpecialistProposalId("prop_thumbs".to_string()),
        specialist: ProjectSpecialist {
            id: "thumbnailer".to_string(),
            name: "Thumbnail maker".to_string(),
            ..specialist()
        },
        issues: Vec::new(),
    });
    stage.settle();
    stage.click("Decline Thumbnail maker");
}

fn request() -> CapabilityRequestId {
    CapabilityRequestId("cap_mesh".to_string())
}

fn model(id: &str, name: &str) -> ModelInfo {
    ModelInfo {
        context_window: None,
        provider: "openai".to_string(),
        model: id.to_string(),
        display_name: Some(name.to_string()),
        input_types: vec!["model/obj".to_string()],
        output_types: vec!["text/plain".to_string()],
        supports_tools: true,
        configured: false,
        pricing: None,
    }
}

fn offer() -> ProviderOffer {
    ProviderOffer {
        provider: ProviderInfo {
            id: "openai".to_string(),
            name: "OpenAI".to_string(),
            auth: ProviderAuth::ApiKey,
            configured: false,
        },
        models: vec![model("gpt-4o", "GPT-4o"), model("gpt-4.1", "GPT-4.1")],
        how: ConnectHow::ApiKey {
            steps: Vec::new(),
            provider: "openai".to_string(),
            get_key_url: Some("https://platform.openai.com/api-keys".to_string()),
        },
    }
}

/// The conversation, then a model request in `status`.
fn need(stage: &mut Stage, status: CapabilityStatus) {
    opening(stage);
    stage.emit(Event::CapabilityNeeded {
        request: request(),
        for_what: "Mesh checker".to_string(),
        needs: vec![obj()],
        status,
        holds: None,
    });
    stage.settle();
}

fn available(stage: &mut Stage) {
    need(stage, CapabilityStatus::Available { route: route() });
}

fn connect(stage: &mut Stage) {
    need(stage, CapabilityStatus::NeedsProvider { offer: offer() });
}

/// Type `text` into the field named `name`.
fn type_into(stage: &mut Stage, name: &str, text: &str) {
    let field = stage
        .harness
        .get_by_role_and_label(A11y::PasswordInput, name);
    field.focus();
    field.type_text(text);
    stage.settle();
}

fn checking(stage: &mut Stage) {
    connect(stage);
    type_into(stage, "OpenAI key", "sk-proj-0123456789");
    stage.click("Connect OpenAI");
}

fn sign_in_offer(stage: &mut Stage) {
    let offer = ProviderOffer {
        provider: ProviderInfo {
            id: "codex".to_string(),
            name: "ChatGPT".to_string(),
            auth: ProviderAuth::SignIn,
            configured: false,
        },
        how: ConnectHow::SignIn {
            provider: "codex".to_string(),
        },
        ..offer()
    };
    need(stage, CapabilityStatus::NeedsProvider { offer });
}

fn signing_in(stage: &mut Stage) {
    sign_in_offer(stage);
    stage.emit(Event::CapabilitySignIn {
        request: request(),
        url: "http://localhost:1455/auth/callback".to_string(),
        code: None,
    });
    stage.settle();
}

fn research(stage: &mut Stage) {
    need(stage, CapabilityStatus::Unknown);
}

fn scouting(stage: &mut Stage) {
    research(stage);
    stage.click("Allow web research");
    stage.emit(Event::ScoutStarted { request: request() });
    stage.emit(Event::ActivityStarted {
        id: ActivityId(40),
        label: "Provider scout".to_string(),
        kind: ActivityKind::Agent,
        cancellable: true,
    });
    stage.emit(Event::ActivityUpdated {
        id: ActivityId(40),
        detail: "Reading openrouter.ai/models".to_string(),
    });
    stage.harness.run_steps(40);
}

fn found(stage: &mut Stage) {
    research(stage);
    stage.emit(Event::ScoutFinished {
        unconnected: None,
        request: request(),
        finding: Some(ScoutFinding {
            serves: Vec::new(),
            summary: "**OpenRouter** serves several models that take OBJ meshes as input, \
                      through one OpenAI-compatible endpoint. Its `mesh-vision` models handle \
                      files up to 20 MB."
                .to_string(),
            how: ConnectHow::Endpoint {
                name: "OpenRouter".to_string(),
                base_url: "https://openrouter.ai/api/v1".to_string(),
                models: vec![
                    "mesh-vision-large".to_string(),
                    "mesh-vision-mini".to_string(),
                ],
                needs_key: true,
            },
            sources: vec![
                "https://openrouter.ai/models?input=obj".to_string(),
                "https://openrouter.ai/docs/quickstart".to_string(),
            ],
        }),
    });
    stage.settle();
}

/// A provider script the scout found.
const SCRIPT: &str = r#"// Meshwise: an OBJ-aware model API, as a Leviath provider.
fn models() {
    ["meshwise-1", "meshwise-1-mini"]
}

fn request(ctx, body) {
    let url = ctx.base_url + "/v1/chat";
    let headers = #{
        "Authorization": "Bearer " + ctx.key,
        "Content-Type": "application/json",
    };
    let payload = #{
        model: body.model,
        messages: body.messages,
        attachments: body.files.filter(|f| f.mime == "model/obj"),
    };
    http_post(url, headers, payload)
}

fn response(raw) {
    #{ text: raw.output, usage: raw.usage }
}
"#;

fn script(stage: &mut Stage) {
    research(stage);
    stage.emit(Event::ScoutFinished {
        unconnected: None,
        request: request(),
        finding: Some(ScoutFinding {
            serves: Vec::new(),
            summary: "Meshwise reads OBJ files natively, but no gateway serves it, so this \
                      script connects its API directly."
                .to_string(),
            how: ConnectHow::Script {
                steps: Vec::new(),
                name: "Meshwise".to_string(),
                source: SCRIPT.to_string(),
                base_url: Some("https://api.meshwise.dev".to_string()),
                models: vec!["meshwise-1".to_string(), "meshwise-1-mini".to_string()],
                needs_key: true,
            },
            sources: vec!["https://meshwise.dev/docs/api".to_string()],
        }),
    });
    stage.settle();
}

fn connected(stage: &mut Stage) {
    checking(stage);
    stage.emit(Event::CapabilityResolved {
        request: request(),
        route: route(),
    });
    stage.emit(text_after(
        "Connected. I’ll hand the meshes to the Mesh checker now.",
    ));
    stage.settle();
}

/// The agent writing after a card.
fn text_after(words: &str) -> Event {
    Event::MessageAdded {
        conversation: fixtures::conv(),
        message: text(Role::Agent, words, 0),
    }
}

fn failed(stage: &mut Stage) {
    checking(stage);
    stage.emit(Event::Refused {
        subject: Subject::Capability(request()),
        message: "OpenAI didn’t accept that key. Check that it’s complete and still active, \
                  then try again."
            .to_string(),
    });
    stage.settle();
}

fn nothing_found(stage: &mut Stage) {
    research(stage);
    stage.emit(Event::ScoutFinished {
        unconnected: None,
        request: request(),
        finding: None,
    });
    stage.settle();
}

fn set_aside(stage: &mut Stage) {
    research(stage);
    stage.click("Not now");
    stage.emit(text_after(
        "Understood. The Mesh checker will wait until a model can read the meshes.",
    ));
    stage.settle();
}

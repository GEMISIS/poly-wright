//! The Agents page and the "New specialist" card of an agent set up for the
//! user's OK.

use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::capability::{
    CapabilityStatus, ConnectHow, ContentNeed, Direction, ModelRoute, ProviderAuth, ProviderInfo,
    ProviderOffer,
};
use polywright_core::conversation::{ConversationKind, Role as Who};
use polywright_core::manifest::ProjectManifest;
use polywright_core::specialist::{AgentSummary, StageStatus};
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{Command, Event, SpecialistProposalId, Subject};
use polywright_testkit::tracing_guard;

use super::conversation::rig_with;
use super::{Rig, Setup, startup_commands, summary};
use crate::tests::fixtures::{agent, conv, mesh_specialist, obj_need, ready_report, text};
use crate::views::Page;
use crate::views::agents::{NEW_AGENT_PROMPT, NONE_MADE, NOT_LOADED, REMOVE_NOTE};

fn route() -> ModelRoute {
    ModelRoute {
        provider: "openai".to_string(),
        model: "gpt-4o".to_string(),
    }
}

fn built_in(id: &str, name: &str) -> AgentSummary {
    AgentSummary {
        models_note: None,
        built_in: true,
        read_only: false,
        ..agent(id, name)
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
        models: Vec::new(),
        how: ConnectHow::ApiKey {
            provider: "openai".to_string(),
            get_key_url: None,
            steps: Vec::new(),
        },
    }
}

/// Every kind of agent the page shows.
fn every_agent() -> Vec<AgentSummary> {
    let png = ContentNeed {
        purpose: None,
        mime: "image/png".to_string(),
        direction: Direction::Write,
        why: String::new(),
    };
    vec![
        built_in("coder", "Coder"),
        AgentSummary {
            models_note: None,
            needs: vec![obj_need()],
            route: Some(route()),
            status: Some(CapabilityStatus::Available { route: route() }),
            ..agent("mesh-checker", "Mesh checker")
        },
        AgentSummary {
            models_note: None,
            description: String::new(),
            read_only: false,
            needs: vec![png.clone()],
            status: Some(CapabilityStatus::NeedsProvider { offer: offer() }),
            ..agent("thumbs", "Thumbnail maker")
        },
        AgentSummary {
            models_note: None,
            needs: vec![png],
            route: Some(route()),
            status: Some(CapabilityStatus::Unknown),
            ..agent("painter", "Painter")
        },
    ]
}

/// A loaded project showing the Agents page.
fn on_agents_page() -> Rig {
    let mut rig = Rig::new().loaded();
    rig.show("Agents");
    assert_eq!(rig.commands(), [Command::LoadAgents]);
    rig
}

#[test]
fn the_nav_opens_the_agents_page_and_asks_for_the_list_each_time() {
    let _trace = tracing_guard();
    let mut rig = on_agents_page();
    assert_eq!(rig.project_screen().ui_state.page, Page::Agents);
    assert!(rig.has_label("Agents"));
    rig.emit(Event::Agents(every_agent()));
    rig.harness.run();
    assert_eq!(rig.nav_value("Agents"), "4");
    rig.show("Agents");
    assert_eq!(rig.commands(), [Command::LoadAgents]);
    rig.show("Decisions");
    assert!(rig.commands().is_empty(), "other pages ask for nothing new");
}

#[test]
fn each_agent_says_what_it_does_what_it_needs_and_whether_its_model_is_ready() {
    let _trace = tracing_guard();
    let mut rig = on_agents_page();
    rig.emit(Event::Agents(every_agent()));
    rig.harness.run();
    assert!(rig.has_label("MADE FOR THIS PROJECT"));
    assert!(rig.has_label("BUILT IN"));
    assert!(rig.has_label("Mesh checker does one thing well."));
    assert!(rig.has_label("Reads 3D models (.obj)"));
    assert!(rig.has_label("Makes images (.png)"));
    assert!(rig.label_count("gpt-4o · OpenAI") >= 2);
    assert!(rig.label_count("Your default model") >= 2);
    assert!(rig.label_count("Ready") >= 2);
    assert!(rig.has_label("Needs OpenAI connected"));
    assert!(rig.has_label("No model you have can make images (.png)"));
    assert!(rig.label_count("read-only") >= 2);
    assert!(rig.label_count("changes files") >= 2);
    assert!(rig.has_label("Remove Mesh checker"));
    assert!(!rig.has_label("Remove Coder"), "built-in agents stay");
}

#[test]
fn a_blocked_stage_is_named_with_only_its_own_needs_and_stand_ins_are_a_soft_note() {
    let _trace = tracing_guard();
    let need = |mime: &str, direction: Direction, purpose: Option<&str>| ContentNeed {
        purpose: purpose.map(str::to_string),
        mime: mime.to_string(),
        direction,
        why: String::new(),
    };
    let sound = need("audio/*", Direction::Write, Some("sound_effect"));
    let images = need("image/*", Direction::Read, None);
    let stage = |name: &str, needs: Vec<ContentNeed>, status, stand_ins: &[&str]| StageStatus {
        stage: name.to_string(),
        needs,
        status,
        stand_in_reads: stand_ins.iter().map(|mime| mime.to_string()).collect(),
    };
    let plan = stage(
        "plan",
        vec![images.clone()],
        CapabilityStatus::Available { route: route() },
        &["audio/*", "video/*"],
    );
    let designer = AgentSummary {
        models_note: None,
        needs: vec![images.clone(), sound.clone()],
        status: Some(CapabilityStatus::Unknown),
        stages: vec![
            plan.clone(),
            stage(
                "generate",
                vec![sound.clone()],
                CapabilityStatus::Unknown,
                &[],
            ),
        ],
        ..agent("sound-designer", "Sound Designer")
    };
    let waiting = AgentSummary {
        models_note: None,
        needs: vec![sound.clone()],
        status: Some(CapabilityStatus::NeedsProvider { offer: offer() }),
        stages: vec![stage(
            "voice_over",
            vec![sound],
            CapabilityStatus::NeedsProvider { offer: offer() },
            &[],
        )],
        ..agent("narrator", "Narrator")
    };
    let mut rig = on_agents_page();
    rig.emit(Event::Agents(vec![designer, waiting]));
    rig.harness.run();
    // The worst stage speaks: never what the planner reads.
    assert!(rig.has_label("Generate stage: no model you have can make audio for sound effect"));
    assert!(!rig.has_label("No model you have can read images and make audio for sound effect"));
    assert!(rig.has_label("Voice over stage: needs OpenAI connected"));
    // What reaches a stage as text is a note, not a warning.
    assert!(rig.has_label("Plan stage reads audio and video as text"));
    // "Works with" is still everything the agent handles.
    assert!(rig.has_label("Reads images · Makes audio"));
}

#[test]
fn make_a_new_agent_asks_the_project_agent_for_one() {
    let _trace = tracing_guard();
    let mut rig = on_agents_page();
    rig.emit(Event::Agents(every_agent()));
    rig.harness.run();
    rig.click("Make a new agent");
    let screen = rig.project_screen();
    assert!(screen.ui_state.drawer_open);
    assert_eq!(screen.ui_state.composer, NEW_AGENT_PROMPT);

    // Before any is made, the page invites one.
    rig.emit(Event::Agents(vec![built_in("coder", "Coder")]));
    rig.harness.run();
    assert!(rig.has_label("No agents made for this project yet"));
    assert!(rig.has_label(NONE_MADE));
    rig.click("Make a new agent");
    assert_eq!(rig.project_screen().ui_state.composer, NEW_AGENT_PROMPT);
}

#[test]
fn without_built_in_agents_their_section_is_left_out() {
    let _trace = tracing_guard();
    let mut rig = on_agents_page();
    rig.emit(Event::Agents(vec![agent("mesh", "Mesh")]));
    rig.harness.run();
    assert!(rig.has_label("MADE FOR THIS PROJECT"));
    assert!(!rig.has_label("BUILT IN"));
}

#[test]
fn removing_a_project_agent_is_confirmed_then_shown_at_once() {
    let _trace = tracing_guard();
    let mut rig = on_agents_page();
    rig.emit(Event::Agents(every_agent()));
    rig.harness.run();

    rig.click("Remove Mesh checker");
    assert!(rig.has_label("Remove Mesh checker?"));
    assert!(rig.has_label(REMOVE_NOTE));
    rig.click("Cancel");
    assert!(!rig.has_label("Remove Mesh checker?"));
    assert!(rig.commands().is_empty());

    rig.click("Remove Mesh checker");
    rig.click("Remove");
    assert_eq!(
        rig.commands(),
        [Command::RemoveSpecialist("mesh-checker".to_string())]
    );
    assert!(rig.has_label("Removing…"));

    // Refused: the page says why, and the agent can be removed again.
    rig.emit(Event::Refused {
        subject: Subject::Settings,
        message: "The agent file is read-only.".to_string(),
    });
    rig.harness.run();
    assert!(rig.has_label("The agent file is read-only."));
    assert!(rig.has_label("Remove Mesh checker"));

    rig.click("Remove Mesh checker");
    rig.click("Remove");
    rig.commands();
    let mut rest = every_agent();
    rest.remove(1);
    rig.emit(Event::Agents(rest));
    rig.harness.run();
    assert!(!rig.has_label("Mesh checker"));
    assert!(!rig.has_label("The agent file is read-only."));
}

/// A project window whose agents were never listed.
fn unlisted() -> Rig {
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    rig.emit(Event::Setup(ready_report()));
    rig.emit(Event::ConversationOpened {
        conversation: conv(),
        messages: Vec::new(),
        kind: ConversationKind::ProjectAgent,
    });
    rig.emit(Event::ProjectConfig(Some(ProjectManifest::named(
        "todo-web",
    ))));
    rig.emit(Event::Tasks(Vec::new()));
    rig.emit(Event::Decisions(Vec::new()));
    rig.emit(Event::Workspace(WorkspaceManifest::default()));
    rig.emit(Event::SummaryLoaded(Ok(summary(Vec::new(), false))));
    rig.harness.run();
    rig
}

#[test]
fn the_page_shows_loading_then_why_the_list_failed_and_tries_again() {
    let _trace = tracing_guard();
    let mut rig = unlisted();
    rig.show("Agents");
    rig.commands();
    assert!(!rig.has_label("Couldn’t load agents"), "loading");
    rig.emit(Event::Refused {
        subject: Subject::Settings,
        message: "The task runner isn’t answering.".to_string(),
    });
    rig.harness.run();
    assert!(rig.has_label("Couldn’t load agents"));
    assert!(rig.has_label("The task runner isn’t answering."));
    rig.click("Try again");
    assert_eq!(rig.commands(), [Command::LoadAgents]);
    assert!(!rig.has_label("Couldn’t load agents"));
}

#[test]
fn a_stopped_worker_leaves_the_page_saying_the_list_could_not_be_read() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        worker_alive: false,
        ..Setup::default()
    }
    .build();
    rig.harness.run();
    rig.show("Agents");
    assert!(rig.has_label(NOT_LOADED));
}

fn proposal() -> SpecialistProposalId {
    SpecialistProposalId("prop_1".to_string())
}

fn propose(rig: &Rig, specialist: polywright_core::specialist::ProjectSpecialist, issues: &[&str]) {
    rig.emit(Event::SpecialistProposed {
        proposal: proposal(),
        specialist,
        issues: issues.iter().map(|issue| issue.to_string()).collect(),
    });
}

#[test]
fn a_proposal_shows_what_the_specialist_may_do_and_needs() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![text(Who::User, "Check the meshes")]);
    let mut meshes = mesh_specialist();
    meshes.regions = vec![polywright_core::specialist::RegionChoice {
        name: "brief".to_string(),
        kind: "pinned".to_string(),
        budget: "5%".to_string(),
        reason: "the plan every stage follows".to_string(),
        on_continue: Some(polywright_core::specialist::Continuation::Keep),
    }];
    propose(&rig, meshes, &[]);
    rig.harness.run();
    assert!(rig.has_label("NEW SPECIALIST"));
    assert!(rig.has_label("Mesh checker"));
    assert!(rig.has_label("Checks 3D models for holes and flipped faces."));
    assert!(rig.has_label("changes files"));
    assert!(
        rig.has_label("Reads files · edits files and runs shell commands only with your approval")
    );
    assert!(rig.has_label("Reads 3D models (.obj)"));
    assert!(rig.has_label("gpt-4o · OpenAI"));
    assert!(!rig.has_label_containing("Validation found"));
    rig.reveal_and_click("Details");
    assert!(rig.has_label("Saved as .polywright/agents/mesh-checker.toml"));
    assert!(rig.has_label_containing("Tools: read_file (allow), list_dir (allow)"));
    assert!(rig.has_label("Content: model/obj (Read) — it reads the meshes"));
    assert!(rig.has_label("First model: gpt-4o"));
    assert!(rig.has_label(
        "Region brief: pinned, 5% (the plan every stage follows; keeps when continued)"
    ));
    assert!(!rig.has_label("Leviath’s check of its graph found:"));
}

#[test]
fn a_proposal_over_kinds_shows_what_it_consumes_makes_and_runs_on() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    let mut artist = mesh_specialist();
    artist.consumes = vec![polywright_core::kind::KindRef {
        kind: polywright_core::kind::KindId::new("sprite").expect("kind"),
        slot: None,
    }];
    artist.produces = vec![polywright_core::kind::KindRef {
        kind: polywright_core::kind::KindId::new("sprite").expect("kind"),
        slot: Some("frames".to_string()),
    }];
    artist.model_reason = "render makes image/*, which Muse Spark can't.".to_string();
    artist.graph = serde_json::json!({"stages": [
        {"name": "plan", "model": {"models": [{"model": "muse-spark-1.3"}]}},
        {"name": "render", "model": {"models": [{"model": "muse-image-1.0"}]}},
        {"name": "check"}
    ]});
    propose(&rig, artist, &[]);
    rig.harness.run();
    assert!(rig.has_label("sprite"));
    assert!(rig.has_label("sprite (its frames)"));
    assert!(rig.has_label_containing("plan: muse-spark-1.3"));
    assert!(rig.has_label_containing("render: muse-image-1.0"));
    assert!(rig.has_label_containing("check: no model named"));
    assert!(rig.has_label("render makes image/*, which Muse Spark can't."));
    assert!(!rig.has_label("gpt-4o · OpenAI"));
    rig.reveal_and_click("Details");
    assert!(rig.has_label("Stage render: muse-image-1.0"));
    assert!(rig.has_label("Why: render makes image/*, which Muse Spark can't."));
    let mut nothing = mesh_specialist();
    nothing.produces = vec![polywright_core::kind::KindRef {
        kind: polywright_core::kind::KindId::new("level").expect("kind"),
        slot: None,
    }];
    propose(&rig, nothing, &[]);
    rig.harness.run();
    assert!(rig.has_label("nothing"));
}

#[test]
fn validation_issues_warn_and_are_listed_in_details() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    let mut quiet = mesh_specialist();
    quiet.read_only = true;
    quiet.description.clear();
    quiet.route = None;
    quiet.needs[0].why.clear();
    quiet.graph = "null".parse().expect("json");
    propose(&rig, quiet, &["stage `x` has no edges"]);
    rig.harness.run();
    assert!(rig.has_label("read-only"));
    assert!(rig.has_label("Uses no tools"));
    assert!(rig.has_label("Your default model"));
    assert!(rig.has_label("Validation found 1 issue. Read it in Details before you accept."));
    rig.reveal_and_click("Details");
    assert!(rig.has_label("Content: model/obj (Read)"));
    assert!(!rig.has_label_containing("Tools:"));
    assert!(!rig.has_label_containing("First model"));
    assert!(rig.has_label("Leviath’s check of its graph found:"));
    assert!(rig.has_label("• stage `x` has no edges"));

    let mut bare = mesh_specialist();
    bare.needs.clear();
    propose(&rig, bare, &["one", "two"]);
    rig.harness.run();
    assert!(rig.has_label("Validation found 2 issues. Read them in Details before you accept."));
}

#[test]
fn accepting_waits_for_the_save_then_folds_and_links_to_the_agents() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    propose(&rig, mesh_specialist(), &[]);
    rig.harness.run();
    rig.reveal_and_click("Accept Mesh checker");
    assert_eq!(rig.commands(), [Command::AcceptSpecialist(proposal())]);
    assert!(rig.has_label(crate::views::agents::proposal::SAVING));
    assert!(
        rig.control("Decline Mesh checker")
            .accesskit_node()
            .is_disabled()
    );

    // Refused: it can be decided again, with the reason.
    rig.emit(Event::Refused {
        subject: Subject::Specialist(proposal()),
        message: "Couldn’t save the specialist.".to_string(),
    });
    rig.harness.run();
    assert!(rig.has_label("Couldn’t save the specialist."));
    rig.reveal_and_click("Accept Mesh checker");
    rig.commands();
    assert!(!rig.has_label("Couldn’t save the specialist."));

    // A list that holds its agent (a redesign keeps the id) is no answer.
    rig.emit(Event::Agents(vec![agent("mesh-checker", "Mesh checker")]));
    rig.harness.run();
    assert!(!rig.has_label("Added Mesh checker to this project’s agents."));
    rig.emit(Event::SpecialistAccepted {
        proposal: proposal(),
    });
    rig.harness.run();
    assert!(rig.has_label("Added Mesh checker to this project’s agents."));
    // What was saved stays a click away.
    rig.reveal_and_click("Details");
    assert!(rig.has_label("Saved as .polywright/agents/mesh-checker.toml"));
    rig.reveal_and_click("View agents");
    assert_eq!(rig.commands(), [Command::LoadAgents]);
    assert_eq!(rig.project_screen().ui_state.page, Page::Agents);
}

#[test]
fn declining_folds_the_card_at_once() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    propose(&rig, mesh_specialist(), &[]);
    rig.harness.run();
    rig.reveal_and_click("Decline Mesh checker");
    assert_eq!(rig.commands(), [Command::DeclineSpecialist(proposal())]);
    assert!(rig.has_label("Declined the Mesh checker specialist."));
}

#[test]
fn cards_sit_where_they_arrived_among_the_messages() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![text(Who::User, "First")]);
    propose(&rig, mesh_specialist(), &[]);
    rig.emit(Event::MessageAdded {
        conversation: conv(),
        message: text(Who::Agent, "Second"),
    });
    rig.harness.run();
    let y = |rig: &Rig, label: &str| {
        rig.harness
            .query_all_by_label(label)
            .next()
            .unwrap_or_else(|| panic!("no {label}"))
            .rect()
            .top()
    };
    assert!(y(&rig, "First") < y(&rig, "Mesh checker"));
    assert!(y(&rig, "Mesh checker") < y(&rig, "Second"));
}

#[test]
fn a_card_before_the_history_shown_leads_the_list() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![text(Who::User, "First")]);
    propose(&rig, mesh_specialist(), &[]);
    for index in 0..crate::views::conversation::HISTORY_PAGE {
        rig.emit(Event::MessageAdded {
            conversation: conv(),
            message: text(Who::Agent, &format!("Line {index}")),
        });
    }
    rig.harness.run();
    assert!(!rig.has_label("First"), "beyond the page shown");
    assert!(rig.has_label("Accept Mesh checker"), "still on show");
}

#[test]
fn a_card_alone_replaces_the_empty_chat() {
    let _trace = tracing_guard();
    let mut rig = rig_with(Vec::new());
    assert!(rig.has_label("WHAT I CAN HELP WITH"));
    propose(&rig, mesh_specialist(), &[]);
    rig.harness.run();
    assert!(!rig.has_label("WHAT I CAN HELP WITH"));
    assert!(rig.has_label("Accept Mesh checker"));
}

#[test]
fn an_agent_whose_models_are_picked_for_each_task_says_so_where_its_model_is() {
    let mut rig = on_agents_page();
    let editor = AgentSummary {
        models_note: Some("Picked for each file".to_string()),
        ..built_in("media-editor", "Media editor")
    };
    rig.emit(Event::Agents(vec![editor]));
    rig.harness.run();
    assert!(rig.has_label("Picked for each file"));
    assert!(!rig.has_label("Your default model"));
}

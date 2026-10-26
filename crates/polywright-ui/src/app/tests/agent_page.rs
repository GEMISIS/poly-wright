//! An agent's own page: opened from its card, what it shows of the agent,
//! its flow and stages, its runs, and the way back.

use eframe::egui;
use egui_kittest::kittest::Queryable;
use polywright_core::agent_page::{AgentPageCommand, AgentPageEvent};
use polywright_core::task::TaskResult;
use polywright_core::{Command, Event, TaskStatus};
use polywright_testkit::tracing_guard;

use super::Rig;
use crate::tests::fixtures::{agent, agent_page, finished_task, task_at, video_maker};
use crate::views::Page;
use crate::views::agents::page::{BUILT_IN_NOTE, NO_RUNS, PICK_A_STAGE};

fn load(id: &str) -> Command {
    Command::AgentPage(AgentPageCommand::Load(id.to_string()))
}

/// A loaded project on the Agents page, listing the video maker.
fn on_agents_page() -> Rig {
    let mut rig = Rig::new().loaded();
    rig.show("Agents");
    rig.commands();
    rig.emit(Event::Agents(vec![agent("video-maker", "Video maker")]));
    rig.harness.run();
    rig
}

/// The video maker's page, open and read.
fn on_its_page() -> Rig {
    let mut rig = on_agents_page();
    rig.click("Open Video maker");
    assert_eq!(rig.commands(), [load("video-maker")]);
    rig.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(
        agent_page(video_maker()),
    ))));
    rig.harness.run();
    rig
}

#[test]
fn an_agent_s_card_opens_its_page_which_waits_for_it_then_leads_back() {
    let _trace = tracing_guard();
    let mut rig = on_agents_page();
    rig.click("Open Video maker");
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::Agent("video-maker".to_string())
    );
    assert_eq!(rig.commands(), [load("video-maker")]);
    // The list's name heads it while it is on its way, and the nav still
    // shows Agents as the page.
    assert!(rig.has_label("Video maker"));
    assert!(!rig.has_label(PICK_A_STAGE));
    // Its breadcrumb leads back.
    rig.harness
        .get_by_role_and_label(egui::accesskit::Role::Link, "Agents")
        .click();
    rig.harness.run();
    assert_eq!(rig.project_screen().ui_state.page, Page::Agents);
    assert_eq!(rig.commands(), [Command::LoadAgents]);
}

#[test]
fn the_page_says_what_the_agent_is_and_how_it_works() {
    let _trace = tracing_guard();
    let rig = on_its_page();
    for label in [
        "Makes one short vertical video for a post.",
        "read-only",
        "The campaign's short videos",
        "Ready",
        "Reads files",
        "brief: muse-spark-1.3\ngenerate: sora-2, sora-2-pro",
        PICK_A_STAGE,
        // The first stage shows until another is picked.
        "Read the post and write the video brief.",
        "starts here",
        "Up to 30 turns · comes back at most 2 times",
        "Generate, once the brief is written\nGenerate, if it runs out of turns",
        "You work for PolyWright. Write the brief.",
        NO_RUNS,
    ] {
        assert!(rig.has_label(label), "{label}");
    }
    assert!(rig.has_label_containing("Briefing reads the brand references"));
    assert!(!rig.has_label(BUILT_IN_NOTE));
}

#[test]
fn clicking_a_stage_in_the_flow_shows_it() {
    let _trace = tracing_guard();
    let mut rig = on_its_page();
    rig.harness.get_by_label("Node Generate").click();
    rig.harness.run();
    for label in [
        "Make the video from the brief.",
        "hands back the result",
        "sora-2, then sora-2-pro if it can’t",
        "Low",
        "Up to 3 turns",
        "Make one vertical video from the brief.",
    ] {
        assert!(rig.has_label(label), "{label}");
    }
    assert!(!rig.has_label("starts here"));
    let picked = &rig.project_screen().ui_state.agents.stages;
    assert_eq!(picked["video-maker"], "generate");
}

#[test]
fn its_runs_show_newest_first_with_what_they_cost() {
    let _trace = tracing_guard();
    let mut rig = on_its_page();
    let mut done = finished_task("t1", "Make the beach video");
    done.specialist = "video-maker".to_string();
    done.created_at = crate::tests::fixtures::time(1_000).into();
    done.result = Some(TaskResult {
        cost_micros: Some(1_250_000),
        ..TaskResult::default()
    });
    let mut running = task_at("t2", "Make the city video", TaskStatus::Queued, 2_000);
    running.specialist = "video-maker".to_string();
    let other = finished_task("t3", "Someone else's work");
    rig.emit(Event::Tasks(vec![done, running, other]));
    rig.harness.run();
    assert!(rig.has_label("Make the city video"));
    assert!(rig.has_label("Make the beach video"));
    assert!(!rig.has_label("Someone else's work"));
    assert!(rig.has_label("Spent so far: $1.25"));
    assert!(rig.has_label_containing("Done · $1.25 · "));
    assert!(rig.has_label_containing("Queued · "));
    assert!(!rig.has_label(NO_RUNS));
}

#[test]
fn a_built_in_agent_s_page_says_it_can_t_be_changed() {
    let _trace = tracing_guard();
    let mut rig = on_its_page();
    let mut page = agent_page(video_maker());
    page.built_in = true;
    page.specialist.focus = None;
    page.specialist.model_reason.clear();
    page.specialist.read_only = false;
    page.specialist.description.clear();
    rig.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(page))));
    rig.harness.run();
    assert!(rig.has_label(BUILT_IN_NOTE));
    assert!(rig.has_label("built in"));
    assert!(rig.has_label("changes files"));
    assert!(!rig.has_label("Focus"));
}

#[test]
fn an_agent_that_can_t_be_read_says_why_and_leads_back() {
    let _trace = tracing_guard();
    let mut rig = on_agents_page();
    rig.click("Open Video maker");
    rig.commands();
    let gone = "There's no agent called \"video-maker\" in this project any more.";
    rig.emit(Event::AgentPage(AgentPageEvent::Refused {
        agent: "video-maker".to_string(),
        problems: vec![gone.to_string()],
    }));
    rig.harness.run();
    assert!(rig.has_label("Couldn’t open this agent"));
    assert!(rig.has_label(gone));
    rig.click("Back to Agents");
    assert_eq!(rig.project_screen().ui_state.page, Page::Agents);
    assert_eq!(rig.commands(), [Command::LoadAgents]);
}

#[test]
fn a_refusal_shows_above_a_page_already_read() {
    let _trace = tracing_guard();
    let mut rig = on_its_page();
    rig.emit(Event::AgentPage(AgentPageEvent::Refused {
        agent: "video-maker".to_string(),
        problems: vec!["The task runner isn't answering.".to_string()],
    }));
    rig.harness.run();
    assert!(rig.has_label("The task runner isn't answering."));
    assert!(rig.has_label(PICK_A_STAGE));
}

/// Saved preferences that open the project on `page`.
fn remembered(page: &str) -> polywright_testkit::FakeStorage {
    let mut storage = polywright_testkit::FakeStorage::default();
    let mut prefs = crate::prefs::Prefs::default();
    prefs.project(super::ROOT).last_page = Some(page.to_string());
    prefs.save(&mut storage);
    storage
}

#[test]
fn a_remembered_agent_page_reads_its_agent_when_it_opens() {
    let _trace = tracing_guard();
    let mut rig = super::Setup {
        storage: Some(remembered("agent:video-maker")),
        ..super::Setup::default()
    }
    .build();
    // The first frame asks for it with everything else.
    let mut first = super::startup_commands(false);
    first.push(load("video-maker"));
    assert_eq!(rig.commands(), first);
    rig.answer_startup(crate::tests::fixtures::ready_report(), Vec::new());
    rig.emit(Event::Agents(vec![agent("tidy", "Tidy")]));
    rig.load(Ok(super::summary(super::sample_entries(), false)));
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::Agent("video-maker".to_string())
    );
    assert_eq!(rig.commands(), [], "asked once");
    // Until the list names it, the page goes by its id.
    assert!(rig.has_label("video-maker"));
    assert!(!rig.has_label("Couldn’t open this agent"));
}

#[test]
fn without_an_entry_the_first_stage_shows_and_without_stages_none_does() {
    let _trace = tracing_guard();
    let mut rig = on_its_page();
    let mut page = agent_page(video_maker());
    let graph = page.specialist.graph.as_object_mut().unwrap();
    graph.remove("entry");
    rig.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(
        page.clone(),
    ))));
    rig.harness.run();
    assert!(rig.has_label("Read the post and write the video brief."));
    assert!(!rig.has_label("starts here"));
    page.specialist.graph = serde_json::Value::Null;
    rig.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(
        page.clone(),
    ))));
    rig.harness.run();
    assert!(rig.has_label(PICK_A_STAGE));
    assert!(!rig.has_label("INSTRUCTIONS"));
    // A stage that says nothing of itself shows only what it runs on.
    page.specialist.graph = serde_json::json!({"stages": [{"name": "check"}]});
    rig.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(page))));
    rig.harness.run();
    assert!(rig.has_label("Your default model"));
    assert!(!rig.has_label("INSTRUCTIONS"));
    assert!(!rig.has_label("Effort"));
    assert!(!rig.has_label("Turns"));
}

#[test]
fn what_it_reads_makes_and_works_with_are_named() {
    let _trace = tracing_guard();
    let mut rig = on_its_page();
    let kind = |kind: &str, slot: Option<&str>| polywright_core::kind::KindRef {
        kind: polywright_core::kind::KindId::new(kind).unwrap(),
        slot: slot.map(str::to_string),
    };
    let mut page = agent_page(video_maker());
    page.specialist.consumes = vec![kind("post", None)];
    page.specialist.produces = vec![kind("post", Some("video"))];
    page.summary.needs = vec![polywright_core::capability::ContentNeed {
        mime: "video/*".to_string(),
        direction: polywright_core::capability::Direction::Write,
        why: String::new(),
        purpose: None,
    }];
    rig.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(page))));
    rig.harness.run();
    assert!(rig.has_label("post"));
    assert!(rig.has_label("post (its video)"));
    assert!(rig.has_label("Makes video"));
}

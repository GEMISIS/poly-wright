//! Changing an agent on its page: Edit, the fields and the stage's
//! controls, Save with what changed, a refusal's problems in place, Discard,
//! and going back to a kept version.

use eframe::egui::{self, accesskit::Role};
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::agent_page::{AgentPage, AgentPageCommand, AgentPageEvent};
use polywright_core::agent_versions::{AgentChange, AgentVersion};
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::{Command, Event};
use polywright_testkit::tracing_guard;
use serde_json::{Value, json};

use super::Rig;
use crate::tests::fixtures::{agent, agent_page, video_maker};
use crate::views::agents::page::form::{CANT_SAVE, NO_CHANGES, UNSAVED};
use crate::views::agents::page::versions::{NONE_KEPT, UNDO, back_name};

/// A loaded project on the video maker's page, read as `page`.
fn on_page(page: AgentPage) -> Rig {
    let mut rig = Rig::new().loaded();
    rig.show("Agents");
    rig.emit(Event::Agents(vec![agent("video-maker", "Video maker")]));
    rig.harness.run();
    press(&mut rig, "Open Video maker");
    rig.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(page))));
    rig.harness.run();
    rig.commands();
    rig
}

/// The video maker's page, being changed.
fn editing() -> Rig {
    let mut rig = on_page(agent_page(video_maker()));
    press(&mut rig, "Edit Video maker");
    rig
}

/// The video maker's draft, as the page holds it.
fn draft(rig: &Rig) -> ProjectSpecialist {
    let pages = &rig.project_screen().model.agent_pages;
    pages.get("video-maker").unwrap().draft.clone().unwrap()
}

/// The stage `name` of `agent`'s graph.
fn stage(agent: &ProjectSpecialist, name: &str) -> Value {
    let stages = agent.graph["stages"].as_array().unwrap();
    stages.iter().find(|s| s["name"] == name).unwrap().clone()
}

/// Show the stage `title` by clicking it in the flow.
fn pick(rig: &mut Rig, title: &str) {
    let node = format!("Node {title}");
    rig.harness.get_by_label(&node).scroll_to_me();
    rig.harness.run();
    rig.harness.get_by_label(&node).click();
    rig.harness.run();
}

/// Scroll to the control `label`, wherever the page has it, and click it.
fn press(rig: &mut Rig, label: &str) {
    rig.control(label).scroll_to_me();
    rig.harness.run();
    rig.click(label);
}

#[test]
fn edit_turns_the_page_into_fields_and_save_sends_the_whole_agent() {
    let _trace = tracing_guard();
    let mut rig = editing();
    assert!(rig.has_label(NO_CHANGES));
    assert!(rig.control("Save changes").accesskit_node().is_disabled());
    assert!(!rig.has_label("Edit Video maker"));
    rig.type_into(Role::TextInput, "Agent name", " 2");
    rig.type_into(
        Role::MultilineTextInput,
        "Instructions for the Brief stage",
        " Keep it short.",
    );
    rig.harness.run();
    assert!(rig.has_label(UNSAVED));
    press(&mut rig, "Save changes");
    let mut expected = video_maker();
    expected.name = "Video maker 2".to_string();
    expected.graph["stages"][0]["system_prompt"] =
        json!("You work for PolyWright. Write the brief. Keep it short.");
    assert_eq!(
        rig.commands(),
        [Command::AgentPage(AgentPageCommand::Save {
            agent: Box::new(expected.clone()),
            summary: "Renamed it; Changed the brief stage's instructions".to_string(),
        })]
    );
    assert!(rig.has_label("Checking and saving…"));
    // The check refused it: its problems show, and the draft stays to fix.
    rig.emit(Event::AgentPage(AgentPageEvent::Refused {
        agent: "video-maker".to_string(),
        problems: vec!["The brief stage's models can't handle what it works with.".into()],
    }));
    rig.harness.run();
    assert!(rig.has_label(CANT_SAVE));
    assert!(rig.has_label("• The brief stage's models can't handle what it works with."));
    assert_eq!(draft(&rig), expected);
    // Saved: the page shows it, and the fields go.
    rig.emit(Event::AgentPage(AgentPageEvent::Saved(Box::new(
        agent_page(expected),
    ))));
    rig.harness.run();
    assert!(rig.has_label("Video maker 2"));
    assert!(rig.has_label("Edit Video maker 2"));
    assert!(!rig.has_label(CANT_SAVE));
}

#[test]
fn the_overview_s_fields_change_the_draft() {
    let _trace = tracing_guard();
    let mut rig = editing();
    rig.type_into(Role::MultilineTextInput, "What the agent does", " Fast.");
    rig.type_into(
        Role::MultilineTextInput,
        "Why it uses its models",
        " Cheap.",
    );
    let focus = rig
        .harness
        .get_by_role_and_label(Role::MultilineTextInput, "Its focus");
    focus.focus();
    for _ in 0..40 {
        rig.harness.key_press(egui::Key::Backspace);
    }
    rig.harness.run();
    let changed = draft(&rig);
    assert_eq!(
        changed.description,
        "Makes one short vertical video for a post. Fast."
    );
    assert!(changed.model_reason.ends_with(" Cheap."));
    assert_eq!(changed.focus, None, "cleared");
    rig.type_into(Role::MultilineTextInput, "Its focus", "reels");
    assert_eq!(draft(&rig).focus.as_deref(), Some("reels"));
}

#[test]
fn discard_throws_the_draft_away() {
    let _trace = tracing_guard();
    let mut rig = editing();
    rig.type_into(Role::TextInput, "Agent name", " 2");
    press(&mut rig, "Discard changes");
    let pages = &rig.project_screen().model.agent_pages;
    assert_eq!(pages.get("video-maker").unwrap().draft, None);
    assert!(rig.has_label("Edit Video maker"));
    assert!(rig.commands().is_empty(), "nothing sent");
}

/// The video maker's page with the models each stage can run on.
fn with_choices() -> AgentPage {
    use polywright_core::agent_page::StageChoices;
    use polywright_core::capability::lookup::Candidate;
    use polywright_core::capability::{ContentNeed, Direction, Fitness, ModelRoute};
    let candidate = |name: &str, reasons: &[&str]| Candidate {
        route: ModelRoute {
            provider: "openai".to_string(),
            model: name.to_string(),
        },
        name: name.to_string(),
        configured: true,
        fitness: Fitness::Unverified,
        reasons: reasons.iter().map(|r| r.to_string()).collect(),
    };
    let mut page = agent_page(video_maker());
    page.stages = vec![
        StageChoices {
            stage: "brief".to_string(),
            needs: Vec::new(),
            models: vec![candidate("muse-spark-1.3", &["connected", "takes tools"])],
        },
        StageChoices {
            stage: "generate".to_string(),
            needs: vec![ContentNeed {
                mime: "video/*".to_string(),
                direction: Direction::Write,
                why: String::new(),
                purpose: None,
            }],
            models: vec![
                candidate("sora-2", &["connected"]),
                candidate("veo-3", &[]),
                candidate("sora-2-pro", &["connected"]),
            ],
        },
    ];
    page
}

#[test]
fn a_stage_s_models_move_go_and_come_from_those_that_fit() {
    let _trace = tracing_guard();
    let mut rig = on_page(with_choices());
    press(&mut rig, "Edit Video maker");
    pick(&mut rig, "Generate");
    assert!(rig.has_label("connected"));
    press(&mut rig, "Try sora-2-pro sooner");
    let models = |rig: &Rig| stage(&draft(rig), "generate")["model"]["models"].clone();
    assert_eq!(
        models(&rig),
        json!([{"model": "sora-2-pro"}, {"model": "sora-2"}])
    );
    press(&mut rig, "Try sora-2-pro later");
    assert_eq!(
        models(&rig),
        json!([{"model": "sora-2"}, {"model": "sora-2-pro"}])
    );
    press(&mut rig, "Remove sora-2");
    assert_eq!(models(&rig), json!([{"model": "sora-2-pro"}]));
    press(&mut rig, "Add a model to the Generate stage");
    press(&mut rig, "sora-2 — connected");
    press(&mut rig, "Add a model to the Generate stage");
    press(&mut rig, "veo-3");
    assert_eq!(
        models(&rig),
        json!([{"model": "sora-2-pro"}, {"model": "sora-2"}, {"model": "veo-3"}])
    );
    assert!(rig.has_label("Every model that fits is listed."));
    // Its model makes the result, so it has no tools to choose.
    assert!(rig.has_label("It hands back the run's result, so it has no other tools."));
}

#[test]
fn a_model_that_does_not_fit_says_so_and_without_choices_none_can_be_added() {
    let _trace = tracing_guard();
    let mut page = with_choices();
    page.stages[0].models.clear();
    let mut rig = on_page(page);
    press(&mut rig, "Edit Video maker");
    assert!(rig.has_label("Not among the models that fit this stage"));
    press(&mut rig, "Remove muse-spark-1.3");
    assert!(rig.has_label("None named: it runs on your default model."));
    let mut rig = editing();
    assert!(rig.has_label("PolyWright couldn't read which models fit, so none can be added now."));
    pick(&mut rig, "Generate");
    assert!(!rig.has_label("Add a model to the Generate stage"));
}

#[test]
fn effort_tools_and_turns_change_the_stage() {
    let _trace = tracing_guard();
    let mut rig = editing();
    press(&mut rig, "High");
    press(&mut rig, "Write files (asks you first)");
    let turns = "Most turns for the Brief stage";
    rig.type_into(Role::TextInput, turns, "0");
    let brief = stage(&draft(&rig), "brief");
    assert_eq!(brief["model"]["effort"], "high");
    assert!(
        brief["tools"]
            .as_array()
            .unwrap()
            .contains(&json!("write_file"))
    );
    assert_eq!(draft(&rig).graph["tool_permissions"]["write_file"], "ask");
    assert_eq!(brief["max_iterations"], 300);
    // Letters aren't turns.
    rig.type_into(Role::TextInput, turns, "x");
    assert_eq!(stage(&draft(&rig), "brief")["max_iterations"], 300);
    let field = rig.harness.get_by_role_and_label(Role::TextInput, turns);
    field.focus();
    for _ in 0..4 {
        rig.harness.key_press(egui::Key::Backspace);
    }
    rig.harness.run();
    assert!(stage(&draft(&rig), "brief").get("max_iterations").is_none());
}

#[test]
fn a_stage_whose_model_makes_media_has_no_tools_to_choose() {
    let _trace = tracing_guard();
    let mut page = with_choices();
    page.stages[0].needs = page.stages[1].needs.clone();
    let mut rig = on_page(page);
    press(&mut rig, "Edit Video maker");
    assert!(rig.has_label("Its model makes media, so it takes no tools."));
}

#[test]
fn a_stage_that_says_nothing_of_itself_is_edited_all_the_same() {
    let _trace = tracing_guard();
    let mut page = agent_page(video_maker());
    let stages = page.specialist.graph["stages"].as_array_mut().unwrap();
    stages[0].as_object_mut().unwrap().remove("description");
    let mut rig = on_page(page);
    press(&mut rig, "Edit Video maker");
    assert!(!rig.has_label("Read the post and write the video brief."));
    assert!(rig.has_label("INSTRUCTIONS"));
}

#[test]
fn a_built_in_agent_can_t_be_edited() {
    let _trace = tracing_guard();
    let mut page = agent_page(video_maker());
    page.built_in = true;
    let rig = on_page(page);
    assert!(!rig.has_label("Edit Video maker"));
}

fn version(seq: u64, by: AgentChange, summary: &str) -> AgentVersion {
    AgentVersion {
        seq,
        at: crate::tests::fixtures::time(1_000 * seq).into(),
        by,
        summary: summary.to_string(),
    }
}

#[test]
fn versions_list_newest_first_with_undo_and_a_way_back() {
    let _trace = tracing_guard();
    let rig = on_page(agent_page(video_maker()));
    assert!(rig.has_label(NONE_KEPT));
    assert!(!rig.has_label(UNDO));
    let mut page = agent_page(video_maker());
    page.versions = vec![
        version(3, AgentChange::You, "Renamed it"),
        version(2, AgentChange::Earlier, ""),
        version(1, AgentChange::Designed, ""),
    ];
    let mut rig = on_page(page);
    assert!(rig.has_label("Version 3"));
    assert!(rig.has_label("now"));
    assert!(rig.has_label_containing("You · Renamed it · "));
    assert!(rig.has_label_containing("Changed outside PolyWright · "));
    press(&mut rig, UNDO);
    let back = |seq| {
        vec![Command::AgentPage(AgentPageCommand::Restore {
            agent: "video-maker".to_string(),
            seq,
        })]
    };
    assert_eq!(rig.commands(), back(2));
    // While it goes back, nothing else can.
    assert!(rig.control(UNDO).accesskit_node().is_disabled());
    rig.emit(Event::AgentPage(AgentPageEvent::Refused {
        agent: "video-maker".to_string(),
        problems: vec!["That version is no longer kept on this machine.".to_string()],
    }));
    rig.harness.run();
    assert!(rig.has_label("That version is no longer kept on this machine."));
    press(&mut rig, &back_name(1));
    assert_eq!(rig.commands(), back(1));
}

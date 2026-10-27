//! Advanced: an agent's whole definition, written as JSON and read back
//! into the draft; reset to PolyWright's design after a confirmation; and
//! a redesign asked of the Project Agent.

use eframe::egui::{self, accesskit::Role};
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::agent_page::{AgentPage, AgentPageCommand, AgentPageEvent};
use polywright_core::agent_versions::{AgentChange, AgentVersion};
use polywright_core::{Command, Event};
use polywright_testkit::tracing_guard;

use super::Rig;
use crate::model::agent_pages::raw::definition_text;
use crate::tests::fixtures::{agent, agent_page, video_maker};
use crate::views::agents::page::HOW;
use crate::views::agents::page::actions::{REDESIGN, RESET, menu_name};
use crate::views::agents::page::definition::{ABOUT, NOT_YET};
use crate::views::agents::page::form::FIX_DEFINITION;

/// A loaded project on the video maker's page, read as `page`.
fn on_page(page: AgentPage) -> Rig {
    let mut rig = Rig::new().loaded();
    rig.show("Agents");
    rig.emit(Event::Agents(vec![agent("video-maker", "Video maker")]));
    rig.harness.run();
    rig.click("Open Video maker");
    rig.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(page))));
    rig.harness.run();
    rig.commands();
    rig
}

/// Scroll to the control `label`, wherever the page has it, and click it.
fn press(rig: &mut Rig, label: &str) {
    rig.control(label).scroll_to_me();
    rig.harness.run();
    rig.click(label);
}

/// The definition editor's text.
fn definition(rig: &Rig) -> String {
    let field = rig
        .harness
        .get_by_role_and_label(Role::MultilineTextInput, "The agent's definition");
    field.value().unwrap_or_default()
}

/// Replace everything in the definition editor with `text`.
fn rewrite(rig: &mut Rig, text: &str) {
    let field = rig
        .harness
        .get_by_role_and_label(Role::MultilineTextInput, "The agent's definition");
    field.focus();
    rig.harness
        .key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    rig.harness
        .get_by_role_and_label(Role::MultilineTextInput, "The agent's definition")
        .type_text(text);
    rig.harness.run();
}

fn version(seq: u64, by: AgentChange) -> AgentVersion {
    AgentVersion {
        seq,
        at: crate::tests::fixtures::time(1_000 * seq).into(),
        by,
        summary: String::new(),
    }
}

#[test]
fn the_definition_shows_the_whole_agent_and_reads_back_into_the_draft() {
    let _trace = tracing_guard();
    let mut rig = on_page(agent_page(video_maker()));
    press(&mut rig, "Edit Video maker");
    press(&mut rig, "Definition");
    assert!(rig.has_label(ABOUT));
    assert_eq!(definition(&rig), definition_text(&video_maker()));
    // Text that isn't a definition says why, and Save waits.
    rewrite(&mut rig, "{ not json");
    assert!(rig.has_label(NOT_YET));
    assert!(rig.has_label(FIX_DEFINITION));
    assert!(rig.control("Save changes").accesskit_node().is_disabled());
    // One that reads is the draft.
    let mut changed = video_maker();
    changed.name = "Reel maker".to_string();
    changed.graph["stages"][1]["max_iterations"] = serde_json::json!(5);
    rewrite(&mut rig, &definition_text(&changed));
    assert!(!rig.has_label(NOT_YET));
    press(&mut rig, "Save changes");
    assert_eq!(
        rig.commands(),
        [Command::AgentPage(AgentPageCommand::Save {
            agent: Box::new(changed),
            summary: "Renamed it; Changed the generate stage's turn limit".to_string(),
        })]
    );
    // The fields show the same draft.
    press(&mut rig, "Fields");
    assert!(!rig.has_label(ABOUT));
    let name = rig
        .harness
        .get_by_role_and_label(Role::TextInput, "Agent name");
    assert_eq!(name.value().as_deref(), Some("Reel maker"));
    assert!(rig.project_screen().ui_state.agents.definitions.is_empty());
}

#[test]
fn discarding_or_saving_closes_the_definition() {
    let _trace = tracing_guard();
    let mut rig = on_page(agent_page(video_maker()));
    press(&mut rig, "Edit Video maker");
    press(&mut rig, "Definition");
    press(&mut rig, "Discard changes");
    assert!(rig.project_screen().ui_state.agents.definitions.is_empty());
    press(&mut rig, "Edit Video maker");
    assert!(rig.control(HOW).accesskit_node().role() != Role::Label);
    assert!(!rig.has_label(ABOUT), "the fields again");
    press(&mut rig, "Definition");
    rig.emit(Event::AgentPage(AgentPageEvent::Saved(Box::new(
        agent_page(video_maker()),
    ))));
    rig.harness.run();
    assert!(rig.project_screen().ui_state.agents.definitions.is_empty());
    assert!(rig.has_label("Edit Video maker"));
}

#[test]
fn reset_goes_back_to_the_design_after_a_confirmation() {
    let _trace = tracing_guard();
    let mut page = agent_page(video_maker());
    page.versions = vec![
        version(2, AgentChange::You),
        version(1, AgentChange::Designed),
    ];
    let mut rig = on_page(page);
    press(&mut rig, &menu_name("Video maker"));
    press(&mut rig, RESET);
    assert!(rig.has_label("Reset Video maker to PolyWright's design?"));
    assert!(rig.commands().is_empty(), "asked first");
    press(&mut rig, "Reset");
    assert_eq!(
        rig.commands(),
        [Command::AgentPage(AgentPageCommand::Restore {
            agent: "video-maker".to_string(),
            seq: 1,
        })]
    );
    // While it goes back, Edit and the menu wait.
    assert!(
        rig.control("Edit Video maker")
            .accesskit_node()
            .is_disabled()
    );
}

#[test]
fn an_agent_as_polywright_designed_it_has_nothing_to_reset() {
    let _trace = tracing_guard();
    let mut page = agent_page(video_maker());
    page.versions = vec![version(1, AgentChange::Designed)];
    let mut rig = on_page(page);
    press(&mut rig, &menu_name("Video maker"));
    assert!(rig.control(RESET).accesskit_node().is_disabled());
    let mut rig = on_page(agent_page(video_maker()));
    press(&mut rig, &menu_name("Video maker"));
    assert!(
        rig.control(RESET).accesskit_node().is_disabled(),
        "none kept"
    );
}

#[test]
fn redesign_asks_the_project_agent() {
    let _trace = tracing_guard();
    let mut rig = on_page(agent_page(video_maker()));
    press(&mut rig, &menu_name("Video maker"));
    press(&mut rig, REDESIGN);
    let ui_state = &rig.project_screen().ui_state;
    assert!(ui_state.drawer_open);
    assert_eq!(
        ui_state.composer,
        "Redesign the Video maker agent (video-maker) so that "
    );
    assert!(rig.commands().is_empty(), "the user says how first");
}

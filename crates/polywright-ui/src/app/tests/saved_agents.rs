//! Agents installed in Leviath for every project: listed in their own
//! section, their pages read-only, and one the user saved removed from its
//! page; a project agent's page offers no saving.

use polywright_core::agent_page::{AgentPage, AgentPageCommand, AgentPageEvent};
use polywright_core::saved_agents::LeviathCopy;
use polywright_core::specialist::AgentSummary;
use polywright_core::{Command, Event};
use polywright_testkit::tracing_guard;

use super::Rig;
use crate::tests::fixtures::{agent, agent_page, video_maker};
use crate::views::agents::page::REMOVED;
use crate::views::agents::page::leviath::{INSTALLED_NOTE, NOT_OURS, SECTION, WORKING};

fn copy(name: &str, saved: bool) -> LeviathCopy {
    LeviathCopy {
        name: name.to_string(),
        digest: "d1".to_string(),
        version: "1".to_string(),
        saved,
    }
}

/// The installed `lint` as the Agents page lists it.
fn lint(saved: bool) -> AgentSummary {
    AgentSummary {
        models_note: None,
        installed: Some(copy("lint", saved)),
        ..agent("lint", "Lint")
    }
}

/// The installed `lint`'s page.
fn lint_page(saved: bool) -> AgentPage {
    let mut specialist = video_maker();
    specialist.id = "lint".to_string();
    specialist.name = "Lint".to_string();
    AgentPage {
        installed: Some(copy("lint", saved)),
        summary: lint(saved),
        ..agent_page(specialist)
    }
}

/// A loaded project on the page of `id`, listed as `listed`, read as
/// `page`.
fn on_page(listed: AgentSummary, page: AgentPage) -> Rig {
    let mut rig = Rig::new().loaded();
    rig.show("Agents");
    let open = format!("Open {}", listed.name);
    rig.emit(Event::Agents(vec![listed]));
    rig.harness.run();
    rig.click(&open);
    rig.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(page))));
    rig.harness.run();
    rig.commands();
    rig
}

fn press(rig: &mut Rig, label: &str) {
    rig.control(label).scroll_to_me();
    rig.harness.run();
    rig.click(label);
}

#[test]
fn installed_agents_are_listed_in_their_own_section_without_remove() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.show("Agents");
    rig.emit(Event::Agents(vec![
        agent("tidy", "Tidy"),
        lint(true),
        AgentSummary {
            models_note: None,
            built_in: true,
            ..agent("coder", "Coder")
        },
    ]));
    rig.harness.run();
    assert!(rig.has_label("Remove Tidy"));
    rig.control("Open Lint").scroll_to_me();
    rig.harness.run();
    assert!(rig.has_label("INSTALLED IN LEVIATH"));
    assert!(rig.has_label(crate::views::agents::INSTALLED_MODELS));
    assert!(!rig.has_label("Remove Lint"));
    rig.control("Open Coder").scroll_to_me();
    rig.harness.run();
    assert!(rig.has_label("BUILT IN"));
}

#[test]
fn an_installed_agent_s_page_is_read_only_and_says_where_it_comes_from() {
    let _trace = tracing_guard();
    let rig = on_page(lint(false), lint_page(false));
    assert!(rig.has_label("installed"));
    assert!(rig.has_label(INSTALLED_NOTE));
    assert!(rig.has_label(NOT_OURS));
    assert!(!rig.has_label("Edit Lint"));
    assert!(!rig.has_label("Remove lint from Leviath"));
    assert!(!rig.has_label("Versions"));
}

#[test]
fn an_installed_agent_the_user_saved_is_removed_after_a_confirmation() {
    let _trace = tracing_guard();
    let mut rig = on_page(lint(true), lint_page(true));
    press(&mut rig, "Remove lint from Leviath");
    assert!(rig.has_label("Remove “lint” from Leviath?"));
    rig.click("Remove");
    assert_eq!(
        rig.commands(),
        [Command::AgentPage(AgentPageCommand::Uninstall {
            agent: "lint".to_string(),
            name: "lint".to_string(),
            digest: "d1".to_string(),
        })]
    );
    assert!(rig.has_label(WORKING));
    rig.emit(Event::AgentPage(AgentPageEvent::Removed {
        agent: "lint".to_string(),
    }));
    rig.harness.run();
    assert!(rig.has_label("Removed from Leviath"));
    assert!(rig.has_label(REMOVED));
    rig.click("Back to Agents");
    assert!(rig.commands().contains(&Command::LoadAgents));
}

#[test]
fn a_project_agent_s_page_offers_no_place_in_leviath() {
    let _trace = tracing_guard();
    let rig = on_page(
        agent("video-maker", "Video maker"),
        agent_page(video_maker()),
    );
    assert!(!rig.has_label(SECTION));
    assert!(!rig.has_label(INSTALLED_NOTE));
}

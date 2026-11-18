//! Agents installed in Leviath for every project: listed in their own
//! section, their pages read-only, and a project agent saved there (asked
//! about when its name is taken) or removed, from its page.

use eframe::egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use polywright_core::agent_page::{AgentPage, AgentPageCommand, AgentPageEvent};
use polywright_core::saved_agents::{LeviathCopy, NameTaken};
use polywright_core::specialist::AgentSummary;
use polywright_core::{Command, Event};
use polywright_testkit::tracing_guard;

use super::Rig;
use crate::tests::fixtures::{agent, agent_page, video_maker};
use crate::views::agents::page::REMOVED;
use crate::views::agents::page::leviath::{
    INSTALLED_NOTE, NOT_OURS, SAVE, SAVE_INTRO, WORKING, saved_words, taken_words,
};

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

/// The video maker's page, which can be saved into Leviath.
fn savable() -> AgentPage {
    AgentPage {
        can_save: true,
        ..agent_page(video_maker())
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
fn a_project_agent_is_saved_under_the_name_typed() {
    let _trace = tracing_guard();
    let mut rig = on_page(agent("video-maker", "Video maker"), savable());
    assert!(rig.has_label(SAVE_INTRO));
    rig.type_into(Role::TextInput, "Name in Leviath", "-shared");
    press(&mut rig, SAVE);
    assert_eq!(
        rig.commands(),
        [Command::AgentPage(AgentPageCommand::Install {
            agent: "video-maker".to_string(),
            name: "video-maker-shared".to_string(),
            replace: None,
        })]
    );
    let saved = AgentPage {
        saved_as: Some(copy("video-maker-shared", true)),
        ..savable()
    };
    rig.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(saved))));
    rig.harness.run();
    assert!(rig.has_label(&saved_words("video-maker-shared")));
    press(&mut rig, "Remove video-maker-shared from Leviath");
    rig.click("Remove");
    assert_eq!(
        rig.commands(),
        [Command::AgentPage(AgentPageCommand::Uninstall {
            agent: "video-maker".to_string(),
            name: "video-maker-shared".to_string(),
            digest: "d1".to_string(),
        })]
    );
}

#[test]
fn a_name_taken_is_replaced_after_a_confirmation_kept_or_changed() {
    let _trace = tracing_guard();
    let mut rig = on_page(agent("video-maker", "Video maker"), savable());
    let taken = NameTaken {
        name: "video-maker".to_string(),
        digest: "d9".to_string(),
        saved: false,
    };
    let ask = |rig: &mut Rig, taken: &NameTaken| {
        rig.emit(Event::AgentPage(AgentPageEvent::NameTaken {
            agent: "video-maker".to_string(),
            taken: taken.clone(),
        }));
        rig.harness.run();
    };
    ask(&mut rig, &taken);
    assert!(rig.has_label(&taken_words(&taken)));
    press(&mut rig, "Replace it");
    assert!(rig.has_label("Replace “video-maker” in Leviath?"));
    rig.click("Replace");
    assert_eq!(
        rig.commands(),
        [Command::AgentPage(AgentPageCommand::Install {
            agent: "video-maker".to_string(),
            name: "video-maker".to_string(),
            replace: Some("d9".to_string()),
        })]
    );
    // Asked again, of one saved before: Keep it asks nothing.
    let ours = NameTaken {
        saved: true,
        ..taken
    };
    ask(&mut rig, &ours);
    assert!(rig.has_label(&taken_words(&ours)));
    press(&mut rig, "Keep it");
    assert!(rig.commands().is_empty());
    assert!(rig.has_label(SAVE_INTRO));
    // And another name saves under it.
    ask(&mut rig, &ours);
    rig.type_into(Role::TextInput, "Name in Leviath", "-2");
    press(&mut rig, "Save under this name");
    assert_eq!(
        rig.commands(),
        [Command::AgentPage(AgentPageCommand::Install {
            agent: "video-maker".to_string(),
            name: "video-maker-2".to_string(),
            replace: None,
        })]
    );
}

#[test]
fn a_project_agent_on_a_runner_without_installed_agents_offers_no_saving() {
    let _trace = tracing_guard();
    let rig = on_page(
        agent("video-maker", "Video maker"),
        agent_page(video_maker()),
    );
    assert!(!rig.has_label(SAVE_INTRO));
    assert!(rig.harness.query_all_by_label(SAVE).next().is_none());
}

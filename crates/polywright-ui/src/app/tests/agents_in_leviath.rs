//! Advanced's "PolyWright's agents in Leviath", and the setup checklist's
//! row for the agents that wait on the user.

use egui_kittest::kittest::Queryable;
use polywright_core::blueprints::{AgentBlueprint, BlueprintState};
use polywright_core::{Command, Event};
use polywright_testkit::tracing_guard;

use super::Rig;
use super::settings::settings_with;
use crate::screens::settings::SettingsSection;
use crate::tests::fixtures::ready_report;
use crate::theme::Tone;
use crate::views::settings_view::agents::{AGENTS, AGENTS_NOTE, UPDATE_ALL, row_note, summary};
use crate::views::setup_checklist::AGENTS_WHY;

fn agent(name: &str, label: &str, state: BlueprintState) -> AgentBlueprint {
    let installed = state != BlueprintState::Missing;
    AgentBlueprint {
        name: name.to_string(),
        agent: label.to_string(),
        state,
        kept: false,
        installed_version: installed.then(|| "0.3.0".to_string()),
        installed_digest: installed.then(|| format!("{name}-digest")),
        changes: match state {
            BlueprintState::Outdated => vec!["plan: effort low → high.".to_string()],
            _ => Vec::new(),
        },
    }
}

fn rows() -> Vec<AgentBlueprint> {
    vec![
        agent("polywright-coder", "Coder", BlueprintState::Outdated),
        agent(
            "polywright-investigator",
            "Investigator",
            BlueprintState::Current,
        ),
        agent(
            "polywright-scout",
            "Provider scout",
            BlueprintState::Missing,
        ),
        agent("polywright-filer", "Bug filer", BlueprintState::Modified),
    ]
}

fn advanced() -> Rig {
    settings_with(ready_report(), SettingsSection::Advanced)
}

#[test]
fn the_agents_are_read_only_when_the_user_asks() {
    let _trace = tracing_guard();
    let mut rig = advanced();
    assert!(rig.has_label(AGENTS_NOTE));
    assert!(rig.has_label("Not checked"));
    assert!(rig.commands().is_empty(), "nothing is read on its own");
    rig.reveal_and_click(&format!("Check: {AGENTS}"));
    assert_eq!(rig.commands(), [Command::CheckAgentBlueprints]);
    rig.emit(Event::AgentBlueprints {
        rows: Ok(rows()),
        installed: None,
    });
    rig.harness.run();
    assert!(rig.has_label("1 of 4 up to date"));
    assert!(rig.has_label("Coder"));
    assert!(rig.has_label_containing("Update available · 0.3.0 in Leviath"));
    assert!(rig.has_label_containing("plan: effort low → high."));
    assert!(rig.has_label("Up to date"));
    // Installing replaces nothing: it goes at once.
    rig.reveal_and_click("Install Provider scout");
    assert_eq!(
        rig.commands(),
        [Command::InstallAgentBlueprint {
            name: "polywright-scout".to_string(),
            installed: None,
        }]
    );
    rig.harness.run();
    rig.reveal_and_click(&format!("Check again: {AGENTS}"));
    assert_eq!(rig.commands(), [Command::CheckAgentBlueprints]);
}

#[test]
fn replacing_an_installed_agent_is_confirmed_and_pinned_to_the_copy_seen() {
    let _trace = tracing_guard();
    let mut rig = advanced();
    rig.emit(Event::AgentBlueprints {
        rows: Ok(rows()),
        installed: None,
    });
    rig.harness.run();
    rig.reveal_and_click("Update Coder");
    rig.harness.run();
    assert!(rig.has_label("Update the Coder agent?"));
    assert!(rig.commands().is_empty(), "asked first");
    let confirm = rig
        .harness
        .query_all_by_label("Update")
        .last()
        .expect("the confirmation's button");
    confirm.click_accesskit();
    rig.harness.step();
    rig.harness.step();
    assert_eq!(
        rig.commands(),
        [Command::InstallAgentBlueprint {
            name: "polywright-coder".to_string(),
            installed: Some("polywright-coder-digest".to_string()),
        }]
    );
    rig.harness.run();
    rig.reveal_and_click("Replace Bug filer");
    rig.harness.run();
    assert!(rig.has_label("Replace the Bug filer agent?"));
    assert!(rig.has_label_containing("The changes made there are lost."));
    // Pressed again, the button closes its question.
    rig.reveal_and_click("Replace Bug filer");
    rig.harness.run();
    assert!(rig.commands().is_empty());
}

#[test]
fn an_agent_being_installed_shows_it_and_a_failed_check_says_why() {
    let _trace = tracing_guard();
    let mut rig = advanced();
    rig.emit(Event::AgentBlueprints {
        rows: Ok(rows()),
        installed: None,
    });
    rig.harness.run();
    rig.reveal_and_click("Install Provider scout");
    rig.commands();
    // A second press while it installs sends nothing more.
    rig.reveal_and_click("Install Provider scout");
    assert!(rig.commands().is_empty());
    rig.emit(Event::AgentBlueprints {
        rows: Err("Leviath is busy".to_string()),
        installed: None,
    });
    rig.harness.run();
    assert!(rig.has_label("Couldn’t check"));
    assert!(rig.has_label("Leviath is busy"));
}

#[test]
fn the_summary_and_each_row_say_where_the_agents_stand() {
    let mut agents = crate::model::setup::AgentsInLeviath::default();
    assert_eq!(summary(&agents), ("Not checked".to_string(), Tone::Neutral));
    agents.arrived(Ok(vec![agent("a", "A", BlueprintState::Current)]), None);
    assert_eq!(
        summary(&agents),
        ("All up to date".to_string(), Tone::Success)
    );
    agents.arrived(Ok(rows()), None);
    assert_eq!(
        summary(&agents),
        ("1 of 4 up to date".to_string(), Tone::Warning)
    );
    agents.arrived(Err("down".to_string()), None);
    assert_eq!(
        summary(&agents),
        ("Couldn’t check".to_string(), Tone::Warning)
    );
    let mut kept = agent("polywright-filer", "Bug filer", BlueprintState::Modified);
    kept.kept = true;
    kept.installed_version = Some(String::new());
    assert_eq!(row_note(&kept), "Changed outside PolyWright (kept yours)");
    assert_eq!(
        row_note(&agent("polywright-scout", "Scout", BlueprintState::Missing)),
        "Not installed"
    );
}

#[test]
fn with_no_project_open_the_agents_wait_for_one() {
    let _trace = tracing_guard();
    let mut rig = super::Setup {
        config: super::LaunchConfig {
            project: None,
            ..super::config()
        },
        ..super::Setup::default()
    }
    .build();
    rig.harness
        .state_mut()
        .open_settings(Some(SettingsSection::Advanced));
    rig.harness.run();
    assert!(rig.has_label(crate::views::settings_view::agents::NO_PROJECT));
}

#[test]
fn the_checklist_lists_the_agents_that_wait_on_the_user() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Setup);
    assert!(!rig.has_label(AGENTS), "listed only once checked");
    rig.emit(Event::AgentBlueprints {
        rows: Ok(rows()),
        installed: None,
    });
    rig.harness.run();
    assert!(rig.has_label(AGENTS));
    assert!(rig.has_label("2 to review"));
    assert!(rig.has_label_containing(AGENTS_WHY) || rig.has_label("Review"));
    rig.reveal_and_click("Review");
    rig.harness.run();
    assert!(rig.has_label(AGENTS_NOTE), "it opened Advanced");
}

#[test]
fn every_outdated_agent_is_updated_at_once_once_confirmed() {
    let _trace = tracing_guard();
    let mut rig = advanced();
    let mut both = rows();
    both.push(agent(
        "polywright-designer",
        "Panel designer",
        BlueprintState::Outdated,
    ));
    rig.emit(Event::AgentBlueprints {
        rows: Ok(both),
        installed: None,
    });
    rig.harness.run();
    assert!(rig.has_label("2 of PolyWright’s agents have a newer version."));
    rig.reveal_and_click(&format!("{UPDATE_ALL}: {AGENTS}"));
    rig.harness.run();
    assert!(rig.has_label("Update 2 agents?"));
    assert!(rig.commands().is_empty(), "asked first");
    rig.reveal_and_click(UPDATE_ALL);
    assert_eq!(
        rig.commands(),
        [
            Command::InstallAgentBlueprint {
                name: "polywright-coder".to_string(),
                installed: Some("polywright-coder-digest".to_string()),
            },
            Command::InstallAgentBlueprint {
                name: "polywright-designer".to_string(),
                installed: Some("polywright-designer-digest".to_string()),
            },
        ]
    );
    rig.harness.run();
    // While they update there is nothing left to update at once, and each
    // row waits for its own answer.
    assert!(!rig.has_label(&format!("{UPDATE_ALL}: {AGENTS}")));
    rig.reveal_and_click("Update Coder");
    assert!(rig.commands().is_empty(), "pending");
    rig.emit(Event::AgentBlueprints {
        rows: Ok(rows()),
        installed: Some("polywright-coder".to_string()),
    });
    rig.harness.run();
    assert!(!rig.has_label(&format!("{UPDATE_ALL}: {AGENTS}")));
    rig.reveal_and_click("Update Coder");
    rig.harness.run();
    assert!(
        rig.has_label("Update the Coder agent?"),
        "the coder answered"
    );
}

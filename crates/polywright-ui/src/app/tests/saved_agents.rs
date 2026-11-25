//! Agents installed in Leviath for every project: listed in their own
//! section, their pages read-only, and one the user saved removed from its
//! page; a project agent saved for every project from its page, a name
//! something else holds asked about; and an agent for every project used
//! for one of this project's kinds.

use polywright_core::agent_page::{AgentPage, AgentPageCommand, AgentPageEvent, Fit, Share};
use polywright_core::saved_agents::{LeviathCopy, NameTaken};
use polywright_core::specialist::AgentSummary;
use polywright_core::{Command, Event};
use polywright_testkit::tracing_guard;

use super::Rig;
use crate::tests::fixtures::{agent, agent_page, video_maker};
use crate::views::agents::page::REMOVED;
use crate::views::agents::page::leviath::{
    CHANGED, FITS_NONE, INSTALLED_NOTE, NOT_OURS, PRESET_NOTE, SAVE, SAVE_INTRO, SECTION, WORKING,
    lacks_words, saved_words, taken_words,
};

fn copy(name: &str, saved: bool) -> LeviathCopy {
    LeviathCopy {
        name: name.to_string(),
        digest: "d1".to_string(),
        version: "1".to_string(),
        saved,
        preset: false,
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
    assert!(rig.has_label("FOR EVERY PROJECT"));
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
    assert!(!rig.has_label("Remove lint from every project"));
    assert!(!rig.has_label("Versions"));
}

#[test]
fn an_installed_agent_the_user_saved_is_removed_after_a_confirmation() {
    let _trace = tracing_guard();
    let mut rig = on_page(lint(true), lint_page(true));
    press(&mut rig, "Remove lint from every project");
    assert!(rig.has_label("Remove “lint” from every project?"));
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
    assert!(rig.has_label("Removed from every project"));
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

/// The video maker's page, standing as `share` for every project.
fn sharing(share: Share) -> Rig {
    let page = AgentPage {
        share: Some(share),
        ..agent_page(video_maker())
    };
    on_page(agent("video-maker", "Video maker"), page)
}

/// What saving the video maker sends, replacing `replace`.
fn save(replace: Option<&str>) -> Command {
    Command::AgentPage(AgentPageCommand::Save {
        agent: "video-maker".to_string(),
        replace: replace.map(str::to_string),
    })
}

#[test]
fn a_project_agent_is_saved_for_every_project_and_a_name_taken_is_asked_about() {
    let _trace = tracing_guard();
    let mut rig = sharing(Share::Unsaved {
        name: "video-maker".to_string(),
    });
    assert!(rig.has_label(SAVE_INTRO));
    press(&mut rig, SAVE);
    assert_eq!(rig.commands(), [save(None)]);
    assert!(rig.has_label(WORKING));
    let taken = NameTaken {
        name: "video-maker".to_string(),
        digest: "d7".to_string(),
        saved: false,
    };
    let asked = || {
        Event::AgentPage(AgentPageEvent::NameTaken {
            agent: "video-maker".to_string(),
            taken: taken.clone(),
        })
    };
    rig.emit(asked());
    rig.harness.run();
    assert!(rig.has_label(&taken_words(&taken)));
    press(&mut rig, "Replace it");
    assert!(rig.has_label("Replace “video-maker” for every project?"));
    rig.click("Replace");
    assert_eq!(rig.commands(), [save(Some("d7"))]);
    // Kept: nothing is sent, and the card offers to save again.
    rig.emit(asked());
    rig.harness.run();
    press(&mut rig, "Keep it");
    assert!(rig.commands().is_empty());
    assert!(rig.has_label(SAVE_INTRO));
    let saved = NameTaken {
        saved: true,
        ..taken
    };
    assert!(taken_words(&saved).contains("from another agent"));
}

#[test]
fn a_saved_agent_says_so_offers_to_save_its_changes_and_is_removed() {
    let _trace = tracing_guard();
    let copy = LeviathCopy {
        preset: true,
        ..copy("video-maker", true)
    };
    let mut rig = sharing(Share::Saved {
        copy: copy.clone(),
        current: false,
    });
    assert!(rig.has_label(&saved_words("video-maker")));
    assert!(rig.has_label(CHANGED));
    press(&mut rig, "Save again");
    assert_eq!(rig.commands(), [save(None)]);
    rig.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(
        AgentPage {
            share: Some(Share::Saved {
                copy,
                current: true,
            }),
            ..agent_page(video_maker())
        },
    ))));
    rig.harness.run();
    assert!(!rig.has_label(CHANGED));
    press(&mut rig, "Remove video-maker from every project");
    rig.click("Remove");
    assert_eq!(
        rig.commands(),
        [Command::AgentPage(AgentPageCommand::Uninstall {
            agent: "video-maker".to_string(),
            name: "video-maker".to_string(),
            digest: "d1".to_string(),
        })]
    );
}

#[test]
fn an_agent_that_can_t_be_saved_says_why_and_offers_nothing() {
    let _trace = tracing_guard();
    let why = "It hands work to `helper`, another of this project's agents.";
    let rig = sharing(Share::Cannot(why.to_string()));
    assert!(rig.has_label(why));
    assert!(!rig.has_label(SAVE));
}

/// A preset's page, fitting as `fits`.
fn preset_page(fits: Vec<Fit>) -> Rig {
    let copy = LeviathCopy {
        preset: true,
        version: String::new(),
        ..copy("lint", true)
    };
    let listed = AgentSummary {
        installed: Some(copy.clone()),
        ..lint(true)
    };
    let page = AgentPage {
        installed: Some(copy),
        summary: listed.clone(),
        fits,
        ..lint_page(true)
    };
    on_page(listed, page)
}

#[test]
fn an_agent_for_every_project_is_used_for_a_kind_it_fits() {
    let _trace = tracing_guard();
    let lacks = vec!["`note` has no piece that takes it".to_string()];
    let fits = vec![
        Fit {
            kind: Some("shot".to_string()),
            problems: Vec::new(),
        },
        Fit {
            kind: Some("note".to_string()),
            problems: lacks.clone(),
        },
    ];
    let mut rig = preset_page(fits);
    assert!(rig.has_label(PRESET_NOTE));
    assert!(rig.has_label("Remove lint from every project"));
    assert!(rig.has_label(&lacks_words(Some("note"), &lacks)));
    assert!(!rig.has_label(FITS_NONE));
    press(&mut rig, "Use for shot items");
    assert_eq!(
        rig.commands(),
        [Command::AgentPage(AgentPageCommand::Use {
            agent: "lint".to_string(),
            kind: Some("shot".to_string()),
        })]
    );
    assert!(rig.has_label(WORKING));
}

#[test]
fn an_agent_for_every_project_that_fits_nothing_says_what_it_lacks() {
    let _trace = tracing_guard();
    let lacks = vec!["a kind".to_string()];
    let rig = preset_page(vec![Fit {
        kind: None,
        problems: lacks.clone(),
    }]);
    assert!(rig.has_label(FITS_NONE));
    assert!(rig.has_label(&lacks_words(None, &lacks)));
    let mut rig = preset_page(vec![Fit {
        kind: None,
        problems: Vec::new(),
    }]);
    press(&mut rig, "Use in this project");
    assert_eq!(
        rig.commands(),
        [Command::AgentPage(AgentPageCommand::Use {
            agent: "lint".to_string(),
            kind: None,
        })]
    );
}

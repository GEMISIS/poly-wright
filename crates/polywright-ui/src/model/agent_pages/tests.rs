//! Agents' pages: asked for, arrived, refused, changed and saved, and the
//! worker gone.

use polywright_core::agent_page::{AgentPageCommand, AgentPageEvent};

use super::*;
use crate::tests::fixtures::{agent_page, video_maker};

fn load(id: &str) -> AgentPageCommand {
    AgentPageCommand::Load(id.to_string())
}

fn save(agent: ProjectSpecialist) -> AgentPageCommand {
    AgentPageCommand::Save {
        agent: Box::new(agent),
        summary: "Renamed it".to_string(),
    }
}

/// Pages with the video maker read.
fn read() -> AgentPages {
    let mut pages = AgentPages::default();
    pages.apply(AgentPageEvent::Loaded(Box::new(agent_page(video_maker()))));
    pages
}

#[test]
fn a_page_waits_for_the_agent_then_shows_it() {
    let mut pages = AgentPages::default();
    assert_eq!(pages.get("video-maker"), None);
    pages.sent(&load("video-maker"));
    let state = pages.get("video-maker").unwrap();
    assert!(state.loading);
    assert_eq!(state.page, None);
    let page = agent_page(video_maker());
    pages.apply(AgentPageEvent::Loaded(Box::new(page.clone())));
    let state = pages.get("video-maker").unwrap();
    assert!(!state.loading);
    assert_eq!(state.page.as_ref(), Some(&page));
}

#[test]
fn a_refusal_is_kept_until_the_page_asks_again_and_the_agent_stays() {
    let mut pages = read();
    let page = agent_page(video_maker());
    pages.sent(&load("video-maker"));
    let gone = vec!["There's no agent called \"video-maker\".".to_string()];
    pages.apply(AgentPageEvent::Refused {
        agent: "video-maker".to_string(),
        problems: gone.clone(),
    });
    let state = pages.get("video-maker").unwrap();
    assert!(!state.loading);
    assert_eq!(state.problems, gone);
    assert_eq!(state.page.as_ref(), Some(&page), "what it showed stays");
    pages.sent(&load("video-maker"));
    assert!(pages.get("video-maker").unwrap().problems.is_empty());
}

#[test]
fn a_draft_starts_from_the_agent_and_says_when_it_differs() {
    let mut pages = AgentPages::default();
    pages.edit("video-maker");
    assert_eq!(pages.get("video-maker"), None, "nothing to change yet");
    pages.sent(&load("video-maker"));
    pages.edit("video-maker");
    assert_eq!(pages.draft_mut("video-maker"), None, "not arrived yet");
    let mut pages = read();
    assert!(!pages.get("video-maker").unwrap().changed());
    pages.edit("video-maker");
    let state = pages.get("video-maker").unwrap();
    assert_eq!(state.draft.as_ref(), Some(&video_maker()));
    assert!(!state.changed());
    pages.draft_mut("video-maker").unwrap().name = "Reel maker".to_string();
    assert!(pages.get("video-maker").unwrap().changed());
    // Editing again keeps the draft.
    pages.edit("video-maker");
    assert_eq!(pages.draft_mut("video-maker").unwrap().name, "Reel maker");
    assert_eq!(pages.draft_mut("nobody"), None);
}

#[test]
fn a_refused_change_keeps_its_draft_and_a_saved_one_ends_it() {
    let mut pages = read();
    pages.edit("video-maker");
    let draft = pages.draft_mut("video-maker").unwrap();
    draft.name = "Reel maker".to_string();
    let draft = draft.clone();
    pages.sent(&save(draft.clone()));
    assert!(pages.get("video-maker").unwrap().saving);
    pages.apply(AgentPageEvent::Refused {
        agent: "video-maker".to_string(),
        problems: vec!["Bad.".to_string()],
    });
    let state = pages.get("video-maker").unwrap();
    assert!(!state.saving);
    assert_eq!(state.problems, ["Bad."]);
    assert_eq!(state.draft.as_ref(), Some(&draft));
    pages.sent(&save(draft.clone()));
    assert!(pages.get("video-maker").unwrap().problems.is_empty());
    let mut page = agent_page(draft);
    page.specialist.description = "Checked.".to_string();
    pages.apply(AgentPageEvent::Saved(Box::new(page.clone())));
    let state = pages.get("video-maker").unwrap();
    assert!(!state.saving);
    assert_eq!(state.draft, None);
    assert_eq!(state.page.as_ref(), Some(&page));
}

#[test]
fn going_back_to_a_version_waits_like_a_save() {
    let mut pages = read();
    pages.sent(&AgentPageCommand::Restore {
        agent: "video-maker".to_string(),
        seq: 1,
    });
    assert!(pages.get("video-maker").unwrap().saving);
}

#[test]
fn discarding_drops_the_draft_and_what_was_refused() {
    let mut pages = read();
    pages.edit("video-maker");
    pages.apply(AgentPageEvent::Refused {
        agent: "video-maker".to_string(),
        problems: vec!["Bad.".to_string()],
    });
    pages.discard("video-maker");
    let state = pages.get("video-maker").unwrap();
    assert_eq!(state.draft, None);
    assert!(state.problems.is_empty());
    pages.discard("nobody");
    assert_eq!(pages.get("nobody"), None);
}

#[test]
fn a_stopped_worker_ends_every_wait_and_says_why() {
    let mut pages = read();
    pages.sent(&load("a"));
    pages.edit("video-maker");
    let draft = pages.draft_mut("video-maker").unwrap().clone();
    pages.sent(&save(draft));
    pages.sent(&load("b"));
    pages.apply(AgentPageEvent::Loaded(Box::new(agent_page(
        crate::tests::fixtures::mesh_specialist(),
    ))));
    pages.worker_stopped("Gone.");
    for id in ["a", "video-maker"] {
        let waiting = pages.get(id).unwrap();
        assert!(!waiting.loading && !waiting.saving, "{id}");
        assert_eq!(waiting.problems, ["Gone."], "{id}");
    }
    assert!(pages.get("mesh-checker").unwrap().problems.is_empty());
}

#[test]
fn saving_into_leviath_waits_then_asks_about_a_name_taken_until_answered() {
    let mut pages = read();
    let install = AgentPageCommand::Install {
        agent: "video-maker".to_string(),
        name: "clips".to_string(),
        replace: None,
    };
    pages.sent(&install);
    assert!(pages.get("video-maker").unwrap().leviath_busy);
    let taken = polywright_core::saved_agents::NameTaken {
        name: "clips".to_string(),
        digest: "d".to_string(),
        saved: false,
    };
    pages.apply(AgentPageEvent::NameTaken {
        agent: "video-maker".to_string(),
        taken: taken.clone(),
    });
    let state = pages.get("video-maker").unwrap();
    assert!(!state.leviath_busy);
    assert_eq!(state.taken.as_ref(), Some(&taken));
    pages.keep_taken("video-maker");
    assert_eq!(pages.get("video-maker").unwrap().taken, None);
    pages.keep_taken("nobody");
    assert_eq!(pages.get("nobody"), None);
    pages.sent(&install);
    pages.worker_stopped("Gone.");
    assert!(!pages.get("video-maker").unwrap().leviath_busy);
    pages.sent(&install);
    pages.apply(AgentPageEvent::Refused {
        agent: "video-maker".to_string(),
        problems: vec!["No.".to_string()],
    });
    assert!(!pages.get("video-maker").unwrap().leviath_busy);
}

#[test]
fn an_installed_agent_removed_leaves_its_page_saying_so() {
    let mut pages = read();
    pages.sent(&AgentPageCommand::Uninstall {
        agent: "video-maker".to_string(),
        name: "video-maker".to_string(),
        digest: "d".to_string(),
    });
    pages.apply(AgentPageEvent::Removed {
        agent: "video-maker".to_string(),
    });
    let state = pages.get("video-maker").unwrap();
    assert!(state.removed && !state.leviath_busy && state.page.is_none());
    pages.apply(AgentPageEvent::Loaded(Box::new(agent_page(video_maker()))));
    assert!(!pages.get("video-maker").unwrap().removed);
}

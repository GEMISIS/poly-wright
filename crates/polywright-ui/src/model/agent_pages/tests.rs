//! Agents' pages: asked for, arrived, refused, removed from Leviath, and
//! the worker gone.

use polywright_core::agent_page::{AgentPageCommand, AgentPageEvent};

use super::*;
use crate::tests::fixtures::{agent_page, video_maker};

fn load(id: &str) -> AgentPageCommand {
    AgentPageCommand::Load(id.to_string())
}

fn uninstall(id: &str) -> AgentPageCommand {
    AgentPageCommand::Uninstall {
        agent: id.to_string(),
        name: id.to_string(),
        digest: "d".to_string(),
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
fn a_stopped_worker_ends_every_wait_and_says_why() {
    let mut pages = read();
    pages.sent(&load("a"));
    pages.sent(&uninstall("video-maker"));
    assert!(pages.get("video-maker").unwrap().leviath_busy);
    pages.sent(&load("b"));
    pages.apply(AgentPageEvent::Loaded(Box::new(agent_page(
        crate::tests::fixtures::mesh_specialist(),
    ))));
    pages.worker_stopped("Gone.");
    for id in ["a", "video-maker"] {
        let waiting = pages.get(id).unwrap();
        assert!(!waiting.loading && !waiting.leviath_busy, "{id}");
        assert_eq!(waiting.problems, ["Gone."], "{id}");
    }
    assert!(pages.get("mesh-checker").unwrap().problems.is_empty());
    // A removal refused stops waiting too.
    pages.sent(&uninstall("video-maker"));
    pages.apply(AgentPageEvent::Refused {
        agent: "video-maker".to_string(),
        problems: vec!["No.".to_string()],
    });
    assert!(!pages.get("video-maker").unwrap().leviath_busy);
}

#[test]
fn an_installed_agent_removed_leaves_its_page_saying_so() {
    let mut pages = read();
    pages.sent(&uninstall("video-maker"));
    pages.apply(AgentPageEvent::Removed {
        agent: "video-maker".to_string(),
    });
    let state = pages.get("video-maker").unwrap();
    assert!(state.removed && !state.leviath_busy && state.page.is_none());
    pages.apply(AgentPageEvent::Loaded(Box::new(agent_page(video_maker()))));
    assert!(!pages.get("video-maker").unwrap().removed);
}

#[test]
fn a_name_taken_is_asked_until_answered_or_sent_again() {
    let mut pages = read();
    let save = AgentPageCommand::Save {
        agent: "video-maker".to_string(),
        replace: None,
    };
    pages.sent(&save);
    assert!(pages.get("video-maker").unwrap().leviath_busy);
    let taken = polywright_core::saved_agents::NameTaken {
        name: "video-maker".to_string(),
        digest: "d".to_string(),
        saved: true,
    };
    pages.apply(AgentPageEvent::NameTaken {
        agent: "video-maker".to_string(),
        taken: taken.clone(),
    });
    let state = pages.get("video-maker").unwrap();
    assert!(!state.leviath_busy);
    assert_eq!(state.taken.as_ref(), Some(&taken));
    pages.keep_taken("video-maker");
    assert!(pages.get("video-maker").unwrap().taken.is_none());
    pages.keep_taken("nobody");
    // Asked again, then sent: the question goes with the send.
    pages.apply(AgentPageEvent::NameTaken {
        agent: "video-maker".to_string(),
        taken,
    });
    let used = AgentPageCommand::Use {
        agent: "video-maker".to_string(),
        kind: None,
    };
    pages.sent(&used);
    let state = pages.get("video-maker").unwrap();
    assert!(state.taken.is_none() && state.leviath_busy);
    pages.apply(AgentPageEvent::Loaded(Box::new(agent_page(video_maker()))));
    assert!(!pages.get("video-maker").unwrap().leviath_busy);
}

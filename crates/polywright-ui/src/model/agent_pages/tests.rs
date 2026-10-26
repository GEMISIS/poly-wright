//! Agents' pages: asked for, arrived, refused, and the worker gone.

use polywright_core::agent_page::{AgentPageCommand, AgentPageEvent};

use super::*;
use crate::tests::fixtures::{agent_page, video_maker};

fn load(id: &str) -> AgentPageCommand {
    AgentPageCommand::Load(id.to_string())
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
    let mut pages = AgentPages::default();
    let page = agent_page(video_maker());
    pages.apply(AgentPageEvent::Loaded(Box::new(page.clone())));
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
    let mut pages = AgentPages::default();
    pages.sent(&load("a"));
    pages.apply(AgentPageEvent::Loaded(Box::new(agent_page(video_maker()))));
    pages.worker_stopped("Gone.");
    let waiting = pages.get("a").unwrap();
    assert!(!waiting.loading);
    assert_eq!(waiting.problems, ["Gone."]);
    assert!(pages.get("video-maker").unwrap().problems.is_empty());
}

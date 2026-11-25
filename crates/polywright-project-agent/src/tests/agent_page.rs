//! An agent's page: a project agent read from its file, a built-in one from
//! the catalog, and one there is no longer any of.

use polywright_core::agent_page::{AgentPage, AgentPageCommand, AgentPageEvent};
use polywright_core::specialist::{AgentUpdate, ProjectSpecialist};
use polywright_core::store::StateStore;
use polywright_core::{Command, Event};

use super::routing::mine;
use super::support::*;

fn load(id: &str) -> Command {
    Command::AgentPage(AgentPageCommand::Load(id.to_string()))
}

/// The next news for an agent's page.
fn page_news(h: &mut Harness) -> AgentPageEvent {
    match h.next("the page", &|e| matches!(e, Event::AgentPage(_))) {
        Event::AgentPage(event) => event,
        other => unreachable!("{other:?}"),
    }
}

/// The next page that arrives.
fn page(h: &mut Harness) -> AgentPage {
    match page_news(h) {
        AgentPageEvent::Loaded(page) => *page,
        other => unreachable!("{other:?}"),
    }
}

/// A rig with the project agent `tidy` saved in the old format.
fn with_tidy() -> (Rig, ProjectSpecialist) {
    let rig = Rig::new(Vec::new());
    let tidy = mine("tidy", Vec::new(), true);
    rig.store.inner.save_specialist(&tidy).unwrap();
    (rig, tidy)
}

#[test]
fn an_old_agent_s_page_is_its_file_with_no_models_and_the_offer_to_update_it() {
    let (rig, tidy) = with_tidy();
    let mut h = rig.start();
    h.send(load("tidy"));
    let shown = page(&mut h);
    assert!(!shown.built_in);
    assert_eq!(shown.specialist, tidy);
    assert_eq!(shown.summary.id, "tidy");
    assert_eq!(shown.summary.name, "tidy name");
    // It no longer runs: no stage has a model to pick.
    assert_eq!(shown.summary.status, None);
    assert!(
        matches!(shown.summary.update, Some(AgentUpdate::Convert { .. })),
        "{:?}",
        shown.summary.update
    );
    h.stop();
}

#[test]
fn a_built_in_agent_s_page_is_its_catalog_graph() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(load("coder"));
    let shown = page(&mut h);
    let coder = catalog().specialist("coder").unwrap().clone();
    assert!(shown.built_in);
    assert_eq!(shown.specialist.name, coder.name);
    assert_eq!(shown.specialist.graph, coder.graph);
    assert_eq!(shown.specialist.focus, None);
    assert!(shown.summary.built_in);
    h.stop();
}

#[test]
fn an_agent_there_is_none_of_is_refused_in_plain_words() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(load("nobody"));
    assert_eq!(
        page_news(&mut h),
        AgentPageEvent::Refused {
            agent: "nobody".to_string(),
            problems: vec![
                "There's no agent called \"nobody\" in this project any more.".to_string()
            ],
        }
    );
    h.stop();
}

//! Old agents brought to the new kind of agent, end to end on the
//! scripted backend: opening and listing a project converts nothing, the
//! user's click converts and keeps each old file, going back puts it back,
//! and what can't be converted is refused saying why.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use polywright_context::testing::Seed;
use polywright_context::{FsItems, ItemStore};
use polywright_core::agent_page::{AgentPageCommand, AgentPageEvent};
use polywright_core::specialist::{AgentSummary, AgentUpdate, ProjectSpecialist};
use polywright_core::store::{FsStateStore, StateStore};
use polywright_core::worker::InvokeAsk;
use polywright_core::{Command, Event, Project, Subject, channel};
use polywright_testkit::projects::{SAVED_AGENT_PROJECTS, hop_run15, saved_agents_project};
use polywright_testkit::wait_until;

use super::support::*;
use crate::run_service;

/// A rig whose project holds the kinds and saved agents of the project at
/// `root`, read as the store on disk reads them.
fn seeded(root: &Path) -> Rig {
    let rig = Rig::new(Vec::new());
    for kind in FsItems::new(root).load_kinds().unwrap() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    for agent in olds(root) {
        rig.store.inner.save_specialist(&agent).unwrap();
    }
    rig
}

/// The saved agents of the project at `root`.
fn olds(root: &Path) -> Vec<ProjectSpecialist> {
    FsStateStore::new(root).load_specialists().unwrap()
}

/// A rig on the film's saved agents, and those agents as saved.
fn film() -> (Rig, Vec<ProjectSpecialist>) {
    let dir = tempfile::tempdir().unwrap();
    saved_agents_project("movie-live6", dir.path());
    (seeded(dir.path()), olds(dir.path()))
}

/// The next list of agents.
fn agents(h: &mut Harness) -> Vec<AgentSummary> {
    match h.next("the agents", &|e| matches!(e, Event::Agents(_))) {
        Event::Agents(list) => list,
        other => unreachable!("{other:?}"),
    }
}

/// What `list` offers the agent `id`.
fn offered(list: &[AgentSummary], id: &str) -> Option<AgentUpdate> {
    let agent = list.iter().find(|agent| agent.id == id).unwrap();
    agent.update.clone()
}

/// The next page shown, for the agent `id`.
fn page(h: &mut Harness, id: &str) -> Option<AgentUpdate> {
    let event = h.next("the agent's page", &|e| {
        matches!(e, Event::AgentPage(AgentPageEvent::Loaded(page)) if page.specialist.id == id)
    });
    match event {
        Event::AgentPage(AgentPageEvent::Loaded(page)) => page.summary.update,
        other => unreachable!("{other:?}"),
    }
}

/// Every decision the ledger holds, by its summary.
fn decided(h: &Harness) -> Vec<String> {
    let ledger = h.rig.store.inner.load_decisions().unwrap();
    ledger.into_iter().map(|record| record.summary).collect()
}

#[test]
fn opening_hop_run15_and_listing_its_agents_converts_nothing_and_offers_what_each_can_become() {
    let rig = seeded(&hop_run15());
    let before = rig.store.inner.load_specialists().unwrap();
    let mut h = rig.start();
    h.open();
    h.send(Command::LoadAgents);
    let list = agents(&mut h);
    let convert = |block: &str, makes: &str| {
        Some(AgentUpdate::Convert {
            block: block.to_owned(),
            makes: makes.to_owned(),
        })
    };
    assert_eq!(
        offered(&list, "composer"),
        convert("polywright-make-music", "level.music")
    );
    assert_eq!(
        offered(&list, "sound-designer"),
        convert("polywright-make-sound", "sound_effect.audio")
    );
    let recreate = offered(&list, "sprite-artist");
    assert!(
        matches!(&recreate, Some(AgentUpdate::Recreate { why }) if why.starts_with("it makes more than one piece")),
        "{recreate:?}"
    );
    // A map is the data block's, and work on the code the code block's.
    assert_eq!(
        offered(&list, "level-designer"),
        convert("polywright-make-data", "level.map")
    );
    assert_eq!(
        offered(&list, "godot-developer"),
        convert("polywright-make-code", crate::agent_convert::WHOLE_PROJECT)
    );
    // Built-in agents are offered nothing.
    assert_eq!(offered(&list, "coder"), None);
    // Each page says the same, and reading it writes nothing either.
    for agent in &before {
        let id = agent.id.clone();
        h.send(Command::AgentPage(AgentPageCommand::Load(id.clone())));
        assert_eq!(page(&mut h, &id), offered(&list, &id));
    }
    let store = &h.rig.store.inner;
    assert_eq!(store.load_specialists().unwrap(), before);
    assert_eq!(store.load_hookups().unwrap(), Vec::new());
    assert_eq!(store.load_old_agents().unwrap(), Vec::new());
    assert_eq!(decided(&h), Vec::<String>::new());
    h.stop();
}

#[test]
fn updating_keeps_each_old_file_and_going_back_puts_it_in_place() {
    let (rig, saved) = film();
    let mut h = rig.start();
    let ids = ["storyboard-artist", "character-reference-artist"].map(str::to_owned);
    h.send(Command::UpdateAgents(ids.to_vec()));
    let list = agents(&mut h);
    assert_eq!(offered(&list, "storyboard-artist"), Some(AgentUpdate::Undo));
    assert_eq!(
        offered(&list, "character-reference-artist"),
        Some(AgentUpdate::Undo)
    );
    // The page of each, should it be open, shows it as it is now.
    assert_eq!(page(&mut h, "storyboard-artist"), Some(AgentUpdate::Undo));
    let store = &h.rig.store.inner;
    let hooked: Vec<String> = store
        .load_hookups()
        .unwrap()
        .into_iter()
        .map(|h| h.id)
        .collect();
    assert_eq!(hooked, ids.iter().rev().cloned().collect::<Vec<_>>());
    let left: Vec<String> = store
        .load_specialists()
        .unwrap()
        .into_iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(left, ["beat-video-generator", "location-reference-artist"]);
    let kept = store.load_old_agents().unwrap();
    let was = |id: &str| saved.iter().find(|old| old.id == id).unwrap().clone();
    assert_eq!(
        kept,
        [was("character-reference-artist"), was("storyboard-artist")]
    );
    assert_eq!(
        decided(&h),
        [
            "Updated the agent \"Storyboard Artist\" to a hookup of polywright-make-image",
            "Updated the agent \"Character Reference Artist\" to a hookup of \
             polywright-make-image",
        ]
    );
    // Going back puts the old file where the hookup was.
    h.send(Command::UndoAgentUpdate("storyboard-artist".to_owned()));
    let list = agents(&mut h);
    assert_eq!(
        offered(&list, "storyboard-artist"),
        Some(AgentUpdate::Convert {
            block: "polywright-make-image".to_owned(),
            makes: "frame.picture".to_owned(),
        })
    );
    page(&mut h, "storyboard-artist");
    let store = &h.rig.store.inner;
    let back = store.load_specialists().unwrap();
    assert!(back.contains(&was("storyboard-artist")));
    assert_eq!(
        store.load_old_agents().unwrap(),
        [was("character-reference-artist")]
    );
    assert!(decided(&h).contains(&"Put the agent \"Storyboard Artist\" back as it was".to_owned()));
    // Removing an updated agent takes its kept file with it.
    h.send(Command::RemoveSpecialist(
        "character-reference-artist".to_owned(),
    ));
    agents(&mut h);
    let store = &h.rig.store.inner;
    assert_eq!(store.load_old_agents().unwrap(), Vec::new());
    assert_eq!(store.load_hookups().unwrap(), Vec::new());
    h.stop();
}

#[test]
fn what_can_t_be_updated_is_refused_saying_why_and_nothing_is_written() {
    let rig = seeded(&hop_run15());
    let before = rig.store.inner.load_specialists().unwrap();
    let mut h = rig.start();
    let ids = ["sprite-artist", "nobody"].map(str::to_owned);
    h.send(Command::UpdateAgents(ids.to_vec()));
    let refused = h.refused(&Subject::Settings);
    assert_eq!(
        refused,
        "The Sprite Artist agent can't be updated by itself: it makes more than one piece \
         (hero.sprite, enemy.sprite, tileset.sheet), and an agent of the new kind makes one \
         piece, so it is set up again as one for each. Agents that make one piece a block makes \
         (a picture, sound or clip, a sprite's frames, a tile set, a long sound or clip, a map \
         or other data, a text) or none can. There's no agent \"nobody\" saved with a graph of \
         its own in this project, so there is nothing to update."
    );
    // The kinds can't be read: nothing is updated.
    h.rig.store.fail.set("load_kinds");
    h.send(Command::UpdateAgents(vec!["composer".to_owned()]));
    assert!(
        h.refused(&Subject::Settings)
            .starts_with("The Composer agent wasn't updated: the project's kinds can't be read"),
    );
    h.rig.store.fail.clear("load_kinds");
    // Its old file can't be kept: it isn't updated.
    h.rig.store.fail.set("keep_old_agent");
    h.send(Command::UpdateAgents(vec!["composer".to_owned()]));
    assert!(
        h.refused(&Subject::Settings)
            .starts_with("The Composer agent wasn't updated: "),
    );
    let store = &h.rig.store.inner;
    assert_eq!(store.load_specialists().unwrap(), before);
    assert_eq!(store.load_hookups().unwrap(), Vec::new());
    h.stop();
}

#[test]
fn going_back_is_refused_with_nothing_kept_or_when_the_old_file_can_t_be_written() {
    let (rig, _) = film();
    let mut h = rig.start();
    h.send(Command::UndoAgentUpdate("storyboard-artist".to_owned()));
    assert_eq!(
        h.refused(&Subject::Settings),
        "No earlier version of \"storyboard-artist\" is kept, so there is nothing to go back to."
    );
    h.send(Command::UpdateAgents(vec!["storyboard-artist".to_owned()]));
    agents(&mut h);
    h.rig.store.fail.set("save_specialist");
    h.send(Command::UndoAgentUpdate("storyboard-artist".to_owned()));
    assert!(
        h.refused(&Subject::Settings)
            .starts_with("The Storyboard Artist agent couldn't go back: "),
    );
    h.rig.store.fail.clear("save_specialist");
    // Removing it, when its kept file can't go, is refused.
    h.rig.store.fail.set("remove_old_agent");
    h.send(Command::RemoveSpecialist("storyboard-artist".to_owned()));
    assert!(
        h.refused(&Subject::Settings)
            .starts_with("Couldn't remove the specialist: ")
    );
    h.stop();
}

#[test]
fn an_old_agent_is_offered_recreate_when_the_kinds_can_t_be_read_and_nothing_when_its_kept_file_can_t()
 {
    let (rig, _) = film();
    let mut h = rig.start();
    h.send(Command::UpdateAgents(vec!["storyboard-artist".to_owned()]));
    agents(&mut h);
    h.rig.store.fail.set("load_kinds");
    h.send(Command::LoadAgents);
    let list = agents(&mut h);
    // It still can't run, so it is still offered what can be done.
    assert_eq!(
        offered(&list, "beat-video-generator"),
        Some(AgentUpdate::Recreate {
            why: crate::agent_convert::NO_KINDS.to_owned()
        })
    );
    h.rig.store.fail.clear("load_kinds");
    h.rig.store.fail.set("load_old_agents");
    h.send(Command::LoadAgents);
    let list = agents(&mut h);
    assert_eq!(offered(&list, "storyboard-artist"), None);
    let warned = h.count(&|e| {
        matches!(e, Event::Notice { text, .. }
            if text.starts_with("Could not read the agents kept from before they were updated: "))
    });
    assert!(warned > 0);
    h.stop();
}

/// Every file under `root`, by its path, with what it holds.
fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    for entry in std::fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        match path.is_dir() {
            true => found.extend(tree(&path)),
            false => {
                let bytes = std::fs::read(&path).unwrap();
                found.insert(path, bytes);
            }
        }
    }
    found
}

/// Copy the folder `from` into `to`, everything under it.
fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let into = to.join(path.file_name().unwrap());
        match path.is_dir() {
            true => copy_tree(&path, &into),
            false => drop(std::fs::copy(&path, into).unwrap()),
        }
    }
}

#[test]
fn opening_a_project_of_old_agents_listing_them_and_showing_each_page_writes_nothing() {
    let projects = std::iter::once("hop-run15").chain(SAVED_AGENT_PROJECTS);
    for project in projects {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join(project);
        match project {
            "hop-run15" => copy_tree(&hop_run15(), &root),
            saved => saved_agents_project(saved, &root),
        }
        let before = tree(&root);
        let olds = olds(&root);
        assert!(!olds.is_empty(), "{project} has old agents");
        // The service on the copy as it is on disk, as a window opens it.
        let rig = Rig::new(Vec::new());
        let mut parts = rig.parts();
        parts.project = Project::open(&root).unwrap();
        parts.store = Arc::new(FsStateStore::new(&root));
        let (link, endpoint) = channel(Arc::new(|| {}));
        let service = std::thread::spawn(move || run_service(parts, endpoint));
        let mut seen: Vec<Event> = Vec::new();
        let mut wait = |what: &str, want: &dyn Fn(&Event) -> bool| {
            wait_until(what, &mut || {
                seen.extend(link.drain());
                seen.iter().any(want)
            });
            seen.clear();
        };
        link.send(Command::LoadAgents);
        wait(
            "the agents",
            &|e| matches!(e, Event::Agents(list) if !list.is_empty()),
        );
        for old in &olds {
            link.send(Command::AgentPage(AgentPageCommand::Load(old.id.clone())));
            let id = old.id.clone();
            let shown = move |e: &Event| {
                matches!(e, Event::AgentPage(AgentPageEvent::Loaded(page))
                    if page.specialist.id == id
                        && matches!(page.summary.update, Some(AgentUpdate::Convert { .. } | AgentUpdate::Recreate { .. })))
            };
            wait("the old agent's page, with its offer", &shown);
        }
        drop(link);
        service.join().unwrap();
        assert_eq!(tree(&root), before, "{project}: nothing is written");
    }
}

#[test]
fn an_old_agent_is_refused_before_anything_is_asked_or_spent_wherever_it_is_started() {
    let rig = Rig::new(Vec::new());
    let tidy = super::routing::mine("tidy", Vec::new(), true);
    rig.store.inner.save_specialist(&tidy).unwrap();
    let unit = rig.unit();
    // A dispatch or a run, from the chat: refused where any is.
    let words = unit.service.dispatch_problem("tidy").unwrap();
    assert!(
        words.starts_with("The tidy name agent was saved in the old format, so it no longer runs.")
            && words.contains("Update it on its page (Agents, then tidy name)"),
        "{words}"
    );
    // Started as an answered question starts it: refused all the same.
    let conversation = unit.service.open_conversation();
    let args = crate::setup_flow::setup_args("tidy", "Tidy", "Tidy up".to_owned());
    let began = unit.service.begin_task(&conversation, "call", args, None);
    assert_eq!(began.err(), Some(words.clone()));
    // A panel's button for it.
    let ask = InvokeAsk {
        agent: "tidy".to_owned(),
        ..InvokeAsk::default()
    };
    let refused = unit.service.invoke_once("p", "P", &ask).unwrap_err();
    assert_eq!(refused.said, words);
    assert!(unit.rig.backend.started().is_empty());
    // One PolyWright can't update by itself is told to recreate it.
    let recreate = AgentUpdate::Recreate {
        why: "it makes more than one piece".to_owned(),
    };
    assert_eq!(
        crate::agent_convert::old_agent_refusal("Sprite Artist", &recreate),
        "The Sprite Artist agent was saved in the old format, so it no longer runs. PolyWright \
         can't update it by itself (it makes more than one piece), so recreate it on its page \
         (Agents, then Sprite Artist): the Project Agent sets it up again as the new kind of \
         agent from what it is for."
    );
}

#[test]
fn a_project_without_state_keeps_no_old_agents() {
    let unit = Rig::new(Vec::new()).without_state().unit();
    assert_eq!(unit.service.old_agents(), Vec::new());
}

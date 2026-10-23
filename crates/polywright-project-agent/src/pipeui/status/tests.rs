//! Agents' live status and the dispatch busy guard: the hub sends each
//! source only what changed, the service reads every state an agent can
//! be in, and a panel never starts the same agent on the same items twice.

use std::sync::mpsc::{self, Receiver};

use polywright_backend::tools::ProposedAgent;
use polywright_core::pipe_items::{Dispatch, parse_key};
use polywright_core::pipe_status::AgentState;
use polywright_core::task::{ChangedFile, FileChange, ItemPlan, TaskLanding, TaskResult};
use polywright_core::worker::CreationProgress;

use super::*;
use crate::tests::support::Rig;

/// A source's output, as a channel.
fn output() -> (HostOutput, Receiver<Vec<Named>>) {
    let (tx, rx) = mpsc::channel();
    let output: HostOutput = Arc::new(move |result| {
        let _ = tx.send(result.unwrap());
    });
    (output, rx)
}

fn dispatch(agent: &str, keys: &[&str]) -> PanelDispatch {
    PanelDispatch {
        agent: agent.to_owned(),
        title: None,
        prompt: None,
        request: Dispatch {
            items: keys.iter().map(|key| parse_key(key).unwrap()).collect(),
            prompt: None,
            target: None,
            animation: None,
        },
    }
}

/// The artist's task making art, going.
fn record() -> TaskRecord {
    TaskRecord {
        id: TaskId("t1".to_owned()),
        conversation: None,
        specialist: "artist".to_owned(),
        title: "Make art".to_owned(),
        instructions: String::new(),
        constraints: Vec::new(),
        workdir: std::path::PathBuf::new(),
        branch: None,
        base: None,
        created_at: chrono::Utc::now(),
        status: TaskStatus::Running { stage: None },
        run_id: None,
        result: None,
        disposition: polywright_core::task::TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
    }
}

fn ready(agent: &str, running: usize) -> AgentStatus {
    let mut status = AgentStatus::missing(agent);
    status.state = AgentState::Ready;
    status.running = running;
    status
}

#[test]
fn the_hub_sends_each_source_only_what_changed_until_it_ends() {
    let hub = StatusHub::default();
    let (out, rx) = output();
    let (subscription, watch) = hub.watch("artist", out);
    assert_eq!(watch.agent(), "artist");
    watch.first(ready("artist", 0));
    let first = rx.try_recv().unwrap();
    assert_eq!(first[0].payload.as_json().unwrap()["state"], "ready");
    assert_eq!(first[1].payload.mime.essence(), STATUS);
    // The same status again sends nothing; a change does.
    hub.refresh(&|agent| ready(agent, 0));
    assert!(rx.try_recv().is_err());
    hub.refresh(&|agent| ready(agent, 1));
    assert_eq!(rx.try_recv().unwrap()[2].payload.as_json().unwrap(), true);
    // A second source of the same agent is asked once per refresh.
    let (other, other_rx) = output();
    let (_second, _) = hub.watch("artist", other);
    let asked = Mutex::new(0);
    hub.refresh(&|agent| {
        *asked.lock().unwrap() += 1;
        ready(agent, 2)
    });
    assert_eq!(*asked.lock().unwrap(), 1);
    assert!(rx.try_recv().is_ok());
    assert!(other_rx.try_recv().is_ok());
    // An ended source hears nothing more, and is let go.
    subscription.cancel();
    hub.refresh(&|agent| ready(agent, 3));
    assert!(rx.try_recv().is_err());
    let (_third, _) = hub.watch("painter", Arc::new(|_| {}));
    assert_eq!(lock(&hub.watchers).len(), 2, "the ended one is let go");
}

#[test]
fn a_run_that_ended_is_its_agent_s_last_with_its_cost() {
    let hub = StatusHub::default();
    let last = |hub: &StatusHub| hub.recent("artist").into_iter().next();
    let mut record = record();
    hub.ended(&record);
    assert_eq!(last(&hub), None, "a run going is no last run");
    for (status, outcome) in [
        (TaskStatus::Cancelled, "cancelled"),
        (
            TaskStatus::Failed {
                message: "no".to_owned(),
            },
            "failed",
        ),
        (TaskStatus::Succeeded, "succeeded"),
    ] {
        record.status = status;
        hub.ended(&record);
        assert_eq!(last(&hub).unwrap().outcome, outcome);
    }
    assert_eq!(last(&hub).unwrap().cost_micros, None);
    record.result = Some(TaskResult {
        cost_micros: Some(120_000),
        ..TaskResult::default()
    });
    hub.ended(&record);
    let last = last(&hub).unwrap();
    assert_eq!(last.cost_micros, Some(120_000));
    assert_eq!(last.title, "Make art");
}

fn changed(path: &str, change: FileChange) -> ChangedFile {
    ChangedFile {
        path: path.to_owned(),
        change,
    }
}

#[test]
fn an_ended_run_says_what_it_did_what_changed_where_and_what_was_noted() {
    let hub = StatusHub::default();
    let mut record = record();
    record.status = TaskStatus::Succeeded;
    record.result = Some(TaskResult {
        summary: "Added a flag.".to_owned(),
        changed_files: vec![
            changed("crates/a/src/lib.rs", FileChange::Modified),
            changed("crates/b/src/lib.rs", FileChange::Modified),
            changed("docs/cli.md", FileChange::Added),
            changed("old.txt", FileChange::Deleted),
            changed("moved.txt", FileChange::Other),
        ],
        notes: vec!["Also changed docs/cli.md".to_owned()],
        ..TaskResult::default()
    });
    hub.ended(&record);
    let last = hub.recent("artist").remove(0);
    assert_eq!(last.summary, "Added a flag.");
    assert_eq!(last.diff, "2 edited, 1 added, 1 deleted, 1 changed");
    assert_eq!(last.areas, [".", "crates", "docs"]);
    assert_eq!(last.notes, ["Also changed docs/cli.md"]);
    // A run with no result says nothing of its changes.
    record.id = TaskId("t2".to_owned());
    record.result = None;
    hub.ended(&record);
    let bare = hub.recent("artist").remove(0);
    assert_eq!(
        (bare.summary.as_str(), bare.diff.as_str(), bare.areas.len()),
        ("", "", 0)
    );
}

#[test]
fn the_latest_ended_runs_are_kept_newest_first_and_an_update_replaces_its_run() {
    let hub = StatusHub::default();
    let mut record = record();
    record.status = TaskStatus::Succeeded;
    for n in 0..12 {
        record.id = TaskId(format!("t{n}"));
        hub.ended(&record);
    }
    let kept: Vec<String> = hub
        .recent("artist")
        .into_iter()
        .map(|run| run.task)
        .collect();
    assert_eq!(kept.len(), 10);
    assert_eq!((kept[0].as_str(), kept[9].as_str()), ("t11", "t2"));
    // The same run again is no second entry: it is replaced where it
    // stands, and an undone one says so.
    record.id = TaskId("t5".to_owned());
    record.disposition = polywright_core::task::TaskDisposition::Undone;
    hub.ended(&record);
    let all = hub.recent("artist");
    let kept: Vec<String> = all.iter().map(|run| run.task.clone()).collect();
    assert_eq!(kept.len(), 10);
    assert_eq!(kept[0], "t11");
    assert_eq!(kept.iter().filter(|task| *task == "t5").count(), 1);
    assert!(all.iter().find(|run| run.task == "t5").unwrap().undone);
    assert!(!all[0].undone);
    assert!(hub.recent("nobody").is_empty());
}

#[test]
fn a_long_summary_is_cut_at_a_character() {
    assert_eq!(clip("short", SUMMARY_BYTES), "short");
    assert_eq!(clip("abcdef", 3), "abc...");
    // Never inside a character.
    assert_eq!(clip("a\u{e9}b", 2), "a...");
    let hub = StatusHub::default();
    let mut record = record();
    record.status = TaskStatus::Succeeded;
    record.result = Some(TaskResult {
        summary: "x".repeat(SUMMARY_BYTES + 50),
        ..TaskResult::default()
    });
    hub.ended(&record);
    let said = hub.recent("artist").remove(0).summary;
    assert_eq!(said.len(), SUMMARY_BYTES + 3);
}

#[test]
fn refreshes_asked_while_one_runs_are_taken_by_it() {
    let hub = StatusHub::default();
    assert!(hub.want(), "the first asks runs it");
    assert!(!hub.want(), "one running takes the next");
    let (out, rx) = output();
    let (_source, _) = hub.watch("artist", out);
    let rounds = Mutex::new(0);
    hub.drain(&|agent| {
        let mut rounds = rounds.lock().unwrap();
        *rounds += 1;
        if *rounds == 1 {
            // Asked during a refresh: taken by this drain.
            assert!(!hub.want());
        }
        ready(agent, *rounds)
    });
    assert_eq!(*rounds.lock().unwrap(), 2);
    assert_eq!(rx.try_iter().count(), 2);
    assert!(hub.want(), "once drained, the next ask runs again");
}

#[test]
fn only_events_about_tasks_agents_and_setup_move_agents() {
    assert!(moves_agents(&Event::TaskUpdated(Box::new(record()))));
    assert!(moves_agents(&Event::Tasks(Vec::new())));
    assert!(moves_agents(&Event::Agents(Vec::new())));
    assert!(moves_agents(&Event::CreationProgress(CreationProgress {
        step: polywright_core::CreationStep::Panels,
        state: polywright_core::StepState::Running,
        detail: None,
    })));
    assert!(!moves_agents(&Event::Actions(3)));
}

#[test]
fn an_agent_is_ready_being_set_up_failed_or_missing_with_its_runs() {
    let unit = Rig::new(Vec::new()).unit();
    let service = &unit.service;
    assert_eq!(service.agent_status("coder").state, AgentState::Ready);
    assert_eq!(service.agent_status("coder").name.as_deref(), Some("coder"));
    let nobody = service.agent_status("nobody");
    assert_eq!(nobody, AgentStatus::missing("nobody"));
    let artist = ProposedAgent {
        id: "artist".to_owned(),
        name: "Artist".to_owned(),
        ..serde_json::from_value(serde_json::json!({
            "id": "x", "name": "x", "purpose": "Makes art.", "why": "Art."
        }))
        .unwrap()
    };
    service
        .state()
        .starting_agents
        .insert("artist".to_owned(), artist);
    let starting = service.agent_status("artist");
    assert_eq!(starting.state, AgentState::BeingSetUp);
    assert_eq!(starting.name.as_deref(), Some("Artist"));
    service.state().starting_agents.clear();
    service.state().failed_agents.insert(
        "artist".to_owned(),
        ("Artist".to_owned(), "its design failed".to_owned()),
    );
    let failed = service.agent_status("artist");
    assert_eq!(failed.state, AgentState::Failed);
    assert_eq!(failed.why.as_deref(), Some("its design failed"));
    // A run of the agent going counts, with its items.
    service.open_conversation();
    let (task, _) = service
        .dispatch_items("board", dispatch("coder", &[]))
        .unwrap();
    {
        let mut state = service.state();
        let record = &mut state.tasks.get_mut(&task).unwrap().record;
        record.landing = Some(TaskLanding {
            items: Some(ItemPlan {
                agent: "coder".to_owned(),
                from: vec![parse_key("card/a").unwrap()],
                ..ItemPlan::default()
            }),
            ..TaskLanding::default()
        });
    }
    let working = service.agent_status("coder");
    assert_eq!(working.running, 1);
    assert_eq!(working.tasks[0].items, ["card/a"]);
}

#[test]
fn a_panel_never_starts_an_agent_twice_on_the_same_items() {
    let unit = Rig::new(Vec::new()).unit();
    let service = &unit.service;
    service.open_conversation();
    let Dispatched::Started(first, title) = service
        .dispatch_once("board", dispatch("coder", &[]))
        .unwrap()
    else {
        panic!("the first starts");
    };
    let again = service.dispatch_once("board", dispatch("coder", &[]));
    assert_eq!(again, Ok(Dispatched::Going(first.clone(), title)));
    // Another item set is another run.
    polywright_core::store::ItemStore::save_kind(
        &unit.rig.store.inner,
        &toml::from_str("id = \"card\"\nname = \"Card\"\n").unwrap(),
    )
    .unwrap();
    let mut card = polywright_core::item::ItemRecord::new(
        polywright_core::kind::KindId::new("card").unwrap(),
        polywright_core::ItemId("a".to_owned()),
    );
    card.fields = serde_json::Map::new();
    polywright_core::store::ItemStore::save_item(&unit.rig.store.inner, &card).unwrap();
    let other = service.dispatch_once("board", dispatch("coder", &["card/a"]));
    assert!(matches!(other, Ok(Dispatched::Started(..))), "{other:?}");
    // Once the first has ended, it may start again.
    service.state().tasks.get_mut(&first).unwrap().record.status = TaskStatus::Cancelled;
    let later = service.dispatch_once("board", dispatch("coder", &[]));
    assert!(matches!(later, Ok(Dispatched::Started(..))), "{later:?}");
    // A refusal is said, and nothing is noted as going.
    let refused = service.dispatch_once("board", dispatch("nobody", &[]));
    assert!(refused.is_err());
    assert_eq!(service.dispatch_going(&dispatch("nobody", &[])), None);
}

//! The look a panel is owed when it lands: taken by PolyWright when its
//! writer submitted it without the look its last repair asked for, for
//! the panels that land, together; never taken when none is owed, or when
//! the task was stopped.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use polywright_context::stage::StagedRun;
use polywright_core::landing::{FileChange as Landed, Lander};
use polywright_core::panel::PanelStorage;
use polywright_core::store::StateStore;
use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult, TaskStatus};
use polywright_core::{Event, TaskId};
use polywright_testkit::wait_until;

use super::looking;
use crate::designer::PanelTask;
use crate::look_desk::tests::found;
use crate::look_desk::{
    Judged, LookFinding, LookRequest, LookVerdict, read_verdict, requests, write_verdict,
};
use crate::panel_look::tests::{critiqued, good, repair, story};
use crate::panels::tests::{designer_task, put, shots_spec};
use crate::panels::{Ending, Gathered, UNLOOKED, UNREPAIRED, Unlooked};
use crate::tests::support::{Unit, gated};

/// What the shots' first look found blocking.
fn cut() -> LookFinding {
    found("The title is cut off.")
}

/// A look, `round`, that found [`cut`] blocking, on a file other than the
/// one written last.
fn sent_back(round: u32) -> LookVerdict {
    LookVerdict {
        hash: "the panel as looked at".to_string(),
        judged: Judged::Repair,
        problems: vec![cut()],
        polish: Vec::new(),
        summary: "Cut off.".to_string(),
        round,
        repairing: Vec::new(),
        brief: "Every shot, to edit.".to_string(),
    }
}

/// A designer task in `unit` that wrote the panels `ids`, each's last look
/// `verdict`: its record and its copy of the project.
fn wrote(unit: &Unit, ids: &[&str], verdict: &LookVerdict) -> (TaskRecord, std::path::PathBuf) {
    let lander = &unit.rig.lander;
    let work = lander.open(&TaskId("task_d".to_string())).unwrap().dir;
    let record = designer_task(&work, &ids.join(", "));
    let mut changed = Vec::new();
    for id in ids {
        put(&work, id, &shots_spec(id));
        write_verdict(&work, id, verdict);
        changed.push(Landed::Added(format!(".polywright/panels/{id}.yaml")));
    }
    lander.set_changes(&record.id, changed);
    (record, work)
}

/// [`wrote`] for the panel `shots` alone.
fn written(unit: &Unit, verdict: &LookVerdict) -> (TaskRecord, std::path::PathBuf) {
    wrote(unit, &["shots"], verdict)
}

/// The panels `record` lands in `unit`, and its summary.
fn landed(unit: &Unit, record: &TaskRecord) -> (Gathered, String) {
    let gathered = unit
        .service
        .gather_panels(record, None, &Ending::default())
        .unwrap();
    let mut result = TaskResult::default();
    gathered.report(&mut result);
    (gathered, result.summary)
}

/// `record`'s task picked up as after a reopen, its run then ending
/// `status`, in `unit`; once it has settled, its record. Settling is the
/// last save of the watcher's thread (after the workspace is closed), so
/// the record is waited for until its disposition is no longer pending.
fn ended(unit: &Unit, record: &TaskRecord, status: TaskStatus, stop: bool) -> TaskRecord {
    let record = TaskRecord {
        status: TaskStatus::Running { stage: None },
        run_id: Some("run_d".to_string()),
        ..record.clone()
    };
    unit.rig.store.inner.save_task(&record).unwrap();
    unit.service.pick_up(record.clone());
    if stop {
        let mut state = unit.service.state();
        state.tasks.get_mut(&record.id).unwrap().stopping = true;
    }
    let task = record.id.clone();
    let event = polywright_backend::TaskEvent::Finished {
        task: task.clone(),
        status,
        result: None,
    };
    unit.rig.backend.emit(&task, event);
    wait_until("the designer's task to settle", &mut || {
        unit.service.task_record(&task).is_some_and(|landed| {
            landed.status.is_terminal() && landed.disposition != TaskDisposition::Pending
        })
    });
    unit.service.task_record(&task).unwrap()
}

#[test]
fn a_panel_written_again_after_its_look_is_looked_at_as_it_lands() {
    // Live run 10: the writer wrote its panel again after its look and
    // submitted without the look the write asked for.
    let (unit, camera) = story(Ok(b"empty".to_vec()), vec![critiqued(good())]);
    let (record, work) = written(&unit, &sent_back(1));
    let (gathered, summary) = landed(&unit, &record);
    assert_eq!(gathered.added.len(), 1);
    assert_eq!(gathered.unlooked, BTreeMap::new());
    assert_eq!(gathered.unrepaired, BTreeMap::new());
    assert!(!summary.contains(UNLOOKED), "{summary}");
    assert!(
        summary.ends_with("The panel added is ready to use."),
        "{summary}"
    );
    // Drawn with items and without, once.
    assert_eq!(camera.seen.lock().unwrap().len(), 2);
    let verdict = read_verdict(&work, "shots").unwrap();
    assert_eq!((verdict.judged, verdict.round), (Judged::Good, 2));
    assert_eq!(verdict.repairing, [cut()]);
    // The look a writer gets: its rubric, told what the panel is for and
    // what the look before found blocking, to check again.
    let asked = unit.rig.reasoner.requests();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].instructions, crate::panel_look::RUBRIC);
    let polywright_backend::TurnItem::User { text, .. } = &asked[0].history[0] else {
        panic!("a user turn");
    };
    assert!(text.contains("Every shot, to edit."), "{text}");
    assert!(
        text.contains("It was written again to fix what its last look found blocking"),
        "{text}"
    );
    assert!(text.contains(&cut().said()), "{text}");
}

#[test]
fn a_look_taken_as_it_lands_that_finds_it_blocked_lands_it_flagged_unrepaired() {
    let (unit, _) = story(Ok(b"empty".to_vec()), vec![repair()]);
    let (record, _work) = written(&unit, &sent_back(1));
    let (gathered, summary) = landed(&unit, &record);
    let blocking = "`main`: The badge fills the panel's height. Fix: Put it in the header.";
    assert_eq!(gathered.added.len(), 1, "it works, so it is added");
    assert_eq!(
        gathered.unrepaired,
        BTreeMap::from([("shots".to_string(), vec![blocking.to_string()])])
    );
    assert_eq!(gathered.unlooked, BTreeMap::new());
    assert!(
        summary.contains(&format!("{UNREPAIRED}\n- shots: {blocking}")),
        "{summary}"
    );
    assert!(!summary.contains(UNLOOKED), "{summary}");
}

#[test]
fn a_look_that_cannot_be_had_as_it_lands_leaves_it_unlooked_saying_why() {
    // No camera to draw it with: the look is taken, and can't judge it.
    let unit = crate::panels::tests::unit();
    let (record, work) = written(&unit, &sent_back(1));
    let (gathered, summary) = landed(&unit, &record);
    let why = format!(
        "Its last look couldn't judge it: {}.",
        crate::panel_look::NO_CAMERA
    );
    let unlooked = Unlooked {
        why: why.clone(),
        found: vec![cut().said()],
    };
    assert_eq!(
        gathered.unlooked,
        BTreeMap::from([("shots".to_string(), unlooked)])
    );
    // The reason first, then what the earlier look found, under it.
    assert!(
        summary.contains(&format!("{UNLOOKED}\n- shots: {why}\n  - {}", cut().said())),
        "{summary}"
    );
    // It counts as one of the panel's looks.
    let verdict = read_verdict(&work, "shots").unwrap();
    assert_eq!((verdict.judged, verdict.round), (Judged::Unjudged, 2));
}

#[test]
fn a_panel_whose_looks_are_spent_or_that_was_looked_at_again_gets_no_look_as_it_lands() {
    // Its looks spent: none is taken, and its note says so.
    let (unit, camera) = story(Ok(b"empty".to_vec()), Vec::new());
    let (record, _work) = written(&unit, &sent_back(crate::look_desk::MOST_LOOKS));
    let (gathered, _) = landed(&unit, &record);
    assert_eq!(
        gathered.unlooked["shots"].why,
        crate::look_desk::LOOKS_SPENT
    );
    assert!(camera.seen.lock().unwrap().is_empty());
    assert!(unit.rig.reasoner.requests().is_empty());
    // Its writer took the look after its repair, which found it fixed:
    // none more.
    let (unit, camera) = story(Ok(b"empty".to_vec()), Vec::new());
    let (record, work) = written(&unit, &sent_back(1));
    let text = std::fs::read_to_string(work.join(".polywright/panels/shots.yaml")).unwrap();
    let fixed = LookVerdict {
        hash: crate::run_docs::RunDocs::new(&work).look_key(&text),
        judged: Judged::Good,
        problems: Vec::new(),
        round: 2,
        repairing: vec![cut()],
        ..sent_back(2)
    };
    write_verdict(&work, "shots", &fixed);
    let (gathered, summary) = landed(&unit, &record);
    assert_eq!(gathered.unlooked, BTreeMap::new());
    assert_eq!(gathered.unrepaired, BTreeMap::new());
    assert!(
        summary.ends_with("The panel added is ready to use."),
        "{summary}"
    );
    assert!(camera.seen.lock().unwrap().is_empty());
    assert!(unit.rig.reasoner.requests().is_empty());
}

#[test]
fn a_designer_that_ended_while_the_app_was_closed_takes_the_owed_look_as_it_lands() {
    // Read back after a reopen, its run already over: followed again, it
    // ends at once, and lands as one ending while the app is open does.
    let (unit, camera) = story(Ok(b"empty".to_vec()), vec![critiqued(good())]);
    let (record, work) = written(&unit, &sent_back(1));
    // Closing the workspace would remove the verdict this reads, so a
    // failed close keeps it (the landing only logs that).
    unit.rig.lander.fail("close");
    let landed = ended(&unit, &record, TaskStatus::Succeeded, false);
    let summary = landed.result.unwrap().summary;
    assert!(!summary.contains(UNLOOKED), "{summary}");
    assert!(
        summary.contains("The panel added is ready to use."),
        "{summary}"
    );
    assert_eq!(camera.seen.lock().unwrap().len(), 2);
    let verdict = read_verdict(&work, "shots").unwrap();
    assert_eq!((verdict.judged, verdict.round), (Judged::Good, 2));
    // Its activity said what was being done meanwhile.
    let said = unit.events().into_iter().any(|event| {
        matches!(event, Event::ActivityUpdated { detail, .. }
            if detail == "Looking at the Shots panel once more before it lands")
    });
    assert!(said, "the activity says the look is taken");
    assert_eq!(
        looking(&["Shots", "Cards"]),
        "Looking at the Shots and Cards panels once more before they land"
    );
}

#[test]
fn a_stopped_designer_takes_no_look_and_a_failed_one_with_panels_does() {
    // Stopped: nothing it did lands, so its panel is not looked at.
    let (unit, camera) = story(Ok(b"empty".to_vec()), Vec::new());
    let (record, _work) = written(&unit, &sent_back(1));
    let stopped = ended(&unit, &record, TaskStatus::Succeeded, true);
    assert_eq!(stopped.status, TaskStatus::Cancelled);
    assert!(camera.seen.lock().unwrap().is_empty());
    assert!(unit.rig.reasoner.requests().is_empty());
    unit.events();
    // Failed after writing it: the panel still lands, so it is looked at.
    let (unit, camera) = story(Ok(b"empty".to_vec()), vec![critiqued(good())]);
    let (record, work) = written(&unit, &sent_back(1));
    // Closing the workspace would remove the verdict this reads, so a
    // failed close keeps it (the landing only logs that).
    unit.rig.lander.fail("close");
    let failed = TaskStatus::Failed {
        message: "out of replies".to_string(),
    };
    let landed = ended(&unit, &record, failed, false);
    assert_eq!(landed.status, TaskStatus::Succeeded);
    assert_eq!(camera.seen.lock().unwrap().len(), 2);
    let verdict = read_verdict(&work, "shots").unwrap();
    assert_eq!((verdict.judged, verdict.round), (Judged::Good, 2));
    unit.events();
}

#[test]
fn a_panel_owed_a_look_that_is_not_delivered_is_not_looked_at() {
    // The plan recorded a diagram as what the request was for; the panel
    // shows a form instead, so it doesn't land.
    let (unit, camera) = story(Ok(b"empty".to_vec()), Vec::new());
    let (record, _work) = written(&unit, &sent_back(1));
    let mains = StagedRun::new(&unit.rig.project.root, &record.id.0)
        .dir()
        .join("main");
    std::fs::create_dir_all(&mains).unwrap();
    let main = r#"{"component": "view.diagram", "what": "the diagram"}"#;
    std::fs::write(mains.join("shots"), main).unwrap();
    let (gathered, _) = landed(&unit, &record);
    assert_eq!(gathered.undelivered.len(), 1, "{gathered:?}");
    assert!(gathered.added.is_empty(), "{gathered:?}");
    assert!(camera.seen.lock().unwrap().is_empty());
    assert!(unit.rig.reasoner.requests().is_empty());
}

#[test]
fn the_looks_two_panels_are_owed_are_both_asked_before_either_is_waited_for() {
    // Each vision call waits to be let go: both are asked only if neither
    // look waits for the other's verdict first.
    let steps = vec![gated(critiqued(good())), gated(critiqued(good()))];
    let (unit, _) = story(Ok(b"empty".to_vec()), steps);
    let (record, work) = wrote(&unit, &["cards", "shots"], &sent_back(1));
    let service = Arc::clone(&unit.service);
    let landing = {
        let record = record.clone();
        std::thread::spawn(move || {
            service
                .gather_panels(&record, None, &Ending::default())
                .unwrap()
        })
    };
    wait_until("both looks to be asked", &mut || {
        unit.rig.reasoner.request_count() == 2
    });
    unit.rig.reasoner.release();
    unit.rig.reasoner.release();
    let gathered = landing.join().unwrap();
    assert_eq!(gathered.added.len(), 2);
    assert_eq!(gathered.unlooked, BTreeMap::new());
    for id in ["cards", "shots"] {
        assert_eq!(read_verdict(&work, id).unwrap().judged, Judged::Good);
    }
}

#[test]
fn a_look_the_run_was_already_taking_for_the_same_file_is_waited_for_not_asked_again() {
    let (unit, _) = story(Ok(b"empty".to_vec()), vec![gated(critiqued(good()))]);
    let (record, work) = written(&unit, &sent_back(1));
    // The run's reader is judging this file's look: it is recorded as
    // being judged, but its judge is not started yet, so no verdict can
    // exist while the landing below places its own request.
    let text = std::fs::read_to_string(work.join(".polywright/panels/shots.yaml")).unwrap();
    let request = LookRequest::for_file(&work, &text, String::new()).unwrap();
    unit.service.state().panel_tasks.insert(
        record.id.clone(),
        PanelTask {
            storage: PanelStorage::Committed,
            scope: unit.service.scope_of(&record),
            looking: BTreeSet::from([format!("shots {}", request.hash)]),
        },
    );
    let service = Arc::clone(&unit.service);
    let landing = {
        let record = record.clone();
        std::thread::spawn(move || {
            service
                .gather_panels(&record, None, &Ending::default())
                .unwrap()
        })
    };
    // The landing's own request for the file is on the look desk: it was
    // placed as asked, and the file was being judged, so it only waits.
    wait_until("the landing's request to be on the look desk", &mut || {
        requests(&work).iter().any(|(id, _)| id == "shots")
    });
    let (_, asked) = requests(&work).into_iter().next().unwrap();
    unit.service.judge_panel(
        (&record.id, &work),
        PanelStorage::Committed,
        "shots",
        &asked,
    );
    wait_until("the run's look to be asked", &mut || {
        unit.rig.reasoner.request_count() == 1
    });
    unit.rig.reasoner.release();
    let gathered = landing.join().unwrap();
    // Its verdict was waited for, and no second look was asked.
    assert_eq!(gathered.unlooked, BTreeMap::new());
    assert_eq!(unit.rig.reasoner.request_count(), 1);
    let verdict = read_verdict(&work, "shots").unwrap();
    assert_eq!((verdict.judged, verdict.round), (Judged::Good, 2));
    unit.events();
}

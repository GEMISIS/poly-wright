//! What follows a change that lands breaking its contract.

use polywright_core::TaskStatus;
use polywright_core::kind::KindCatalog;
use polywright_core::kind::animation::job::AnimationJob;
use polywright_core::store::StateStore as _;
use polywright_core::task::{ItemPlan, TaskLanding};
use serde_json::json;

use super::*;
use crate::mend::Failure;
use crate::tests::animation::animated_kinds;
use crate::tests::support::*;

fn spec() -> AnimationSpec {
    let catalog = KindCatalog::with_project(animated_kinds()).0;
    catalog.slot("hero", "sprite").unwrap().animation().unwrap()
}

/// The knight's index with `walk` frames in its walk.
fn index(walk: usize) -> Index {
    let cell = json!({"x": 0, "y": 0});
    serde_json::from_value(json!({"frame_size": "4x4", "fps": 8, "states": [
        {"name": "idle", "frames": [cell, cell]},
        {"name": "walk", "frames": vec![cell; walk]},
    ]}))
    .unwrap()
}

fn knight() -> ItemKey {
    ItemKey::parse("hero/knight").unwrap()
}

/// Task `n`, which landed the knight's sprite, a change when `change`.
fn landed(n: usize, change: bool) -> TaskRecord {
    let mut task = crate::tests::records::task(n, TaskStatus::Succeeded, &[]);
    let kind = polywright_core::kind::KindId::new("hero").unwrap();
    let ask = polywright_core::kind::animation::job::AnimationAsk::default();
    let mut job = AnimationJob::plan((&kind, "sprite"), &spec(), &ask, None).unwrap();
    job.change = change;
    task.landing = Some(TaskLanding {
        items: Some(ItemPlan {
            repairing: None,
            agent: "hero-animator".to_owned(),
            produces: Vec::new(),
            from: Vec::new(),
            target: Some(knight()),
            slot: Some("sprite".to_owned()),
            count: None,
            prompt: "Add an outline.".to_owned(),
            animation: Some(job),
            pieces: None,
            makes: Vec::new(),
            passed_over: None,
        }),
        ..TaskLanding::default()
    });
    task
}

/// The knight's sprite on the ledger, first broken by `first`.
fn ledger(first: &TaskRecord) -> Repair {
    Repair {
        item: knight(),
        slot: "sprite".to_owned(),
        agent: "hero-animator".to_owned(),
        asked: "Add an outline.".to_owned(),
        failures: vec![Failure {
            task: first.id.clone(),
            diffs: Vec::new(),
            late: false,
        }],
        repairs: Vec::new(),
        running: false,
        sha256: None,
        exhausted: false,
        conversation: None,
    }
}

#[test]
fn a_change_whose_part_breaks_its_contract_is_said_repaired_only_when_a_repair_starts() {
    let unit = Rig::new(Vec::new()).unit();
    let said = |task: &TaskRecord, walk: usize, redo: bool| {
        let index = index(walk);
        let part = (&knight(), "sprite");
        unit.service
            .repairing_words(task, part, (&spec(), Some(&index)), redo)
    };
    let words = |task: &TaskRecord, walk: usize| said(task, walk, false);
    // After a change with every state whole, a repair would make the whole
    // part again: none starts, and none is said to.
    let change = landed(1, true);
    assert_eq!(
        words(&change, 3),
        " It doesn't hold to its contract, and no repair was started: one would make the \
         whole part again from nothing."
    );
    // A state short of frames is repaired, as after any task.
    let repairing = " It doesn't hold to its contract yet, so its agent is repairing it.";
    assert_eq!(words(&change, 1), repairing);
    assert_eq!(words(&landed(2, false), 3), repairing);
    // So is a frame found wrong by measuring it: only it is drawn again.
    assert_eq!(said(&change, 3, true), repairing);
}

#[test]
fn a_repair_after_a_change_asks_only_for_frames_a_state_lacks_or_none() {
    let unit = Rig::new(Vec::new()).unit();
    let change = landed(1, true);
    let held = ledger(&change);
    let whole = Some(AnimationAsk::default());
    assert_eq!(
        unit.service.repair_ask(&change, &held, whole.clone()),
        Err(NO_REPAIR.to_owned())
    );
    let missing = Some(AnimationAsk {
        states: vec!["walk".to_owned()],
        missing: true,
        ..AnimationAsk::default()
    });
    assert_eq!(
        unit.service.repair_ask(&change, &held, missing.clone()),
        Ok(missing)
    );
    let redo = Some(AnimationAsk {
        redo: vec![("walk".to_owned(), 2)],
        ..AnimationAsk::default()
    });
    assert_eq!(
        unit.service.repair_ask(&change, &held, redo.clone()),
        Ok(redo)
    );
    // A repair of a repair that followed a change is held to it too: the
    // ledger names the change first.
    unit.rig.store.inner.save_task(&change).unwrap();
    unit.service.repairs().put(held.clone());
    let repair = landed(2, false);
    assert!(unit.service.came_from_change(&repair, &knight(), "sprite"));
    assert!(
        unit.service
            .repair_ask(&repair, &held, whole.clone())
            .is_err()
    );
    // A remake's repair asks as it always has.
    let unit = Rig::new(Vec::new()).unit();
    let remake = landed(3, false);
    assert_eq!(
        unit.service
            .repair_ask(&remake, &ledger(&remake), whole.clone()),
        Ok(whole)
    );
    assert!(!unit.service.came_from_change(&remake, &knight(), "sprite"));
}

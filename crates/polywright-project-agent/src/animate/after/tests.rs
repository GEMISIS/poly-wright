//! What follows a change that lands breaking its contract.

use polywright_core::TaskStatus;
use polywright_core::kind::KindCatalog;
use polywright_core::kind::animation::job::AnimationJob;
use polywright_core::task::{ItemPlan, TaskLanding};
use serde_json::json;

use super::*;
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
    // A later task on the part whose repairs began with a change is that
    // change's, as the part's ledger says; one whose began otherwise isn't.
    use polywright_core::store::StateStore as _;
    unit.rig.store.inner.save_task(&change).unwrap();
    let ledger = |first: &TaskRecord| crate::mend::Repair {
        item: knight(),
        slot: "sprite".to_owned(),
        agent: "hero-animator".to_owned(),
        asked: String::new(),
        failures: vec![crate::mend::Failure {
            late: false,
            task: first.id.clone(),
            diffs: Vec::new(),
        }],
        repairs: Vec::new(),
        running: false,
        sha256: None,
        exhausted: false,
        conversation: None,
    };
    unit.service.repairs().put(ledger(&change));
    let later = landed(3, false);
    assert_eq!(
        words(&later, 3),
        " It doesn't hold to its contract, and no repair was \
        started: one would make the whole part again from nothing."
    );
    unit.service.repairs().put(ledger(&later));
    assert_eq!(words(&later, 3), repairing);
}

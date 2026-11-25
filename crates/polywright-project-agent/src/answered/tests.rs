//! Which model a stage ran on is read from the run's own record, once per
//! run and stage, and named only when the record names one model.

use polywright_backend::BackendError;
use polywright_backend::fake::FakeBackendCall;
use polywright_core::task::{TaskRecord, TaskStatus};

use super::KEPT_ANSWERS;
use crate::tests::support::{Rig, Unit};

/// The runs `unit` asked the backend which models answered.
fn asked(unit: &Unit) -> Vec<String> {
    let calls = unit.rig.backend.inner.calls().into_iter();
    calls
        .filter_map(|call| match call {
            FakeBackendCall::AnsweredModels { run_id, .. } => Some(run_id),
            _ => None,
        })
        .collect()
}

/// A task whose run is `run`, of no project agent: no stage list to fall
/// back on.
fn task_of(run: Option<&str>) -> TaskRecord {
    let mut task = crate::tests::records::task(1, TaskStatus::Succeeded, &[]);
    task.run_id = run.map(str::to_owned);
    task
}

/// `models`, as the record answers them.
fn models(models: &[&str]) -> Result<Option<Vec<String>>, BackendError> {
    Ok(Some(models.iter().map(|m| m.to_string()).collect()))
}

#[test]
fn one_model_that_answered_every_call_is_named_by_its_bare_name() {
    let unit = Rig::new(Vec::new()).unit();
    let task = task_of(Some("run_1"));
    unit.rig
        .backend
        .inner
        .on_answered_models(models(&["acme/long-form", "long-form"]));
    assert_eq!(
        unit.service.answered_on(&task, "compose"),
        Some("long-form".to_string())
    );
    assert_eq!(
        unit.service.ran_on(&task, "compose"),
        Some("long-form".to_string())
    );
    let read = FakeBackendCall::AnsweredModels {
        run_id: "run_1".to_string(),
        stage: "compose".to_string(),
    };
    let calls = unit.rig.backend.inner.calls().into_iter();
    let reads: Vec<_> = calls
        .filter(|call| matches!(call, FakeBackendCall::AnsweredModels { .. }))
        .collect();
    assert_eq!(reads, vec![read], "kept, not read again");
}

#[test]
fn a_stage_that_answered_on_two_models_names_none() {
    let unit = Rig::new(Vec::new()).unit();
    let task = task_of(Some("run_1"));
    unit.rig
        .backend
        .inner
        .on_answered_models(models(&["short-clip", "long-form"]));
    assert_eq!(unit.service.answered_on(&task, "compose"), None);
    assert_eq!(unit.service.ran_on(&task, "compose"), None);
}

#[test]
fn a_record_that_can_t_say_names_no_model() {
    let unit = Rig::new(Vec::new()).unit();
    // No run: nothing is asked.
    assert_eq!(unit.service.ran_on(&task_of(None), "compose"), None);
    assert!(asked(&unit).is_empty());
    // No answered try, a record longer than is read, and a read that
    // fails.
    let down = BackendError::Unavailable("lev is not running".to_string());
    unit.rig
        .backend
        .inner
        .on_answered_models(models(&[]))
        .on_answered_models(Ok(None))
        .on_answered_models(Err(down));
    for run in ["run_1", "run_2", "run_3"] {
        assert_eq!(
            unit.service.answered_on(&task_of(Some(run)), "compose"),
            None
        );
    }
}

#[test]
fn a_read_that_failed_is_not_kept_and_the_next_ask_reads_again() {
    let unit = Rig::new(Vec::new()).unit();
    let task = task_of(Some("run_1"));
    let down = BackendError::Unavailable("lev is not running".to_string());
    unit.rig
        .backend
        .inner
        .on_answered_models(Err(down))
        .on_answered_models(models(&["long-form"]));
    assert_eq!(unit.service.answered_on(&task, "compose"), None);
    assert_eq!(
        unit.service.answered_on(&task, "compose"),
        Some("long-form".to_string())
    );
    assert_eq!(
        unit.service.answered_on(&task, "compose"),
        Some("long-form".to_string())
    );
    assert_eq!(asked(&unit), ["run_1", "run_1"]);
}

#[test]
fn a_record_that_names_none_is_kept_too() {
    let unit = Rig::new(Vec::new()).unit();
    let task = task_of(Some("run_1"));
    unit.rig.backend.inner.on_answered_models(models(&[]));
    assert_eq!(unit.service.answered_on(&task, "compose"), None);
    assert_eq!(unit.service.answered_on(&task, "compose"), None);
    assert_eq!(asked(&unit), ["run_1"]);
}

#[test]
fn the_kept_answers_are_bounded_and_the_oldest_goes_first() {
    let unit = Rig::new(Vec::new()).unit();
    unit.rig
        .backend
        .inner
        .on_answered_models(models(&["long-form"]));
    let run = |n: usize| task_of(Some(&format!("run_{n}")));
    for n in 0..=KEPT_ANSWERS {
        unit.service.answered_on(&run(n), "compose");
    }
    // The newest are still kept; the oldest was dropped, and is read again.
    unit.service.answered_on(&run(KEPT_ANSWERS), "compose");
    unit.service.answered_on(&run(1), "compose");
    assert_eq!(asked(&unit).len(), KEPT_ANSWERS + 1);
    unit.service.answered_on(&run(0), "compose");
    assert_eq!(asked(&unit).len(), KEPT_ANSWERS + 2);
}

#[test]
fn only_the_media_editor_s_task_has_a_list_of_models_to_read() {
    let unit = Rig::new(Vec::new()).unit();
    let mut task = task_of(None);
    task.landing = None;
    assert_eq!(unit.service.listed(&task, "compose"), Vec::<String>::new());
    task.landing = Some(Default::default());
    assert_eq!(unit.service.only_listed(&task, "compose"), None);
}

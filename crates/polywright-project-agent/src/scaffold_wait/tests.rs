//! Whether a scaffold is in the project whole.

use polywright_core::task::{TaskDisposition, TaskStatus};

use super::{settling, whole};
use crate::tests::resume::task;

#[test]
fn a_scaffold_is_whole_once_its_succeeded_task_landed() {
    let succeeded = TaskStatus::Succeeded;
    let failed = TaskStatus::Failed {
        message: "no".to_string(),
    };
    for (status, disposition, is_whole) in [
        (&succeeded, TaskDisposition::Landed, true),
        (&failed, TaskDisposition::Landed, false),
        (&succeeded, TaskDisposition::Resolving, false),
        (&succeeded, TaskDisposition::Pending, false),
        (&succeeded, TaskDisposition::Undone, false),
    ] {
        let mut scaffold = task("s", "scaffolder", status.clone(), None);
        scaffold.disposition = disposition;
        assert_eq!(whole(&scaffold), is_whole, "{status:?} {disposition:?}");
    }
}

#[test]
fn a_task_that_is_no_setup_s_scaffold_settles_nothing() {
    let unit = crate::tests::support::Rig::new(Vec::new()).unit();
    let mut other = task("o", "coder", TaskStatus::Succeeded, None);
    other.disposition = TaskDisposition::Landed;
    unit.events();
    unit.service.scaffold_settled(&other);
    assert!(unit.events().is_empty());
    // A setup's scaffold settled out of the project (an undo of it) starts
    // no live view client, and setting up carries on to its end.
    let home = unit.service.open_conversation();
    unit.events();
    let mut record = polywright_core::creation::CreationRecord {
        agent: Some(home),
        live_view: Some("The app's screen.".to_string()),
        ..Default::default()
    };
    record.tasks.insert(
        polywright_core::creation::SCAFFOLD_TASK.to_string(),
        polywright_core::TaskId("s".to_string()),
    );
    unit.service.begin_record(record);
    let mut undone = task("s", "scaffolder", TaskStatus::Succeeded, None);
    undone.disposition = TaskDisposition::Undone;
    unit.service.scaffold_settled(&undone);
    let events = unit.events();
    let over = events
        .iter()
        .any(|event| matches!(event, polywright_core::Event::CreationFinished { .. }));
    assert!(over, "{events:?}");
    assert!(unit.rig.backend.started().is_empty());
}

#[test]
fn a_scaffold_is_settling_while_its_files_are_settled() {
    for (disposition, is_settling) in [
        (TaskDisposition::Resolving, true),
        (TaskDisposition::NeedsYou, true),
        (TaskDisposition::Landed, false),
        (TaskDisposition::Pending, false),
    ] {
        let mut scaffold = task("s", "scaffolder", TaskStatus::Succeeded, None);
        scaffold.disposition = disposition;
        assert_eq!(settling(&scaffold), is_settling, "{disposition:?}");
    }
}

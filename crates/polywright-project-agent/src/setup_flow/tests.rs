//! Setting a project up: what a task handed back, and which step each
//! part of it runs.

use polywright_core::TaskId;
use polywright_core::clock::Timestamp;
use polywright_core::creation::JOBS_TASK;
use polywright_core::jobs::JobsDerived;
use polywright_core::task::TaskResult;
use polywright_core::worker::CreationStep;

use super::*;

#[test]
fn a_task_s_answer_is_read_only_when_it_succeeded() {
    let mut task = TaskRecord {
        id: TaskId("t".to_string()),
        conversation: None,
        specialist: "job-deriver".to_string(),
        title: String::new(),
        instructions: String::new(),
        constraints: Vec::new(),
        workdir: std::path::PathBuf::new(),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status: TaskStatus::Succeeded,
        run_id: None,
        result: Some(TaskResult {
            summary: r#"{"jobs": []}"#.to_string(),
            ..TaskResult::default()
        }),
        disposition: polywright_core::task::TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    };
    assert_eq!(answer::<JobsDerived>(&task), Some(JobsDerived::default()));
    task.status = TaskStatus::Cancelled;
    assert_eq!(answer::<JobsDerived>(&task), None);
}

#[test]
fn each_part_of_setting_up_runs_its_step() {
    use crate::record::step_of;
    assert_eq!(
        step_of(JOBS_TASK),
        Some(CreationStep::Jobs),
        "an older setup's part"
    );
    assert_eq!(step_of("slice_plan"), None, "a legacy record's part");
    assert_eq!(step_of("slice_media_2"), None);
    assert_eq!(step_of("refresh_jobs"), None);
}

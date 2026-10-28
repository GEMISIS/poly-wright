//! Leviath's words for a run that ended without its output, said plainly.

use super::*;

#[test]
fn leviaths_words_for_an_ending_without_output_are_replaced() {
    let said = "ran out of replies before submitting";
    let run = format!("{RUN_WITHOUT_OUTPUT}; {STAGE_NEVER_SUBMITTED}");
    assert_eq!(reword(&run, said), said);
    assert_eq!(
        reword(&format!("stage summary: {STAGE_NEVER_SUBMITTED}"), said),
        format!("stage summary: {said}")
    );
    assert_eq!(
        reword(&format!("panel-1: {WORKER_WITHOUT_OUTPUT}"), said),
        format!("panel-1: {said}")
    );
    assert_eq!(reword("API error: 404", said), "API error: 404");
}

#[test]
fn a_run_that_ended_without_its_output_says_so_plainly() {
    let leviath = format!("{RUN_WITHOUT_OUTPUT}; {STAGE_NEVER_SUBMITTED}");
    assert_eq!(
        plain(TaskStatus::Failed { message: leviath }),
        TaskStatus::Failed {
            message: RUN_ENDED.to_string()
        }
    );
    assert_eq!(plain(TaskStatus::Succeeded), TaskStatus::Succeeded);
}

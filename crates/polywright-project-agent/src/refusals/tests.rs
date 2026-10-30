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

#[test]
fn every_submission_refused_as_not_json_names_the_fix() {
    // Live run 15's coder, as its task's failure read: its nine
    // submissions passed the report's fields (`content`, `files`,
    // `caveats`, `blocked`, `beyond_focus`) as the tool's arguments, with
    // prose as `content`, which Leviath read as the JSON.
    let run15 = "the run finished without the final output it requires; stage 'summary' \
                 submitted 9 times, every submission was refused; last refusal: [error] the \
                 final output is not valid json: expected value at line 1 column 1";
    assert_eq!(
        plain(TaskStatus::Failed {
            message: run15.to_string()
        }),
        TaskStatus::Failed {
            message: format!("{run15}; {FIELDS_AS_ARGUMENTS}")
        }
    );
    // A refusal for another reason, or a run that never submitted, is not
    // told this fix.
    let other = format!("{EVERY_REFUSED}; last refusal: [error] missing field `verdict`");
    assert_eq!(with_fix(&other), other);
    let never = format!("{RUN_WITHOUT_OUTPUT}; {NOT_JSON}");
    assert_eq!(with_fix(&never), never);
}

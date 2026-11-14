//! What a task says and keeps of the models its run was started without.

use polywright_core::kind::KindDef;
use polywright_core::task::{ItemPlan, TaskLanding};

use super::*;
use crate::tests::records::task;

/// A kind whose part takes one sound type first, then any sound.
fn tune() -> KindDef {
    toml::from_str(
        r#"
id = "tune"
name = "Tune"
description = "A theme."
[[parts]]
name = "music"
accepts = ["audio/mpeg", "audio/*"]
description = "The theme music."
contract = "audio@1"
"#,
    )
    .unwrap()
}

fn passed(gone: &[(&str, u64)]) -> PassedOver {
    PassedOver {
        long: Vec::new(),
        stage: "compose".to_string(),
        asked_ms: 60_000,
        gone: gone
            .iter()
            .map(|(model, made)| (model.to_string(), *made))
            .collect(),
        started: "lyria-3-pro-preview".to_string(),
    }
}

/// A record of a started task whose plan keeps `passed`.
fn record(passed: Option<PassedOver>) -> TaskRecord {
    let mut record = task(1, TaskStatus::Queued, &[]);
    record.run_id = Some("run".to_string());
    let plan = ItemPlan {
        passed_over: passed,
        ..ItemPlan::default()
    };
    record.landing = Some(TaskLanding {
        items: Some(plan),
        ..TaskLanding::default()
    });
    record
}

#[test]
fn a_length_is_said_whole_or_to_a_tenth() {
    assert_eq!(said_seconds(30.0), "30");
    assert_eq!(said_seconds(30.8), "30.8");
    assert_eq!(said_millis(45_000), "45");
    // What a model makes, as its reach says it, the one way.
    assert_eq!(
        said_reach("a-1", Reach::Short(30.8)),
        "a-1 makes up to 30.8 s"
    );
    assert_eq!(
        said_reach("a-1", Reach::Long(55.0)),
        "a-1 makes 55 s or more"
    );
    assert_eq!(said_reach("a-1", Reach::Reaches), "a-1 may make it");
}

#[test]
fn the_note_says_the_ask_once_and_whether_one_model_or_several_were_left_out() {
    assert_eq!(
        passed_over_words(&passed(&[("lyria-3-clip-preview", 30_800)])),
        "lyria-3-clip-preview makes up to 30.8 s; 60 s was asked, so the run left it out and \
         started on lyria-3-pro-preview."
    );
    let two = passed(&[("a-1", 30_800), ("b-2", 45_000)]);
    assert_eq!(
        passed_over_words(&two),
        "a-1 makes up to 30.8 s and b-2 makes up to 45 s; 60 s was asked, so the run left them \
         out and started on lyria-3-pro-preview."
    );
    let three = passed(&[("a-1", 30_000), ("b-2", 40_000), ("c-3", 50_000)]);
    assert!(passed_over_words(&three).starts_with(
        "a-1 makes up to 30 s, b-2 makes up to 40 s and c-3 makes up to 50 s; 60 s was asked"
    ));
}

#[test]
fn a_model_left_out_as_making_too_much_is_said_to_make_that_or_more_also_after_a_reopen() {
    let mut both = passed(&[("lyria-3-clip-preview", 30_800)]);
    both.asked_ms = 45_000;
    both.long = vec![("lyria-002".to_string(), 54_900)];
    let words = "lyria-3-clip-preview makes up to 30.8 s and lyria-002 makes 54.9 s or \
                 more; 45 s was asked, so the run left them out and started on \
                 lyria-3-pro-preview.";
    assert_eq!(passed_over_words(&both), words);
    let mut long = passed(&[]);
    long.long = vec![("lyria-002".to_string(), 54_900)];
    assert!(
        passed_over_words(&long).starts_with("lyria-002 makes 54.9 s or more; 60 s"),
        "{}",
        passed_over_words(&long)
    );
    // Read back from the task's record as a reopen reads it, the words
    // are the same.
    let saved = serde_json::to_string(&record(Some(both))).unwrap();
    let reopened: TaskRecord = serde_json::from_str(&saved).unwrap();
    let noted = note_passed_over(None, (&reopened, &TaskStatus::Succeeded)).unwrap();
    assert_eq!(noted.notes, [words]);
}

#[test]
fn a_task_that_started_says_it_and_one_that_never_did_or_was_stopped_says_nothing() {
    let kept = Some(passed(&[("a-1", 30_800)]));
    let ended = TaskStatus::Succeeded;
    let noted = note_passed_over(None, (&record(kept.clone()), &ended)).unwrap();
    assert_eq!(
        noted.notes,
        [passed_over_words(&passed(&[("a-1", 30_800)]))]
    );
    // The note is added to the notes a result has.
    let mut result = TaskResult::default();
    result.notes.push("first".to_string());
    let noted = note_passed_over(Some(result), (&record(kept.clone()), &ended)).unwrap();
    assert_eq!(noted.notes.len(), 2);
    // No run ever started, or it was stopped: nothing.
    let mut never = record(kept.clone());
    never.run_id = None;
    assert_eq!(note_passed_over(None, (&never, &ended)), None);
    let mut never = record(kept.clone());
    never.never_launched = true;
    assert_eq!(note_passed_over(None, (&never, &ended)), None);
    let stopped = TaskStatus::Cancelled;
    assert_eq!(note_passed_over(None, (&record(kept), &stopped)), None);
    // A task that passed nothing over, or has no plan, says nothing.
    assert_eq!(note_passed_over(None, (&record(None), &ended)), None);
    let mut bare = record(None);
    bare.landing = None;
    assert_eq!(note_passed_over(None, (&bare, &ended)), None);
}

#[test]
fn the_model_a_stage_started_on_is_kept_with_the_task_by_stage() {
    let kept = record(Some(passed(&[("a-1", 30_800)])));
    assert_eq!(
        started_on(&kept, "compose"),
        Some("lyria-3-pro-preview".to_string())
    );
    assert_eq!(started_on(&kept, "report"), None);
    assert_eq!(started_on(&record(None), "compose"), None);
    let mut bare = record(None);
    bare.landing = None;
    assert_eq!(started_on(&bare, "compose"), None);
    bare.landing = Some(TaskLanding::default());
    assert_eq!(started_on(&bare, "compose"), None);
    // An old record with no such field still loads.
    let old = serde_json::json!({"agent": "composer", "produces": []});
    let plan: ItemPlan = serde_json::from_value(old).unwrap();
    assert_eq!(plan.passed_over, None);
}

#[test]
fn the_stage_s_purpose_is_used_else_the_slot_s_and_the_timed_type_is_found() {
    let kind = tune();
    let part = &kind.parts[0];
    // A stage that writes the sound says its purpose.
    let stage = StageNeed {
        stage: "compose".to_string(),
        writes: vec!["audio/*".to_string()],
        purpose: Some("speech".to_string()),
        ..StageNeed::default()
    };
    let timed = timed_need(std::slice::from_ref(&stage), (&kind, part));
    assert_eq!(timed.stage.as_deref(), Some("compose"));
    assert_eq!(timed.mime, "audio/*");
    assert_eq!(timed.purpose.as_deref(), Some("speech"));
    // A stage with no purpose of its own takes the slot's, which its words say.
    let aimless = StageNeed {
        purpose: None,
        ..stage
    };
    let timed = timed_need(&[aimless], (&kind, part));
    assert_eq!(timed.purpose.as_deref(), Some("music"));
    // With no stage, the type is the timed family the part takes.
    let timed = timed_need(&[], (&kind, part));
    assert_eq!(timed.stage, None);
    assert_eq!(timed.mime, "audio/*");
    // A part with no sound or clip type to take has no type.
    let mut plain = tune();
    plain.parts[0].accepts = vec!["image/*".to_string()];
    let timed = timed_need(&[], (&plain, &plain.parts[0]));
    assert_eq!(timed.mime, "");
    plain.parts[0].accepts.clear();
    assert_eq!(timed_need(&[], (&plain, &plain.parts[0])).mime, "");
}

#[test]
fn a_run_left_without_a_model_is_told_in_its_own_input_and_one_with_none_is_told_nothing() {
    let plan = |passed| ItemPlan {
        passed_over: passed,
        ..ItemPlan::default()
    };
    let gone = plan(Some(passed(&[("lyria-3-clip-preview", 30_800)])));
    let (name, told) = left_out(Some(&gone)).unwrap();
    assert_eq!(name, "left_out");
    assert_eq!(
        told,
        "lyria-3-clip-preview makes up to 30.8 s; 60 s was asked, so the run left it out and \
         started on lyria-3-pro-preview. A model the run left out made nothing in it: never \
         credit one with a take. The compose stage starts on lyria-3-pro-preview, and may move \
         on to another model it lists if that one fails: when you name its model, say the stage \
         starts on lyria-3-pro-preview."
    );
    assert_eq!(left_out(Some(&plan(None))), None);
    assert_eq!(left_out(None), None);
}

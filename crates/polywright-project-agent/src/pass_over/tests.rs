//! What a task says and keeps of the models its run was started without.

use polywright_core::kind::KindDef;
use polywright_core::task::{ItemPlan, TaskLanding};

use serde_json::Value;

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

/// A media stage `name` of a graph listing `models`, and what it needs.
fn media_stage(name: &str, models: &[&str]) -> (Value, StageNeed) {
    let listed: Vec<Value> = models
        .iter()
        .map(|model| serde_json::json!({ "model": model }))
        .collect();
    let stage = serde_json::json!({ "name": name, "model": { "models": listed } });
    let need = StageNeed {
        stage: name.to_string(),
        writes: vec!["audio/*".to_string()],
        ..StageNeed::default()
    };
    (stage, need)
}

/// Every model the tests list, as set up.
fn everything(_: &StageNeed) -> Vec<String> {
    let names = ["a-1", "a-2", "b-1", "lyria-3-pro-preview", "lyria-3-clip"];
    let others = [
        "lyria-3-clip-preview",
        "google/lyria-3-pro-preview",
        "openai/other-1",
    ];
    names
        .into_iter()
        .chain(others)
        .map(str::to_string)
        .collect()
}

/// A graph of `stages`.
fn graph_of(stages: Vec<Value>) -> Value {
    serde_json::json!({ "stages": stages })
}

const RULE: &str = "A stage moves to a later model only if an earlier one cannot make the thing. \
    PolyWright's record of the take, not this run, knows which model made a file: when you name \
    a model, say the stage starts on it, and never guess.";

#[test]
fn a_media_stage_with_nothing_left_out_is_told_its_starting_model_and_the_rest_in_order() {
    let (stage, need) = media_stage("compose", &["google/lyria-3-pro-preview", "lyria-3-clip"]);
    let (name, told) = left_out(None, (&graph_of(vec![stage]), &[need]), &everything).unwrap();
    assert_eq!(name, "left_out");
    assert_eq!(
        told,
        format!(
            "The compose stage starts on lyria-3-pro-preview, then, in order, lyria-3-clip. \
             {RULE}"
        )
    );
    let (stage, need) = media_stage("compose", &["lyria-3-pro-preview"]);
    let plan = ItemPlan::default();
    let (_, told) = left_out(Some(&plan), (&graph_of(vec![stage]), &[need]), &everything).unwrap();
    assert!(
        told.starts_with("The compose stage starts on lyria-3-pro-preview, no model after it.")
    );
}

#[test]
fn a_media_stage_with_a_model_left_out_is_told_the_same_and_what_was_left_out_and_why() {
    let (stage, need) = media_stage("compose", &["lyria-3-pro-preview", "lyria-3-clip"]);
    let plan = ItemPlan {
        passed_over: Some(passed(&[("lyria-3-clip-preview", 30_800)])),
        ..ItemPlan::default()
    };
    let (_, told) = left_out(Some(&plan), (&graph_of(vec![stage]), &[need]), &everything).unwrap();
    assert_eq!(
        told,
        format!(
            "lyria-3-clip-preview makes up to 30.8 s; 60 s was asked, so the run left it out and \
             started on lyria-3-pro-preview. A model the run left out made nothing in it: never \
             credit one with a take. The compose stage starts on lyria-3-pro-preview, then, in \
             order, lyria-3-clip. {RULE}"
        )
    );
}

#[test]
fn two_media_stages_are_each_told_on_their_own_line() {
    let (first, need_a) = media_stage("compose", &["a-1", "a-2"]);
    let (second, need_b) = media_stage("sing", &["b-1"]);
    let (_, told) = left_out(
        None,
        (&graph_of(vec![first, second]), &[need_a, need_b]),
        &everything,
    )
    .unwrap();
    assert!(told.starts_with(
        "The compose stage starts on a-1, then, in order, a-2. The sing stage starts on b-1, \
         no model after it. "
    ));
}

#[test]
fn a_run_with_no_media_stage_is_told_nothing() {
    let text = StageNeed {
        stage: "brief".to_string(),
        ..StageNeed::default()
    };
    let (stage, _) = media_stage("brief", &["muse-spark-1.3"]);
    assert_eq!(
        left_out(None, (&graph_of(vec![stage]), &[text]), &everything),
        None
    );
    // A media stage that lists no model gives no line to tell.
    let routed = serde_json::json!({ "name": "compose" });
    let (_, need) = media_stage("compose", &[]);
    assert_eq!(
        left_out(
            None,
            (&graph_of(vec![routed]), std::slice::from_ref(&need)),
            &everything
        ),
        None
    );
    assert_eq!(
        left_out(None, (&graph_of(Vec::new()), &[need]), &everything),
        None
    );
}

#[test]
fn the_words_carry_no_provider_name() {
    let (stage, need) = media_stage("compose", &["google/lyria-3-pro-preview", "openai/other-1"]);
    let (_, told) = left_out(None, (&graph_of(vec![stage]), &[need]), &everything).unwrap();
    assert!(!told.contains("google") && !told.contains("openai") && !told.contains('/'));
}

#[test]
fn the_launch_reads_the_stage_list_the_run_is_sent_and_says_nothing_for_an_unknown_agent() {
    let (unit, graph) = composing_unit(Ok(vec![crate::tests::media_lands::lyria()]));
    let args = crate::setup_flow::setup_args("composer", "Compose", String::new());
    let (_, told) = unit.service.told_models(&args, &graph, None).unwrap();
    assert!(
        told.starts_with("The compose stage starts on lyria-3-clip-preview, no model after it."),
        "{told}"
    );
    let unknown = crate::setup_flow::setup_args("nobody", "Compose", String::new());
    assert_eq!(unit.service.told_models(&unknown, &graph, None), None);
}

#[test]
fn a_list_whose_first_model_is_not_set_up_starts_on_the_first_that_is_and_never_names_the_other() {
    let (stage, need) = media_stage(
        "compose",
        &["gone-1", "lyria-3-pro-preview", "lyria-3-clip"],
    );
    let graph = graph_of(vec![stage]);
    let up = |_: &StageNeed| {
        vec![
            "lyria-3-pro-preview".to_string(),
            "lyria-3-clip".to_string(),
        ]
    };
    let (_, told) = left_out(None, (&graph, &[need]), &up).unwrap();
    assert!(told.starts_with(
        "The compose stage starts on lyria-3-pro-preview, then, in order, lyria-3-clip. "
    ));
    assert!(!told.contains("gone-1"));
}

#[test]
fn with_a_model_left_out_and_the_first_listed_not_set_up_both_sentences_name_one_starting_model() {
    let (stage, need) = media_stage("compose", &["gone-1", "lyria-3-pro-preview"]);
    let graph = graph_of(vec![stage]);
    let plan = ItemPlan {
        passed_over: Some(passed(&[("lyria-3-clip-preview", 30_800)])),
        ..ItemPlan::default()
    };
    let up = |_: &StageNeed| vec!["lyria-3-pro-preview".to_string()];
    let (_, told) = left_out(Some(&plan), (&graph, &[need]), &up).unwrap();
    assert!(told.contains("started on lyria-3-pro-preview."), "{told}");
    assert!(told.contains("The compose stage starts on lyria-3-pro-preview, no model after it."));
    assert!(!told.contains("gone-1"));
}

#[test]
fn models_that_cannot_be_read_or_none_of_the_list_set_up_give_no_stage_line() {
    let (stage, need) = media_stage("compose", &["a-1"]);
    let graph = graph_of(vec![stage]);
    let nothing = |_: &StageNeed| Vec::new();
    let one = std::slice::from_ref(&need);
    assert_eq!(left_out(None, (&graph, one), &nothing), None);
    // Something left out is still said, with the rule and no stage line.
    let plan = ItemPlan {
        passed_over: Some(passed(&[("lyria-3-clip-preview", 30_800)])),
        ..ItemPlan::default()
    };
    let (_, told) = left_out(Some(&plan), (&graph, one), &nothing).unwrap();
    assert!(told.starts_with("lyria-3-clip-preview makes up to 30.8 s;"));
    assert!(!told.contains("The compose stage"));
    assert!(told.ends_with(RULE));
}

/// The service of a rig with the composer saved and `models` set up, and
/// the composer's graph with its compose stage routed.
fn composing_unit(
    models: polywright_backend::fake::ModelsReply,
) -> (crate::tests::support::Unit, Value) {
    use crate::tests::media_lands::composer;
    use crate::tests::support::Rig;
    use polywright_core::store::StateStore;
    let rig = Rig::new(Vec::new());
    rig.store.inner.save_specialist(&composer()).unwrap();
    rig.backend.inner.on_models(models);
    let mut graph = composer().graph;
    graph["stages"][1]["output_routing"] = serde_json::json!({"audio/*": "brief"});
    (rig.unit(), graph)
}

#[test]
fn a_run_with_no_media_stage_reads_no_models_and_one_that_cannot_be_read_names_no_stage() {
    use polywright_backend::fake::FakeBackendCall;
    let reads = |unit: &crate::tests::support::Unit| {
        let calls = unit.rig.backend.calls();
        calls
            .iter()
            .filter(|call| **call == FakeBackendCall::Models)
            .count()
    };
    let args = crate::setup_flow::setup_args("composer", "Compose", String::new());
    // No stage routed to make media: nothing is told and no read is made.
    let (unit, _) = composing_unit(Ok(Vec::new()));
    let plain = crate::tests::media_lands::composer().graph;
    assert_eq!(unit.service.told_models(&args, &plain, None), None);
    assert_eq!(reads(&unit), 0);
    // A media stage reads them, once; unreadable, it is given no line.
    let (unit, graph) = composing_unit(Err(polywright_backend::BackendError::Transport(
        "offline".to_owned(),
    )));
    assert_eq!(unit.service.told_models(&args, &graph, None), None);
    assert_eq!(reads(&unit), 1);
}

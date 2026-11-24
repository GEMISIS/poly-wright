//! The decision policy at work: assumptions, Guide me before a dispatch, and
//! the questions that always take free text.

use std::collections::BTreeMap;

use polywright_backend::TaskEvent;
use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::{DISPATCH_SPECIALIST, RECORD_ASSUMPTION};
use polywright_core::conversation::{Answer, MessageContent};
use polywright_core::decision::{
    AutonomyLevel, CategoryRule, DecidedBy, DecisionCategory, DecisionRecord, DecisionStatus, Door,
    Impact, Preferences,
};
use polywright_core::manifest::ProjectManifest;
use polywright_core::settings::UserSettings;
use polywright_core::store::StateStore;
use polywright_core::task::TaskStatus;
use polywright_core::{Command, Event, Subject};
use serde_json::{Value, json};

use super::support::*;
use crate::turn::OPTIONS_ONLY;

fn assumption(category: &str, impact: &str, revert: Option<&str>) -> Value {
    let mut args = json!({
        "summary": format!("A {category} choice"),
        "assumption": format!("Use the usual {category} default"),
        "rationale": "It is the common choice",
        "category": category,
        "impact": impact,
    });
    if let Some(revert) = revert {
        args["revert"] = json!(revert);
    }
    args
}

fn decision(h: &mut Harness) -> DecisionRecord {
    match h.next("a decision", &|e| matches!(e, Event::DecisionRecorded(_))) {
        Event::DecisionRecorded(record) => record,
        other => unreachable!("{other:?}"),
    }
}

fn settings(autonomy: AutonomyLevel) -> UserSettings {
    UserSettings {
        autonomy,
        ..UserSettings::default()
    }
}

#[test]
fn balanced_assumes_low_impact_two_way_doors_and_refuses_the_rest() {
    let mut h = Rig::new(vec![
        calls(vec![
            call(
                "low",
                RECORD_ASSUMPTION,
                assumption("testing", "low", Some("Delete the test")),
            ),
            call(
                "oneway",
                RECORD_ASSUMPTION,
                assumption("architecture", "low", None),
            ),
            call(
                "high",
                RECORD_ASSUMPTION,
                assumption("design", "high", None),
            ),
            call(
                "default",
                RECORD_ASSUMPTION,
                assumption("code", "low", None),
            ),
        ]),
        reply("Noted."),
    ])
    .start();
    let conversation = h.open();
    h.say(&conversation, "Set things up");

    let shown = h.message("the assumption", &|c| {
        matches!(c, MessageContent::Assumption { .. })
    });
    let first = decision(&mut h);
    assert_eq!(
        shown.content,
        MessageContent::Assumption {
            decision: first.id.clone(),
            text: "Use the usual testing default".to_string(),
        }
    );
    assert_eq!(
        (
            first.decided_by,
            first.status,
            first.door,
            first.category,
            first.impact
        ),
        (
            DecidedBy::Agent,
            DecisionStatus::Accepted,
            Door::TwoWay,
            DecisionCategory::Testing,
            Impact::Low
        )
    );
    assert_eq!(first.summary, "A testing choice");
    assert_eq!(first.rationale, "It is the common choice");
    assert_eq!(first.revert.as_deref(), Some("Delete the test"));
    assert_eq!(first.conversation.as_ref(), Some(&conversation));
    let second = decision(&mut h);
    assert_eq!(second.category, DecisionCategory::Code);
    assert_eq!(
        second.revert.as_deref(),
        Some("Tell the Project Agent to change it.")
    );
    h.turn_finished();

    let request = &h.requests(2)[1];
    assert_eq!(result_of(request, "low"), ("recorded".to_string(), false));
    assert_eq!(
        result_of(request, "oneway"),
        (
            "Not allowed to assume this: ask the user with ask_user instead (architecture \
             decisions are one-way doors, which always go to the user)"
                .to_string(),
            true
        )
    );
    assert_eq!(
        result_of(request, "high"),
        (
            "Not allowed to assume this: ask the user with ask_user instead (the user chose \
             Balanced, which asks before high-impact decisions)"
                .to_string(),
            true
        )
    );
    assert_eq!(result_of(request, "default").0, "recorded");
    assert_eq!(
        h.rig.store.inner.load_decisions().unwrap(),
        vec![first, second]
    );
    h.stop();
}

#[test]
fn guide_me_refuses_every_assumption() {
    let mut h = Rig::new(vec![
        calls(vec![call(
            "a",
            RECORD_ASSUMPTION,
            assumption("testing", "low", None),
        )]),
        reply("I'll ask instead."),
    ])
    .settings(settings(AutonomyLevel::GuideMe))
    .start();
    let conversation = h.open();
    h.say(&conversation, "Set things up");
    h.turn_finished();
    let request = &h.requests(2)[1];
    let (text, is_error) = result_of(request, "a");
    assert!(is_error);
    assert!(
        text.ends_with("(the user chose Guide me, which asks before every decision)"),
        "{text}"
    );
    assert!(block(request, "preferences").contains("Autonomy: Guide me."));
    h.stop();
}

#[test]
fn a_projects_category_rules_override_its_autonomy() {
    let mut categories = BTreeMap::new();
    categories.insert(DecisionCategory::Dependencies, CategoryRule::AlwaysAsk);
    categories.insert(DecisionCategory::Testing, CategoryRule::Proceed);
    let manifest = ProjectManifest {
        preferences: Preferences {
            autonomy: Some(AutonomyLevel::Autonomous),
            categories,
        },
        ..ProjectManifest::named("demo")
    };
    let mut h = Rig::new(vec![
        calls(vec![
            call(
                "deps",
                RECORD_ASSUMPTION,
                assumption("dependencies", "low", None),
            ),
            call(
                "tests",
                RECORD_ASSUMPTION,
                assumption("testing", "high", None),
            ),
            call(
                "claimed",
                RECORD_ASSUMPTION,
                assumption("design", "high", None),
            ),
        ]),
        reply("Done."),
    ])
    .settings(settings(AutonomyLevel::GuideMe))
    .manifest(manifest)
    .start();
    let conversation = h.open();
    h.say(&conversation, "Go");
    h.turn_finished();
    let request = &h.requests(2)[1];
    let (deps, is_error) = result_of(request, "deps");
    assert!(is_error);
    assert!(deps.ends_with("(the user's preferences always ask about dependencies decisions)"));
    assert_eq!(result_of(request, "tests").0, "recorded");
    assert_eq!(result_of(request, "claimed").0, "recorded");
    assert!(block(request, "preferences").contains("Autonomy: Autonomous."));
    assert!(block(request, "preferences").contains("always ask about dependencies"));
    h.stop();
}

#[test]
fn guide_me_asks_before_dispatching_and_runs_it_on_yes() {
    let mut h = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))]),
        reply("Started."),
    ])
    .settings(settings(AutonomyLevel::GuideMe))
    .start();
    let conversation = h.open();
    h.say(&conversation, "Make it blue");
    let question = h.question();
    assert_eq!(
        question.prompt,
        "Run the coder specialist on \"Make it blue\"?\n\nChange the accent colour to blue"
    );
    assert!(h.rig.backend.started().is_empty());
    h.send(Command::AnswerQuestion {
        conversation: conversation.clone(),
        question: question.id.clone(),
        answer: Answer::Option(0),
    });
    let record = decision(&mut h);
    assert_eq!(
        (record.choice.as_str(), record.status),
        ("Run it", DecisionStatus::Accepted)
    );
    assert_eq!(
        (record.door, record.category),
        (Door::TwoWay, DecisionCategory::Code)
    );
    // The task is set up on its own task, shown as its activity from the start.
    h.next(
        "the task's activity",
        &|e| matches!(e, Event::ActivityStarted { label, .. } if label == "coder: Make it blue"),
    );
    let task = h.task_started();
    // Once it starts, the turn goes on with the news, while the task works.
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Started.".to_string(),
        }
    });
    let request = &h.requests(2)[1];
    assert_eq!(
        result_of(request, "d"),
        (format!("Started “Make it blue” (task {})", task.0), false)
    );
    h.rig.backend.emit(
        &task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Succeeded,
            result: None,
        },
    );
    h.message("the task's card", &|c| {
        matches!(
            c,
            MessageContent::TaskFinished {
                status: TaskStatus::Succeeded,
                ..
            }
        )
    });
    h.sync();
    assert_eq!(h.rig.reasoner.request_count(), 2, "no turn of its own");
    h.stop();
}

#[test]
fn guide_me_does_not_dispatch_on_no() {
    let mut h = Rig::new(vec![
        calls(vec![
            call("d1", DISPATCH_SPECIALIST, dispatch_args("coder")),
            call("d2", DISPATCH_SPECIALIST, dispatch_args("investigator")),
        ]),
        reply("Fine."),
    ])
    .settings(settings(AutonomyLevel::GuideMe))
    .start();
    let conversation = h.open();
    h.say(&conversation, "Make it blue");
    let first = h.question();
    let second = h.question();
    h.turn_finished();
    h.send(Command::AnswerQuestion {
        conversation: conversation.clone(),
        question: first.id.clone(),
        answer: Answer::Option(1),
    });
    let record = decision(&mut h);
    assert_eq!(
        (record.choice.as_str(), record.status),
        ("Not now", DecisionStatus::Rejected)
    );
    // It takes only its options: words are not taken as a "no".
    assert!(!second.allow_free_text);
    h.send(Command::AnswerQuestion {
        conversation: conversation.clone(),
        question: second.id.clone(),
        answer: Answer::Text("only after lunch".to_string()),
    });
    assert_eq!(
        h.refused(&Subject::Question(second.id.clone())),
        OPTIONS_ONLY
    );
    h.send(Command::AnswerQuestion {
        conversation: conversation.clone(),
        question: second.id.clone(),
        answer: Answer::Option(1),
    });
    decision(&mut h);
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Fine.".to_string(),
        }
    });
    let request = &h.requests(2)[1];
    assert_eq!(
        result_of(request, "d1"),
        (
            "The user chose not to run it now: Not now".to_string(),
            false
        )
    );
    assert_eq!(
        result_of(request, "d2").0,
        "The user chose not to run it now: Not now"
    );
    assert_eq!(
        h.count(
            &|e| matches!(e, Event::DecisionRecorded(r) if r.status == DecisionStatus::Rejected)
        ),
        2
    );
    assert!(
        !h.rig
            .backend
            .calls()
            .iter()
            .any(|c| matches!(c, FakeBackendCall::Start(_)))
    );
    h.stop();
}

#[test]
fn guide_me_reports_a_task_that_cannot_start_after_yes() {
    let mut h = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))]),
        reply("It could not start."),
    ])
    .settings(settings(AutonomyLevel::GuideMe))
    .start();
    h.rig.lander.fail("open");
    let conversation = h.open();
    h.say(&conversation, "Make it blue");
    let question = h.question();
    h.send(Command::AnswerQuestion {
        conversation,
        question: question.id,
        answer: Answer::Option(0),
    });
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "It could not start.".to_string(),
        }
    });
    assert_eq!(
        result_of(&h.requests(2)[1], "d"),
        (
            polywright_core::worker::with_details(
                crate::tasks::NO_COPY,
                "couldn't open a test path: a test failure"
            ),
            true
        )
    );
    h.stop();
}

#[test]
fn questions_without_options_always_take_free_text() {
    let mut h = Rig::new(vec![calls(vec![
        call(
            "strict",
            polywright_backend::tools::ASK_USER,
            json!({
                "question": "Pick one", "options": [{"label": "A"}], "recommended": 4,
                "allow_free_text": false, "door": "one_way", "category": "code", "impact": "high"
            }),
        ),
        call(
            "open",
            polywright_backend::tools::ASK_USER,
            json!({
                "question": "Name it", "allow_free_text": false, "door": "two_way",
                "category": "security", "impact": "low"
            }),
        ),
    ])])
    .start();
    let conversation = h.open();
    h.say(&conversation, "Ask");
    let strict = h.question();
    assert_eq!(
        (strict.allow_free_text, strict.recommended, strict.door),
        (false, None, Door::OneWay)
    );
    let open = h.question();
    // Security is a one-way door whatever the model says.
    assert_eq!((open.allow_free_text, open.door), (true, Door::OneWay));
    h.stop();
}

#[test]
fn a_ledger_entry_that_cannot_be_saved_is_reported() {
    let mut h = Rig::new(vec![
        calls(vec![call(
            "a",
            RECORD_ASSUMPTION,
            assumption("testing", "low", None),
        )]),
        reply("Noted."),
    ])
    .start();
    h.rig.store.fail.set("append_decision");
    let conversation = h.open();
    h.say(&conversation, "Go");
    assert!(h.notice().starts_with("Could not save to .polywright/: "));
    decision(&mut h);
    h.stop();
}

fn premise(call_id: &str, door: &str, category: &str, impact: &str, recommended: bool) -> Step {
    let mut args = json!({
        "question": "May I use this premise?",
        "options": [
            {"label": "Use it", "description": "A lighthouse keeper finds a map."},
            {"label": "Another"}
        ],
        "door": door,
        "category": category,
        "impact": impact,
    });
    if recommended {
        args["recommended"] = json!(0);
    }
    calls(vec![call(
        call_id,
        polywright_backend::tools::ASK_USER,
        args,
    )])
}

#[test]
fn balanced_does_not_pose_a_low_impact_question_that_recommends_an_answer() {
    let mut h = Rig::new(vec![
        premise("q", "two_way", "product", "low", true),
        reply("I used the lighthouse premise."),
    ])
    .start();
    let conversation = h.open();
    h.say(
        &conversation,
        "Write it. The details are decided: don't ask.",
    );
    let shown = h.message("the assumption", &|c| {
        matches!(c, MessageContent::Assumption { .. })
    });
    let record = decision(&mut h);
    assert_eq!(
        shown.content,
        MessageContent::Assumption {
            decision: record.id.clone(),
            text: "Use it (in place of asking: May I use this premise?)".to_string(),
        }
    );
    assert_eq!(
        (
            record.summary.as_str(),
            record.rationale.as_str(),
            record.decided_by,
            record.status,
            record.door,
            record.category,
            record.impact,
            record.revert.as_deref(),
        ),
        (
            "May I use this premise?",
            crate::calls::NOT_ASKED_WHY,
            DecidedBy::Agent,
            DecisionStatus::Accepted,
            Door::TwoWay,
            DecisionCategory::Product,
            Impact::Low,
            Some(crate::calls::DEFAULT_REVERT),
        )
    );
    h.turn_finished();
    assert_eq!(
        result_of(&h.requests(2)[1], "q"),
        (
            "Not asked: at the user's autonomy setting this choice is yours to make. Go on with \
             the option you recommended, \"Use it\". It is recorded as an assumption; say in your \
             reply what you assumed, in a sentence, so the user can correct it. Don't ask this \
             again."
                .to_string(),
            false
        )
    );
    assert_eq!(h.count(&|e| question_of(e).is_some()), 0);
    h.stop();
}

#[test]
fn balanced_still_poses_what_matters_and_what_recommends_nothing() {
    for (door, category, impact, recommended) in [
        // High impact: the user would want a say.
        ("two_way", "product", "high", true),
        // Nothing recommended: there is nothing to go on with.
        ("two_way", "product", "low", false),
        // A one-way door, claimed or by its category.
        ("one_way", "product", "low", true),
        ("two_way", "spending", "low", true),
    ] {
        let mut h = Rig::new(vec![premise("q", door, category, impact, recommended)]).start();
        let conversation = h.open();
        h.say(&conversation, "Write it");
        let question = h.question();
        assert_eq!(
            (question.prompt.as_str(), question.recommended),
            ("May I use this premise?", recommended.then_some(0)),
            "{door} {category} {impact}"
        );
        h.stop();
    }
}

#[test]
fn guide_me_poses_every_question_and_autonomous_only_one_way_doors() {
    let mut h = Rig::new(vec![premise("q", "two_way", "product", "low", true)])
        .settings(settings(AutonomyLevel::GuideMe))
        .start();
    let conversation = h.open();
    h.say(&conversation, "Write it");
    assert_eq!(h.question().recommended, Some(0));
    h.stop();

    let mut h = Rig::new(vec![
        premise("q", "two_way", "product", "high", true),
        premise("one", "one_way", "product", "low", true),
    ])
    .settings(settings(AutonomyLevel::Autonomous))
    .start();
    let conversation = h.open();
    h.say(&conversation, "Write it");
    decision(&mut h);
    let question = h.question();
    assert_eq!(question.door, Door::OneWay);
    assert!(
        result_of(&h.requests(2)[1], "q")
            .0
            .starts_with("Not asked: ")
    );
    h.stop();
}

#[test]
fn a_category_the_user_always_wants_asked_is_posed() {
    let mut categories = BTreeMap::new();
    categories.insert(DecisionCategory::Product, CategoryRule::AlwaysAsk);
    let manifest = ProjectManifest {
        preferences: Preferences {
            autonomy: Some(AutonomyLevel::Autonomous),
            categories,
        },
        ..ProjectManifest::named("demo")
    };
    let mut h = Rig::new(vec![premise("q", "two_way", "product", "low", true)])
        .manifest(manifest)
        .start();
    let conversation = h.open();
    h.say(&conversation, "Write it");
    assert_eq!(h.question().category, DecisionCategory::Product);
    h.stop();
}

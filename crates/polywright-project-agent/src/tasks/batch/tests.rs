//! One dispatch for several items: split, asked about once, each started.

use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::{DISPATCH_SPECIALIST, DispatchCall};
use polywright_context::testing::Seed;
use polywright_core::Command;
use polywright_core::conversation::{Answer, MessageContent};
use polywright_core::decision::AutonomyLevel;
use polywright_core::settings::UserSettings;
use polywright_core::store::StateStore;
use serde_json::{Value, json};

use super::*;
use crate::tests::kinds::*;
use crate::tests::support::*;

fn asked(target: Option<&str>, targets: &[&str]) -> DispatchCall {
    DispatchCall {
        args: handing("storyboard-artist", &["character/mira"], target),
        targets: targets.iter().map(|text| (*text).to_string()).collect(),
        then: Vec::new(),
    }
}

/// The story with a second shot and its artist, a model that draws, and
/// the Project Agent dispatching `args` at `autonomy`.
fn rig(args: Value, autonomy: AutonomyLevel) -> Rig {
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ])
    .settings(UserSettings {
        autonomy,
        ..UserSettings::default()
    });
    with_story(&rig);
    rig.store.inner.save_item(&item("shot/second")).unwrap();
    rig.store.inner.save_specialist(&artist()).unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    rig
}

fn frames(targets: &[&str]) -> Value {
    json!({
        "specialist": "storyboard-artist",
        "title": "Draw the frames",
        "task": "Draw each shot's frame",
        "items": ["character/mira"],
        "targets": targets
    })
}

#[test]
fn a_call_is_one_dispatch_or_one_for_each_target_named_once() {
    let one = each(asked(Some("shot/opening"), &[])).unwrap();
    assert_eq!(one, [asked(Some("shot/opening"), &[]).args]);
    let all = each(asked(
        None,
        &["shot/opening", "shot/second", "shot/opening"],
    ))
    .unwrap();
    let said: Vec<_> = all
        .iter()
        .map(|args| (args.title.as_str(), args.target.as_deref().unwrap()))
        .collect();
    assert_eq!(
        said,
        [
            ("Draw the opening: opening", "shot/opening"),
            ("Draw the opening: second", "shot/second")
        ]
    );
    assert_eq!(all[0].items, ["character/mira"]);
    assert_eq!(
        each(asked(Some("shot/opening"), &["shot/second"])),
        Err(BOTH.to_string())
    );
    assert!(
        each(asked(None, &["shot"]))
            .unwrap_err()
            .contains("kind/id")
    );
}

#[test]
fn several_items_are_asked_about_once_and_each_gets_its_task() {
    let mut h = rig(
        frames(&["shot/opening", "shot/second"]),
        AutonomyLevel::GuideMe,
    )
    .start();
    let conversation = h.open();
    h.say(&conversation, "Draw both frames");
    let question = h.question();
    assert_eq!(
        question.prompt,
        "Run the storyboard-artist specialist on \"Draw the frames\", once for each of 2 \
         items?\n\nDraw each shot's frame\n\nOne task each, filling: shot/opening, shot/second."
    );
    assert!(h.rig.backend.started().is_empty());
    h.send(Command::AnswerQuestion {
        conversation,
        question: question.id,
        answer: Answer::Option(0),
    });
    let started = h.rig.backend.wait_started(2);
    let mut titles: Vec<_> = started.iter().map(|task| task.title.clone()).collect();
    titles.sort();
    assert_eq!(
        titles,
        ["Draw the frames: opening", "Draw the frames: second"]
    );
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Started.".to_string(),
        }
    });
    let (said, failed) = result_of(&h.requests(2)[1], "d");
    assert!(!failed, "{said}");
    let lines: Vec<&str> = said.lines().collect();
    assert_eq!(lines.len(), 2, "{said}");
    assert!(
        lines[0].starts_with("Started “Draw the frames: opening”"),
        "{said}"
    );
    assert!(
        lines[1].starts_with("Started “Draw the frames: second”"),
        "{said}"
    );
    h.stop();
}

#[test]
fn several_items_are_not_started_on_no() {
    let mut h = rig(
        frames(&["shot/opening", "shot/second"]),
        AutonomyLevel::GuideMe,
    )
    .start();
    let conversation = h.open();
    h.say(&conversation, "Draw both frames");
    let question = h.question();
    h.send(Command::AnswerQuestion {
        conversation,
        question: question.id,
        answer: Answer::Option(1),
    });
    h.message("the reply", &|c| matches!(c, MessageContent::Text { .. }));
    assert_eq!(
        result_of(&h.requests(2)[1], "d").0,
        "The user chose not to run it now: Not now"
    );
    let calls = h.rig.backend.calls();
    assert!(!calls.iter().any(|c| matches!(c, FakeBackendCall::Start(_))));
    h.stop();
}

#[test]
fn several_items_start_unasked_when_nothing_asks_and_one_that_cannot_stops_them_all() {
    let mut h = rig(
        frames(&["shot/opening", "shot/second"]),
        AutonomyLevel::Autonomous,
    )
    .start();
    let conversation = h.open();
    h.say(&conversation, "Draw both frames");
    assert_eq!(h.rig.backend.wait_started(2).len(), 2);
    h.message("the reply", &|c| matches!(c, MessageContent::Text { .. }));
    assert!(!result_of(&h.requests(2)[1], "d").1);
    h.stop();
    // An item the agent doesn't make refuses the call before any starts.
    let mut h = rig(
        frames(&["shot/opening", "character/mira"]),
        AutonomyLevel::Autonomous,
    )
    .start();
    let conversation = h.open();
    h.say(&conversation, "Draw both frames");
    h.message("the reply", &|c| matches!(c, MessageContent::Text { .. }));
    let (said, failed) = result_of(&h.requests(2)[1], "d");
    assert!(
        failed && said.contains("doesn't make character items"),
        "{said}"
    );
    assert!(h.rig.backend.started().is_empty());
    h.stop();
    // A target beside targets is refused as it is said.
    let mut both = frames(&["shot/second"]);
    both["target"] = json!("shot/opening");
    let mut h = rig(both, AutonomyLevel::Autonomous).start();
    let conversation = h.open();
    h.say(&conversation, "Draw the frame");
    h.message("the reply", &|c| matches!(c, MessageContent::Text { .. }));
    assert_eq!(result_of(&h.requests(2)[1], "d"), (BOTH.to_string(), true));
    h.stop();
    // One target is the plain dispatch, titled after its item.
    let mut h = rig(frames(&["shot/second"]), AutonomyLevel::Autonomous).start();
    let conversation = h.open();
    h.say(&conversation, "Draw the frame");
    assert_eq!(
        h.rig.backend.wait_started(1)[0].title,
        "Draw the frames: second"
    );
    h.stop();
}

#[test]
fn tasks_that_cannot_start_say_so_a_line_each() {
    let rig = rig(
        frames(&["shot/opening", "shot/second"]),
        AutonomyLevel::Autonomous,
    );
    rig.lander.fail("open");
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Draw both frames");
    h.message("the reply", &|c| matches!(c, MessageContent::Text { .. }));
    let (said, failed) = result_of(&h.requests(2)[1], "d");
    assert!(failed, "{said}");
    assert_eq!(said.matches(" did not start: ").count(), 2, "{said}");
    assert!(
        said.starts_with("“Draw the frames: opening” did not start: "),
        "{said}"
    );
    h.stop();
    // Asked first, the same is told after the yes.
    let rig = rig_failing();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Draw both frames");
    let question = h.question();
    h.send(Command::AnswerQuestion {
        conversation,
        question: question.id,
        answer: Answer::Option(0),
    });
    h.message("the reply", &|c| matches!(c, MessageContent::Text { .. }));
    assert!(result_of(&h.requests(2)[1], "d").1);
    h.stop();
}

fn rig_failing() -> Rig {
    let rig = rig(
        frames(&["shot/opening", "shot/second"]),
        AutonomyLevel::GuideMe,
    );
    rig.lander.fail("open");
    rig
}

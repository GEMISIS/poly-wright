//! A plan of dispatches in order: checked whole, asked about once, each
//! step started when the one before landed, and dropped with a report when
//! one doesn't.

use polywright_backend::TaskEvent;
use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_core::chain::ChainStepState;
use polywright_core::conversation::{Answer, ConversationKind, MessageContent, Role};
use polywright_core::decision::AutonomyLevel;
use polywright_core::settings::UserSettings;
use polywright_core::store::{StateStore, TranscriptRecord};
use polywright_core::task::{TaskDisposition, TaskLanding, TaskRecord, TaskStatus};
use polywright_core::worker::NoticeLevel;
use polywright_core::{Command, Event};
use serde_json::{Value, json};

use super::ended::{Cause, NO_MORE, STOPPED, UNPLANNED, UNREPAIRED, stopped_text};
use super::*;
use crate::conversation::new_message;
use crate::tests::kinds::*;
use crate::tests::support::*;

/// A dispatch of the coder titled `title`.
fn coder(title: &str) -> Value {
    json!({"specialist": "coder", "title": title, "task": format!("Do: {title}")})
}

/// The coder making the tiles, then the level, then loading it.
fn three() -> Value {
    let mut args = coder("Make the tiles");
    args["then"] = json!([coder("Lay out the level"), coder("Load the level")]);
    args
}

/// The Project Agent dispatching `args` at `autonomy`, then saying
/// "Started.", and `after` when it is given a turn again.
fn rig(args: Value, autonomy: AutonomyLevel, after: &[&str]) -> Rig {
    let mut steps = vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ];
    steps.extend(after.iter().map(|text| reply(text)));
    Rig::new(steps).settings(UserSettings {
        autonomy,
        ..UserSettings::default()
    })
}

/// The plan asked for and its first reply given: the conversation.
fn asked_for(h: &mut Harness) -> polywright_core::ConversationId {
    let conversation = h.open();
    h.say(&conversation, "Make the tiles, then the level");
    conversation
}

fn finish(h: &Harness, task: &polywright_core::TaskId, status: TaskStatus) {
    h.rig.backend.emit(
        task,
        TaskEvent::Finished {
            task: task.clone(),
            status,
            result: None,
        },
    );
}

/// The plans as the shell was last shown them.
fn shown(h: &mut Harness, want: &dyn Fn(&[polywright_core::chain::ChainView]) -> bool) {
    h.next(
        "the plans",
        &|e| matches!(e, Event::Chains(chains) if want(chains)),
    );
}

fn dispatch(title: &str) -> DispatchArgs {
    DispatchArgs {
        title: title.to_owned(),
        ..handing("coder", &[], None)
    }
}

/// A plan of `titles`, a step each, with the first `at` landed and the
/// task `task` running in the step it is at.
fn chain(titles: &[&str], at: usize, task: &str) -> Chain {
    let mut steps: Vec<super::Step> = titles
        .iter()
        .map(|title| super::Step::new(vec![dispatch(title)]))
        .collect();
    steps[at].tasks.push(StepTask {
        task: TaskId(task.to_owned()),
        title: titles[at].to_owned(),
        state: StepState::Running,
        plan: false,
    });
    Chain {
        id: "chain_1".to_owned(),
        conversation: ConversationId("conv_main".to_owned()),
        call: Some("d".to_owned()),
        press: None,
        steps,
        at,
    }
}

/// A coder task `id` that ended as `status`, its changes at `disposition`.
fn ended(id: &str, status: TaskStatus, disposition: TaskDisposition) -> TaskRecord {
    TaskRecord {
        id: TaskId(id.to_owned()),
        conversation: Some(ConversationId("conv_main".to_owned())),
        specialist: "coder".to_owned(),
        title: format!("Task {id}"),
        instructions: "Do it".to_owned(),
        constraints: Vec::new(),
        workdir: std::path::PathBuf::from(format!("/work/{id}")),
        branch: None,
        base: None,
        created_at: polywright_core::clock::Timestamp::now(),
        status,
        run_id: Some(format!("run-{id}")),
        result: None,
        disposition,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    }
}

fn failed(why: &str) -> TaskStatus {
    TaskStatus::Failed {
        message: why.to_owned(),
    }
}

/// A saved Project Agent conversation `conv_main` in `rig`'s store.
fn with_conversation(rig: &Rig) -> ConversationId {
    let main = ConversationId("conv_main".to_owned());
    for saved in [
        TranscriptRecord::opened(ConversationKind::ProjectAgent),
        TranscriptRecord::Message {
            message: new_message(
                Role::User,
                MessageContent::Text {
                    text: "Make the tiles, then the level".to_owned(),
                },
            ),
        },
    ] {
        rig.store.inner.append_transcript(&main, &saved).unwrap();
    }
    main
}

/// Keep `chains` in `rig`'s project, as a session before left them.
fn kept(rig: &Rig, chains: &[Chain]) {
    let held = Chains::new(&rig.project.root);
    for chain in chains {
        held.put(chain.clone());
    }
}

fn started_titles(h: &Harness, count: usize) -> Vec<String> {
    let started = h.rig.backend.wait_started(count);
    started.iter().map(|task| task.title.clone()).collect()
}

#[test]
fn a_plan_is_asked_about_once_and_each_step_starts_when_the_one_before_landed() {
    let mut h = rig(three(), AutonomyLevel::GuideMe, &[]).start();
    let conversation = asked_for(&mut h);
    let question = h.question();
    assert_eq!(
        question.prompt,
        format!(
            "Run these 3 steps in order?\n\n1. coder: Make the tiles\n   Do: Make the tiles\n\
             2. coder: Lay out the level\n   Do: Lay out the level\n3. coder: Load the level\n   \
             Do: Load the level\n\n{}",
            question::IN_ORDER
        )
    );
    assert_eq!(question.options[0].label, "Run them");
    assert!(h.rig.backend.started().is_empty());
    h.send(Command::AnswerQuestion {
        conversation,
        question: question.id,
        answer: Answer::Option(0),
    });
    assert_eq!(started_titles(&h, 1), ["Make the tiles"]);
    h.message("the reply", &|c| matches!(c, MessageContent::Text { .. }));
    let (said, failed) = result_of(&h.requests(2)[1], "d");
    assert!(!failed, "{said}");
    assert!(
        said.starts_with("Started “Make the tiles” (task "),
        "{said}"
    );
    assert!(
        said.ends_with(
            "Queued, each starting by itself once the step before it has landed:\n2. coder: \
             Lay out the level\n3. coder: Load the level\nWhen a step fails or is stopped, the \
             steps after it don't start, and you are told which. Never dispatch a queued step \
             yourself."
        ),
        "{said}"
    );
    // The waiting steps show, each after the one before it.
    let first = h.rig.backend.started()[0].task.clone();
    finish(&h, &first, TaskStatus::Succeeded);
    assert_eq!(
        started_titles(&h, 2),
        ["Make the tiles", "Lay out the level"]
    );
    shown(&mut h, &|chains| {
        let states: Vec<_> = chains[0].steps.iter().map(|step| step.state).collect();
        states
            == [
                ChainStepState::Landed,
                ChainStepState::Running,
                ChainStepState::Queued,
            ]
    });
    let second = h.rig.backend.started()[1].task.clone();
    finish(&h, &second, TaskStatus::Succeeded);
    assert_eq!(started_titles(&h, 3).len(), 3);
    let third = h.rig.backend.started()[2].task.clone();
    finish(&h, &third, TaskStatus::Succeeded);
    shown(&mut h, &|chains| chains.is_empty());
    h.sync();
    // No step took a turn of the Project Agent's.
    assert_eq!(h.rig.reasoner.request_count(), 2);
    let rig = h.stop();
    assert!(Chains::new(&rig.project.root).all().is_empty());
}

#[test]
fn a_plan_the_user_declines_starts_nothing() {
    let mut h = rig(three(), AutonomyLevel::GuideMe, &[]).start();
    let conversation = asked_for(&mut h);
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
fn a_step_that_fails_drops_the_rest_and_the_project_agent_hears_which() {
    let mut h = rig(three(), AutonomyLevel::Autonomous, &["It failed."]).start();
    asked_for(&mut h);
    // Nothing is asked where a dispatch isn't.
    let first = h.task_started();
    h.message("the reply", &|c| matches!(c, MessageContent::Text { .. }));
    finish(&h, &first, failed("the compiler said no\nand more"));
    let report = "The plan of 3 steps stopped at step 1, which did not land: the 2 steps after \
                  it were not started.\nDid not land:\n1. coder: Make the tiles\n   - “Make the \
                  tiles”: it failed: the compiler said no\nNot started, because step 1 did not \
                  land:\n2. coder: Lay out the level\n3. coder: Load the level";
    let said = h.notice_message();
    assert_eq!(said, format!("{report}\n{NO_MORE}"));
    // One turn tells the failed task and the plan together, and starts
    // nothing.
    let told = format!("{:?}", last_item(&h.requests(3)[2]));
    assert!(told.contains(crate::task_news::FAILED_LEAD), "{told}");
    assert!(
        told.contains("The plan of 3 steps stopped at step 1"),
        "{told}"
    );
    h.message("the news' reply", &|c| {
        *c == MessageContent::Text {
            text: "It failed.".to_owned(),
        }
    });
    h.sync();
    assert_eq!(h.rig.backend.started().len(), 1);
    assert_eq!(h.rig.reasoner.request_count(), 3);
    let rig = h.stop();
    assert!(Chains::new(&rig.project.root).all().is_empty());
}

#[test]
fn stopping_a_step_drops_the_rest_with_a_notice_and_no_turn() {
    let mut h = rig(three(), AutonomyLevel::Autonomous, &[]).start();
    asked_for(&mut h);
    let first = h.task_started();
    h.message("the reply", &|c| matches!(c, MessageContent::Text { .. }));
    h.send(Command::StopTask(first.clone()));
    finish(&h, &first, TaskStatus::Cancelled);
    let said = h.notice_message();
    assert!(
        said.contains("   - “Make the tiles”: it was stopped\n"),
        "{said}"
    );
    h.sync();
    assert_eq!(h.rig.backend.started().len(), 1);
    assert_eq!(h.rig.reasoner.request_count(), 2);
    h.stop();
}

/// What the plan's call is told when `args` is refused before anything
/// starts.
fn refused(args: Value) -> String {
    let mut h = rig(args, AutonomyLevel::Autonomous, &[]).start();
    asked_for(&mut h);
    h.message("the reply", &|c| matches!(c, MessageContent::Text { .. }));
    let (said, failed) = result_of(&h.requests(2)[1], "d");
    assert!(failed, "{said}");
    assert!(h.rig.backend.started().is_empty());
    let rig = h.stop();
    assert!(Chains::new(&rig.project.root).all().is_empty());
    said
}

#[test]
fn every_step_is_checked_before_anything_starts() {
    // A step no specialist does stops the whole plan.
    let mut unknown = coder("Make the tiles");
    unknown["then"] = json!([{"specialist": "nobody", "title": "Lay out", "task": "Lay it out"}]);
    let said = refused(unknown);
    assert!(
        said.starts_with(
            "Step 2 can't run, so nothing was started: There is no specialist called \"nobody\"."
        ),
        "{said}"
    );
    // So does one that names both a target and targets.
    let mut both = coder("Make the tiles");
    both["target"] = json!("shot/opening");
    both["targets"] = json!(["shot/second"]);
    both["then"] = json!([coder("Lay out the level")]);
    assert_eq!(
        refused(both),
        "Step 1 can't run, so nothing was started: Name the item to fill as target, or several \
         as targets, not both."
    );
    // The media editor is no step of a plan.
    let mut editor = coder("Make the tiles");
    editor["then"] = json!([{
        "specialist": polywright_agents::MEDIA_EDITOR_ID,
        "title": "Brighten",
        "task": "Brighten it",
        "file": "art/mira.png"
    }]);
    assert_eq!(refused(editor), NO_EDITOR);
}

#[test]
fn a_plan_takes_four_steps_at_most() {
    let unit = rig(three(), AutonomyLevel::Autonomous, &[]).unit();
    let step = |title: &str| polywright_backend::tools::DispatchStep {
        args: dispatch(title),
        targets: Vec::new(),
    };
    let asked = DispatchCall {
        args: dispatch("One"),
        targets: Vec::new(),
        then: vec![step("Two"), step("Three"), step("Four"), step("Five")],
    };
    let id = ConversationId("conv_main".to_owned());
    assert_eq!(
        unit.service.dispatch_call(&id, "d", asked),
        Err(TOO_MANY.to_owned())
    );
}

#[test]
fn a_first_step_that_cannot_start_drops_the_plan_and_says_so() {
    let rig = rig(three(), AutonomyLevel::Autonomous, &[]);
    rig.lander.fail("open");
    let mut h = rig.start();
    asked_for(&mut h);
    h.message("the reply", &|c| matches!(c, MessageContent::Text { .. }));
    let (said, failed) = result_of(&h.requests(2)[1], "d");
    assert!(failed, "{said}");
    assert!(
        said.starts_with("“Make the tiles” did not start: "),
        "{said}"
    );
    assert!(
        said.ends_with(
            "The plan's first step did not start whole, so the steps after it were dropped \
             and will not start:\n2. coder: Lay out the level\n3. coder: Load the level"
        ),
        "{said}"
    );
    let rig = h.stop();
    assert!(Chains::new(&rig.project.root).all().is_empty());
}

#[test]
fn a_plan_asked_about_first_tells_its_call_after_the_yes() {
    let rig = rig(three(), AutonomyLevel::GuideMe, &[]);
    rig.lander.fail("open");
    let mut h = rig.start();
    let conversation = asked_for(&mut h);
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

#[test]
fn a_later_step_that_cannot_start_stops_the_plan_with_a_report() {
    // Refused when it is checked again: the backend is gone meanwhile.
    let mut h = rig(three(), AutonomyLevel::Autonomous, &["It stopped."]).start();
    asked_for(&mut h);
    let first = h.task_started();
    h.message("the reply", &|c| matches!(c, MessageContent::Text { .. }));
    h.rig.backend.fail.set("probe_down");
    finish(&h, &first, TaskStatus::Succeeded);
    let said = h.notice_message();
    assert!(
        said.starts_with(
            "The plan of 3 steps stopped at step 2, which could not start: the step after it \
             was not started.\nLanded:\n1. coder: Make the tiles\nCould not start:\n2. coder: \
             Lay out the level\n   - “Lay out the level”: "
        ),
        "{said}"
    );
    assert!(
        said.ends_with(&format!(
            "Not started, because step 2 could not start:\n3. coder: Load the level\n{NO_MORE}"
        )),
        "{said}"
    );
    let told = format!("{:?}", last_item(&h.requests(3)[2]));
    assert!(told.contains("stopped at step 2"), "{told}");
    assert_eq!(h.rig.backend.started().len(), 1);
    h.stop();
    // Refused when it starts: no copy of the project can be made.
    let mut h = rig(three(), AutonomyLevel::Autonomous, &["It stopped."]).start();
    asked_for(&mut h);
    let first = h.task_started();
    h.message("the reply", &|c| matches!(c, MessageContent::Text { .. }));
    h.rig.lander.fail("open");
    finish(&h, &first, TaskStatus::Succeeded);
    let said = h.notice_message();
    assert!(
        said.contains("Could not start:\n2. coder: Lay out the level\n   - “Lay out the level” did not start: "),
        "{said}"
    );
    h.requests(3);
    h.stop();
}

#[test]
fn a_step_held_for_a_model_is_no_task_for_the_plan_to_wait_on() {
    let mut args = json!({
        "specialist": "storyboard-artist",
        "title": "Draw the opening",
        "task": "Draw the opening shot's frame",
        "target": "shot/opening",
    });
    args["then"] = json!([coder("Load the frame")]);
    let rig = rig(args, AutonomyLevel::Autonomous, &[]);
    with_story(&rig);
    rig.store.inner.save_specialist(&artist()).unwrap();
    rig.backend.inner.on_models(Ok(vec![muse()]));
    let mut h = rig.start();
    asked_for(&mut h);
    h.message("the reply", &|c| matches!(c, MessageContent::Text { .. }));
    let (said, failed) = result_of(&h.requests(2)[1], "d");
    assert!(failed, "{said}");
    assert!(
        said.starts_with("“Draw the opening” did not start: "),
        "{said}"
    );
    assert!(said.contains("2. coder: Load the frame"), "{said}");
    h.stop();
}

#[test]
fn a_plan_reads_in_lines_and_is_kept_as_it_is() {
    let two = vec![dispatch("Draw: a"), dispatch("Draw: b")];
    assert_eq!(label(&two), "coder: Draw: a, and 1 more");
    let mut several = two.clone();
    several[0].target = Some("shot/a".to_owned());
    several[1].target = Some("shot/b".to_owned());
    let plan = ChainPlan {
        steps: vec![several, vec![dispatch("Load them")]],
    };
    let prompt = chain_question(&plan).prompt;
    assert!(
        prompt.contains(
            "1. coder: Draw, one task for each of 2 items (shot/a, shot/b)\n   Draw the \
             opening shot's frame\n2. coder: Load them\n"
        ),
        "{prompt}"
    );
    let rig = Rig::new(Vec::new());
    let chains = Chains::new(&rig.project.root);
    let kept = chain(&["Make the tiles", "Lay out the level"], 0, "task_a");
    chains.put(kept.clone());
    assert!(!chains.unread());
    let again = Chains::new(&rig.project.root);
    assert_eq!(again.all(), std::slice::from_ref(&kept));
    assert_eq!(again.get("chain_1"), Some(kept.clone()));
    assert_eq!(again.get("chain_2"), None);
    // A task noted for a plan that is gone is noted nowhere.
    again.started("chain_2", kept.steps[0].tasks[0].clone());
    assert_eq!(again.all(), std::slice::from_ref(&kept));
    // A task hands on, as a plan of an item's values or not.
    let (a, b) = (TaskId("task_a".to_owned()), TaskId("task_b".to_owned()));
    assert!(again.follow_on(&a, &b, true));
    assert!(!again.follow_on(&a, &b, false));
    let held = again.of_task(&b, StepState::Running).unwrap();
    assert!(held.steps[0].tasks[0].plan);
    assert_eq!(again.of_task(&a, StepState::Running), None);
    // Marking moves the plan on step by step, then lets it go.
    let states = (StepState::Running, StepState::Landed);
    assert_eq!(again.mark("chain_2", &b, states), None);
    assert_eq!(again.mark("chain_1", &a, states), None);
    let settling = (StepState::Running, StepState::Settling);
    assert_eq!(again.mark("chain_1", &b, settling), Some(Marked::Waiting));
    let landed = (StepState::Settling, StepState::Landed);
    assert_eq!(again.mark("chain_1", &b, landed), Some(Marked::Next));
    again.started(
        "chain_1",
        StepTask {
            task: a.clone(),
            title: "Lay out the level".to_owned(),
            state: StepState::Running,
            plan: false,
        },
    );
    assert_eq!(again.mark("chain_1", &a, states), Some(Marked::Done));
    assert_eq!(again.take("chain_1"), None);
    // A file that is no ledger is set aside, and said.
    std::fs::write(rig.project.root.join(".polywright").join(CHAINS_FILE), "{").unwrap();
    assert!(Chains::new(&rig.project.root).unread());
}

#[test]
fn a_report_says_what_became_of_every_task_of_the_step_it_stopped_at() {
    let mut stopped = chain(&["Tiles", "Level"], 1, "task_b");
    stopped.steps[1].tasks.push(StepTask {
        task: TaskId("task_c".to_owned()),
        title: "Level: two".to_owned(),
        state: StepState::Landed,
        plan: false,
    });
    stopped.steps[1].tasks.push(StepTask {
        task: TaskId("task_d".to_owned()),
        title: "Level: three".to_owned(),
        state: StepState::Running,
        plan: false,
    });
    let cause = Cause::Ended(TaskId("task_b".to_owned()), STOPPED.to_owned());
    assert_eq!(
        stopped_text(&stopped, &cause),
        format!(
            "The plan of 2 steps stopped at step 2, which did not land: it was the last \
             step.\nLanded:\n1. coder: Tiles\nDid not land:\n2. coder: Level\n   - “Level”: it \
             was stopped\n   - “Level: two”: landed\n   - “Level: three”: still going, and goes \
             on by itself\n{NO_MORE}"
        )
    );
}

/// A unit whose plan `kept` waits on its tasks, with `conv_main` open or
/// not.
fn unit_with(kept_chain: &Chain, open: bool) -> Unit {
    let rig = rig(three(), AutonomyLevel::Autonomous, &[]);
    let main = with_conversation(&rig);
    kept(&rig, std::slice::from_ref(kept_chain));
    let unit = rig.unit();
    if open {
        let records = unit.rig.store.inner.load_transcript(&main).unwrap();
        let reopened = crate::conversation::Conversation::reopened(records);
        unit.service.state().conversations.insert(main, reopened);
    }
    unit
}

fn warnings(events: &[Event]) -> Vec<String> {
    let warned = events.iter().filter_map(|event| match event {
        Event::Notice {
            level: NoticeLevel::Warning,
            text,
        } => Some(text.clone()),
        _ => None,
    });
    warned.collect()
}

#[test]
fn a_task_that_ends_without_landing_stops_its_plan_each_way_it_can() {
    let kept_chain = chain(&["Tiles", "Level"], 0, "task_a");
    // A plan of an item's values that handed nothing on.
    let mut planning = kept_chain.clone();
    planning.steps[0].tasks[0].plan = true;
    let unit = unit_with(&planning, false);
    let record = ended("task_a", TaskStatus::Succeeded, TaskDisposition::Landed);
    assert_eq!(unit.service.chain_task_ended(&record, None), None);
    let said = warnings(&unit.events());
    assert!(
        said[0].contains(&format!("“Tiles”: {UNPLANNED}")),
        "{said:?}"
    );
    assert!(unit.service.chains().all().is_empty());
    drop(unit);
    // A part that breaks its contract and is repaired no more.
    let unit = unit_with(&kept_chain, true);
    unit.service.repairs().put(crate::mend::Repair {
        item: key("shot/opening"),
        slot: "frame".to_owned(),
        agent: "storyboard-artist".to_owned(),
        asked: "Draw it".to_owned(),
        failures: vec![crate::mend::Failure {
            task: TaskId("task_a".to_owned()),
            diffs: Vec::new(),
            late: false,
        }],
        repairs: Vec::new(),
        running: false,
        sha256: None,
        exhausted: true,
        conversation: None,
    });
    assert_eq!(unit.service.chain_task_ended(&record, None), None);
    let posted = unit.events();
    let notice = posted.iter().find_map(|event| match event {
        Event::MessageAdded { message, .. } => match &message.content {
            MessageContent::Notice { text, .. } => Some(text.clone()),
            _ => None,
        },
        _ => None,
    });
    assert!(notice.unwrap().contains(UNREPAIRED));
    drop(unit);
    // Changes that did not land, with the landing's own reason or none.
    for (problem, said) in [
        (
            Some("the disk is full"),
            "what it made did not land: the disk is full",
        ),
        (None, crate::land::COULD_NOT_LAND),
    ] {
        let unit = unit_with(&kept_chain, false);
        let mut record = ended("task_a", TaskStatus::Succeeded, TaskDisposition::Pending);
        record.landing = problem.map(|problem| TaskLanding {
            problem: Some(problem.to_owned()),
            ..TaskLanding::default()
        });
        // The task's own news carries the plan's report along.
        let news = crate::task_news::Failure {
            home: ConversationId("conv_main".to_owned()),
            part: "Task failed.".to_owned(),
        };
        let told = unit.service.chain_task_ended(&record, Some(news)).unwrap();
        assert!(told.part.starts_with("Task failed.\n\nThe plan of 2 steps"));
        assert!(told.part.contains(said), "{}", told.part);
    }
    // A task of no plan changes nothing, and its news stays as it is.
    let unit = unit_with(&kept_chain, false);
    // A task that ends before its step has noted it finds no plan; the
    // step looks at it again once it has, and the plan moves then.
    let quick = ended("task_q", TaskStatus::Succeeded, TaskDisposition::Landed);
    let chains = unit.service.chains();
    chains.open_step();
    assert_eq!(unit.service.chain_task_ended(&quick, None), None);
    assert_eq!(chains.all(), std::slice::from_ref(&kept_chain));
    let (a, q) = (TaskId("task_a".to_owned()), TaskId("task_q".to_owned()));
    chains.follow_on(&a, &q, false);
    unit.service.step_opened();
    assert_eq!(chains.all()[0].at, 1);
    // With no step starting, an end that finds no plan is kept nowhere.
    assert_eq!(unit.service.chain_task_ended(&quick, None), None);
    chains.open_step();
    assert!(chains.step_open().is_empty());
    drop(unit);
    let unit = unit_with(&kept_chain, false);
    // Nor does looking again at a task that has not ended, whether or
    // not it is followed.
    let going = TaskRecord {
        status: TaskStatus::Running { stage: None },
        ..ended("task_a", TaskStatus::Succeeded, TaskDisposition::Pending)
    };
    unit.rig.store.inner.save_task(&going).unwrap();
    unit.service.settle_chain("chain_1");
    assert_eq!(
        unit.service.chains().all(),
        std::slice::from_ref(&kept_chain)
    );
    let other = ended("task_z", failed("no"), TaskDisposition::Pending);
    assert_eq!(unit.service.chain_task_ended(&other, None), None);
    assert_eq!(unit.service.chains().all(), [kept_chain]);
    unit.service.next_step("chain_gone");
}

#[test]
fn a_step_whose_files_are_being_settled_waits_for_its_landing() {
    let kept_chain = chain(&["Tiles"], 0, "task_a");
    let unit = unit_with(&kept_chain, false);
    let mut record = ended("task_a", TaskStatus::Succeeded, TaskDisposition::Resolving);
    assert_eq!(unit.service.chain_task_ended(&record, None), None);
    let waiting = unit.service.chains().all();
    assert_eq!(waiting[0].steps[0].tasks[0].state, StepState::Settling);
    // Ending again changes nothing; its landing moves the plan on.
    assert_eq!(unit.service.chain_task_ended(&record, None), None);
    record.disposition = TaskDisposition::NeedsYou;
    unit.service.chain_task_landed(&record);
    assert_eq!(unit.service.chains().all(), waiting);
    record.disposition = TaskDisposition::Landed;
    unit.service.chain_task_landed(&record);
    assert!(unit.service.chains().all().is_empty());
}

#[test]
fn a_task_that_hands_its_work_on_takes_its_place_in_the_step_along() {
    let kept_chain = chain(&["Tiles", "Level"], 0, "task_a");
    let unit = unit_with(&kept_chain, false);
    let (a, b) = (TaskId("task_a".to_owned()), TaskId("task_b".to_owned()));
    unit.service.carry_on(&a, &b);
    let held = unit.service.chains().all();
    assert_eq!(held[0].steps[0].tasks[0].task, b);
    assert!(
        unit.events()
            .iter()
            .any(|event| matches!(event, Event::Chains(_)))
    );
    // The task it handed on from ends as a task of no plan.
    let old = ended(
        "task_a",
        failed("its models were gone"),
        TaskDisposition::Pending,
    );
    assert_eq!(unit.service.chain_task_ended(&old, None), None);
    assert_eq!(unit.service.chains().all(), held);
}

#[test]
fn reopening_takes_the_plans_back_and_a_step_that_ends_then_starts_the_next() {
    let rig = rig(three(), AutonomyLevel::Autonomous, &[]);
    with_conversation(&rig);
    let running = TaskRecord {
        status: TaskStatus::Running { stage: None },
        ..ended("task_a", TaskStatus::Succeeded, TaskDisposition::Pending)
    };
    rig.store.inner.save_task(&running).unwrap();
    polywright_core::landing::Lander::open(&*rig.lander, &running.id).unwrap();
    let mut gone = chain(&["Old", "Older"], 0, "task_gone");
    gone.id = "chain_0".to_owned();
    kept(
        &rig,
        &[
            gone,
            chain(&["Make the tiles", "Lay out the level"], 0, "task_a"),
        ],
    );
    let mut h = rig.start();
    h.send(Command::OpenConversation);
    // The plan whose task has no record is let go; the other waits.
    shown(&mut h, &|chains| {
        chains.len() == 1
            && chains[0].queued() == [("coder: Lay out the level", "coder: Make the tiles")]
    });
    assert!(h.rig.backend.started().is_empty());
    finish(&h, &running.id, TaskStatus::Succeeded);
    assert_eq!(started_titles(&h, 1), ["Lay out the level"]);
    h.stop();
}

#[test]
fn reopening_moves_a_plan_whose_step_ended_or_never_started() {
    // PolyWright closed after the step landed and before the plan moved.
    let closed = rig(three(), AutonomyLevel::Autonomous, &[]);
    with_conversation(&closed);
    let landed = ended("task_a", TaskStatus::Succeeded, TaskDisposition::Landed);
    closed.store.inner.save_task(&landed).unwrap();
    kept(
        &closed,
        &[chain(&["Make the tiles", "Lay out the level"], 0, "task_a")],
    );
    let h = closed.start();
    h.send(Command::OpenConversation);
    assert_eq!(started_titles(&h, 1), ["Lay out the level"]);
    h.stop();
    // PolyWright closed between two steps: the tasks alone are asked for,
    // and the plan's conversation is read back with it.
    let h = rig_between().start();
    h.send(Command::LoadTasks);
    assert_eq!(started_titles(&h, 1), ["Lay out the level"]);
    h.stop();
    // Plans that can't be read back are said, and start nothing.
    let unread = rig(three(), AutonomyLevel::Autonomous, &[]);
    let file = unread.project.root.join(".polywright").join(CHAINS_FILE);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, "{").unwrap();
    let mut h = unread.start();
    h.send(Command::OpenConversation);
    assert_eq!(h.notice(), UNREAD);
    h.stop();
}

/// A plan whose first step landed and whose second never started.
fn rig_between() -> Rig {
    let rig = rig(three(), AutonomyLevel::Autonomous, &[]);
    with_conversation(&rig);
    let mut between = chain(&["Make the tiles", "Lay out the level"], 0, "task_a");
    between.steps[0].tasks[0].state = StepState::Landed;
    between.at = 1;
    kept(&rig, &[between]);
    rig
}

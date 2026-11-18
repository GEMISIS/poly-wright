//! A project whose setup is over, in [`ChatState`]: read back with agents
//! it could not make (issue #246), an agent tried again, and the live view
//! client's coder still running. Setting up is under way only while it is
//! not over or a step of it runs again by itself, so a finished setup with
//! nothing running holds no wait. Nor does one read back paused (issue
//! #250), until `/continue` carries it on.

use polywright_core::conversation::ConversationKind;
use polywright_core::creation::SetupPause;
use polywright_core::{
    ConversationId, CreationProgress, CreationStep, SpecialistProposalId, StepState,
};

use super::input::parse;
use super::*;
use crate::fakes::{agents_step, inbox_entry, specialist};

fn opened() -> Event {
    Event::ConversationOpened {
        conversation: ConversationId("conv_1".to_string()),
        messages: Vec::new(),
        kind: ConversationKind::ProjectAgent,
    }
}

fn failed() -> StepState {
    StepState::Failed("1 of 2 agents could not be made: Writer (no model).".to_string())
}

/// The Agents step with Writer to try again.
fn writer_failed() -> CreationProgress {
    agents_step(failed(), &[("writer", "Writer")])
}

fn step(step: CreationStep, state: StepState) -> CreationProgress {
    CreationProgress::new(step, state, None)
}

/// A setup read back after a restart: `finished` or not, at `steps`.
fn resumed(steps: Vec<CreationProgress>, finished: bool) -> Event {
    Event::CreationResumed {
        mode: CreatorMode::NewProject,
        steps,
        finished,
        spend: Default::default(),
    }
}

/// A session on a project whose setup is over, read back with Writer to
/// try again.
fn over() -> ChatState {
    let mut state = ChatState::default();
    state.apply(resumed(
        vec![
            step(CreationStep::SaveConfig, StepState::Done),
            writer_failed(),
        ],
        true,
    ));
    state.apply(opened());
    state
}

fn proposed() -> Event {
    Event::SpecialistProposed {
        proposal: SpecialistProposalId("prop_1".to_string()),
        specialist: specialist("writer", "Writer"),
        issues: Vec::new(),
    }
}

#[test]
fn a_finished_setup_read_back_says_where_each_step_ended() {
    let mut state = ChatState::default();
    let text = state.apply(resumed(
        vec![
            step(CreationStep::SaveConfig, StepState::Done),
            writer_failed(),
        ],
        true,
    ));
    assert_eq!(
        text,
        "Setup finished (ready, with gaps):\n  Save the configuration: done\n  Agents: failed: 1 \
         of 2 agents could not be made: Writer (no model).\nSome steps didn’t finish. The \
         project still opens, and the Project Agent can pick them up from there.\nsetup retry 1: \
         Writer couldn't be made. /retry 1 has the agent creator design it again.\n"
    );
    assert!(!state.setup_in_hand());
    // One with nothing that failed is ready, and the step still running is
    // said as running by itself, not as setting up carrying on.
    let mut state = ChatState::default();
    let text = state.apply(resumed(
        vec![step(CreationStep::LiveView, StepState::Running)],
        true,
    ));
    assert_eq!(
        text,
        "Setup finished (workspace ready):\n  Live view client: running\nStill running by itself: \
         Live view client.\n"
    );
    assert!(state.setup_in_hand());
    assert!(!state.setup_under_way());
}

#[test]
fn setup_s_end_reads_the_same_live_and_read_back() {
    // The same end state, said as it happens and as it is read back.
    let steps = || {
        vec![
            step(CreationStep::SaveConfig, StepState::Done),
            writer_failed(),
        ]
    };
    let mut live = ChatState::default();
    for progress in steps() {
        live.apply(Event::CreationProgress(progress));
    }
    let ended = live.apply(Event::CreationFinished {
        conversation: ConversationId("conv_1".to_string()),
        made: Vec::new(),
    });
    let mut read_back = ChatState::default();
    let resumed = read_back.apply(resumed(steps(), true));
    let heading = |text: &str| text.split("setup retry").next().unwrap_or(text).to_string();
    assert_eq!(heading(&ended), heading(&resumed));
    assert!(
        ended.starts_with(&format!(
            "Setup finished ({}):\n",
            polywright_ui::setup_text::READY_WITH_GAPS
        )),
        "{ended}"
    );
    assert!(ended.contains(polywright_ui::setup_text::SOME_FAILED));
}

#[test]
fn an_answer_on_a_finished_setup_settles_once_the_service_takes_it_up() {
    let mut state = over();
    state.apply(Event::Inbox(vec![inbox_entry("in_1", None, "")]));
    let Plan::SendAll { wait, .. } = state.plan(parse("/accept")) else {
        panic!("the entry is answered");
    };
    state.expect(wait);
    assert!(!state.done(), "until the service takes it up");
    state.apply(Event::Inbox(Vec::new()));
    assert!(state.done(), "nothing of setting up runs");
}

#[test]
fn a_finished_setup_with_nothing_running_holds_nothing_at_the_end_of_the_input() {
    let mut state = over();
    assert!(!state.setup_in_hand());
    state.input_over = true;
    state.expect(Wait::Settle);
    assert!(state.done());
    assert_eq!(state.going_on(), "");
    // What waits on the user is no longer setting up's to hold.
    assert_eq!(
        state.left_waiting(),
        "Also waiting for you, holding nothing up: setup retry 1 (for Writer). `polywright \
         chat` in this project shows them again to be answered.\n"
    );
}

#[test]
fn setup_under_way_holds_the_wait_until_it_is_over() {
    let mut state = ChatState::default();
    state.apply(resumed(
        vec![step(CreationStep::Panels, StepState::Pending)],
        false,
    ));
    state.apply(opened());
    assert!(state.setup_in_hand(), "not over, though no step runs");
    state.expect(Wait::Settle);
    assert!(!state.done());
    state.apply(Event::CreationProgress(step(
        CreationStep::Panels,
        StepState::Done,
    )));
    assert!(!state.done(), "until it is over");
    state.apply(Event::CreationFinished {
        conversation: ConversationId("conv_1".to_string()),
        made: Vec::new(),
    });
    assert!(state.done());
    assert!(!state.setup_in_hand());
}

#[test]
fn an_agent_tried_again_after_setup_is_over_runs_until_it_needs_the_user_or_ends() {
    let mut state = over();
    let Plan::SendAll { wait, .. } = state.plan(parse("/retry")) else {
        panic!("the agent is tried again");
    };
    state.expect(wait);
    assert!(!state.done(), "until the service answers");
    // Designed again: setting up runs again, by itself.
    let designing = agents_step(StepState::Running, &[]);
    state.apply(Event::CreationProgress(designing));
    assert!(state.setup_in_hand());
    assert!(!state.done(), "while the agent is designed");
    state.input_over = true;
    assert_eq!(
        state.going_on(),
        "The input has ended: waiting while setting up goes on (Agents).\n"
    );
    state.input_over = false;
    // Its design waits for the user's OK: nothing runs.
    state.apply(proposed());
    let mut awaiting = agents_step(StepState::Done, &[]);
    awaiting.retries.push(polywright_core::creation::StepRetry {
        id: "writer".to_string(),
        name: "Writer".to_string(),
        awaiting: true,
    });
    state.apply(Event::CreationProgress(awaiting));
    assert!(state.done(), "the proposal waits on the user");
    assert!(!state.setup_in_hand());
    // Accepted, the wait goes on until it is added, then ends.
    let Plan::SendAll { wait, .. } = state.plan(parse("/accept 2")) else {
        panic!("the proposal is accepted");
    };
    state.expect(wait);
    assert!(!state.done(), "until it is added");
    state.apply(Event::SpecialistAccepted {
        proposal: SpecialistProposalId("prop_1".to_string()),
    });
    state.apply(Event::CreationProgress(agents_step(StepState::Done, &[])));
    assert!(state.done());
    assert!(!state.setup_in_hand());
}

#[test]
fn an_agent_tried_again_that_fails_again_ends_the_wait() {
    let mut state = over();
    let Plan::SendAll { wait, .. } = state.plan(parse("/retry 1")) else {
        panic!("the agent is tried again");
    };
    state.expect(wait);
    state.apply(Event::CreationProgress(agents_step(
        StepState::Running,
        &[],
    )));
    assert!(!state.done());
    let text = state.apply(Event::CreationProgress(writer_failed()));
    assert!(
        text.ends_with("setup retry 1: Writer still couldn't be made. /retry 1 tries again.\n"),
        "{text}"
    );
    assert!(state.done());
    assert!(!state.setup_in_hand());
}

#[test]
fn the_live_view_client_s_coder_runs_on_after_setup_is_over() {
    let mut state = ChatState::default();
    state.apply(opened());
    state.apply(Event::CreationProgress(step(
        CreationStep::LiveView,
        StepState::Running,
    )));
    state.apply(Event::CreationFinished {
        conversation: ConversationId("conv_1".to_string()),
        made: Vec::new(),
    });
    assert!(state.setup_in_hand(), "its coder still runs");
    state.input_over = true;
    state.expect(Wait::Settle);
    assert!(!state.done());
    assert_eq!(
        state.going_on(),
        "The input has ended: waiting while setting up goes on (Live view client).\n"
    );
    state.apply(Event::CreationProgress(step(
        CreationStep::LiveView,
        StepState::Done,
    )));
    assert!(state.done());
    assert!(!state.setup_in_hand());
}

/// Task `id` running, as the service reports it.
fn task_running(id: &str) -> Event {
    Event::TaskUpdated(Box::new(crate::fakes::record(
        id,
        polywright_core::TaskStatus::Running { stage: None },
        polywright_core::task::TaskDisposition::Pending,
    )))
}

/// Task `id` asking to run a command.
fn asks_approval(id: &str) -> Event {
    Event::TaskNeedsInput {
        task: polywright_core::TaskId(id.to_string()),
        interaction: "int_1".to_string(),
        prompt: "shell: npm install".to_string(),
        door: polywright_core::decision::Door::TwoWay,
        options: Vec::new(),
        call: None,
    }
}

#[test]
fn a_proposal_holds_nothing_once_setup_is_over() {
    // Setup is over, the live view client's coder still runs, and a
    // proposal waits: the proposal holds nothing of setting up, so the
    // wait goes on until the task and the step are over.
    let mut state = ChatState::default();
    state.apply(opened());
    state.apply(Event::CreationProgress(step(
        CreationStep::LiveView,
        StepState::Running,
    )));
    state.apply(Event::CreationFinished {
        conversation: ConversationId("conv_1".to_string()),
        made: Vec::new(),
    });
    state.apply(task_running("task_coder1"));
    state.apply(proposed());
    state.expect(Wait::Settle);
    assert!(!state.done(), "the coder still runs");
    let ended = crate::fakes::record(
        "task_coder1",
        polywright_core::TaskStatus::Succeeded,
        polywright_core::task::TaskDisposition::Pending,
    );
    state.apply(Event::TaskUpdated(Box::new(ended)));
    assert!(!state.done(), "until its step is over too");
    state.apply(Event::CreationProgress(step(
        CreationStep::LiveView,
        StepState::Done,
    )));
    assert!(state.done());
}

#[test]
fn at_the_end_of_the_input_an_approval_is_named_and_not_waited_past() {
    // A step reads running while its task waits for a command's approval:
    // the session doesn't say it waits for the step, since the wait ends
    // on the approval at once, and it names the approval and how to give
    // it.
    let mut state = ChatState::default();
    state.apply(opened());
    state.apply(Event::CreationProgress(step(
        CreationStep::LiveView,
        StepState::Running,
    )));
    state.apply(task_running("task_coder1"));
    state.apply(asks_approval("task_coder1"));
    state.input_over = true;
    assert_eq!(state.going_on(), "");
    state.expect(Wait::Settle);
    assert!(state.done());
    assert_eq!(
        state.left_waiting(),
        "Waiting for your answer: task #coder1's request (/approve or /deny). `polywright chat` \
         in this project shows them again to be answered.\n"
    );
    // A question of the Project Agent's is named the same way.
    let question = crate::fakes::question_with(
        &[("a", "A"), ("b", "B")],
        false,
        polywright_core::decision::Door::TwoWay,
    );
    state.apply(Event::MessageAdded {
        conversation: ConversationId("conv_1".to_string()),
        message: crate::fakes::message(
            polywright_core::conversation::Role::Agent,
            polywright_core::conversation::MessageContent::Question(question),
        ),
    });
    assert_eq!(
        state.left_waiting(),
        "Waiting for your answer: task #coder1's request (/approve or /deny), the Project \
         Agent's question (/answer). `polywright chat` in this project shows them again to be \
         answered.\n"
    );
}

/// A setup read back at `steps` that pauses there, at a step that had not
/// started: what the chat prints of it.
fn paused(state: &mut ChatState, steps: Vec<CreationProgress>) -> String {
    let read_back = state.apply(resumed(steps, false));
    assert!(state.setup_in_hand(), "until it is over or paused");
    read_back
        + state
            .apply(Event::CreationPaused(SetupPause::ReadBack))
            .as_str()
}

#[test]
fn a_paused_setup_holds_no_wait_until_continue_carries_it_on() {
    let mut state = ChatState::default();
    let steps = vec![
        step(CreationStep::SaveConfig, StepState::Done),
        step(CreationStep::Panels, StepState::Pending),
    ];
    let text = paused(&mut state, steps);
    assert_eq!(
        text,
        "Setting the project up, where it was left:\n  Save the configuration: done\n  \
         Panels: waiting\nSetting up is paused. PolyWright closed before setting up was \
         over. Nothing new starts until you continue. /continue carries setting up on.\n"
    );
    state.apply(opened());
    assert!(state.setup_under_way() && state.setup_paused());
    assert!(!state.setup_in_hand(), "nothing of it moves");
    // No wait is held on it: a message's turn ends as on any project.
    state.expect(Wait::Settle);
    assert!(state.done());
    // /continue is the gesture: it sends the one command, and from there
    // setting up holds the wait as any does.
    let Plan::SendAll {
        said,
        commands,
        wait,
    } = state.plan(parse("/continue"))
    else {
        panic!("a paused setup is continued");
    };
    assert_eq!(said, "Setting up continues.\n");
    assert_eq!(commands, vec![Command::ContinueSetup]);
    state.expect(wait);
    assert!(!state.setup_paused());
    assert!(!state.done(), "setting up goes on");
    state.apply(Event::CreationProgress(step(
        CreationStep::Panels,
        StepState::Running,
    )));
    assert!(!state.done());
    state.apply(Event::CreationProgress(step(
        CreationStep::Panels,
        StepState::Done,
    )));
    assert!(!state.done(), "it is not over yet");
    state.apply(Event::CreationFinished {
        conversation: ConversationId("conv_1".to_string()),
        made: Vec::new(),
    });
    assert!(state.done());
    // Not paused, there is nothing to continue: nothing is sent.
    assert_eq!(
        state.plan(parse("/continue")),
        Plan::Say("Setting up isn't paused: there is nothing to continue.\n".to_string())
    );
}

#[test]
fn a_paused_setup_waits_for_the_runs_it_had_then_leaves_saying_it_is_paused() {
    let paused_still = "Setting up is still paused: /continue, in `polywright chat` in this \
                        project, carries it on.\n";
    let mut state = ChatState::default();
    let steps = vec![
        step(CreationStep::Panels, StepState::Running),
        step(CreationStep::GapReview, StepState::Pending),
    ];
    let text = paused(&mut state, steps);
    assert!(
        text.contains("What was already running carries on"),
        "{text}"
    );
    state.apply(opened());
    assert!(state.setup_in_hand(), "its panel designer still runs");
    state.input_over = true;
    assert_eq!(
        state.going_on(),
        "The input has ended: waiting while setting up goes on (Panels).\n"
    );
    state.expect(Wait::Settle);
    assert!(!state.done());
    state.apply(Event::CreationProgress(step(
        CreationStep::Panels,
        StepState::Done,
    )));
    assert!(state.done(), "the review after it waits for /continue");
    assert_eq!(state.left_waiting(), paused_still);
    // With an agent waiting for an OK too, the pause is said last.
    state.apply(proposed());
    let left = state.left_waiting();
    assert!(left.starts_with("Setting up waits for you: "), "{left}");
    assert!(
        left.ends_with(&format!(
            "`polywright chat` in this project shows them again to be answered.\n{paused_still}"
        )),
        "{left}"
    );
}

#[test]
fn a_setup_read_back_holds_the_wait_until_it_is_paused_or_over() {
    // Its panel designer was still running as the project opened: nothing
    // of it is withheld yet, so nothing says it is paused.
    let mut state = ChatState::default();
    state.apply(resumed(
        vec![
            step(CreationStep::Panels, StepState::Running),
            step(CreationStep::GapReview, StepState::Pending),
        ],
        false,
    ));
    state.apply(opened());
    assert!(!state.setup_paused());
    state.input_over = true;
    state.expect(Wait::Settle);
    assert!(!state.done());
    // The designer's end is not the wait's: the review after it ends
    // setting up or is withheld, and the wait lasts until that is said.
    state.apply(Event::CreationProgress(step(
        CreationStep::Panels,
        StepState::Done,
    )));
    assert!(!state.done(), "what comes next has not been said");
    let text = state.apply(Event::CreationPaused(SetupPause::ReadBack));
    assert!(text.starts_with("Setting up is paused. "), "{text}");
    assert!(state.setup_paused());
    assert!(state.done(), "it waits for /continue");
    assert_eq!(
        state.left_waiting(),
        "Setting up is still paused: /continue, in `polywright chat` in this project, carries \
         it on.\n"
    );
}

#[test]
fn a_setup_paused_for_its_starting_setup_says_what_happened_and_how_to_go_on() {
    let mut state = ChatState::default();
    state.apply(Event::CreationProgress(step(
        CreationStep::Scaffold,
        StepState::Failed("no".to_string()),
    )));
    state.apply(Event::CreationProgress(step(
        CreationStep::Jobs,
        StepState::Pending,
    )));
    let text = state.apply(Event::CreationPaused(SetupPause::StartingSetup));
    assert!(text.contains(
        "Setting up is paused. Setting up stopped before the project's commands: its starting \
         setup didn't make it into the project. Nothing new starts until you continue. \
         /continue carries setting up on.\n"
    ));
    assert!(!text.contains("PolyWright closed"), "{text}");
    assert!(state.setup_paused());
    assert_eq!(
        state.left_waiting(),
        "Setting up is still paused: /continue, in `polywright chat` in this project, carries \
         it on.\n"
    );
}

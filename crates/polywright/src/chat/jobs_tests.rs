//! A job asked for in the conversation (issue #336), through
//! [`ChatState`]: printed once in the words of the window's approval,
//! answered with `/run once`, `/run always` or `/run deny` as the panel's
//! own answer, closed here when the window answers it, and named at the
//! end of the input.

use polywright_core::ConversationId;
use polywright_core::conversation::ConversationKind;
use polywright_core::worker::{PanelCommand, PanelEvent, RunAsk, RunVerdict};

use super::input::{Input, parse};
use super::*;

/// What `/run` says with no job waiting.
const NO_JOB: &str = "No job is waiting for /run.\n";

fn open() -> ChatState {
    let mut state = ChatState::default();
    state.apply(Event::ConversationOpened {
        conversation: ConversationId("conv_1".to_string()),
        messages: Vec::new(),
        kind: ConversationKind::ProjectAgent,
    });
    state
}

/// The run `run` of "Run the game" on the panel `play`, in `category`,
/// asked for in the conversation when `from_chat`.
fn game(run: u64, category: &str, from_chat: bool) -> Event {
    Event::Panel(PanelEvent::Approval {
        panel: "play".to_string(),
        ask: RunAsk {
            run,
            command: "command/game".to_string(),
            title: "Run the game".to_string(),
            argv: vec!["godot".to_string(), "--path".to_string(), ".".to_string()],
            before: Vec::new(),
            cwd: Some("game".to_string()),
            env: Default::default(),
            timeout_s: None,
            scripts: Vec::new(),
            category: category.to_string(),
            can_remember: category == "run",
            asked_in: from_chat.then(|| ConversationId("conv_1".to_string())),
            panel_title: "Play".to_string(),
        },
    })
}

fn closed(run: u64) -> Event {
    Event::Panel(PanelEvent::ApprovalClosed {
        panel: "play".to_string(),
        run,
    })
}

fn approve(run: u64, verdict: RunVerdict) -> Plan {
    Plan::Send(Request {
        command: Command::Panel(PanelCommand::Approve {
            panel: "play".to_string(),
            run,
            verdict,
        }),
        wait: Wait::Reply(Reply::Job(run)),
    })
}

#[test]
fn a_job_prints_its_approval_once_and_run_once_answers_it_as_its_panel_does() {
    let mut state = open();
    // A pressed run's approval is the window's alone.
    assert_eq!(state.apply(game(1, "run", false)), "");
    assert_eq!(
        state.plan(parse("/run once")),
        Plan::Say(NO_JOB.to_string())
    );
    let printed = state.apply(game(4, "run", true));
    assert_eq!(
        printed,
        "job 1 waits for your approval: Run “Run the game”? godot --path . (run)\n  in game\n  \
         /run once 1 runs it; /run always 1 runs it and always allows it; /run deny 1 \
         refuses.\n  Always allow lets its button on the Play panel run it without asking. \
         Asked for here, it asks each time.\n"
    );
    assert_eq!(state.apply(game(4, "run", true)), "", "printed once");
    assert_eq!(
        state.plan(parse("/run once 2")),
        Plan::Say("No job 2 is waiting for /run.\n".to_string())
    );
    let plan = state.plan(parse("/run once"));
    assert_eq!(plan, approve(4, RunVerdict::Once));
    state.expect(Wait::Reply(Reply::Job(4)));
    assert!(!state.done(), "until the worker closes it");
    state.apply(closed(9));
    assert!(!state.done());
    state.apply(closed(4));
    assert!(state.done());
    assert_eq!(
        state.plan(parse("/run once")),
        Plan::Say(NO_JOB.to_string())
    );
}

#[test]
fn always_and_deny_answer_by_number_and_a_one_way_job_is_never_always_allowed() {
    let mut state = open();
    state.apply(game(4, "run", true));
    let printed = state.apply(game(5, "external", true));
    assert_eq!(
        printed,
        "job 2 waits for your approval: Run “Run the game”? godot --path . (external)\n  in \
         game\n  /run once 2 runs it; /run deny 2 refuses. It can't be always allowed: \
         external commands ask each time.\n"
    );
    assert_eq!(
        state.plan(parse("/run always")),
        Plan::Say(
            "Run the game can't be always allowed: external commands ask each time. Use /run \
             once 2 or /run deny 2.\n"
                .to_string()
        )
    );
    assert_eq!(
        state.plan(parse("/run always 1")),
        approve(4, RunVerdict::Always)
    );
    assert_eq!(
        state.plan(parse("/run deny 2")),
        approve(5, RunVerdict::Deny)
    );
    // Answered in the window, it waits here no more, and its number is
    // never used again: `/run once 2` typed for it finds nothing.
    state.apply(closed(5));
    let next = state.apply(game(6, "run", true));
    assert!(next.starts_with("job 3 waits"), "{next}");
    assert_eq!(
        state.plan(parse("/run once 2")),
        Plan::Say("No job 2 is waiting for /run.\n".to_string())
    );
    state.apply(closed(4));
    state.apply(closed(6));
    let after = state.apply(game(7, "run", true));
    assert!(after.starts_with("job 4 waits"), "{after}");
}

#[test]
fn a_job_asked_for_in_another_conversation_is_not_shown_here() {
    let mut state = open();
    let mut elsewhere = game(4, "run", true);
    if let Event::Panel(PanelEvent::Approval { ask, .. }) = &mut elsewhere {
        ask.asked_in = Some(ConversationId("conv_2".to_string()));
    }
    assert_eq!(state.apply(elsewhere), "");
    assert_eq!(
        state.plan(parse("/run once")),
        Plan::Say(NO_JOB.to_string())
    );
    // Before any conversation is open, none is this one's.
    let mut unopened = ChatState::default();
    assert_eq!(unopened.apply(game(5, "run", true)), "");
}

#[test]
fn a_waiting_job_is_named_when_the_input_ends_and_help_lists_run() {
    let mut state = open();
    assert_eq!(state.left_waiting(), "");
    state.apply(game(4, "run", true));
    assert_eq!(
        state.left_waiting(),
        "Waiting for /run: job 1 (Run the game). A job isn't kept once this session ends: ask \
         for it again.\n"
    );
    state.apply(Event::TaskNeedsInput {
        task: polywright_core::TaskId("task_1".to_string()),
        interaction: "i1".to_string(),
        prompt: "Run it?".to_string(),
        door: polywright_core::decision::Door::TwoWay,
        options: Vec::new(),
        call: None,
    });
    let left = state.left_waiting();
    assert!(left.contains("task_1"), "{left}");
    assert!(left.ends_with("ask for it again.\n"), "{left}");
    let Plan::Say(help) = state.plan(Input::Help) else {
        panic!("/help says")
    };
    for line in ["/run once [N]", "/run always [N]", "/run deny [N]"] {
        assert!(help.contains(line), "{line}");
    }
}

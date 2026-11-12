//! The chat's inbox entries, bug report drafts and setup retries, end to
//! end through [`ChatState`] and a [`Session`]: printed once, listed by
//! `/help` only while one waits, answered by a typed command, waited for
//! until the service answers, and refused in the window's words.

use std::path::PathBuf;

use polywright_core::conversation::ConversationKind;
use polywright_core::diagnostics::{BugDraft, BundleResult};
use polywright_core::{ConversationId, StepState, Subject};

use super::capability::Build;
use super::help::{INBOX_HELP, NOW_HEADING, REPORT_HELP, RETRY_HELP};
use super::input::{Input, parse};
use super::*;
use crate::fakes::{
    FailOn, FakeService, Keys, agents_step, bug_draft, inbox_entry, ready_report, specialist,
};

fn conversation() -> ConversationId {
    ConversationId("conv_1".to_string())
}

fn opened(creator: bool) -> Event {
    let kind = match creator {
        true => ConversationKind::Creator(CreatorMode::NewProject),
        false => ConversationKind::ProjectAgent,
    };
    Event::ConversationOpened {
        conversation: conversation(),
        messages: Vec::new(),
        kind,
    }
}

fn open() -> ChatState {
    let mut state = ChatState::default();
    state.apply(opened(false));
    state
}

fn refused(subject: Subject, message: &str) -> Event {
    Event::Refused {
        subject,
        message: message.to_string(),
    }
}

/// What a command that answers something sends, confirmed by `said`.
fn sent(said: &str, command: Command) -> Plan {
    Plan::SendAll {
        said: said.to_string(),
        commands: vec![command],
        wait: Wait::Settle,
    }
}

fn help(state: &mut ChatState) -> Plan {
    state.plan(Input::Help)
}

fn says(text: String) -> Plan {
    Plan::Say(text)
}

#[test]
fn help_lists_each_command_only_while_it_has_something_to_act_on() {
    let mut state = open();
    assert_eq!(help(&mut state), says(HELP.to_string()), "nothing waits");
    state.apply(Event::Inbox(vec![inbox_entry("in_1", None, "")]));
    assert_eq!(
        help(&mut state),
        says(format!("{HELP}{NOW_HEADING}{INBOX_HELP}"))
    );
    state.apply(Event::BugReportDraft(bug_draft("Export fails")));
    state.apply(Event::CreationProgress(agents_step(
        StepState::Failed("no".to_string()),
        &[("writer", "Writer")],
    )));
    assert_eq!(
        help(&mut state),
        says(format!(
            "{HELP}{NOW_HEADING}{INBOX_HELP}{REPORT_HELP}{RETRY_HELP}"
        ))
    );
    assert!(REPORT_HELP.contains("GEMISIS/poly-wright"));
    // Once nothing waits, they are gone again.
    state.apply(Event::Inbox(Vec::new()));
    let _ = state.plan(parse("/report drop"));
    state.apply(Event::CreationProgress(agents_step(
        StepState::Running,
        &[],
    )));
    assert_eq!(help(&mut state), says(HELP.to_string()));
}

#[test]
fn an_inbox_entry_is_answered_and_waited_for_until_the_inbox_comes() {
    let mut state = open();
    let text = state.apply(Event::Inbox(vec![inbox_entry("in_1", Some("note/b"), "")]));
    assert!(text.starts_with("inbox entry 1: Deleted note/a"), "{text}");
    assert_eq!(
        state.apply(Event::Inbox(vec![inbox_entry("in_1", Some("note/b"), "")])),
        "",
        "the same inbox again"
    );
    let plan = state.plan(parse("/retarget note/c"));
    assert_eq!(
        plan,
        sent(
            "inbox entry 1: pointing it at note/c.\n",
            Command::InboxRetarget {
                id: "in_1".to_string(),
                target: "note/c".to_string(),
            }
        )
    );
    state.expect(Wait::Settle);
    assert!(!state.done(), "until the inbox comes");
    // Refused: the window's warning prints, and the inbox that follows
    // offers it again.
    let warned = state.apply(Event::Notice {
        level: polywright_core::worker::NoticeLevel::Warning,
        text: "Could not update the inbox: disk full".to_string(),
    });
    assert_eq!(warned, "warning: Could not update the inbox: disk full\n");
    let again = state.apply(Event::Inbox(vec![inbox_entry("in_1", Some("note/b"), "")]));
    assert!(
        again.starts_with("inbox entry 1 waits for you again"),
        "{again}"
    );
    assert!(state.done());
    assert_eq!(
        state.plan(parse("/reject 1")),
        sent(
            "inbox entry 1: rejecting it.\n",
            Command::InboxReject("in_1".to_string())
        )
    );
    assert_eq!(state.apply(Event::Inbox(Vec::new())), "");
}

fn bundle() -> BundleResult {
    BundleResult {
        path: PathBuf::from("/reports/report.zip"),
        summary_markdown: "v1".to_string(),
        included: Vec::new(),
        excluded: Vec::new(),
    }
}

fn without_conversation(draft: BugDraft) -> BugDraft {
    BugDraft {
        include_conversation: false,
        ..draft
    }
}

#[test]
fn a_draft_is_made_shown_and_filed_only_after_yes() {
    let mut state = open();
    assert_eq!(state.apply(Event::Integrations { github_mcp: true }), "");
    let text = state.apply(Event::BugReportDraft(bug_draft("Export fails")));
    assert!(text.starts_with("bug report draft 1, from the Project Agent"));
    assert_eq!(
        state.apply(Event::BugReportDraft(bug_draft("Export fails"))),
        "",
        "the same draft again"
    );
    let build = Build {
        number: 1,
        draft: without_conversation(bug_draft("Export fails")),
    };
    assert_eq!(
        state.plan(parse("/report send")),
        Plan::Build(build.clone())
    );
    let shown = state.report_built(build.clone(), Ok((bundle(), Vec::new())));
    assert!(
        shown.contains("this is exactly what would be filed"),
        "{shown}"
    );
    // Anything but yes keeps it.
    assert_eq!(
        state.plan(Input::Message("not yet".to_string())),
        Plan::Say("Not filed. /report send 1 makes it again; /report drop 1 drops it.\n".into())
    );
    let _ = state.plan(parse("/report send 1"));
    state.report_built(build.clone(), Ok((bundle(), Vec::new())));
    assert_eq!(
        state.plan(Input::Message("yes".to_string())),
        sent(
            "bug report draft 1: filing it as a public issue on GitHub, in \
             GEMISIS/poly-wright.\n",
            Command::FileBugReport {
                draft: build.draft.clone(),
                bundle: bundle(),
            }
        )
    );
    state.expect(Wait::Settle);
    assert!(!state.done(), "until it is filed or refused");
    let url = "https://github.com/GEMISIS/poly-wright/issues/3";
    assert_eq!(
        state.apply(Event::BugReportFiled {
            url: url.to_string()
        }),
        format!("bug report draft 1 filed: {url}\n")
    );
    assert!(state.done());
}

#[test]
fn a_refused_filing_prints_the_refusal_then_the_browser_way() {
    let mut state = open();
    state.apply(Event::Integrations { github_mcp: true });
    state.apply(Event::BugReportDraft(bug_draft("Export fails")));
    let build = Build {
        number: 1,
        draft: without_conversation(bug_draft("Export fails")),
    };
    assert_eq!(
        state.plan(parse("/report send")),
        Plan::Build(build.clone())
    );
    state.report_built(build, Ok((bundle(), Vec::new())));
    let _ = state.plan(Input::Message("y".to_string()));
    let text = state.apply(refused(Subject::BugReport, "No GitHub server."));
    assert!(
        text.starts_with(
            "refused: No GitHub server.\nbug report draft 1 wasn't filed. To file it yourself, \
             open this address in your browser: https://github.com/"
        ),
        "{text}"
    );
}

#[test]
fn a_failed_agent_is_offered_again_and_a_refused_retry_says_so() {
    let mut state = ChatState::default();
    state.apply(opened(true));
    let text = state.apply(Event::CreationProgress(agents_step(
        StepState::Failed("no".to_string()),
        &[("writer", "Writer")],
    )));
    assert_eq!(
        text,
        "setup: Agents: failed: no\nsetup retry 1: Writer couldn't be made. /retry 1 has the \
         agent creator design it again.\n"
    );
    assert_eq!(
        state.plan(parse("/retry")),
        sent(
            "setup retry 1: designing Writer again.\n",
            Command::RetrySetupAgent("writer".to_string())
        )
    );
    state.expect(Wait::Settle);
    assert!(!state.done(), "until the step's news or a refusal");
    assert_eq!(
        state.apply(refused(Subject::Settings, "Setting up is busy.")),
        "refused: Setting up is busy.\nsetup retry 1 (Writer) didn't start: /retry 1 tries \
         again.\n"
    );
    assert!(state.done(), "it waits on the user again");
}

#[test]
fn a_resumed_setup_offers_its_failed_agents() {
    let mut state = ChatState::default();
    let text = state.apply(Event::CreationResumed {
        mode: CreatorMode::NewProject,
        steps: vec![agents_step(
            StepState::Failed("no".to_string()),
            &[("writer", "Writer")],
        )],
        finished: false,
        spend: Default::default(),
    });
    assert!(
        text.ends_with(
            "setup retry 1: Writer couldn't be made. /retry 1 has the agent creator design it \
             again.\n"
        ),
        "{text}"
    );
}

#[test]
fn the_end_of_the_input_counts_them_as_it_counts_a_proposal() {
    let mut state = ChatState::default();
    state.apply(opened(true));
    state.apply(Event::CreationProgress(agents_step(
        StepState::Failed("no".to_string()),
        &[("writer", "Writer")],
    )));
    state.apply(Event::SpecialistProposed {
        proposal: polywright_core::SpecialistProposalId("prop_1".to_string()),
        specialist: specialist("editor", "Editor"),
        issues: Vec::new(),
    });
    state.apply(Event::Inbox(vec![inbox_entry("in_1", None, "")]));
    state.apply(Event::BugReportDraft(bug_draft("Export fails")));
    state.input_over = true;
    state.expect(Wait::Settle);
    assert!(state.done(), "nothing moves, and each waits on the user");
    assert_eq!(state.going_on(), "");
    assert_eq!(
        state.left_waiting(),
        "Setting up waits for you: setup retry 1 (for Writer), Editor (agent proposal 2), inbox \
         entry 3, bug report draft 4. `polywright chat` in this project shows them again to be \
         answered.\n"
    );
}

/// A service whose conversation opens with `extra` events after it.
fn service(extra: Vec<Event>) -> FakeService {
    FakeService::new(
        move |command| match command {
            Command::LoadSetup => vec![Event::Setup(ready_report())],
            Command::OpenConversation => {
                let mut events = vec![opened(false)];
                events.extend(extra.clone());
                events
            }
            Command::LoadInbox => vec![Event::Inbox(vec![inbox_entry("in_1", None, "")])],
            Command::LoadTasks => vec![Event::Tasks(Vec::new())],
            _ => Vec::new(),
        },
        Vec::new(),
    )
}

fn chat(service: &FakeService, typed: &'static [u8]) -> String {
    let link = service.link();
    let mut keys = Keys::typing(typed);
    let mut out = Vec::new();
    let wait = || service.wait();
    Session::new(&link, &mut keys, false, &mut out, &wait)
        .run()
        .unwrap();
    String::from_utf8(out).unwrap()
}

#[test]
fn the_session_reads_the_inbox_as_it_opens_and_prints_what_waits() {
    let service = service(Vec::new());
    // The inbox comes while the next command waits on the service.
    let out = chat(&service, b"/tasks\n");
    assert!(out.contains("inbox entry 1: Deleted note/a"), "{out}");
    assert_eq!(service.commands.borrow()[2], Command::LoadInbox);
}

/// A session on `service` typing `typed`, writing to an output that fails
/// on `needle`: the error it ends with.
fn failing(service: &FakeService, typed: &'static [u8], needle: &'static str) -> String {
    let link = service.link();
    let mut keys = Keys::typing(typed);
    let mut out = FailOn {
        needle,
        written: Vec::new(),
    };
    let wait = || service.wait();
    let result = Session::new(&link, &mut keys, false, &mut out, &wait).run();
    format!("{:#}", result.unwrap_err())
}

#[test]
fn an_output_that_fails_ends_the_session_at_each_line_it_would_print() {
    let broken = "could not write the output: broken pipe";
    let draft = || service(vec![Event::BugReportDraft(bug_draft("Export fails"))]);
    assert_eq!(
        failing(&draft(), b"/report send\n", "making the report"),
        broken
    );
    assert_eq!(
        failing(&draft(), b"/report send\n", "couldn't be made"),
        broken
    );
    // What the service says to an answer fails to print.
    let failed = Event::CreationProgress(agents_step(
        StepState::Failed("no".to_string()),
        &[("writer", "Writer")],
    ));
    let refusing = FakeService::new(
        move |command| match command {
            Command::LoadSetup => vec![Event::Setup(ready_report())],
            Command::OpenConversation => vec![opened(false), failed.clone()],
            Command::RetrySetupAgent(_) => vec![refused(Subject::Settings, "Busy.")],
            _ => Vec::new(),
        },
        Vec::new(),
    );
    assert_eq!(failing(&refusing, b"/retry\n", "didn't start"), broken);
}

#[test]
fn report_send_makes_the_report_through_the_session_s_reporter() {
    let service = service(vec![Event::BugReportDraft(bug_draft("Export fails"))]);
    let out = chat(&service, b"/report send\n");
    assert!(
        out.contains(
            "bug report draft 1: making the report...\nbug report draft 1: the report couldn't \
             be made: this session can't make reports; the window's Report dialog can\n"
        ),
        "{out}"
    );
}

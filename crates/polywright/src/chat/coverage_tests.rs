//! Every worker event that asks something of the user, and every command
//! that answers one, against what `polywright chat` does with it.
//!
//! [`event_role`] and [`command_role`] match every variant with no
//! wildcard arm, so a new event or command does not compile until it is
//! given a role here: asked or answered through a named chat command, sent
//! by the chat on its own, or not something the chat acts on, with the
//! reason. There is no role for a gap: something the window asks that the
//! chat can't answer has none to take (#243 closed the last three). The tests then hold the table to the chat itself: each
//! event said to ask prints its commands, which parse and which `/help`
//! lists, and each command said to answer is what the chat sends for the
//! typed command named. Before this, three things the window lets the user
//! act on had no command in the chat (#240), and nothing said so.
//!
//! The table, in short:
//!
//! | Event | Chat command |
//! |---|---|
//! | `MessageAdded`, `ConversationOpened` (a question) | `/answer` |
//! | `TaskNeedsInput` | `/approve`, `/deny` |
//! | `TaskUpdated` (didn't land) | `/land`, `/discard` |
//! | `CapabilityNeeded`, `ScoutFinished` | `/research`, `/connect`, `/script`, `/decline`, `/dismiss` |
//! | `SpecialistProposed` | `/accept`, `/decline` |
//! | `Inbox` | `/accept`, `/retarget`, `/reject` |
//! | `BugReportDraft` | `/report send`, `/report drop` |
//! | `CreationProgress`, `CreationResumed` (a failed agent) | `/retry` |
//! | `CreationPaused` | `/continue` |
//! | `TaskUpdated`, `Tasks` (a file a landing left to the user) | `/resolve`, `/compare` |
//! | `Panel` (a job asked for in the conversation, waiting for an OK) | `/run once`, `/run always`, `/run deny` |
//! | `Panel` (a pressed run waiting for an OK) | not acted on: it waits on its panel in the window |
//! | `Workspace` (a proposed panel) | `/accept`, `/decline` |
//! | `Proposal` (the proposals, listed) | `/proposal`, `/build`, `/later` |
//! | `Proposal` (a window opened, a draft's spec) | not acted on: the list prints it |
//! | every other event | not acted on |
//!
//! | Command | Typed |
//! |---|---|
//! | `AnswerQuestion` | `/answer` |
//! | `AnswerTask` | `/approve` (`/deny`) |
//! | `SetRunWithoutAsking` | `/approve all` |
//! | `LandTask`, `StopTask`, `UndoTask` | `/land`, `/discard`, `/undo` |
//! | `InitProjectState` | `/keep` |
//! | `AcceptSpecialist`, `DeclineSpecialist` | `/accept`, `/decline` |
//! | `AllowWebResearch`, `ConnectProvider`, `ApproveScript`, `DismissCapability` | `/research`, `/connect`, `/script approve`, `/dismiss` |
//! | `InboxAccept`, `InboxReject`, `InboxRetarget` | `/accept`, `/reject`, `/retarget` |
//! | `FileBugReport` | `/report send`, then `yes` |
//! | `RetrySetupAgent` | `/retry` |
//! | `ContinueSetup` | `/continue` |
//! | `DecideKind` | `/decide` |
//! | `ResolveConflict` | `/resolve` |
//! | `Panel` (`Approve`, a job's approval) | `/run once`, `/run always`, `/run deny` |
//! | `Panel` (`Build`, a panel asked for) | `/panel` |
//! | `AcceptView`, `RemoveView` | `/accept`, `/decline` |
//! | `Proposal` (`Build`, `Park`) | `/build`, `/later` |
//! | loads, `ReadWorkspace`, `SendMessage`, `StopTurn`, `Cancel` | sent by the chat |
//! | every other command | not acted on |

use polywright_core::TaskStatus;
use polywright_core::capability::{
    CapabilityStatus, ConnectHow, ProviderAuth, ProviderInfo, ProviderOffer, ScoutFinding,
};
use polywright_core::conversation::{ConversationKind, MessageContent, Role as Speaker};
use polywright_core::decision::Door;
use polywright_core::task::TaskDisposition;
use polywright_core::worker::{
    PanelCommand, PanelEvent, ProposalCommand, ProposalEvent, RunAsk, RunVerdict, SetupPause,
};
use polywright_core::{
    CapabilityRequestId, ConversationId, SpecialistProposalId, StepState, TaskId,
};

use super::input::{Input, parse};
use super::*;
use crate::fakes::{
    agents_step, bug_draft, conflicted, inbox_entry, message, question_with, record, specialist,
    workspace_with,
};

/// What the chat does with an event or a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    /// It asks something of the user: the chat prints it with these
    /// commands.
    Asks(&'static [&'static str]),
    /// It answers the user: the chat sends it for this typed command.
    Answers(&'static str),
    /// The chat sends it on its own: a load, a message, a stop.
    Sent,
    /// Not something the chat acts on, for this reason.
    Not(&'static str),
}

const WINDOW_PAGES: &str = "news for the window's own pages (activity, agents, files, panels, \
    history, spend); nothing in it waits on the user";
/// Why a pressed run's approval is not the chat's: a run button pressed in
/// a window raised it (`PanelCommand::Run` and the live preview's run), and
/// it waits on that panel. Only a job asked for in the conversation
/// (`RunAsk::asked_in`) is the chat's to answer, with `/run`.
const PRESSED: &str = "a run button pressed in the window raised it, and it waits on that panel; \
    the chat answers only the jobs asked for in the conversation";
/// Why a proposal's window opening, and its draft's spec, are not the
/// chat's: it draws no draft, and prints the proposal when it is listed.
/// Opening a proposal's window and throwing one away are the window's own.
const PROPOSAL_WINDOW: &str = "a proposal's window and its draft's spec; the chat prints the \
    proposal when it is listed, and draws no draft";
const PRINTED: &str = "printed for the user to read; nothing in it is answered by typing";

/// The role of `event`.
fn event_role(event: &Event) -> Role {
    match event {
        Event::MessageAdded { .. } | Event::ConversationOpened { .. } => Role::Asks(&["/answer"]),
        Event::TaskNeedsInput { .. } => Role::Asks(&["/approve", "/deny"]),
        Event::TaskUpdated(record) if record.disposition == TaskDisposition::NeedsYou => {
            Role::Asks(&["/resolve", "/compare"])
        }
        Event::TaskUpdated(_) => Role::Asks(&["/land", "/discard"]),
        Event::CapabilityNeeded { .. } | Event::ScoutFinished { .. } => Role::Asks(&[
            "/research",
            "/connect",
            "/script approve",
            "/decline",
            "/dismiss",
        ]),
        Event::SpecialistProposed { .. } => Role::Asks(&["/accept", "/decline"]),
        Event::Inbox(_) => Role::Asks(&["/accept", "/retarget", "/reject"]),
        Event::BugReportDraft(_) => Role::Asks(&["/report send", "/report drop"]),
        Event::CreationPaused(_) => Role::Asks(&["/continue"]),
        Event::Undecided(_) => Role::Asks(&["/decide"]),
        Event::CreationProgress(_) | Event::CreationResumed { .. } => Role::Asks(&["/retry"]),
        Event::Panel(PanelEvent::Approval { ask, .. }) if ask.asked_in.is_some() => {
            Role::Asks(&["/run once", "/run always", "/run deny"])
        }
        Event::Panel(PanelEvent::Approval { .. }) => Role::Not(PRESSED),
        Event::Workspace(_) => Role::Asks(&["/accept", "/decline"]),
        Event::Proposal(ProposalEvent::Listed(_)) => Role::Asks(&["/proposal", "/build", "/later"]),
        Event::Proposal(_) => Role::Not(PROPOSAL_WINDOW),
        Event::Panel(_) => Role::Not(WINDOW_PAGES),
        Event::Integrations { .. } => Role::Not(
            "says whether a report can be filed from PolyWright; the chat keeps it for /report \
             send",
        ),
        Event::Refused { .. }
        | Event::Setup(_)
        | Event::ProjectStateReady
        | Event::TurnStarted { .. }
        | Event::ReplyDelta { .. }
        | Event::TurnFinished { .. }
        | Event::Tasks(_)
        | Event::Chains(_)
        | Event::TaskMessaged { .. }
        | Event::TaskInputSettled { .. }
        | Event::Decisions(_)
        | Event::Notice { .. }
        | Event::CreationDoing { .. }
        | Event::SetupSpent(_)
        | Event::CreationFinished { .. }
        | Event::ScoutStarted { .. }
        | Event::OpenInBrowser { .. }
        | Event::CapabilitySignIn { .. }
        | Event::CapabilityResolved { .. }
        | Event::SpecialistAccepted { .. }
        | Event::BugReportFiled { .. } => Role::Not(PRINTED),
        Event::ActivityUpdated { .. }
        | Event::ActivityDoing { .. }
        | Event::Actions(_)
        | Event::AgentBlueprints { .. }
        | Event::ProjectConfig(_)
        | Event::CallsSpent(_)
        | Event::CallSpent { .. }
        | Event::ThinkingDelta { .. }
        | Event::TaskAgents { .. }
        | Event::AgentDetail { .. }
        | Event::TaskTakesMessages { .. }
        | Event::History(_)
        | Event::Diff { .. }
        | Event::DecisionRecorded(_)
        | Event::PanelVersions { .. }
        | Event::PanelVersionPreview { .. }
        | Event::ActivityStarted { .. }
        | Event::ActivityFinished { .. }
        | Event::SummaryLoaded(_)
        | Event::Agents(_)
        | Event::MediaLimits { .. }
        | Event::ProviderDone { .. }
        | Event::FileOpened { .. }
        | Event::FileChanged { .. }
        | Event::FileSaved { .. }
        | Event::FileCompared { .. }
        | Event::FileOwner { .. }
        | Event::FileMedia { .. }
        | Event::AttachmentStaged { .. }
        | Event::AttachmentPicture { .. }
        | Event::Browse(_)
        | Event::AgentPage(_)
        | Event::Found(_)
        | Event::Plan(_)
        | Event::Planning(_)
        | Event::Timeline(_) => Role::Not(WINDOW_PAGES),
    }
}

/// The role of `command`.
fn command_role(command: &Command) -> Role {
    match command {
        Command::AnswerQuestion { .. } => Role::Answers("/answer"),
        Command::AnswerTask { .. } => Role::Answers("/approve"),
        Command::SetRunWithoutAsking(_) => Role::Answers("/approve all"),
        Command::LandTask(_) => Role::Answers("/land"),
        Command::StopTask(_) => Role::Answers("/discard"),
        Command::UndoTask(_) => Role::Answers("/undo"),
        Command::InitProjectState => Role::Answers("/keep"),
        Command::AcceptSpecialist(_) | Command::InboxAccept(_) => Role::Answers("/accept"),
        Command::DeclineSpecialist(_) => Role::Answers("/decline"),
        Command::AllowWebResearch { .. } => Role::Answers("/research"),
        Command::ConnectProvider { .. } => Role::Answers("/connect"),
        Command::ApproveScript { .. } => Role::Answers("/script approve"),
        Command::DismissCapability(_) => Role::Answers("/dismiss"),
        Command::InboxReject(_) => Role::Answers("/reject"),
        Command::InboxRetarget { .. } => Role::Answers("/retarget"),
        Command::FileBugReport { .. } => Role::Answers("/report send"),
        Command::RetrySetupAgent(_) => Role::Answers("/retry"),
        Command::ContinueSetup => Role::Answers("/continue"),
        Command::DecideKind(_) => Role::Answers("/decide"),
        Command::ResolveConflict { .. } => Role::Answers("/resolve"),
        Command::Panel(PanelCommand::Approve { verdict, .. }) => Role::Answers(match verdict {
            RunVerdict::Once => "/run once",
            RunVerdict::Always => "/run always",
            RunVerdict::Deny => "/run deny",
        }),
        Command::Panel(PanelCommand::Build { .. }) => Role::Answers("/panel"),
        Command::Proposal(ProposalCommand::Build(_)) => Role::Answers("/build"),
        Command::Proposal(ProposalCommand::Park(_)) => Role::Answers("/later"),
        Command::AcceptView(_) => Role::Answers("/accept"),
        Command::RemoveView(_) => Role::Answers("/decline"),
        Command::LoadSetup
        | Command::OpenConversation
        | Command::StartCreator(_)
        | Command::LoadInbox
        | Command::ReadWorkspace
        | Command::LoadTasks
        | Command::LoadDecisions
        | Command::SendMessage { .. }
        | Command::StopTurn(_)
        | Command::Cancel(_) => Role::Sent,
        Command::CheckSetup
        | Command::InitGit
        | Command::StoreProviderKey { .. }
        | Command::ForgetKey(_)
        | Command::SignIn(_)
        | Command::SignOut(_)
        | Command::SetDefaultProvider(_)
        | Command::LetSpecialistsUse(_)
        | Command::CheckAgentBlueprints
        | Command::InstallAgentBlueprint { .. }
        | Command::SetAutonomy(_)
        | Command::SetModel { .. }
        | Command::SetProjectAutonomy(_)
        | Command::SetCommitLanded(_)
        | Command::SetPanelStorage(_)
        | Command::LoadProjectConfig
        | Command::SaveProjectConfig(_)
        | Command::LoadAgents
        | Command::RemoveSpecialist(_)
        | Command::FindModel(_)
        | Command::LoadMediaLimits
        | Command::CorrectMediaLimit { .. }
        | Command::ForgetSeenLimit { .. } => Role::Not(
            "a setting the user changes in Settings or with `polywright key`; it answers nothing \
             waiting",
        ),
        Command::LoadSummary
        | Command::NewConversation
        | Command::StageAttachment { .. }
        | Command::LoadAttachmentPicture { .. }
        | Command::ChangeAssumption { .. }
        | Command::CancelTask(_)
        | Command::MessageTask { .. }
        | Command::LoadAgentDetail { .. }
        | Command::StopAgent { .. }
        | Command::LoadDiff(_)
        | Command::LoadHistory
        | Command::LoadWorkspace
        | Command::Panel(_)
        | Command::Proposal(
            ProposalCommand::Start { .. } | ProposalCommand::Open(_) | ProposalCommand::Discard(_),
        )
        | Command::RenameView { .. }
        | Command::MoveView { .. }
        | Command::MovePanel { .. }
        | Command::LoadPanelVersions { .. }
        | Command::LoadPanelVersion { .. }
        | Command::RestorePanelVersion { .. }
        | Command::OpenFile(_)
        | Command::CloseFile(_)
        | Command::SaveFile { .. }
        | Command::CompareFile { .. }
        | Command::LoadFileMedia { .. }
        | Command::AskAboutFile { .. }
        | Command::LoadTimeline
        | Command::LoadSuggestions
        | Command::LookDeeper
        | Command::AcceptPlan { .. }
        | Command::ShowConversation(_)
        | Command::UndoEntry { .. }
        | Command::Browse(_)
        | Command::AgentPage(_) => Role::Not(
            "something the user starts on one of the window's pages; it answers nothing waiting",
        ),
    }
}

fn conversation() -> ConversationId {
    ConversationId("conv_1".to_string())
}

fn open() -> ChatState {
    let mut state = ChatState::default();
    state.apply(Event::ConversationOpened {
        conversation: conversation(),
        messages: Vec::new(),
        kind: ConversationKind::ProjectAgent,
    });
    state
}

fn request() -> CapabilityRequestId {
    CapabilityRequestId("cap_1".to_string())
}

/// A model request no model can meet.
fn needed(status: CapabilityStatus) -> Event {
    Event::CapabilityNeeded {
        request: request(),
        for_what: String::new(),
        needs: Vec::new(),
        status,
        holds: None,
    }
}

fn sign_in_offer() -> CapabilityStatus {
    CapabilityStatus::NeedsProvider {
        offer: ProviderOffer {
            provider: ProviderInfo {
                id: "acme".to_string(),
                name: "Acme".to_string(),
                auth: ProviderAuth::ApiKey,
                configured: false,
            },
            models: Vec::new(),
            how: ConnectHow::SignIn {
                provider: "acme".to_string(),
            },
        },
    }
}

fn found_script() -> Event {
    Event::ScoutFinished {
        request: request(),
        finding: Some(ScoutFinding {
            summary: "A script.".to_string(),
            how: ConnectHow::Script {
                name: "acme".to_string(),
                source: "x".to_string(),
                base_url: None,
                models: Vec::new(),
                needs_key: false,
                steps: Vec::new(),
            },
            sources: Vec::new(),
            serves: Vec::new(),
        }),
        unconnected: None,
    }
}

fn proposed() -> Event {
    Event::SpecialistProposed {
        proposal: SpecialistProposalId("prop_1".to_string()),
        specialist: specialist("writer", "Writer"),
        issues: Vec::new(),
    }
}

/// Task `task_1`, failed without landing on its own, standing at
/// `disposition`: what it changed is not known, so it may hold something.
fn finished_task(disposition: TaskDisposition) -> Event {
    let failed = TaskStatus::Failed {
        message: "tests failed".to_string(),
    };
    Event::TaskUpdated(Box::new(record("task_1", failed, disposition)))
}

/// Each event that asks something of the user, as the chat first sees it.
fn asking() -> Vec<Event> {
    let question = question_with(&[("Yes", "")], true, Door::TwoWay);
    vec![
        Event::MessageAdded {
            conversation: conversation(),
            message: message(Speaker::Agent, MessageContent::Question(question)),
        },
        Event::TaskNeedsInput {
            task: TaskId("task_1".to_string()),
            interaction: "i1".to_string(),
            prompt: "Run it?".to_string(),
            door: Door::OneWay,
            options: Vec::new(),
            call: None,
        },
        finished_task(TaskDisposition::Pending),
        needed(CapabilityStatus::Unknown),
        proposed(),
        Event::Inbox(vec![inbox_entry("in_1", None, "")]),
        Event::BugReportDraft(bug_draft("Export fails")),
        Event::CreationProgress(agents_step(
            StepState::Failed("no".to_string()),
            &[("writer", "Writer")],
        )),
        Event::CreationPaused(SetupPause::ReadBack),
        Event::TaskUpdated(Box::new(conflicted("task_1", &[("a.txt", "x")], false))),
        Event::Workspace(workspace_with(&[("notes", "Notes", "", false)])),
        job(9, true),
        proposal_listed(),
        undecided(),
    ]
}

/// A kind with pieces nobody chose a component for.
fn undecided() -> Event {
    Event::Undecided(vec![polywright_core::worker::UndecidedKind {
        kind: "beat".to_string(),
        name: "Beat".to_string(),
        pieces: vec!["screenplay".to_string()],
        panels: vec!["beat".to_string()],
    }])
}

/// A panel proposal the proposer wrote, listed.
fn proposal_listed() -> Event {
    let proposal = super::panel_proposals::tests::written("pp_1");
    Event::Proposal(ProposalEvent::Listed(vec![proposal]))
}

#[test]
fn every_event_that_asks_prints_commands_the_chat_takes_and_help_lists() {
    for event in asking() {
        let role = event_role(&event);
        let Role::Asks(commands) = role else {
            panic!("{event:?} asks nothing: {role:?}")
        };
        let mut state = open();
        let printed = state.apply(event);
        assert!(
            commands.iter().any(|command| printed.contains(command)),
            "{printed}"
        );
        let Plan::Say(help) = state.plan(Input::Help) else {
            panic!("/help says")
        };
        for command in commands {
            assert!(
                !matches!(parse(command), Input::Unknown(_)),
                "{command} is a chat command"
            );
            let name = command.split(' ').next().expect("a name");
            assert!(help.contains(name), "/help lists {command}");
        }
    }
}

/// What a plan sends.
fn commands(plan: Plan) -> Vec<Command> {
    match plan {
        Plan::Send(request) => vec![request.command],
        Plan::SendAll { commands, .. } => commands,
        Plan::Quit | Plan::Say(_) | Plan::Build(_) => Vec::new(),
    }
}

/// `typed`, after `events`, from a fresh conversation: what it sends.
fn typed(events: Vec<Event>, lines: &[&str]) -> Vec<Command> {
    let mut state = open();
    for event in events {
        state.apply(event);
    }
    lines
        .iter()
        .flat_map(|line| commands(state.plan(parse(line))))
        .collect()
}

/// What `/report send` and then `yes` send, the report made.
fn filed() -> Vec<Command> {
    let mut state = open();
    state.apply(Event::Integrations { github_mcp: true });
    state.apply(Event::BugReportDraft(bug_draft("Export fails")));
    let plan = state.plan(parse("/report send"));
    let build = super::capability::Build {
        number: 1,
        draft: polywright_core::diagnostics::BugDraft {
            include_conversation: false,
            ..bug_draft("Export fails")
        },
    };
    assert_eq!(plan, Plan::Build(build.clone()));
    assert_eq!(commands(plan), Vec::<Command>::new(), "nothing is sent yet");
    let bundle = polywright_core::diagnostics::BundleResult {
        path: std::path::PathBuf::from("/reports/report.zip"),
        summary_markdown: String::new(),
        included: Vec::new(),
        excluded: Vec::new(),
    };
    let made = super::capability::Report {
        draft: build.draft.clone(),
        bundle,
        files: Vec::new(),
    };
    state.report_built(build, Ok(made));
    commands(state.plan(Input::Message("yes".to_string())))
}

#[test]
fn every_command_that_answers_is_what_the_chat_sends_for_its_typed_command() {
    let question = question_with(&[("Yes", "")], true, Door::TwoWay);
    let asked = Event::MessageAdded {
        conversation: conversation(),
        message: message(Speaker::Agent, MessageContent::Question(question)),
    };
    let input = Event::TaskNeedsInput {
        task: TaskId("task_1".to_string()),
        interaction: "i1".to_string(),
        prompt: "Run it?".to_string(),
        door: Door::OneWay,
        options: Vec::new(),
        call: None,
    };
    let inbox = || Event::Inbox(vec![inbox_entry("in_1", None, "")]);
    let panel = || Event::Workspace(workspace_with(&[("notes", "Notes", "", false)]));
    let failed = Event::CreationProgress(agents_step(
        StepState::Failed("no".to_string()),
        &[("writer", "Writer")],
    ));
    let scenarios: Vec<(&str, Vec<Command>)> = vec![
        ("/answer", typed(vec![asked], &["/answer 1"])),
        ("/approve", typed(vec![input], &["/approve"])),
        ("/approve all", typed(Vec::new(), &["/approve all", "yes"])),
        (
            "/land",
            typed(vec![finished_task(TaskDisposition::Pending)], &["/land"]),
        ),
        (
            "/discard",
            typed(vec![finished_task(TaskDisposition::Pending)], &["/discard"]),
        ),
        (
            "/undo",
            typed(vec![finished_task(TaskDisposition::Landed)], &["/undo"]),
        ),
        ("/keep", typed(Vec::new(), &["/keep"])),
        ("/accept", typed(vec![proposed()], &["/accept"])),
        ("/decline", typed(vec![proposed()], &["/decline"])),
        (
            "/research",
            typed(vec![needed(CapabilityStatus::Unknown)], &["/research"]),
        ),
        (
            "/connect",
            typed(vec![needed(sign_in_offer())], &["/connect"]),
        ),
        (
            "/script approve",
            typed(
                vec![needed(CapabilityStatus::Unknown), found_script()],
                &["/script approve"],
            ),
        ),
        (
            "/dismiss",
            typed(vec![needed(CapabilityStatus::Unknown)], &["/dismiss"]),
        ),
        ("/accept", typed(vec![inbox()], &["/accept"])),
        ("/reject", typed(vec![inbox()], &["/reject"])),
        ("/retarget", typed(vec![inbox()], &["/retarget note/b"])),
        ("/report send", filed()),
        ("/retry", typed(vec![failed], &["/retry"])),
        (
            "/continue",
            typed(
                vec![Event::CreationPaused(SetupPause::ReadBack)],
                &["/continue"],
            ),
        ),
        (
            "/resolve",
            typed(
                vec![Event::TaskUpdated(Box::new(conflicted(
                    "task_1",
                    &[("a.txt", "x")],
                    false,
                )))],
                &["/resolve mine"],
            ),
        ),
        ("/accept", typed(vec![panel()], &["/accept"])),
        ("/decline", typed(vec![panel()], &["/decline 1"])),
        ("/run once", typed(vec![job(2, true)], &["/run once"])),
        ("/run always", typed(vec![job(2, true)], &["/run always 1"])),
        ("/run deny", typed(vec![job(2, true)], &["/run deny"])),
        (
            "/panel",
            typed(Vec::new(), &["/panel a place to tune the game"]),
        ),
        ("/build", typed(vec![proposal_listed()], &["/build"])),
        ("/later", typed(vec![proposal_listed()], &["/later"])),
        ("/decide", typed(vec![undecided()], &["/decide beat"])),
    ];
    for (typed, sent) in scenarios {
        assert_eq!(sent.len(), 1, "{typed} sends one command: {sent:?}");
        for command in &sent {
            assert_eq!(command_role(command), Role::Answers(typed), "{command:?}");
        }
    }
    // What the chat sends on its own answers nothing.
    for command in typed(Vec::new(), &["hello", "/stop", "/tasks", "/decisions"]) {
        assert_eq!(command_role(&command), Role::Sent, "{command:?}");
    }
    // What the user says to the proposer is a message, in its conversation.
    let said = typed(vec![proposal_listed()], &["/proposal a bigger map"]);
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(command_role(&said[0]), Role::Sent);
}

/// The run `run` of "Check", waiting on the panel `board`: asked for in the
/// conversation when `from_chat`, else pressed in the window.
fn job(run: u64, from_chat: bool) -> Event {
    Event::Panel(PanelEvent::Approval {
        panel: "board".to_string(),
        ask: RunAsk {
            run,
            command: "command/1".to_string(),
            title: "Check".to_string(),
            argv: vec!["cargo".to_string(), "test".to_string()],
            before: Vec::new(),
            cwd: None,
            env: Default::default(),
            timeout_s: None,
            scripts: Vec::new(),
            category: "check".to_string(),
            can_remember: true,
            asked_in: from_chat.then(|| ConversationId("conv_1".to_string())),
            panel_title: "Play".to_string(),
        },
    })
}

#[test]
fn every_other_event_and_command_needs_nothing_typed() {
    let quiet = [
        Event::Integrations { github_mcp: false },
        Event::ProjectStateReady,
        Event::Actions(1),
        Event::Panel(PanelEvent::Listed(Vec::new())),
        job(1, false),
    ];
    for event in quiet {
        assert!(matches!(event_role(&event), Role::Not(_)), "{event:?}");
    }
    let page = Command::Panel(PanelCommand::Run {
        panel: "board".to_string(),
        command: "command/1".to_string(),
    });
    let open = Command::LoadWorkspace;
    for command in [Command::LoadAgents, Command::LoadTimeline, page, open] {
        assert!(
            matches!(command_role(&command), Role::Not(_)),
            "{command:?}"
        );
    }
}

#[test]
fn only_run_answers_a_job_and_only_one_asked_for_in_the_conversation() {
    // Every command on everything that waits, a pressed run's approval
    // among it: none but `/run` reaches a panel, and `/run` reaches only
    // a job asked for in the conversation.
    let mut waiting = asking();
    waiting.retain(|event| !matches!(event, Event::Panel(_)));
    waiting.push(job(1, false));
    let lines = [
        "hello",
        "/answer 1",
        "/approve",
        "/approve 1",
        "/approve 1 always",
        "/deny 1",
        "/approve step",
        "/land",
        "/discard",
        "/undo",
        "/tasks",
        "/decisions",
        "/keep",
        "/stop",
        "/requests",
        "/research",
        "/connect",
        "/script approve",
        "/decline",
        "/decline 1",
        "/dismiss",
        "/accept",
        "/accept 1",
        "/reject",
        "/retarget note/b",
        "/report send",
        "/report drop",
        "/retry",
        "/resolve mine",
        "/compare",
        "/run once",
        "/run always 1",
        "/run deny",
    ];
    for line in lines {
        for command in typed(waiting.clone(), &[line]) {
            assert!(!matches!(command, Command::Panel(_)), "{line}: {command:?}");
        }
    }
    // A job asked for in the conversation is answered by `/run` alone:
    // neither a task's answers nor their wider reaches cover it.
    let mut both = asking();
    both.push(job(7, true));
    for line in ["/approve", "/deny", "/approve step", "/approve task"] {
        for command in typed(both.clone(), &[line]) {
            assert!(!matches!(command, Command::Panel(_)), "{line}: {command:?}");
        }
    }
    assert_eq!(
        typed(both.clone(), &["/approve all", "yes", "/run deny"]),
        [
            Command::SetRunWithoutAsking(true),
            Command::Panel(PanelCommand::Approve {
                panel: "board".to_string(),
                run: 7,
                verdict: RunVerdict::Deny,
            }),
        ],
        "still waiting after /approve all"
    );
    assert_eq!(
        typed(vec![job(7, true)], &["/approve", "/deny", "/approve step"])
            .into_iter()
            .filter(|command| matches!(command, Command::Panel(_)))
            .count(),
        0
    );
}

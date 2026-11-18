use std::path::PathBuf;

use polywright_audio::Cue;
use polywright_core::capability::{CapabilityStatus, ConnectHow, ModelRoute};
use polywright_core::conversation::{Answer, ConversationKind, CreatorMode, Role};
use polywright_core::decision::{AutonomyLevel, Door};
use polywright_core::manifest::ProjectManifest;
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::task::TaskDisposition;
use polywright_core::worker::NoticeLevel;
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{
    ActivityId, ActivityKind, ActivityOutcome, CapabilityRequestId, CreationProgress, CreationStep,
    DecisionId, Entry, EntryKind, QuestionId, Secret, SpecialistProposalId, StepState, TaskAnswer,
    TaskId, TaskStatus, TurnId,
};
use polywright_testkit::tracing_guard;

use super::*;
use crate::diff::{DiffLine, LineKind};
use crate::tests::fixtures::{conv, decision, ready_report, task, text};

fn summary() -> ProjectSummary {
    ProjectSummary {
        name: "demo".to_string(),
        root: PathBuf::from("/work/demo"),
        polywright_dir: false,
        entries: vec![Entry {
            name: "index.html".to_string(),
            kind: EntryKind::File,
        }],
        truncated: false,
    }
}

fn started(id: u64, kind: ActivityKind) -> Event {
    Event::ActivityStarted {
        id: ActivityId(id),
        label: format!("work {id}"),
        kind,
        cancellable: true,
    }
}

fn finished(id: u64, outcome: ActivityOutcome) -> Event {
    Event::ActivityFinished {
        id: ActivityId(id),
        outcome,
    }
}

/// Apply `events` to `model`, returning the cues they queued.
fn apply_all(model: &mut Model, events: Vec<Event>) -> Vec<Cue> {
    for event in events {
        model.apply(event, 1.0);
    }
    model.take_cues()
}

/// How many of `model`'s activities are still running.
fn running(model: &Model) -> usize {
    model
        .activities
        .items()
        .iter()
        .filter(|item| item.finished.is_none())
        .count()
}

#[test]
fn the_summary_starts_loading() {
    let model = Model::default();
    assert_eq!(model.summary, SummaryState::Loading);
    assert!(model.activities.items().is_empty());
    assert!(!model.worker_stopped);
}

#[test]
fn a_loaded_summary_replaces_the_spinner() {
    let mut model = Model::default();
    let cues = apply_all(&mut model, vec![Event::SummaryLoaded(Ok(summary()))]);
    assert_eq!(model.summary, SummaryState::Loaded(summary()));
    assert!(cues.is_empty());
}

#[test]
fn a_failed_summary_keeps_the_reason() {
    let mut model = Model::default();
    let failed = Event::SummaryLoaded(Err("permission denied".to_string()));
    apply_all(&mut model, vec![failed]);
    assert_eq!(
        model.summary,
        SummaryState::Failed("permission denied".to_string())
    );
}

#[test]
fn activities_start_update_and_finish_with_the_cue_policy() {
    let mut model = Model::default();
    let failure = ActivityOutcome::Failed {
        message: "boom".to_string(),
    };
    let cues = apply_all(
        &mut model,
        vec![
            started(1, ActivityKind::Background),
            started(2, ActivityKind::Agent),
            started(3, ActivityKind::Agent),
            started(4, ActivityKind::Background),
            Event::ActivityUpdated {
                id: ActivityId(2),
                detail: "implement".to_string(),
            },
        ],
    );
    assert!(cues.is_empty());
    assert_eq!(running(&model), 4);
    assert_eq!(
        model.activities.items()[1].detail.as_deref(),
        Some("implement")
    );

    let cues = apply_all(
        &mut model,
        vec![
            finished(1, ActivityOutcome::Succeeded),
            finished(2, ActivityOutcome::Succeeded),
            finished(3, failure.clone()),
            finished(4, failure),
        ],
    );
    assert_eq!(
        cues,
        [Cue::Done, Cue::Error],
        "only an agent's work chimes, once per kind"
    );
    assert_eq!(running(&model), 0);
}

#[test]
fn what_an_agent_does_reaches_its_activity_and_its_task() {
    use crate::detail::AgentView;
    use polywright_core::progress::Doing;
    let mut model = Model::default();
    let writing = Doing {
        stage: Some("build".to_string()),
        tool: Some("write_file".to_string()),
    };
    let task = polywright_core::TaskId("t1".to_string());
    apply_all(
        &mut model,
        vec![
            started(1, ActivityKind::Agent),
            started(2, ActivityKind::Agent),
            Event::ActivityDoing {
                id: ActivityId(1),
                task: Some(task.clone()),
                doing: writing.clone(),
            },
            Event::ActivityDoing {
                id: ActivityId(2),
                task: None,
                doing: Doing {
                    stage: None,
                    tool: Some("read_files".to_string()),
                },
            },
        ],
    );
    assert_eq!(model.tasks.doing.get(&task), Some(&writing));
    assert_eq!(model.tasks.doing.len(), 1, "only a task's agent");
    let items = model.activities.items();
    assert_eq!(
        items[0].detail_for(AgentView::Everything).as_deref(),
        Some("Building · writing files")
    );
    assert_eq!(
        items[1].detail_for(AgentView::Everything).as_deref(),
        Some("Reading the project")
    );
    assert_eq!(items[1].detail_for(AgentView::Progress), None);
    assert_eq!(items[0].detail_for(AgentView::Results), None);
    // A sentence of the worker's own takes over, until the agent moves on.
    apply_all(
        &mut model,
        vec![Event::ActivityUpdated {
            id: ActivityId(1),
            detail: "Waiting for you: npm install".to_string(),
        }],
    );
    assert_eq!(
        model.activities.items()[0]
            .detail_for(AgentView::Progress)
            .as_deref(),
        Some("Waiting for you: npm install")
    );
    apply_all(
        &mut model,
        vec![Event::ActivityDoing {
            id: ActivityId(9),
            task: None,
            doing: Doing::default(),
        }],
    );
    assert_eq!(
        model.activities.items().len(),
        2,
        "an unknown id is ignored"
    );
}

#[test]
fn every_event_reaches_its_part_of_the_model() {
    let _trace = tracing_guard();
    let mut model = Model::default();
    let turn = TurnId("turn_1".to_string());
    let running = task("t1", "Toggle", TaskStatus::Running { stage: None });
    let cues = apply_all(
        &mut model,
        vec![
            Event::Setup(ready_report()),
            Event::ProjectStateReady,
            Event::ConversationOpened {
                conversation: conv(),
                messages: vec![text(Role::User, "hi")],
                kind: ConversationKind::Creator(CreatorMode::NewProject),
            },
            Event::CreationProgress(CreationProgress {
                step: CreationStep::Panels,
                state: StepState::Running,
                detail: None,
                retries: Vec::new(),
            }),
            Event::CreationFinished {
                conversation: conv(),
                made: Vec::new(),
            },
            Event::MessageAdded {
                conversation: conv(),
                message: text(Role::Agent, "hello"),
            },
            Event::TurnStarted {
                conversation: conv(),
                turn: turn.clone(),
            },
            Event::ReplyDelta {
                conversation: conv(),
                turn: turn.clone(),
                text: "So".to_string(),
            },
            Event::ThinkingDelta {
                conversation: conv(),
                turn: turn.clone(),
                text: "Hm".to_string(),
            },
            Event::Tasks(vec![running.clone()]),
            Event::TaskNeedsInput {
                task: running.id.clone(),
                interaction: "i1".to_string(),
                prompt: "Run it?".to_string(),
                door: Door::OneWay,
                options: Vec::new(),
                call: Some(polywright_core::ToolCall {
                    name: "shell".to_string(),
                    arguments: "npm test\nnpm run build".to_string(),
                }),
            },
            Event::TaskUpdated(Box::new(task("t2", "Other", TaskStatus::Queued))),
            Event::Diff {
                task: running.id.clone(),
                diff: Ok("@@ -1 +1 @@\n+x".to_string()),
            },
            Event::Decisions(vec![decision("d1", "First", 1)]),
            Event::DecisionRecorded(decision("d2", "Second", 2)),
            Event::Workspace(WorkspaceManifest::default()),
            Event::Notice {
                level: NoticeLevel::Info,
                text: "FYI".to_string(),
            },
        ],
    );
    assert!(cues.is_empty());
    assert_eq!(model.setup.report, Some(ready_report()));
    assert!(model.conversation.kind.is_creator());
    assert_eq!(model.conversation.messages.len(), 2);
    let streamed = model.conversation.turn.as_ref().expect("a turn");
    assert_eq!(
        (streamed.reply.as_str(), streamed.thinking.as_str()),
        ("So", "Hm")
    );
    assert_eq!(model.tasks.records.len(), 2);
    assert_eq!(model.tasks.needs_input.len(), 1);
    let kept = model.tasks.needs_input.values().next().expect("a request");
    assert_eq!(
        kept.call.as_ref().map(|call| call.arguments.as_str()),
        Some("npm test\nnpm run build")
    );
    assert_eq!(
        model.tasks.diffs.get(&running.id),
        Some(&DiffState::Loaded(vec![
            DiffLine {
                kind: LineKind::Hunk,
                text: "@@ -1 +1 @@".to_string(),
            },
            DiffLine {
                kind: LineKind::Added,
                text: "+x".to_string(),
            },
        ]))
    );
    let summaries: Vec<&str> = model
        .ledger
        .records
        .iter()
        .map(|record| record.summary.as_str())
        .collect();
    assert_eq!(summaries, ["Second", "First"]);
    assert_eq!(model.notices.items().len(), 1);
    // Settled elsewhere: another request's settling leaves it, its own
    // takes it down.
    let settled = |interaction: &str| Event::TaskInputSettled {
        task: running.id.clone(),
        interaction: interaction.to_string(),
    };
    apply_all(&mut model, vec![settled("other")]);
    assert_eq!(model.tasks.needs_input.len(), 1);
    apply_all(&mut model, vec![settled("i1")]);
    assert!(model.tasks.needs_input.is_empty());

    apply_all(
        &mut model,
        vec![Event::TurnFinished {
            conversation: conv(),
            turn,
        }],
    );
    assert_eq!(model.conversation.turn, None);
}

#[test]
fn a_notice_ends_a_pending_undo() {
    let mut model = Model::default();
    let id = TaskId("t1".to_string());
    model.sent(&Command::UndoTask(id.clone()));
    assert_eq!(model.tasks.acting.get(&id), Some(&TaskAction::Undo));
    let cues = apply_all(
        &mut model,
        vec![Event::Notice {
            level: NoticeLevel::Error,
            text: "Conflicts".to_string(),
        }],
    );
    assert!(cues.is_empty(), "a notice is silent");
    assert!(model.tasks.acting.is_empty());
}

/// Every command, in the order `sent` handles them.
fn every_command() -> Vec<Command> {
    let task = TaskId("t1".to_string());
    vec![
        Command::LoadSummary,
        Command::Cancel(ActivityId(7)),
        Command::LoadSetup,
        Command::InitProjectState,
        Command::InitGit,
        Command::StoreProviderKey {
            provider: "openrouter".to_string(),
            key: Secret::new("k".to_string()),
        },
        Command::SetAutonomy(AutonomyLevel::GuideMe),
        Command::SetModel {
            model: "m".to_string(),
            allow_data_sharing: false,
        },
        Command::SetProjectAutonomy(None),
        Command::OpenConversation,
        Command::NewConversation,
        Command::StartCreator(CreatorMode::NewProject),
        Command::SendMessage {
            conversation: conv(),
            text: "hi".to_string(),
            panel: None,
            attachments: Vec::new(),
        },
        Command::AnswerQuestion {
            conversation: conv(),
            question: QuestionId("q1".to_string()),
            answer: Answer::Option(1),
        },
        Command::ChangeAssumption {
            conversation: conv(),
            decision: DecisionId("d1".to_string()),
            correction: "no".to_string(),
        },
        Command::StopTurn(conv()),
        Command::AnswerTask {
            task: task.clone(),
            interaction: "i".to_string(),
            answer: TaskAnswer::Allow { note: None },
        },
        Command::CancelTask(task.clone()),
        Command::StopTask(task.clone()),
        Command::LoadTasks,
        Command::LoadHistory,
        Command::LoadDiff(task.clone()),
        Command::LandTask(task.clone()),
        Command::UndoTask(TaskId("t2".to_string())),
        Command::ResolveConflict {
            task: TaskId("t3".to_string()),
            path: "src/App.tsx".to_string(),
            choice: polywright_core::task::ConflictChoice::KeepMine,
        },
        Command::SetCommitLanded(true),
        Command::LoadDecisions,
        Command::LoadWorkspace,
        Command::AcceptView("a".to_string()),
        Command::RemoveView("r".to_string()),
        Command::RenameView {
            view: "n".to_string(),
            title: "New".to_string(),
        },
        Command::MoveView {
            view: "m".to_string(),
            index: 0,
        },
        Command::LoadProjectConfig,
        Command::SaveProjectConfig(ProjectManifest::named("demo")),
        Command::AcceptView("a".to_string()),
        Command::LoadAgents,
        Command::AcceptSpecialist(proposal()),
        Command::DeclineSpecialist(proposal()),
        Command::RemoveSpecialist("mesh".to_string()),
        Command::ConnectProvider {
            request: capability(),
            how: ConnectHow::SignIn {
                provider: "codex".to_string(),
            },
            key: None,
        },
        Command::AllowWebResearch {
            request: capability(),
            allow: true,
            brave_key: None,
        },
        Command::ApproveScript {
            request: capability(),
            approve: true,
        },
        Command::DismissCapability(capability()),
        Command::FileBugReport {
            draft: draft(),
            bundle: polywright_core::diagnostics::BundleResult {
                path: PathBuf::from("/tmp/report.zip"),
                summary_markdown: String::new(),
                included: Vec::new(),
                excluded: Vec::new(),
            },
        },
    ]
}

fn draft() -> polywright_core::diagnostics::BugDraft {
    polywright_core::diagnostics::BugDraft {
        title: "It crashed".to_string(),
        description: "On launch".to_string(),
        include_conversation: true,
        runs: vec![TaskId("t1".to_string())],
    }
}

#[test]
fn a_bug_report_is_drafted_filed_or_refused() {
    let mut model = Model::default();
    model.apply(Event::BugReportDraft(draft()), 1.0);
    assert_eq!(model.bug_report.draft, Some(draft()));
    model.apply(Event::Integrations { github_mcp: true }, 1.0);
    assert!(model.bug_report.github_mcp);

    for command in every_command() {
        model.sent(&command);
    }
    assert!(model.bug_report.filing);
    model.apply(
        Event::Refused {
            subject: Subject::BugReport,
            message: "not yet".to_string(),
        },
        1.0,
    );
    assert!(!model.bug_report.filing);
    assert_eq!(model.bug_report.refusal.as_deref(), Some("not yet"));

    // Trying again clears the refusal; filing records the issue.
    for command in every_command() {
        model.sent(&command);
    }
    assert_eq!(model.bug_report.refusal, None);
    model.apply(
        Event::BugReportFiled {
            url: "https://github.com/GEMISIS/poly-wright/issues/1".to_string(),
        },
        1.0,
    );
    assert!(!model.bug_report.filing);
    assert_eq!(
        model.bug_report.filed.as_deref(),
        Some("https://github.com/GEMISIS/poly-wright/issues/1")
    );

    // A stopped worker ends a filing in flight.
    for command in every_command() {
        model.sent(&command);
    }
    model.send_failed();
    assert!(!model.bug_report.filing);
}

fn proposal() -> SpecialistProposalId {
    SpecialistProposalId("prop_1".to_string())
}

fn capability() -> CapabilityRequestId {
    CapabilityRequestId("cap_1".to_string())
}

#[test]
fn agent_and_capability_news_reaches_the_agents_at_the_point_it_arrived() {
    let mut model = Model::default();
    let route = ModelRoute {
        provider: "acme".to_string(),
        model: "mesh-1".to_string(),
    };
    model.conversation.opened(
        conv(),
        vec![text(Role::User, "hi")],
        ConversationKind::ProjectAgent,
    );
    let events = vec![
        Event::Agents(vec![]),
        Event::SpecialistProposed {
            proposal: proposal(),
            specialist: ProjectSpecialist {
                schema: 1,
                id: "mesh".to_string(),
                name: "Mesh".to_string(),
                description: String::new(),
                read_only: true,
                focus: None,
                needs: vec![],
                regions: Vec::new(),
                model_reason: String::new(),
                route: None,
                graph: "null".parse().expect("json"),
                stages: Vec::new(),
                roles: Vec::new(),
                created_at: polywright_core::clock::Timestamp::parse_rfc3339(
                    "2026-10-18T09:00:00Z",
                )
                .expect("time"),
                consumes: Vec::new(),
                produces: Vec::new(),
            },
            issues: vec![],
        },
        Event::CapabilityNeeded {
            request: capability(),
            for_what: "Mesh".to_string(),
            needs: vec![],
            status: CapabilityStatus::Unknown,
            holds: None,
        },
        Event::ScoutStarted {
            request: capability(),
        },
    ];
    assert!(apply_all(&mut model, events).is_empty(), "silent");
    let agents = &model.agents;
    assert_eq!(agents.list.as_deref(), Some(&[][..]));
    assert_eq!(agents.proposals[0].after, 1);
    assert_eq!(agents.requests[0].after, 1);
    assert_eq!(
        agents.requests[0].step,
        agents::Step::Scouting { since: 1.0 }
    );

    model.apply(
        Event::ScoutFinished {
            request: capability(),
            unconnected: None,
            finding: None,
        },
        1.0,
    );
    assert_eq!(model.agents.requests[0].step, agents::Step::NothingFound);
    model.apply(
        Event::CapabilitySignIn {
            request: capability(),
            url: "https://example.com/auth".to_string(),
            code: None,
        },
        1.0,
    );
    assert_eq!(model.agents.take_urls(), ["https://example.com/auth"]);
    model.apply(
        Event::OpenInBrowser {
            url: "https://auth.example/codex".to_string(),
        },
        1.0,
    );
    model.apply(
        Event::OpenInBrowser {
            url: "javascript:alert(1)".to_string(),
        },
        1.0,
    );
    assert_eq!(model.agents.take_urls(), ["https://auth.example/codex"]);
    model.apply(
        Event::Refused {
            subject: Subject::Capability(capability()),
            message: "No.".to_string(),
        },
        1.0,
    );
    assert_eq!(model.agents.requests[0].refusal.as_deref(), Some("No."));
    model.apply(
        Event::CapabilityResolved {
            request: capability(),
            route: route.clone(),
        },
        1.0,
    );
    assert_eq!(
        model.agents.requests[0].step,
        agents::Step::Connected(route)
    );
    model.sent(&Command::AcceptSpecialist(proposal()));
    model.apply(
        Event::Refused {
            subject: Subject::Specialist(proposal()),
            message: "No.".to_string(),
        },
        1.0,
    );
    assert_eq!(model.agents.proposals[0].refusal.as_deref(), Some("No."));

    // A new conversation keeps only what still needs the user.
    model.apply(
        Event::ConversationOpened {
            conversation: conv(),
            messages: Vec::new(),
            kind: ConversationKind::ProjectAgent,
        },
        2.0,
    );
    assert!(model.agents.requests.is_empty());
    assert_eq!(model.agents.proposals[0].after, 0);
    assert!(model.notices.items().is_empty());
}

#[test]
fn a_proposal_shown_again_keeps_its_card_and_where_the_decision_stands() {
    let mut model = Model::default();
    model.conversation.opened(
        conv(),
        vec![text(Role::User, "hi")],
        ConversationKind::ProjectAgent,
    );
    let shown = |name: &str| Event::SpecialistProposed {
        proposal: proposal(),
        specialist: ProjectSpecialist {
            schema: 1,
            id: "mesh".to_string(),
            name: name.to_string(),
            description: String::new(),
            read_only: true,
            focus: None,
            needs: vec![],
            regions: Vec::new(),
            model_reason: String::new(),
            route: None,
            graph: serde_json::Value::Null,
            stages: Vec::new(),
            roles: Vec::new(),
            created_at: polywright_core::clock::Timestamp::parse_rfc3339("2026-10-18T09:00:00Z")
                .expect("time"),
            consumes: Vec::new(),
            produces: Vec::new(),
        },
        issues: vec![],
    };
    model.apply(shown("Mesh"), 0.0);
    model.agents.proposals[0].state = agents::ProposalState::Accepting;
    model.conversation.opened(
        conv(),
        vec![text(Role::User, "hi"), text(Role::Agent, "ok")],
        ConversationKind::ProjectAgent,
    );
    // The worker shows every proposal still waiting each time a
    // conversation opens: the same id is one card, as it was.
    model.apply(shown("Mesh checker"), 1.0);
    let proposals = &model.agents.proposals;
    assert_eq!(proposals.len(), 1);
    assert_eq!(proposals[0].after, 1);
    assert_eq!(proposals[0].state, agents::ProposalState::Accepting);
    assert_eq!(proposals[0].specialist.name, "Mesh checker");
}

#[test]
fn finding_a_model_tries_a_settings_refusal_again() {
    use polywright_core::capability::{ContentNeed, Direction};
    let mut model = Model::default();
    model.apply(
        Event::Refused {
            subject: Subject::Settings,
            message: "Could not read which models.".to_string(),
        },
        0.0,
    );
    assert!(model.setup.refusal.is_some());
    model.sent(&Command::FindModel(ContentNeed {
        mime: "audio/*".to_string(),
        direction: Direction::Write,
        why: String::new(),
        purpose: None,
    }));
    assert_eq!(model.setup.refusal, None);
}

#[test]
fn a_settings_refusal_answers_the_agents_list_when_only_it_waits() {
    let mut model = Model::default();
    model.sent(&Command::LoadAgents);
    model.apply(
        Event::Refused {
            subject: Subject::Settings,
            message: "Not yet.".to_string(),
        },
        0.0,
    );
    assert_eq!(model.agents.refusal.as_deref(), Some("Not yet."));
    assert!(!model.agents.loading);
    assert_eq!(model.setup.refusal, None);

    // While a settings change waits too, the refusal is the settings'.
    for busy in [
        Command::SetAutonomy(AutonomyLevel::GuideMe),
        Command::InitProjectState,
        Command::InitGit,
    ] {
        let mut model = Model::default();
        model.sent(&Command::RemoveSpecialist("mesh".to_string()));
        model.sent(&busy);
        model.apply(
            Event::Refused {
                subject: Subject::Settings,
                message: "No.".to_string(),
            },
            0.0,
        );
        assert_eq!(model.setup.refusal.as_deref(), Some("No."));
        assert_eq!(model.agents.refusal, None);
    }

    // A sign-in waiting on the browser is not a settings change: an
    // unrelated refusal still answers the agents list.
    let mut model = Model::default();
    model.sent(&Command::SignIn("codex".to_string()));
    model.sent(&Command::RemoveSpecialist("mesh".to_string()));
    model.apply(
        Event::Refused {
            subject: Subject::Settings,
            message: "No.".to_string(),
        },
        0.0,
    );
    assert_eq!(model.agents.refusal.as_deref(), Some("No."));
    assert_eq!(
        model.setup.pending("codex"),
        Some(ProviderPending::SigningIn)
    );
}

#[test]
fn stopping_a_task_shows_at_once_and_clears_its_last_refusal() {
    let mut model = Model::default();
    let t1 = TaskId("t1".to_string());
    model.tasks.refusals.insert(t1.clone(), "No.".to_string());
    model.sent(&Command::StopTask(t1.clone()));
    assert!(model.tasks.cancelling.contains(&t1));
    assert!(model.tasks.refusals.is_empty());
}

#[test]
fn the_provider_commands_show_their_own_pending_state() {
    let key = Command::StoreProviderKey {
        provider: "openrouter".to_string(),
        key: Secret::new("k".to_string()),
    };
    let codex = |command: fn(String) -> Command| command("codex".to_string());
    for (command, provider, pending) in [
        (key, "openrouter", ProviderPending::SavingKey),
        (
            codex(Command::LetSpecialistsUse),
            "codex",
            ProviderPending::Preferring,
        ),
        (
            codex(Command::ForgetKey),
            "codex",
            ProviderPending::Forgetting,
        ),
        (codex(Command::SignIn), "codex", ProviderPending::SigningIn),
        (
            codex(Command::SignOut),
            "codex",
            ProviderPending::Forgetting,
        ),
        (
            codex(Command::SetDefaultProvider),
            "codex",
            ProviderPending::MakingDefault,
        ),
    ] {
        let mut model = Model::default();
        model.sent(&command);
        assert_eq!(model.setup.pending(provider), Some(pending), "{command:?}");
        assert!(!model.setup.saving, "{command:?}");
    }
}

#[test]
fn a_refused_try_again_shows_where_settings_refusals_do_and_an_inbox_refusal_is_silent() {
    let mut model = Model::default();
    model.sent(&Command::RetrySetupAgent("writer".to_string()));
    apply_all(
        &mut model,
        vec![Event::Refused {
            subject: Subject::SetupAgent("writer".to_string()),
            message: "It isn't failed.".to_string(),
        }],
    );
    assert_eq!(model.setup.refusal.as_deref(), Some("It isn't failed."));
    let before = format!("{:?}", model.setup);
    let cues = apply_all(
        &mut model,
        vec![Event::Refused {
            subject: Subject::InboxEntry("in_1".to_string()),
            message: "That output is no longer in the inbox.".to_string(),
        }],
    );
    assert!(cues.is_empty());
    assert_eq!(format!("{:?}", model.setup), before);
    // A settle refused by its file is the task's refusal, as before.
    let task = TaskId("t1".to_string());
    apply_all(
        &mut model,
        vec![Event::Refused {
            subject: Subject::Conflict {
                task: task.clone(),
                path: "a.txt".to_string(),
            },
            message: "That file is settled already.".to_string(),
        }],
    );
    assert_eq!(
        model.tasks.refusals.get(&task).map(String::as_str),
        Some("That file is settled already.")
    );
}

#[test]
fn a_refused_specialist_preference_clears_its_spinner_even_while_agents_load() {
    let mut model = Model::default();
    model.sent(&Command::LoadAgents);
    model.sent(&Command::LetSpecialistsUse("codex".to_string()));
    assert!(model.agents.loading && model.setup.pending("codex").is_some());
    model.sent(&Command::StoreProviderKey {
        provider: "openrouter".to_string(),
        key: Secret::new("k".to_string()),
    });
    apply_all(
        &mut model,
        vec![Event::Refused {
            subject: Subject::Provider("codex".to_string()),
            message: "Not wired.".to_string(),
        }],
    );
    assert_eq!(model.setup.pending("codex"), None);
    assert_eq!(
        model.setup.pending("openrouter"),
        Some(ProviderPending::SavingKey),
        "another provider's refusal leaves this one waiting"
    );
    assert!(
        model.agents.loading,
        "agents still wait on their own answer"
    );
    assert_eq!(
        model.setup.note("codex").map(|note| note.text.as_str()),
        Some("Not wired.")
    );
    apply_all(
        &mut model,
        vec![Event::ProviderDone {
            provider: "openrouter".to_string(),
            note: None,
        }],
    );
    assert_eq!(model.setup.pending("openrouter"), None);
}

#[test]
fn sending_shows_every_pending_state_at_once() {
    let mut model = Model::default();
    apply_all(
        &mut model,
        vec![
            Event::SummaryLoaded(Ok(summary())),
            started(7, ActivityKind::Agent),
        ],
    );
    for command in every_command() {
        model.sent(&command);
    }
    let t1 = TaskId("t1".to_string());
    assert_eq!(model.summary, SummaryState::Loading);
    assert!(model.activities.items()[0].cancel_requested);
    let setup = &model.setup;
    assert!(setup.loading && setup.initializing_state && setup.initializing_git);
    assert!(setup.saving && setup.pending("openrouter").is_some());
    let conversation = &model.conversation;
    assert!(conversation.opening && conversation.stopping);
    assert_eq!(conversation.outgoing, ["hi"]);
    assert_eq!(
        conversation.answering.get(&QuestionId("q1".to_string())),
        Some(&Answer::Option(1))
    );
    assert!(
        conversation
            .changing
            .contains(&DecisionId("d1".to_string()))
    );
    let tasks = &model.tasks;
    assert!(tasks.loading && tasks.answering.contains(&t1) && tasks.cancelling.contains(&t1));
    assert_eq!(tasks.diffs.get(&t1), Some(&DiffState::Loading));
    assert!(tasks.history_loading);
    assert_eq!(tasks.acting.get(&t1), Some(&TaskAction::Land));
    assert_eq!(
        tasks.acting.get(&TaskId("t2".to_string())),
        Some(&TaskAction::Undo)
    );
    assert_eq!(
        tasks.acting.get(&TaskId("t3".to_string())),
        Some(&TaskAction::Resolve)
    );
    assert!(model.ledger.loading && model.workspace.loading);
    let pending: Vec<&str> = model.workspace.pending.iter().map(String::as_str).collect();
    assert_eq!(pending, ["a", "m", "n", "r"]);
}

#[test]
fn a_stopped_worker_undoes_every_pending_state_and_says_so() {
    let mut model = Model::default();
    apply_all(&mut model, vec![started(7, ActivityKind::Agent)]);
    for command in every_command() {
        model.sent(&command);
    }
    model.send_failed();
    assert!(model.worker_stopped);
    assert_eq!(
        model.summary,
        SummaryState::Failed(WORKER_STOPPED.to_string())
    );
    assert!(!model.activities.items()[0].cancel_requested);
    assert!(!model.setup.loading && !model.setup.saving);
    assert!(!model.conversation.opening && model.conversation.answering.is_empty());
    assert_eq!(
        model.conversation.outgoing,
        ["hi"],
        "kept, shown as not sent"
    );
    assert!(model.tasks.acting.is_empty() && model.tasks.diffs.is_empty());
    assert!(!model.tasks.history_loading);
    assert!(!model.ledger.loading && !model.workspace.loading);
    assert!(model.workspace.pending.is_empty());
}

#[test]
fn refusals_settle_every_pending_state_with_an_error_each() {
    let mut model = Model::default();
    apply_all(
        &mut model,
        vec![
            started(7, ActivityKind::Agent),
            Event::ConversationOpened {
                conversation: conv(),
                messages: Vec::new(),
                kind: ConversationKind::ProjectAgent,
            },
        ],
    );
    for command in every_command() {
        model.sent(&command);
    }
    let t1 = TaskId("t1".to_string());
    let refusals = vec![
        Subject::Task(t1.clone()),
        Subject::Task(TaskId("t2".to_string())),
        Subject::Task(TaskId("t3".to_string())),
        Subject::Question(QuestionId("q1".to_string())),
        Subject::Decision(DecisionId("d1".to_string())),
        Subject::View("a".to_string()),
        Subject::View("r".to_string()),
        Subject::View("n".to_string()),
        Subject::View("m".to_string()),
        Subject::Activity(ActivityId(7)),
        Subject::Settings,
        Subject::Conversation(conv()),
        Subject::Conversation(conv()),
    ];
    let count = refusals.len();
    let events = refusals
        .into_iter()
        .map(|subject| Event::Refused {
            subject,
            message: "No.".to_string(),
        })
        .collect();
    assert_eq!(count, 13);
    assert!(
        apply_all(&mut model, events).is_empty(),
        "refusals are silent"
    );

    assert!(!model.activities.items()[0].cancel_requested);
    let setup = &model.setup;
    assert!(!setup.loading && !setup.saving);
    assert!(
        !setup.providers.is_empty(),
        "only their own outcome ends them"
    );
    assert!(!setup.initializing_state && !setup.initializing_git);
    assert!(setup.state_refused);
    let conversation = &model.conversation;
    assert!(!conversation.opening && !conversation.stopping);
    assert!(conversation.answering.is_empty() && conversation.changing.is_empty());
    assert!(conversation.outgoing.is_empty());
    assert_eq!(
        conversation.returned,
        ["hi"],
        "the second refusal returns it"
    );
    let tasks = &model.tasks;
    assert!(tasks.answering.is_empty() && tasks.cancelling.is_empty());
    assert!(tasks.acting.is_empty());
    assert_eq!(
        tasks.diffs.get(&t1),
        Some(&DiffState::Failed("No.".to_string()))
    );
    assert!(model.workspace.pending.is_empty());

    // Trying again drops each refusal.
    for command in every_command() {
        model.sent(&command);
    }
    assert_eq!(model.setup.refusal, None);
    assert_eq!(model.conversation.refusal, None);
    assert!(model.conversation.answer_refusals.is_empty());
    assert!(model.conversation.change_refusals.is_empty());
    assert!(model.tasks.refusals.is_empty());
    assert!(model.workspace.refusals.is_empty());
    assert_eq!(model.activities.items()[0].cancel_refusal, None);
}

#[test]
fn the_project_config_is_kept_as_the_worker_sends_it() {
    let mut model = Model::default();
    assert_eq!(model.project_config, None);
    let manifest = ProjectManifest::named("demo");
    apply_all(
        &mut model,
        vec![Event::ProjectConfig(Some(manifest.clone()))],
    );
    assert_eq!(model.project_config, Some(manifest));
    apply_all(&mut model, vec![Event::ProjectConfig(None)]);
    assert_eq!(model.project_config, None);
}

#[test]
fn project_state_ready_asks_for_a_fresh_summary() {
    let mut model = Model::default();
    apply_all(&mut model, vec![Event::ProjectStateReady]);
    assert_eq!(model.take_follow_ups(), [Command::LoadSummary]);
    assert!(model.take_follow_ups().is_empty());
}

#[test]
fn a_stopped_worker_keeps_a_summary_it_already_read() {
    let mut model = Model::default();
    apply_all(&mut model, vec![Event::SummaryLoaded(Ok(summary()))]);
    model.send_failed();
    assert_eq!(model.summary, SummaryState::Loaded(summary()));
}

#[test]
fn task_cues_follow_the_record() {
    let mut model = Model::default();
    let mut done = task("t1", "Toggle", TaskStatus::Succeeded);
    let cues = apply_all(&mut model, vec![Event::TaskUpdated(Box::new(done.clone()))]);
    assert_eq!(cues, [Cue::Done]);
    done.disposition = TaskDisposition::Landed;
    let cues = apply_all(&mut model, vec![Event::TaskUpdated(Box::new(done))]);
    assert!(cues.is_empty(), "landing is silent");
    let landed = vec![crate::tests::fixtures::land_record("t1", 5, &["a.js"])];
    assert!(apply_all(&mut model, vec![Event::History(landed.clone())]).is_empty());
    assert_eq!(model.tasks.history, landed);
    assert_eq!(
        model.tasks.landing(&TaskId("t1".to_string())),
        landed.first()
    );
    assert_eq!(model.tasks.landing(&TaskId("t9".to_string())), None);
    let failed = Event::Diff {
        task: TaskId("t1".to_string()),
        diff: Err("no branch".to_string()),
    };
    assert!(apply_all(&mut model, vec![failed]).is_empty());
    let broke = task(
        "t2",
        "Break",
        TaskStatus::Failed {
            message: "x".to_string(),
        },
    );
    let cues = apply_all(&mut model, vec![Event::TaskUpdated(Box::new(broke))]);
    assert_eq!(cues, [Cue::Error]);
}

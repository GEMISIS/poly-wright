use std::path::PathBuf;

use polywright_core::decision::AutonomyLevel;
use polywright_core::setup::{ProviderPreference, SpecialistStanding};

use super::*;
use crate::fakes::{ClosedPipe, FakeService, Step, bare_report, ready_report};

fn project() -> Project {
    Project {
        root: PathBuf::from("/work/todo-web"),
        name: "todo-web".to_string(),
    }
}

/// A service that answers CheckSetup with `report`, and Leviath keeping no
/// blueprints.
fn answering(report: SetupReport) -> FakeService {
    answering_agents(report, Err("Update Leviath".to_string()))
}

/// A service that answers CheckSetup with `report`, and CheckAgentBlueprints
/// with `rows`.
fn answering_agents(report: SetupReport, rows: Result<Vec<AgentBlueprint>, String>) -> FakeService {
    FakeService::new(
        move |command| match command {
            Command::CheckSetup => vec![Event::Setup(report.clone())],
            // The answer to an install, which nobody asked for, comes first.
            Command::CheckAgentBlueprints => vec![
                Event::AgentBlueprints {
                    rows: Ok(Vec::new()),
                    installed: Some("polywright-coder".to_string()),
                },
                Event::AgentBlueprints {
                    rows: rows.clone(),
                    installed: None,
                },
            ],
            _ => Vec::new(),
        },
        Vec::new(),
    )
}

fn blueprint(agent: &str, state: BlueprintState, kept: bool) -> AgentBlueprint {
    AgentBlueprint {
        name: format!("polywright-{}", agent.to_lowercase()),
        agent: agent.to_string(),
        state,
        kept,
        installed_version: None,
        installed_digest: None,
        changes: Vec::new(),
    }
}

fn standing() -> Vec<AgentBlueprint> {
    vec![
        blueprint("Coder", BlueprintState::Modified, true),
        blueprint("Designer", BlueprintState::Current, false),
        blueprint("Tester", BlueprintState::Outdated, false),
        blueprint("Writer", BlueprintState::Missing, false),
        blueprint("Scout", BlueprintState::Foreign, false),
    ]
}

#[test]
fn setup_says_each_agent_that_is_not_current() {
    let service = answering_agents(ready_report(), Ok(standing()));
    let outcome = run_on(&service, false);
    outcome.result.unwrap();
    assert!(
        outcome.out.ends_with(
            "  Autonomy: Balanced (your default)\n  Agent:    Coder: changed outside PolyWright \
             (kept)\n  Agent:    Tester: update available\n  Agent:    Scout: not installed by \
             PolyWright\n"
        ),
        "{}",
        outcome.out
    );
    assert!(!outcome.out.contains("Designer") && !outcome.out.contains("Writer"));
}

#[test]
fn the_json_report_lists_where_each_agent_stands_when_leviath_says() {
    let outcome = run_on(&answering_agents(bare_report(), Ok(standing())), true);
    outcome.result.unwrap();
    let value: serde_json::Value = serde_json::from_str(&outcome.out).unwrap();
    assert_eq!(value["agents"].as_array().unwrap().len(), 5);
    assert_eq!(
        value["agents"][0],
        serde_json::json!({"name": "polywright-coder", "state": "modified", "kept": true})
    );
    assert_eq!(value["agents"][3]["state"], "missing");
}

struct Outcome {
    result: anyhow::Result<()>,
    out: String,
    err: String,
}

fn run_on(service: &FakeService, json: bool) -> Outcome {
    let link = service.link();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let result = run(
        &project(),
        json,
        &link,
        &|| service.wait(),
        &mut out,
        &mut err,
    );
    Outcome {
        result,
        out: String::from_utf8(out).unwrap(),
        err: String::from_utf8(err).unwrap(),
    }
}

#[test]
fn the_human_report_says_what_is_ready() {
    let outcome = run_on(&answering(ready_report()), false);
    outcome.result.unwrap();
    let root = PathBuf::from("/work/todo-web");
    assert_eq!(
        outcome.out,
        format!(
            "todo-web\n  path:     {}\n  Models:   connected\n  \
             Leviath:  ready (lev 0.6.4)\n  Model:    openai/gpt-4.1\n  Git:      a git \
             repository\n  State:    kept in .polywright/\n  Autonomy: Balanced (your \
             default)\n",
            root.display()
        )
    );
    assert_eq!(outcome.err, "");
}

fn row(id: &str, name: &str, state: ProviderCredential) -> ProviderReport {
    ProviderReport {
        id: id.to_string(),
        name: name.to_string(),
        auth: polywright_core::capability::ProviderAuth::ApiKey,
        state,
        is_default: false,
        is_ready_for_specialists: false,
    }
}

fn left_out(provider: &str, preference: &[&str]) -> SpecialistStanding {
    SpecialistStanding {
        provider: provider.to_string(),
        name: provider.to_string(),
        standing: ProviderPreference::LeftOut {
            preference: preference.iter().map(ToString::to_string).collect(),
        },
    }
}

#[test]
fn the_human_report_has_a_line_per_shown_provider() {
    let report = SetupReport {
        providers: vec![
            ProviderReport {
                is_default: true,
                ..row(
                    "openrouter",
                    "OpenRouter",
                    ProviderCredential::Key {
                        origin: KeyOrigin::LeviathFile,
                    },
                )
            },
            row(
                "codex",
                "ChatGPT (OpenAI)",
                ProviderCredential::Grant {
                    account: Some("me@example.com".to_string()),
                    plan: Some("plus".to_string()),
                },
            ),
            row(
                "acme",
                "Acme",
                ProviderCredential::Grant {
                    account: None,
                    plan: None,
                },
            ),
            ProviderReport {
                is_ready_for_specialists: true,
                ..row(
                    "beta",
                    "Beta",
                    ProviderCredential::Missing {
                        detail: "none".to_string(),
                    },
                )
            },
            row(
                "gamma",
                "Gamma",
                ProviderCredential::StoreUnavailable {
                    detail: "locked".to_string(),
                },
            ),
        ],
        specialists: vec![
            left_out("openrouter", &["anthropic", "openai"]),
            left_out("acme", &[]),
        ],
        ..ready_report()
    };
    let outcome = run_on(&answering(report), false);
    outcome.result.unwrap();
    assert!(
        outcome.out.contains(
            "  Leviath:  ready (lev 0.6.4)\n  Provider: OpenRouter, connected (key in Leviath's \
             credentials file); the Project Agent runs on it; specialists can't use it yet; \
             Leviath sends them to anthropic, openai (the window can add it after them)\n  \
             Provider: ChatGPT (OpenAI), signed in as me@example.com (plus)\n  Provider: Acme, \
             signed in; specialists can't use it yet (the window can add it)\n  Provider: \
             Beta, not connected; specialists can use it\n  Provider: Gamma, unknown: the \
             credential store didn't answer (locked)\n  Model:"
        ),
        "{}",
        outcome.out
    );
    assert!(!outcome.out.contains("Meta"));
}

#[test]
fn the_json_report_has_the_documented_fields() {
    let outcome = run_on(&answering(bare_report()), true);
    outcome.result.unwrap();
    assert!(outcome.out.ends_with("}\n"), "{}", outcome.out);
    let value: serde_json::Value = serde_json::from_str(&outcome.out).unwrap();
    assert_eq!(
        value,
        serde_json::json!({
            "name": "todo-web",
            "root": PathBuf::from("/work/todo-web").to_string_lossy(),
            "backend": { "state": "not_installed", "hint": "install Leviath" },
            "project_state": false,
            "git_repo": false,
            "show_version_control": true,
            "autonomy": "balanced",
            "autonomy_from_project": false,
            "default_autonomy": "balanced",
            "run_without_asking": false,
            "panel_storage": "committed",
            "commit_landed": false,
            "connected": false,
            "providers": [],
            "default_provider": "openrouter",
            "specialists": [],
            "polywright_version": env!("CARGO_PKG_VERSION"),
        })
    );
}

#[test]
fn the_json_report_carries_a_git_note_and_the_project_level() {
    let mut report = bare_report();
    report.git_note = Some("inside the repository at /work".to_string());
    report.autonomy = AutonomyLevel::Autonomous;
    report.autonomy_from_project = true;
    let value: serde_json::Value =
        serde_json::from_str(&render_json(&project(), &report, None)).unwrap();
    assert_eq!(value["git_note"], "inside the repository at /work");
    assert_eq!(value["autonomy"], "autonomous");
    assert_eq!(value["autonomy_from_project"], true);
}

/// A service that answers CheckSetup at once with Leviath not checked yet,
/// then, at the next wait, with `checked`.
fn checking(checked: SetupReport) -> FakeService {
    let mut quick = checked.clone();
    quick.backend = BackendStatus::Unknown;
    FakeService::new(
        move |command| match command {
            Command::CheckSetup => vec![Event::Setup(quick.clone())],
            Command::CheckAgentBlueprints => vec![Event::AgentBlueprints {
                rows: Err("Update Leviath".to_string()),
                installed: None,
            }],
            _ => Vec::new(),
        },
        vec![Step::Emit(vec![Event::Setup(checked)])],
    )
}

#[test]
fn setup_waits_for_the_report_with_leviath_checked() {
    let service = checking(ready_report());
    let outcome = run_on(&service, false);
    outcome.result.unwrap();
    assert!(
        outcome.out.contains("  Leviath:  ready (lev 0.6.4)\n"),
        "{}",
        outcome.out
    );
    assert_eq!(service.waits.get(), 3);
}

#[test]
fn a_second_report_ends_the_wait_even_if_leviath_is_still_unknown() {
    let mut unknown = ready_report();
    unknown.backend = BackendStatus::Unknown;
    let outcome = run_on(&checking(unknown), false);
    outcome.result.unwrap();
    assert!(
        outcome.out.contains("  Leviath:  checking...\n"),
        "{}",
        outcome.out
    );
}

#[test]
fn a_settings_wait_takes_the_first_report_and_ends_on_a_refusal() {
    // After a settings command, the first report is the answer, checked or
    // not: storing a key never checks Leviath again.
    let service = checking(ready_report());
    let link = service.link();
    headless::send(&link, Command::CheckSetup).unwrap();
    let report = await_setup(&link, &|| service.wait(), &mut Vec::new()).unwrap();
    assert_eq!(report.backend, BackendStatus::Unknown);

    // A refused settings command ends the wait with its message; a refusal
    // about anything else is not this wait's business.
    let service = FakeService::silent(vec![Step::Emit(vec![
        Event::Refused {
            subject: Subject::Activity(polywright_core::ActivityId(7)),
            message: "no such activity".to_string(),
        },
        Event::Refused {
            subject: Subject::Settings,
            message: "the OS credential store is locked".to_string(),
        },
    ])]);
    let link = service.link();
    let err = await_setup(&link, &|| service.wait(), &mut Vec::new()).unwrap_err();
    assert_eq!(err.to_string(), "the OS credential store is locked");
}

#[test]
fn notices_before_the_report_go_to_stderr() {
    let service = answering(ready_report());
    let link = service.link();
    service.emit(Event::Notice {
        level: NoticeLevel::Warning,
        text: "settings.toml is not valid; using the defaults".to_string(),
    });
    service.emit(Event::Notice {
        level: NoticeLevel::Info,
        text: "checking Leviath".to_string(),
    });
    service.emit(Event::ProjectStateReady);
    service.emit(Event::Setup(ready_report()));
    let mut err = Vec::new();
    let report = await_setup(&link, &|| service.wait(), &mut err);
    assert_eq!(report.unwrap(), ready_report());
    assert_eq!(
        String::from_utf8(err).unwrap(),
        "warning: settings.toml is not valid; using the defaults\nnote: checking Leviath\n"
    );
}

#[test]
fn an_error_notice_fails_the_wait() {
    let service = FakeService::silent(vec![Step::Emit(vec![Event::Notice {
        level: NoticeLevel::Error,
        text: "the keychain is locked".to_string(),
    }])]);
    let outcome = run_on(&service, false);
    assert_eq!(
        outcome.result.unwrap_err().to_string(),
        "the keychain is locked"
    );
    assert_eq!(outcome.out, "");
}

#[test]
fn a_notice_that_cannot_be_written_fails_the_wait() {
    let service = FakeService::silent(Vec::new());
    let link = service.link();
    service.emit(Event::Notice {
        level: NoticeLevel::Info,
        text: "hello".to_string(),
    });
    let err = await_setup(&link, &|| service.wait(), &mut ClosedPipe).unwrap_err();
    assert_eq!(
        format!("{err:#}"),
        "could not write the output: broken pipe"
    );
}

#[test]
fn a_stopped_service_fails_before_and_after_the_request() {
    let service = FakeService::silent(Vec::new());
    let link = service.link();
    service.stop();
    let err = run(
        &project(),
        false,
        &link,
        &|| service.wait(),
        &mut Vec::new(),
        &mut Vec::new(),
    );
    assert_eq!(err.unwrap_err().to_string(), headless::SERVICE_STOPPED);

    let outcome = run_on(&FakeService::silent(vec![Step::Stop]), false);
    assert_eq!(
        outcome.result.unwrap_err().to_string(),
        headless::SERVICE_STOPPED
    );
}

#[test]
fn a_service_that_stops_before_or_while_the_agents_are_read_fails_the_command() {
    // Stopped while the agents are awaited.
    let report = ready_report();
    let service = FakeService::new(
        move |command| match command {
            Command::CheckSetup => vec![Event::Setup(report.clone())],
            _ => Vec::new(),
        },
        vec![Step::Stop],
    );
    let outcome = run_on(&service, false);
    assert_eq!(
        outcome.result.unwrap_err().to_string(),
        headless::SERVICE_STOPPED
    );
    // Stopped right after the report, so the agents cannot even be asked.
    let service = answering(ready_report());
    let link = service.link();
    let err = run(
        &project(),
        false,
        &link,
        &|| {
            service.wait();
            service.stop();
        },
        &mut Vec::new(),
        &mut Vec::new(),
    );
    assert_eq!(err.unwrap_err().to_string(), headless::SERVICE_STOPPED);
}

#[test]
fn a_closed_stdout_fails_the_command() {
    let service = answering(ready_report());
    let link = service.link();
    let err = run(
        &project(),
        true,
        &link,
        &|| service.wait(),
        &mut ClosedPipe,
        &mut Vec::new(),
    );
    assert_eq!(
        format!("{:#}", err.unwrap_err()),
        "could not write the output: broken pipe"
    );
}

#[test]
fn every_missing_piece_says_what_to_do() {
    let text = lines(&bare_report());
    assert_eq!(
        text,
        "  Models:   not connected; Add an OpenRouter key or sign in with ChatGPT in Settings. \
         Or store a key with `polywright key [--provider ID] < FILE`\n  \
         Leviath:  not installed; install Leviath\n  Model:    chosen by PolyWright\n  \
         Git:      not a git repository; optional: tasks land without it and History \
         undoes each (the window can create one)\n  State:    not kept yet; conversations stay in memory until you agree to \
         .polywright/\n  Autonomy: Balanced (your default)\n"
    );
}

#[test]
fn a_folder_inside_another_repository_says_so() {
    let mut report = bare_report();
    report.git_note = Some("inside the repository at /work".to_string());
    assert!(
        lines(&report).contains(
            "  Git:      not a git repository of its own (inside the repository at /work); \
             optional: tasks land without it and History undoes each (the window can create \
             one)\n"
        ),
        "{}",
        lines(&report)
    );
    // A repository's own root has no note to show.
    let mut root = ready_report();
    root.git_note = Some("ignored".to_string());
    assert!(lines(&root).contains("  Git:      a git repository\n"));
}

#[test]
fn the_autonomy_level_says_where_it_comes_from() {
    let mut report = ready_report();
    report.autonomy = AutonomyLevel::GuideMe;
    report.autonomy_from_project = true;
    assert!(
        lines(&report).ends_with("  Autonomy: Guide me (this project's own level)\n"),
        "{}",
        lines(&report)
    );
    assert_eq!(autonomy_name(AutonomyLevel::Autonomous), "Autonomous");
}

#[test]
fn running_commands_without_asking_is_flagged_only_when_on() {
    let mut report = ready_report();
    assert!(!lines(&report).contains("Commands:"));
    report.run_without_asking = true;
    assert!(
        lines(&report).ends_with(
            "  Commands: run without asking (risky: a mistaken command runs too; turn it off \
             in Settings > Decisions & autonomy)\n"
        ),
        "{}",
        lines(&report)
    );
}

#[test]
fn every_key_origin_and_backend_state_has_words() {
    assert_eq!(
        origin_text(&KeyOrigin::LeviathFile),
        "Leviath's credentials file"
    );
    assert_eq!(
        origin_text(&KeyOrigin::PolyWrightKeychain),
        "PolyWright's keychain item"
    );
    assert_eq!(
        origin_text(&KeyOrigin::Environment("OPENROUTER_API_KEY".to_string())),
        "the environment variable OPENROUTER_API_KEY"
    );
    assert_eq!(backend_text(&BackendStatus::Unknown), "checking...");
    assert_eq!(
        backend_text(&BackendStatus::NeedsAttention {
            problem: "the daemon is a different build".to_string(),
            remedy: "restart it with this lev".to_string(),
        }),
        "needs attention: the daemon is a different build; restart it with this lev"
    );
    assert_eq!(
        backend_text(&BackendStatus::NeedsProvider {
            problem: "No provider is connected.".to_string(),
            remedy: "Add an OpenRouter key in Settings.".to_string(),
        }),
        "needs a provider: No provider is connected. Add an OpenRouter key in Settings."
    );
}

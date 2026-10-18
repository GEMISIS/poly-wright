use std::path::PathBuf;

use super::*;
use crate::fakes::{ClosedPipe, FakeService, Step, bare_report, ready_report};

fn project() -> Project {
    Project {
        root: PathBuf::from("/work/todo-web"),
        name: "todo-web".to_string(),
    }
}

/// A service that answers LoadSetup with `report`.
fn answering(report: SetupReport) -> FakeService {
    FakeService::new(
        move |command| match command {
            Command::LoadSetup => vec![Event::Setup(report.clone())],
            _ => Vec::new(),
        },
        Vec::new(),
    )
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
            "todo-web\n  path:     {}\n  API key:  found in Leviath's keychain item\n  \
             Leviath:  ready (lev 0.6.4)\n  Model:    muse-spark-1.3\n  Git:      a git \
             repository\n  State:    kept in .polywright/\n",
            root.display()
        )
    );
    assert_eq!(outcome.err, "");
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
            "credentials": {
                "source": "leviath",
                "found": null,
                "detail": "Leviath has no Meta key.",
            },
            "backend": { "state": "not_installed", "hint": "install Leviath" },
            "model": "muse-spark-1.3",
            "project_state": false,
            "git_repo": false,
            "polywright_version": env!("CARGO_PKG_VERSION"),
        })
    );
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
        "  API key:  missing (PolyWright shares Leviath's key); store one with \
         `polywright key [--share] < FILE`\n            Leviath has no Meta key.\n  \
         Leviath:  not installed; install Leviath\n  Model:    muse-spark-1.3\n  \
         Git:      not a git repository; specialist tasks need one (the window can create \
         it)\n  State:    not kept yet; conversations stay in memory until you agree to \
         .polywright/\n"
    );
}

#[test]
fn every_key_origin_source_and_backend_state_has_words() {
    assert_eq!(
        origin_text(&KeyOrigin::PolyWrightKeychain),
        "PolyWright's keychain item"
    );
    assert_eq!(
        origin_text(&KeyOrigin::Environment("META_AI_API_KEY".to_string())),
        "the environment variable META_AI_API_KEY"
    );
    assert_eq!(
        source_text(CredentialSource::PolyWright),
        "PolyWright uses its own key"
    );
    assert_eq!(backend_text(&BackendStatus::Unknown), "not checked yet");
    assert_eq!(
        backend_text(&BackendStatus::NeedsAttention {
            problem: "the daemon is a different build".to_string(),
            remedy: "restart it with this lev".to_string(),
        }),
        "needs attention: the daemon is a different build; restart it with this lev"
    );
}

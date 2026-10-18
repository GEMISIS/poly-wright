use polywright_core::Event;
use polywright_core::setup::{KeyOrigin, SetupReport};
use polywright_core::worker::NoticeLevel;

use super::*;
use crate::fakes::{ClosedPipe, FakeService, Step, ready_report};

fn secret() -> Secret {
    Secret::new("sk-test".to_string())
}

/// A report after storing, with the key found at `found`. Storing never
/// checks Leviath, so its status is still unknown.
fn report(found: Option<KeyOrigin>) -> SetupReport {
    let mut report = ready_report();
    report.backend = polywright_core::setup::BackendStatus::Unknown;
    report.credentials.found = found;
    report.credentials.detail = "Leviath reads keychain items only with credential_store = \
                                 \"keychain\"."
        .to_string();
    report
}

/// A service that answers every settings command with a Setup refresh in
/// which the key is found at `found`.
fn refreshing(found: Option<KeyOrigin>) -> FakeService {
    FakeService::new(
        move |command| match command {
            Command::StoreApiKey { .. } | Command::SetCredentialSource(_) => {
                vec![Event::Setup(report(found.clone()))]
            }
            _ => Vec::new(),
        },
        Vec::new(),
    )
}

struct Outcome {
    result: anyhow::Result<()>,
    out: String,
}

fn store(service: &FakeService, share: bool) -> Outcome {
    let link = service.link();
    let mut out = Vec::new();
    let result = run(
        secret(),
        share,
        &link,
        &|| service.wait(),
        &mut out,
        &mut Vec::new(),
    );
    Outcome {
        result,
        out: String::from_utf8(out).unwrap(),
    }
}

fn usage(result: anyhow::Result<Secret>) -> UsageError {
    result
        .unwrap_err()
        .downcast::<UsageError>()
        .expect("a usage error")
}

#[test]
fn the_key_is_one_word_from_stdin() {
    let key = read_key(&mut &b"  sk-test \n"[..], false).unwrap();
    assert_eq!(key, secret());
}

#[test]
fn a_terminal_an_empty_input_and_extra_words_are_usage_errors() {
    assert_eq!(
        usage(read_key(&mut &b"sk-test"[..], true)),
        UsageError(NOT_FROM_A_TERMINAL.to_string())
    );
    for input in [&b""[..], b" \n", b"sk-one sk-two\n"] {
        assert_eq!(
            usage(read_key(&mut &input[..], false)),
            UsageError(KEY_USAGE.to_string())
        );
    }
}

#[test]
fn unreadable_stdin_is_a_failure_not_a_usage_error() {
    let err = read_key(&mut &b"\xff\xfe"[..], false).unwrap_err();
    assert!(err.downcast_ref::<UsageError>().is_none());
    assert!(
        format!("{err:#}").starts_with("could not read the API key from stdin: "),
        "{err:#}"
    );
}

#[test]
fn a_shared_key_is_stored_once_and_reported() {
    let service = refreshing(Some(KeyOrigin::LeviathKeychain));
    let outcome = store(&service, true);
    outcome.result.unwrap();
    assert_eq!(
        *service.commands.borrow(),
        [Command::StoreApiKey {
            key: secret(),
            share_with_leviath: true,
        }]
    );
    assert_eq!(
        outcome.out,
        "Stored the API key for PolyWright and in Leviath's keychain item. Leviath reads that \
         item only when its config sets credential_store = \"keychain\".\n\
         PolyWright finds a key in Leviath's keychain item.\n\
         Leviath reads keychain items only with credential_store = \"keychain\".\n"
    );
}

#[test]
fn an_unshared_key_switches_polywright_to_its_own_key() {
    let service = refreshing(Some(KeyOrigin::PolyWrightKeychain));
    let outcome = store(&service, false);
    outcome.result.unwrap();
    assert_eq!(
        *service.commands.borrow(),
        [
            Command::StoreApiKey {
                key: secret(),
                share_with_leviath: false,
            },
            Command::SetCredentialSource(CredentialSource::PolyWright),
        ]
    );
    assert!(
        outcome.out.starts_with(
            "Stored the API key for PolyWright only, and switched PolyWright to reading its own \
             key.\nPolyWright finds a key in PolyWright's keychain item.\n"
        ),
        "{}",
        outcome.out
    );
}

#[test]
fn a_key_that_is_still_not_found_fails() {
    let outcome = store(&refreshing(None), true);
    assert_eq!(
        outcome.result.unwrap_err().to_string(),
        "the key was stored, but PolyWright still finds none: Leviath reads keychain items \
         only with credential_store = \"keychain\"."
    );
    assert_eq!(outcome.out, "");
}

#[test]
fn a_refused_store_fails_with_the_service_notice() {
    let service = FakeService::silent(vec![Step::Emit(vec![Event::Notice {
        level: NoticeLevel::Error,
        text: "the OS credential store is unavailable: locked".to_string(),
    }])]);
    let outcome = store(&service, true);
    assert_eq!(
        outcome.result.unwrap_err().to_string(),
        "the OS credential store is unavailable: locked"
    );
}

#[test]
fn a_refused_source_switch_fails_with_the_service_notice() {
    let service = FakeService::new(
        |command| match command {
            Command::StoreApiKey { .. } => vec![Event::Setup(report(None))],
            _ => vec![Event::Notice {
                level: NoticeLevel::Error,
                text: "settings.toml is read-only".to_string(),
            }],
        },
        Vec::new(),
    );
    let outcome = store(&service, false);
    assert_eq!(
        outcome.result.unwrap_err().to_string(),
        "settings.toml is read-only"
    );
}

#[test]
fn a_service_that_stops_fails_at_either_step() {
    let service = FakeService::silent(Vec::new());
    let link = service.link();
    service.stop();
    let err = run(
        secret(),
        true,
        &link,
        &|| service.wait(),
        &mut Vec::new(),
        &mut Vec::new(),
    );
    assert_eq!(err.unwrap_err().to_string(), headless::SERVICE_STOPPED);

    // Stops right after storing, before the source can be switched.
    let service = FakeService::silent(Vec::new());
    let link = service.link();
    let wait = || {
        service.emit(Event::Setup(report(None)));
        service.stop();
    };
    let err = run(
        secret(),
        false,
        &link,
        &wait,
        &mut Vec::new(),
        &mut Vec::new(),
    );
    assert_eq!(err.unwrap_err().to_string(), headless::SERVICE_STOPPED);
}

#[test]
fn a_closed_stdout_fails_the_command() {
    let service = refreshing(Some(KeyOrigin::LeviathKeychain));
    let link = service.link();
    let err = run(
        secret(),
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
fn the_report_skips_an_empty_detail() {
    let mut status =
        report(Some(KeyOrigin::Environment("META_AI_API_KEY".to_string()))).credentials;
    status.detail.clear();
    assert_eq!(
        stored_text(true, &status).unwrap(),
        "Stored the API key for PolyWright and in Leviath's keychain item. Leviath reads that \
         item only when its config sets credential_store = \"keychain\".\n\
         PolyWright finds a key in the environment variable META_AI_API_KEY.\n"
    );
}

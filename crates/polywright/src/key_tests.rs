use polywright_core::Event;
use polywright_core::capability::ProviderAuth;
use polywright_core::providers;
use polywright_core::setup::{BackendStatus, KeyOrigin, ProviderReport, SetupReport};
use polywright_core::worker::NoticeLevel;

use super::*;
use crate::fakes::{ClosedPipe, FakeService, Step, ready_report};

fn secret() -> Secret {
    Secret::new("sk-or-0123456789".to_string())
}

fn openrouter() -> &'static ProviderEntry {
    providers::entry("openrouter").unwrap()
}

/// A report after storing, with OpenRouter's row at `state` and Leviath not
/// checked.
fn report(state: ProviderCredential) -> SetupReport {
    let mut report = ready_report();
    report.backend = BackendStatus::Unknown;
    report.providers = vec![ProviderReport {
        id: "openrouter".to_string(),
        name: "OpenRouter".to_string(),
        auth: ProviderAuth::ApiKey,
        state,
        is_default: true,
        is_ready_for_specialists: false,
    }];
    report
}

fn found(origin: KeyOrigin) -> ProviderCredential {
    ProviderCredential::Key { origin }
}

/// A service that answers the check with the ready report, and the store
/// with a Setup refresh in which the key is at `state` and Leviath at
/// `backend`.
fn refreshing_with(state: ProviderCredential, backend: BackendStatus) -> FakeService {
    FakeService::new(
        move |command| match command {
            Command::StoreProviderKey { .. } => {
                let mut stored = report(state.clone());
                stored.backend = backend.clone();
                vec![Event::Setup(stored)]
            }
            _ => Vec::new(),
        },
        Vec::new(),
    )
}

/// [`refreshing_with`], Leviath ready.
fn refreshing(state: ProviderCredential) -> FakeService {
    refreshing_with(
        state,
        BackendStatus::Ready {
            version: "lev 0.6.4".to_string(),
        },
    )
}

struct Outcome {
    result: anyhow::Result<()>,
    out: String,
}

fn store(service: &FakeService) -> Outcome {
    let link = service.link();
    let mut out = Vec::new();
    let result = run(
        secret(),
        openrouter(),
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
    let key = read_key(&mut &b"  sk-or-0123456789 \n"[..], false).unwrap();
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
fn only_a_shown_provider_takes_a_key() {
    assert_eq!(provider("openrouter").unwrap().id, "openrouter");
    for hidden in ["meta", "nobody"] {
        let err = provider(hidden).unwrap_err();
        assert_eq!(
            err.downcast::<UsageError>().unwrap(),
            UsageError(provider_commands::UNKNOWN_PROVIDER.to_string())
        );
    }
}

#[test]
fn a_key_is_stored_once_for_its_provider_and_reported() {
    let service = refreshing(found(KeyOrigin::LeviathFile));
    let outcome = store(&service);
    outcome.result.unwrap();
    assert_eq!(
        *service.commands.borrow(),
        [Command::StoreProviderKey {
            provider: "openrouter".to_string(),
            key: secret(),
        }],
        "the service checks Leviath itself; nothing else is asked"
    );
    assert_eq!(
        outcome.out,
        "Stored the OpenRouter key in Leviath; specialists can use it.\n"
    );
    assert!(!outcome.out.contains("sk-or"), "the key is never printed");
}

#[test]
fn a_key_that_is_still_not_found_fails() {
    let missing = ProviderCredential::Missing {
        detail: "nothing there".to_string(),
    };
    let outcome = store(&refreshing(missing));
    assert_eq!(
        outcome.result.unwrap_err().to_string(),
        "the key was stored, but PolyWright still finds none: nothing there"
    );
    assert_eq!(outcome.out, "");
    let locked = ProviderCredential::StoreUnavailable {
        detail: "locked".to_string(),
    };
    assert!(
        store(&refreshing(locked))
            .result
            .unwrap_err()
            .to_string()
            .ends_with(": locked")
    );
}

#[test]
fn a_report_without_the_providers_key_fails() {
    let grant = ProviderCredential::Grant {
        account: None,
        plan: None,
    };
    let none = "the key was stored, but PolyWright still finds none";
    assert_eq!(
        stored_text(openrouter(), &report(grant))
            .unwrap_err()
            .to_string(),
        none
    );
    assert_eq!(
        stored_text(openrouter(), &ready_report())
            .unwrap_err()
            .to_string(),
        none
    );
}

#[test]
fn a_refused_store_fails_with_the_service_notice() {
    let service = FakeService::silent(vec![Step::Emit(vec![Event::Notice {
        level: NoticeLevel::Error,
        text: "the OS credential store is unavailable: locked".to_string(),
    }])]);
    let outcome = store(&service);
    assert_eq!(
        outcome.result.unwrap_err().to_string(),
        "the OS credential store is unavailable: locked"
    );
}

#[test]
fn a_service_that_stops_fails() {
    let service = FakeService::silent(Vec::new());
    let link = service.link();
    service.stop();
    let err = run(
        secret(),
        openrouter(),
        &link,
        &|| service.wait(),
        &mut Vec::new(),
        &mut Vec::new(),
    );
    assert_eq!(err.unwrap_err().to_string(), headless::SERVICE_STOPPED);
}

#[test]
fn a_closed_stdout_fails_the_command() {
    let service = refreshing(found(KeyOrigin::LeviathKeychain));
    let link = service.link();
    let err = run(
        secret(),
        openrouter(),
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
fn a_key_kept_by_polywright_says_why_leviath_did_not_take_it() {
    let own = || found(KeyOrigin::PolyWrightKeychain);
    let said = |backend: BackendStatus| {
        let outcome = store(&refreshing_with(own(), backend));
        outcome.result.unwrap();
        outcome.out
    };
    assert_eq!(
        said(BackendStatus::NotInstalled {
            hint: "install it".to_string()
        }),
        "Stored the OpenRouter key in PolyWright's own storage; Leviath is not installed.\n"
    );
    assert_eq!(
        said(BackendStatus::NeedsAttention {
            problem: "the daemon is another build".to_string(),
            remedy: "restart it".to_string(),
        }),
        "Stored the OpenRouter key in PolyWright's own storage; Leviath could not be started: \
         the daemon is another build.\n"
    );
    assert!(
        said(BackendStatus::Ready {
            version: "lev 1.0.0".to_string()
        })
        .ends_with("Leviath didn't take it, so specialists can't use it yet.\n")
    );
    assert!(said(BackendStatus::Unknown).ends_with("Leviath could not be checked.\n"));
    let env = store(&refreshing(found(KeyOrigin::Environment(
        "OPENROUTER_API_KEY".to_string(),
    ))));
    assert_eq!(
        env.out,
        "Stored the OpenRouter key.\nPolyWright finds it in the environment variable \
         OPENROUTER_API_KEY.\n"
    );
}

fn forgetting(events: Vec<Event>) -> FakeService {
    FakeService::new(
        move |command| match command {
            Command::ForgetKey(_) => events.clone(),
            _ => Vec::new(),
        },
        Vec::new(),
    )
}

fn forget_with(service: &FakeService) -> (anyhow::Result<()>, String, String) {
    let link = service.link();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let result = forget(openrouter(), &link, &|| service.wait(), &mut out, &mut err);
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
    (result, text(out), text(err))
}

fn done(note: Option<&str>) -> Event {
    Event::ProviderDone {
        provider: "openrouter".to_string(),
        note: note.map(str::to_string),
    }
}

#[test]
fn forgetting_a_key_says_what_came_of_it() {
    let gone = ProviderCredential::Missing {
        detail: "none".to_string(),
    };
    let kept = provider_commands::leviath_keeps_key(openrouter());
    let service = forgetting(vec![
        Event::Notice {
            level: NoticeLevel::Info,
            text: "Leviath was checked".to_string(),
        },
        Event::Notice {
            level: NoticeLevel::Warning,
            text: kept.clone(),
        },
        // Another provider's answer is not this one's.
        Event::ProviderDone {
            provider: "codex".to_string(),
            note: None,
        },
        Event::Setup(report(gone.clone())),
        done(Some(&kept)),
    ]);
    let (result, out, err) = forget_with(&service);
    result.unwrap();
    assert_eq!(
        *service.commands.borrow(),
        [Command::ForgetKey("openrouter".to_string())]
    );
    assert_eq!(
        out,
        format!("Removed PolyWright's copy of the OpenRouter key. {kept}\n")
    );
    assert_eq!(
        err, "note: Leviath was checked\n",
        "the warning is said once, in out"
    );
    let env = found(KeyOrigin::Environment("OPENROUTER_API_KEY".to_string()));
    let (_, out, _) = forget_with(&forgetting(vec![Event::Setup(report(env)), done(None)]));
    assert!(out.contains("still set by OPENROUTER_API_KEY"), "{out}");
    let file = found(KeyOrigin::LeviathFile);
    let (_, out, _) = forget_with(&forgetting(vec![Event::Setup(report(file)), done(None)]));
    assert_eq!(
        out,
        "Removed the OpenRouter key from PolyWright, but it is still in Leviath's credentials file.\n"
    );
    let (_, out, _) = forget_with(&forgetting(vec![Event::Setup(report(gone)), done(None)]));
    assert_eq!(
        out,
        "Removed the OpenRouter key from Leviath and PolyWright.\n"
    );
}

#[test]
fn a_forget_whose_service_stops_or_whose_output_closes_fails() {
    let service = FakeService::silent(Vec::new());
    let link = service.link();
    service.stop();
    let stopped = forget(
        openrouter(),
        &link,
        &|| service.wait(),
        &mut Vec::new(),
        &mut Vec::new(),
    );
    assert_eq!(stopped.unwrap_err().to_string(), headless::SERVICE_STOPPED);
    let note = Event::Notice {
        level: NoticeLevel::Info,
        text: "checked".to_string(),
    };
    let service = forgetting(vec![note, done(None)]);
    let link = service.link();
    let closed = forget(
        openrouter(),
        &link,
        &|| service.wait(),
        &mut Vec::new(),
        &mut ClosedPipe,
    );
    assert!(closed.is_err());
    // An answer before any report still says what came of it.
    let (_, out, _) = forget_with(&forgetting(vec![done(None)]));
    assert_eq!(
        out,
        "Removed the OpenRouter key from Leviath and PolyWright.\n"
    );
}

#[test]
fn a_forget_refused_or_failed_is_an_error() {
    let refused = Event::Refused {
        subject: Subject::Provider("openrouter".to_string()),
        message: "Couldn't forget it".to_string(),
    };
    let (result, out, _) = forget_with(&forgetting(vec![refused]));
    assert_eq!(result.unwrap_err().to_string(), "Couldn't forget it");
    assert_eq!(out, "");
    let error = Event::Notice {
        level: NoticeLevel::Error,
        text: "a bug".to_string(),
    };
    let (result, _, _) = forget_with(&forgetting(vec![error]));
    assert_eq!(result.unwrap_err().to_string(), "a bug");
}

#[test]
fn only_a_key_provider_s_key_is_forgotten() {
    assert_eq!(key_provider("openrouter").unwrap().id, "openrouter");
    let err = key_provider("codex").unwrap_err();
    assert!(err.downcast_ref::<UsageError>().is_some());
    assert!(key_provider("meta").is_err());
}

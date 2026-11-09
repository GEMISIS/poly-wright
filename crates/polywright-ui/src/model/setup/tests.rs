use polywright_core::setup::BackendStatus;

use super::*;
use crate::tests::fixtures::{missing_report, ready_report};

#[test]
fn a_report_settles_everything_waiting_on_one() {
    let mut setup = SetupState {
        loading: true,
        saving: true,
        initializing_state: true,
        initializing_git: true,
        ..SetupState::default()
    };
    setup.wait_on("openrouter", ProviderPending::SavingKey);
    setup.loaded(ready_report());
    assert_eq!(setup.report, Some(ready_report()));
    assert!(!setup.loading && !setup.saving && setup.providers.is_empty());
    assert!(!setup.initializing_state && !setup.initializing_git);
}

#[test]
fn project_state_ready_marks_the_report() {
    let mut empty = SetupState {
        initializing_state: true,
        ..SetupState::default()
    };
    empty.state_ready();
    assert_eq!(empty.report, None);
    assert!(!empty.initializing_state);

    let mut setup = SetupState::default();
    setup.loaded(missing_report());
    setup.state_ready();
    assert_eq!(setup.report.map(|report| report.project_state), Some(true));
}

#[test]
fn a_stopped_worker_keeps_the_report_and_drops_the_waiting() {
    let mut setup = SetupState::default();
    setup.loaded(ready_report());
    setup.saving = true;
    setup.worker_stopped();
    assert_eq!(setup.report, Some(ready_report()));
    assert!(!setup.saving);
}

#[test]
fn nothing_is_missing_when_everything_is_ready() {
    assert_eq!(missing(&ready_report()), []);
    let unknown = SetupReport {
        backend: BackendStatus::Unknown,
        ..ready_report()
    };
    assert_eq!(missing(&unknown), []);
}

#[test]
fn everything_missing_is_listed_in_the_order_to_fix_it() {
    let whats: Vec<&str> = missing(&missing_report())
        .iter()
        .map(|item| item.what)
        .collect();
    assert_eq!(
        whats,
        [
            "Connect a model so the Project Agent can talk with you.",
            "Install the task runner so specialists can make changes.",
        ]
    );
    // A folder without git misses nothing: tasks land without it.
    assert!(!missing_report().git_repo);
    assert_eq!(git_detail(&missing_report()), GIT_OPTIONAL);
    let attention = SetupReport {
        backend: BackendStatus::NeedsAttention {
            problem: "Old daemon.".to_string(),
            remedy: "Restart it.".to_string(),
        },
        ..ready_report()
    };
    assert_eq!(
        missing(&attention),
        [Missing {
            what: "The task runner needs attention before specialists can work.",
            detail: "Old daemon. Restart it.".to_string(),
        }]
    );
}

#[test]
fn a_sign_in_waits_for_its_grant_or_a_refusal() {
    use crate::tests::fixtures::{codex_row, openrouter_row, signed_in, stored_key};
    let mut setup = SetupState::default();
    setup.wait_on("codex", ProviderPending::SigningIn);
    setup.wait_on("openrouter", ProviderPending::MakingDefault);
    setup.loaded(ready_report());
    assert_eq!(setup.pending("codex"), Some(ProviderPending::SigningIn));
    assert_eq!(setup.pending("openrouter"), None);
    let granted = SetupReport {
        providers: vec![openrouter_row(stored_key()), codex_row(signed_in())],
        ..ready_report()
    };
    setup.loaded(granted);
    assert_eq!(setup.pending("codex"), None);
    setup.wait_on("codex", ProviderPending::SigningIn);
    setup.refused("Not finished.".to_string());
    assert_eq!(setup.pending("codex"), None);
}

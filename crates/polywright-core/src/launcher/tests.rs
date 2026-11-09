use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

fn counting_repaint() -> (Repaint, Arc<AtomicUsize>) {
    let count = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&count);
    let repaint: Repaint = Arc::new(move || {
        seen.fetch_add(1, Ordering::SeqCst);
    });
    (repaint, count)
}

#[test]
fn drain_returns_nothing_when_idle() {
    let (repaint, _) = counting_repaint();
    let (link, _endpoint) = launcher_channel(repaint);
    assert!(link.drain().is_empty());
}

#[test]
fn commands_reach_the_endpoint_in_order() {
    let (repaint, _) = counting_repaint();
    let (link, endpoint) = launcher_channel(repaint);
    assert!(link.send(LauncherCommand::LoadRecents));
    assert!(link.send(LauncherCommand::ClearRecents));
    assert_eq!(endpoint.try_recv(), Some(LauncherCommand::LoadRecents));
    assert_eq!(endpoint.recv(), Some(LauncherCommand::ClearRecents));
    assert_eq!(endpoint.try_recv(), None);
}

#[test]
fn events_reach_the_link_and_wake_the_ui() {
    let (repaint, wakes) = counting_repaint();
    let (link, endpoint) = launcher_channel(repaint);
    assert!(endpoint.emit(LauncherEvent::Recents(Vec::new())));
    assert!(endpoint.emit(LauncherEvent::FolderPicked {
        purpose: PickPurpose::OpenProject,
        path: None,
    }));
    assert_eq!(wakes.load(Ordering::SeqCst), 2);
    assert_eq!(
        link.drain(),
        [
            LauncherEvent::Recents(Vec::new()),
            LauncherEvent::FolderPicked {
                purpose: PickPurpose::OpenProject,
                path: None,
            },
        ]
    );
    assert!(link.drain().is_empty());
}

#[test]
fn sending_to_a_stopped_launcher_reports_it() {
    let (repaint, _) = counting_repaint();
    let (link, endpoint) = launcher_channel(repaint);
    drop(endpoint);
    assert!(!link.send(LauncherCommand::LoadRecents));
}

#[test]
fn an_endpoint_whose_link_is_gone_ends_and_reports_it() {
    let (repaint, wakes) = counting_repaint();
    let (link, endpoint) = launcher_channel(repaint);
    drop(link);
    assert_eq!(endpoint.recv(), None);
    assert!(!endpoint.emit(LauncherEvent::Recents(Vec::new())));
    assert_eq!(wakes.load(Ordering::SeqCst), 1, "the wake is attempted");
}

#[test]
fn only_the_task_runner_check_and_sharing_a_key_are_slow() {
    assert!(LauncherCommand::CheckTaskRunner.is_slow());
    let store = |share| LauncherCommand::StoreApiKey {
        key: Secret::new("sk-test-key-1234".to_string()),
        share,
    };
    assert!(store(true).is_slow(), "sharing starts Leviath");
    assert!(LauncherCommand::LetSpecialistsUseMeta.is_slow());
    assert!(LauncherCommand::LetSpecialistsUse("codex".to_string()).is_slow());
    assert!(LauncherCommand::SignIn("codex".to_string()).is_slow());
    assert!(
        LauncherCommand::StoreProviderKey {
            provider: "openrouter".to_string(),
            key: Secret::new("sk-test-key-1234".to_string()),
        }
        .is_slow()
    );
    assert!(LauncherCommand::ForgetKey("codex".to_string()).is_slow());
    assert!(LauncherCommand::SignOut("codex".to_string()).is_slow());
    assert!(LauncherCommand::SetDefaultProvider("codex".to_string()).is_slow());
    assert!(!store(false).is_slow());
    assert!(!LauncherCommand::LoadUserSetup.is_slow());
    assert!(!LauncherCommand::LoadRecents.is_slow());
}

#[test]
fn an_emitter_sends_from_another_thread_and_wakes_the_ui() {
    let (repaint, wakes) = counting_repaint();
    let (link, endpoint) = launcher_channel(repaint);
    let emitter = endpoint.emitter();
    std::thread::spawn(move || assert!(emitter.emit(LauncherEvent::Recents(Vec::new()))))
        .join()
        .unwrap();
    assert_eq!(link.drain(), [LauncherEvent::Recents(Vec::new())]);
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
    let late = endpoint.emitter();
    drop(link);
    assert!(!late.emit(LauncherEvent::Recents(Vec::new())));
}

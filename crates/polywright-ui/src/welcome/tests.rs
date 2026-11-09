//! The welcome's state, without drawing: what each launcher answer does.

use polywright_core::launcher::{LauncherEvent, LauncherSubject, UserSetup};
use polywright_core::setup::BackendStatus;

use super::*;
use crate::detail::{AgentView, DetailLevel};
use crate::tests::fixtures::{new_user, not_connected, provider_rows, ready_user};
use crate::theme::Appearance;
use onboarding::Step;

fn missing_runner() -> BackendStatus {
    BackendStatus::NotInstalled {
        hint: "Install it.".to_string(),
    }
}

fn without_key(user: UserSetup) -> UserSetup {
    UserSetup {
        connected: false,
        providers: provider_rows(not_connected(), not_connected()),
        ..user
    }
}

fn answered(welcome: &mut Welcome, user: UserSetup, prefs: &mut Prefs) {
    assert_eq!(welcome.apply(LauncherEvent::UserSetup(user), prefs), None);
}

#[test]
fn only_a_checked_runner_that_cannot_work_is_missing() {
    assert!(runner_missing(&missing_runner()));
    let attention = BackendStatus::NeedsAttention {
        problem: "p".to_string(),
        remedy: "r".to_string(),
    };
    assert!(runner_missing(&attention));
    assert!(!runner_missing(&BackendStatus::Unknown));
    assert!(!runner_missing(&ready_user().task_runner));
}

#[test]
fn needs_leave_out_a_runner_the_user_set_aside() {
    let user = UserSetup {
        task_runner: missing_runner(),
        ..without_key(ready_user())
    };
    assert_eq!(
        Needs::of(&user, false),
        Needs {
            key: true,
            runner: true
        }
    );
    assert_eq!(
        Needs::of(&user, true),
        Needs {
            key: true,
            runner: false
        }
    );
    assert!(!Needs::of(&ready_user(), false).any());
}

#[test]
fn a_ready_user_goes_straight_to_the_screen() {
    let mut welcome = Welcome::default();
    assert!(welcome.covers_screen());
    let mut prefs = Prefs::default();
    answered(&mut welcome, ready_user(), &mut prefs);
    assert_eq!(welcome.stage, Stage::Ready);
    assert!(!welcome.covers_screen());
    assert_eq!(welcome.tick(1.0), None);
}

#[test]
fn a_new_user_starts_first_run_setup() {
    let mut welcome = Welcome::default();
    let mut prefs = Prefs::default();
    answered(&mut welcome, new_user(), &mut prefs);
    let Stage::Onboarding(flow) = &welcome.stage else {
        panic!("expected first-run setup, got {:?}", welcome.stage);
    };
    assert_eq!(flow.step, Step::Welcome);
    assert!(flow.first_run);
    // A later answer leaves it where it is.
    answered(&mut welcome, ready_user(), &mut prefs);
    assert!(matches!(welcome.stage, Stage::Onboarding(_)));
}

#[test]
fn a_missing_key_opens_the_sheet_and_a_missing_runner_joins_it() {
    let mut welcome = Welcome::default();
    let mut prefs = Prefs::default();
    let user = UserSetup {
        task_runner: BackendStatus::Unknown,
        ..without_key(ready_user())
    };
    answered(&mut welcome, user.clone(), &mut prefs);
    assert_eq!(
        welcome.stage,
        Stage::Gate(Needs {
            key: true,
            runner: false
        })
    );
    let checked = UserSetup {
        task_runner: missing_runner(),
        ..user
    };
    answered(&mut welcome, checked, &mut prefs);
    assert_eq!(
        welcome.stage,
        Stage::Gate(Needs {
            key: true,
            runner: true
        })
    );
}

#[test]
fn a_runner_found_missing_later_opens_the_sheet_unless_set_aside() {
    let mut welcome = Welcome::default();
    let mut prefs = Prefs::default();
    answered(&mut welcome, ready_user(), &mut prefs);
    let broken = UserSetup {
        task_runner: missing_runner(),
        ..ready_user()
    };
    prefs.without_specialists = true;
    answered(&mut welcome, broken.clone(), &mut prefs);
    assert_eq!(welcome.stage, Stage::Ready);
    prefs.without_specialists = false;
    answered(&mut welcome, broken, &mut prefs);
    assert_eq!(
        welcome.stage,
        Stage::Gate(Needs {
            key: false,
            runner: true
        })
    );
}

#[test]
fn a_ready_runner_clears_setting_it_aside() {
    let mut welcome = Welcome::default();
    let mut prefs = Prefs {
        without_specialists: true,
        ..Prefs::default()
    };
    answered(&mut welcome, ready_user(), &mut prefs);
    assert!(!prefs.without_specialists);
}

#[test]
fn checking_gives_up_after_its_timeout() {
    let _trace = polywright_testkit::tracing_guard();
    let mut welcome = Welcome::default();
    assert_eq!(welcome.tick(10.0), Some(CHECK_TIMEOUT));
    assert_eq!(welcome.tick(11.0), Some(CHECK_TIMEOUT - 1.0));
    assert_eq!(welcome.tick(10.0 + CHECK_TIMEOUT), None);
    assert_eq!(welcome.stage, Stage::Ready);
}

/// A refusal about `provider`.
fn refused(provider: &str, message: &str) -> LauncherEvent {
    LauncherEvent::Refused {
        about: LauncherSubject::Provider(provider.to_string()),
        message: message.to_string(),
    }
}

#[test]
fn refusals_about_a_key_and_settings_are_the_welcome_s() {
    let mut welcome = Welcome::default();
    let mut prefs = Prefs::default();
    welcome.connect.saving = Some("openrouter".to_string());
    assert_eq!(
        welcome.apply(refused("openrouter", "Not a key."), &mut prefs),
        None
    );
    assert_eq!(welcome.connect.saving, None);
    assert_eq!(welcome.connect.refusal.as_deref(), Some("Not a key."));
    let settings = LauncherEvent::Refused {
        about: LauncherSubject::UserSetup,
        message: "Couldn't save.".to_string(),
    };
    assert_eq!(welcome.apply(settings, &mut prefs), None);
    assert_eq!(welcome.refusal.as_deref(), Some("Couldn't save."));
    let other = LauncherEvent::Recents(Vec::new());
    assert_eq!(welcome.apply(other.clone(), &mut prefs), Some(other));
}

#[test]
fn sign_in_and_preference_refusals_go_beside_what_they_are_about() {
    let mut welcome = Welcome::default();
    let mut prefs = Prefs::default();
    welcome.connect.signing_in = Some("codex".to_string());
    assert_eq!(
        welcome.apply(refused("codex", "Not wired."), &mut prefs),
        None
    );
    assert_eq!(welcome.connect.signing_in, None);
    assert_eq!(
        welcome.connect.sign_in_refusal.as_deref(),
        Some("Not wired.")
    );
    welcome.connect.preferring = Some("codex".to_string());
    assert_eq!(
        welcome.apply(refused("codex", "Not wired either."), &mut prefs),
        None
    );
    assert_eq!(welcome.connect.preferring, None);
    assert_eq!(
        welcome.connect.prefer_refusal,
        Some(("codex".to_string(), "Not wired either.".to_string()))
    );
}

#[test]
fn a_stored_key_waits_for_its_own_outcome_not_another_report() {
    let mut welcome = Welcome::default();
    let mut prefs = Prefs::default();
    welcome.connect.saving = Some("openrouter".to_string());
    welcome.connect.replacing = true;
    welcome.connect.checking = true;
    answered(&mut welcome, ready_user(), &mut prefs);
    assert_eq!(
        welcome.connect.saving.as_deref(),
        Some("openrouter"),
        "a task runner check is not the key's answer"
    );
    assert!(!welcome.connect.checking);
    let done = LauncherEvent::ProviderDone {
        provider: "openrouter".to_string(),
        note: None,
    };
    assert_eq!(welcome.apply(done, &mut prefs), None);
    let ui = &welcome.connect;
    assert!(ui.saving.is_none() && ui.connected && ui.saved && !ui.replacing);
    assert_eq!(ui.notice, None);
    assert!(ui.key_ready(Some(&ready_user())));
    assert!(!ui.key_ready(None));
}

#[test]
fn a_saved_key_the_report_does_not_show_says_so() {
    let mut welcome = Welcome::default();
    let mut prefs = Prefs::default();
    answered(&mut welcome, without_key(ready_user()), &mut prefs);
    welcome.connect.saving = Some("openrouter".to_string());
    let done = LauncherEvent::ProviderDone {
        provider: "openrouter".to_string(),
        note: None,
    };
    welcome.apply(done, &mut prefs);
    assert!(!welcome.connect.connected);
    assert_eq!(
        welcome.connect.notice.as_deref(),
        Some(crate::model::setup::KEY_NOT_FOUND)
    );
}

#[test]
fn setup_run_again_starts_from_the_current_choices() {
    let mut welcome = Welcome::default();
    let mut prefs = Prefs::default();
    answered(&mut welcome, ready_user(), &mut prefs);
    welcome.refusal = Some("old".to_string());
    prefs.detail = DetailLevel::Everything;
    prefs.agents = AgentView::Results;
    prefs.appearance = Appearance::Dark;
    welcome.run_again(&prefs);
    let Stage::Onboarding(flow) = &welcome.stage else {
        panic!("expected setup again, got {:?}", welcome.stage);
    };
    assert_eq!(flow.step, Step::Desk);
    assert!(!flow.first_run);
    assert_eq!(flow.answers.desk, Some(DetailLevel::Everything));
    assert_eq!(flow.answers.watch, Some(AgentView::Results));
    assert_eq!(flow.answers.look, Some(Appearance::Dark));
    assert_eq!(flow.answers.sound, Some(false));
    assert_eq!(welcome.refusal, None);
}

#[test]
fn an_open_sheet_adds_what_goes_missing() {
    let mut welcome = Welcome {
        stage: Stage::Gate(Needs {
            key: false,
            runner: true,
        }),
        ..Welcome::default()
    };
    let mut prefs = Prefs::default();
    answered(&mut welcome, without_key(ready_user()), &mut prefs);
    assert_eq!(
        welcome.stage,
        Stage::Gate(Needs {
            key: true,
            runner: true
        })
    );
}

#[test]
fn the_steps_go_on_and_back_in_order() {
    let mut step = Step::Welcome;
    let mut order = vec![step];
    while step != Step::Done {
        step = step.next();
        order.push(step);
    }
    assert_eq!(Step::Done.next(), Step::Done);
    // Every step but the last goes back to the one before it.
    for pair in order[..order.len() - 1].windows(2) {
        assert_eq!(pair[1].back(), Some(pair[0]));
    }
    assert_eq!(Step::Welcome.back(), None);
    assert_eq!(Step::Done.back(), None);
    assert_eq!(Step::Desk.back(), Some(Step::Welcome));
    assert_eq!(Step::Welcome.progress(), None);
    assert_eq!(Step::Connect.progress(), Some(6));
}

#[test]
fn only_questions_have_choices() {
    let mut flow = Onboarding::first_run();
    let mut prefs = Prefs::default();
    for step in [Step::Welcome, Step::Summary, Step::Connect, Step::Done] {
        flow.step = step;
        assert_eq!(steps::choices(step), 0);
        steps::choose(&mut flow, &mut prefs, 0);
        assert_eq!(steps::chosen(&flow.answers, step), None);
    }
    assert_eq!(flow.answers, onboarding::Answers::default());
}

#[test]
fn a_disabled_picture_is_not_clickable() {
    let harness = crate::tests::themed(
        |ui, clicked: &mut bool| {
            ui.add_enabled_ui(false, |ui| {
                let picture = crate::widgets::Picture {
                    title: "Command center",
                    caption: "Every signal, all at once.",
                    selected: false,
                    name: "Command center",
                };
                let response = crate::widgets::picture_choice(ui, picture, 80.0, &|_, _| {});
                *clicked |= response.clicked();
            });
        },
        false,
    );
    assert!(!harness.state());
}

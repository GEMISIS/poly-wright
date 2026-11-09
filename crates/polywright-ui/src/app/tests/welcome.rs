//! First-run setup, the start-up check's sheet, and what the answers change
//! in a project window, driven through the real app.

use eframe::egui::accesskit::Role;
use eframe::egui::{Key, OutputCommand};
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_audio::Cue;
use polywright_core::decision::AutonomyLevel;
use polywright_core::launcher::{LauncherCommand, LauncherEvent, LauncherSubject, UserSetup};
use polywright_core::settings::ONBOARDING_VERSION;
use polywright_core::setup::BackendStatus;
use polywright_core::{Event, Secret};
use polywright_testkit::tracing_guard;

use super::{LaunchConfig, Rig, Setup, config};
use crate::detail::{AgentView, DetailLevel};
use crate::model::setup::{KEY_NOT_FOUND, SIGN_IN_NOT_SEEN, STOPPED_WAITING};
use crate::tests::fixtures::{
    codex_row, new_user, not_connected, openrouter_left_out, openrouter_row, ready_user, signed_in,
};
use crate::theme::Appearance;
use crate::views::key_form::SAVING_KEY as KEY_SAVING;
use crate::welcome::connect::{
    INSTALL_COMMAND, INSTALL_COMMAND_WINDOWS, WAITING_FOR_SIGN_IN, install_command,
};
use crate::welcome::onboarding::Step;
use crate::welcome::steps::{RISKY_LINE, RISKY_MEANING};
use crate::welcome::{Needs, Stage};

/// A window on the start page, after the launcher said `user`.
pub(super) fn window(user: Option<UserSetup>) -> Rig {
    let mut rig = Setup {
        config: LaunchConfig {
            project: None,
            ..config()
        },
        user,
        ..Setup::default()
    }
    .build();
    rig.harness.step();
    rig.harness.step();
    rig
}

impl Rig {
    /// Where the welcome stands.
    pub(super) fn stage(&self) -> &Stage {
        &self.app().welcome.stage
    }

    /// The step first-run setup shows.
    pub(super) fn step(&self) -> Step {
        match self.stage() {
            Stage::Onboarding(flow) => flow.step,
            other => panic!("not in first-run setup: {other:?}"),
        }
    }

    /// Say `event` as the launcher, and draw it.
    pub(super) fn launcher_says(&mut self, event: LauncherEvent) {
        assert!(self.launcher.emit(event));
        self.harness.step();
        self.harness.step();
    }

    /// Press `key` with nothing focused.
    pub(super) fn key(&mut self, key: Key) {
        self.harness.key_press(key);
        self.harness.step();
    }

    /// The URLs the last frame opened.
    fn urls(&self) -> Vec<String> {
        self.harness
            .output()
            .platform_output
            .commands
            .iter()
            .filter_map(|command| match command {
                OutputCommand::OpenUrl(open) => Some(open.url.clone()),
                _ => None,
            })
            .collect()
    }

    /// Click `name` and draw just the frame that answers it, so what that
    /// frame asked of the platform can be read.
    fn press_once(&mut self, name: &str) {
        self.control(name).click();
        self.harness.step();
    }

    /// The text the last frame copied.
    fn copied(&self) -> Vec<String> {
        self.harness
            .output()
            .platform_output
            .commands
            .iter()
            .filter_map(|command| match command {
                OutputCommand::CopyText(text) => Some(text.clone()),
                _ => None,
            })
            .collect()
    }
}

/// A user with an OpenRouter key found and the task runner as `runner`.
fn with_key(runner: BackendStatus) -> UserSetup {
    UserSetup {
        task_runner: runner,
        ..ready_user()
    }
}

/// A user with nothing connected, the task runner ready, and first-run
/// setup done.
fn unconnected() -> UserSetup {
    UserSetup {
        connected: false,
        providers: new_user().providers,
        ..ready_user()
    }
}

fn missing() -> BackendStatus {
    BackendStatus::NotInstalled {
        hint: "Install Leviath.".to_string(),
    }
}

/// Answer every question with a click and Continue, to the summary.
pub(super) fn to_summary(rig: &mut Rig) {
    rig.click("Get started");
    for answer in [
        "Clean and simple",
        "Just get it done, and show me what changed",
        "Everything, including the agent’s reasoning",
        "Dark",
        "Yes, play a soft chime",
    ] {
        rig.click(answer);
        rig.click("Continue");
    }
    assert_eq!(rig.step(), Step::Summary);
}

#[test]
fn the_window_asks_the_launcher_first_and_waits_for_its_answer() {
    let _trace = tracing_guard();
    let mut rig = window(None);
    assert_eq!(
        rig.launched_all(),
        [
            LauncherCommand::LoadUserSetup,
            LauncherCommand::CheckTaskRunner,
            LauncherCommand::LoadCrashes,
            LauncherCommand::LoadRecents
        ]
    );
    assert!(matches!(rig.stage(), Stage::Checking(Some(_))));
    assert!(
        !rig.has_label(crate::screens::start::TITLE),
        "nothing shows yet"
    );
    for _ in 0..10 {
        rig.harness.step();
    }
    assert_eq!(rig.stage(), &Stage::Ready, "it stops waiting");
    assert!(rig.has_label(crate::screens::start::TITLE));
}

#[test]
fn first_run_setup_asks_each_question_and_keeps_the_answers() {
    let mut rig = window(Some(new_user()));
    assert_eq!(rig.step(), Step::Welcome);
    assert!(rig.has_label("Welcome to PolyWright"));
    to_summary(&mut rig);
    assert!(rig.has_label("Here’s your PolyWright"));
    assert!(rig.has_label("Command center") || rig.has_label("Clean and simple"));
    // Autonomous lets agents run commands without asking, flagged.
    assert!(rig.has_label(RISKY_LINE));
    assert!(rig.has_label(RISKY_MEANING));
    assert_eq!(
        rig.app().prefs.appearance,
        Appearance::Dark,
        "applied at once"
    );
    rig.launched_all();
    rig.click("Keep these settings");
    assert_eq!(rig.step(), Step::Connect);
    assert_eq!(
        rig.launched_all(),
        [
            LauncherCommand::SetAutonomy(AutonomyLevel::Autonomous),
            LauncherCommand::SetRunWithoutAsking(true),
            LauncherCommand::SetOnboarding(ONBOARDING_VERSION),
        ]
    );
    let prefs = &rig.app().prefs;
    assert_eq!(prefs.detail, DetailLevel::Focused);
    assert_eq!(prefs.agents, AgentView::Everything);
    assert!(prefs.background_chime);
}

#[test]
fn the_keyboard_chooses_goes_on_and_goes_back() {
    let mut rig = window(Some(new_user()));
    rig.key(Key::Enter);
    assert_eq!(rig.step(), Step::Desk);
    rig.key(Key::Enter);
    assert_eq!(rig.step(), Step::Desk, "nothing chosen yet");
    rig.key(Key::ArrowRight);
    rig.key(Key::ArrowRight);
    rig.key(Key::ArrowRight);
    rig.key(Key::ArrowLeft);
    let Stage::Onboarding(flow) = rig.stage() else {
        panic!("not onboarding");
    };
    assert_eq!(flow.answers.desk, Some(DetailLevel::Balanced));
    rig.key(Key::Enter);
    assert_eq!(rig.step(), Step::Hands);
    rig.key(Key::ArrowLeft);
    rig.key(Key::Num3);
    let Stage::Onboarding(flow) = rig.stage() else {
        panic!("not onboarding");
    };
    assert_eq!(flow.answers.hands, Some(AutonomyLevel::Autonomous));
    rig.key(Key::Escape);
    assert_eq!(rig.step(), Step::Desk);
    rig.click("Back");
    assert_eq!(rig.step(), Step::Welcome);
    rig.key(Key::Escape);
    assert_eq!(rig.step(), Step::Welcome, "nowhere further back");
}

#[test]
fn enter_goes_on_after_a_click() {
    let mut rig = window(Some(new_user()));
    rig.click("Get started");
    rig.click("Command center");
    rig.key(Key::Enter);
    assert_eq!(rig.step(), Step::Hands);
}

#[test]
fn a_new_desk_is_chosen_with_down_from_nothing() {
    let mut rig = window(Some(new_user()));
    rig.click("Get started");
    rig.key(Key::ArrowDown);
    rig.key(Key::Enter);
    rig.key(Key::ArrowUp);
    let Stage::Onboarding(flow) = rig.stage() else {
        panic!("not onboarding");
    };
    assert_eq!(flow.answers.desk, Some(DetailLevel::Focused));
    assert_eq!(flow.answers.hands, Some(AutonomyLevel::GuideMe));
}

#[test]
fn the_sound_question_plays_a_preview() {
    let mut rig = window(Some(new_user()));
    rig.click("Get started");
    for answer in [
        "One big screen",
        "Ask about big decisions only",
        "Just the results",
        "Match my system",
    ] {
        rig.click(answer);
        rig.click("Continue");
    }
    assert_eq!(rig.step(), Step::Sound);
    rig.played();
    rig.click("Play the chime");
    assert_eq!(
        rig.played(),
        [Cue::Done],
        "even while the window is focused"
    );
}

#[test]
fn change_goes_back_to_one_question_and_returns_to_the_summary() {
    let mut rig = window(Some(new_user()));
    to_summary(&mut rig);
    let change = rig
        .harness
        .query_all_by_label("Change")
        .nth(4)
        .expect("the look's Change, after the risky line's");
    change.click();
    rig.harness.step();
    rig.harness.step();
    assert_eq!(rig.step(), Step::Look);
    rig.click("Light");
    rig.click("Continue");
    assert_eq!(rig.step(), Step::Summary);
    rig.click("Back");
    assert_eq!(rig.step(), Step::Sound);
}

/// First-run setup's "Get connected", with the launcher having said
/// `user`.
pub(super) fn connect_step(user: UserSetup) -> Rig {
    let mut rig = window(Some(new_user()));
    to_summary(&mut rig);
    rig.launcher_says(LauncherEvent::UserSetup(user));
    rig.click("Keep these settings");
    rig
}

#[test]
fn a_key_found_is_used_and_setup_finishes() {
    let mut rig = connect_step(ready_user());
    assert!(rig.has_label("We found your OpenRouter key"));
    rig.click("Details");
    assert!(rig.has_label("OpenRouter: Connected from Leviath’s settings."));
    assert!(rig.control("Continue").accesskit_node().is_disabled());
    rig.click("Use it");
    assert!(rig.has_label("Model connected"));
    rig.click("Continue");
    assert_eq!(rig.step(), Step::Done);
    assert!(rig.has_label("You’re all set"));
    rig.click("Start using PolyWright");
    assert_eq!(rig.stage(), &Stage::Ready);
    assert!(rig.has_label(crate::screens::start::TITLE));
}

#[test]
fn a_sign_in_found_is_named_by_its_account() {
    let user = UserSetup {
        providers: vec![openrouter_row(not_connected()), codex_row(signed_in())],
        ..ready_user()
    };
    let rig = connect_step(user);
    assert!(rig.has_label("You’re signed in to ChatGPT"));
}

#[test]
fn a_pasted_key_is_checked_sent_as_a_secret_and_connects_once_found() {
    let mut rig = connect_step(new_user());
    rig.launched_all();
    assert!(rig.has_label("Connect a model"));
    assert!(
        rig.has_label("Sign in with ChatGPT"),
        "each shown provider is a choice"
    );
    rig.press_once("Get a key");
    assert_eq!(rig.urls(), ["https://openrouter.ai/keys"]);
    rig.click("How to get a key");
    assert!(rig.has_label("2. Open Keys in your account menu."));
    rig.type_into(Role::PasswordInput, "OpenRouter API key", "sk or");
    assert!(rig.has_label_containing("spaces in it"));
    rig.click("Connect OpenRouter");
    assert!(rig.launched_all().is_empty(), "not a key yet");
    let state = &mut rig.harness.state_mut().welcome.connect;
    state.keys.clear();
    rig.type_into(
        Role::PasswordInput,
        "OpenRouter API key",
        " sk-or-v1-0123456789 ",
    );
    rig.click("Connect OpenRouter");
    assert_eq!(
        rig.launched_all(),
        [LauncherCommand::StoreProviderKey {
            provider: "openrouter".to_string(),
            key: Secret::new("sk-or-v1-0123456789".to_string()),
        }]
    );
    assert_eq!(
        rig.app().welcome.connect.keys["openrouter"],
        "",
        "the field is cleared"
    );
    rig.click("Sign in with ChatGPT");
    assert!(rig.launched_all().is_empty(), "one way at a time");
    rig.launcher_says(LauncherEvent::Refused {
        about: LauncherSubject::Provider("openrouter".to_string()),
        message: "Leviath didn’t take your OpenRouter key.".to_string(),
    });
    assert!(rig.has_label("Leviath didn’t take your OpenRouter key."));
    rig.type_into(
        Role::PasswordInput,
        "OpenRouter API key",
        "sk-or-v1-0123456789",
    );
    rig.key(Key::Enter);
    assert!(matches!(
        rig.launched_all().as_slice(),
        [LauncherCommand::StoreProviderKey { .. }]
    ));
    rig.launcher_says(LauncherEvent::UserSetup(with_key(ready_user().task_runner)));
    assert!(
        rig.has_label(KEY_SAVING),
        "a report alone is not the key's answer"
    );
    rig.launcher_says(done("openrouter"));
    assert!(rig.has_label("Model connected"));
    assert!(rig.has_label_containing("You’re connected."));
}

/// The launcher's word that `provider`'s command finished.
fn done(provider: &str) -> LauncherEvent {
    LauncherEvent::ProviderDone {
        provider: provider.to_string(),
        note: None,
    }
}

#[test]
fn a_saved_key_the_launcher_cannot_find_says_so_and_checks_again() {
    let mut rig = connect_step(new_user());
    rig.type_into(
        Role::PasswordInput,
        "OpenRouter API key",
        "sk-or-v1-0123456789",
    );
    rig.click("Connect OpenRouter");
    rig.launcher_says(LauncherEvent::UserSetup(new_user()));
    rig.launcher_says(done("openrouter"));
    assert!(rig.has_label(KEY_NOT_FOUND));
    assert_eq!(
        rig.app().welcome.connect.keys["openrouter"],
        "",
        "still cleared"
    );
    rig.launched_all();
    rig.click("Check the connection again");
    rig.click("Check the connection again");
    assert_eq!(rig.launched_all(), [LauncherCommand::CheckAgain]);
    rig.launcher_says(LauncherEvent::UserSetup(with_key(ready_user().task_runner)));
    assert!(rig.has_label("We found your OpenRouter key"));
}

#[test]
fn signing_in_waits_for_the_browser_and_says_when_it_did_not_finish() {
    let mut rig = connect_step(new_user());
    rig.launched_all();
    rig.click("Sign in with ChatGPT");
    assert_eq!(
        rig.launched_all(),
        [LauncherCommand::SignIn("codex".to_string())]
    );
    assert!(rig.has_label(WAITING_FOR_SIGN_IN));
    rig.launcher_says(LauncherEvent::UserSetup(new_user()));
    assert!(rig.has_label(WAITING_FOR_SIGN_IN), "still waiting");
    rig.launcher_says(LauncherEvent::Refused {
        about: LauncherSubject::Provider("codex".to_string()),
        message: "The sign-in wasn’t finished.".to_string(),
    });
    assert!(rig.has_label("The sign-in wasn’t finished."));
    assert!(!rig.has_label(WAITING_FOR_SIGN_IN));
    rig.click("Sign in with ChatGPT");
    rig.launched_all();
    let signed = UserSetup {
        connected: true,
        providers: vec![openrouter_row(not_connected()), codex_row(signed_in())],
        ..new_user()
    };
    rig.launcher_says(LauncherEvent::UserSetup(signed));
    rig.launcher_says(done("codex"));
    assert!(rig.has_label("Model connected"));
}

#[test]
fn a_sign_in_can_be_stopped_and_one_not_seen_says_so() {
    let mut rig = connect_step(new_user());
    rig.click("Sign in with ChatGPT");
    rig.click("Stop waiting for ChatGPT");
    assert!(!rig.has_label(WAITING_FOR_SIGN_IN));
    assert!(rig.has_label(STOPPED_WAITING));
    assert!(
        !rig.control("Sign in with ChatGPT")
            .accesskit_node()
            .is_disabled(),
        "never left without a way out"
    );
    rig.click("Sign in with ChatGPT");
    rig.launcher_says(LauncherEvent::UserSetup(new_user()));
    rig.launcher_says(done("codex"));
    assert!(rig.has_label(SIGN_IN_NOT_SEEN));
    assert!(rig.has_label("Check the connection again"));
}

#[test]
fn another_way_to_connect_can_be_chosen_or_not() {
    let mut rig = connect_step(with_key(ready_user().task_runner));
    rig.click("Connect another way");
    assert!(rig.has_label("Connect a model"));
    rig.click("Cancel");
    assert!(rig.has_label("We found your OpenRouter key"));
}

#[test]
fn the_task_runner_is_installed_checked_or_set_aside() {
    let mut rig = window(Some(new_user()));
    to_summary(&mut rig);
    rig.launcher_says(LauncherEvent::UserSetup(with_key(missing())));
    rig.click("Keep these settings");
    rig.click("Use it");
    assert!(rig.has_label("Install the task runner"));
    rig.click("Details");
    assert!(rig.has_label_containing("Specialists run on Leviath"));
    rig.press_once("Copy the install command");
    let os = rig.harness.ctx.os();
    assert_eq!(rig.copied(), [install_command(os)]);
    rig.harness.step();
    assert!(rig.app().welcome.connect.copied.is_some());
    rig.launched_all();
    rig.click("Check again");
    rig.click("Check again");
    assert_eq!(rig.launched_all(), [LauncherCommand::CheckAgain]);
    let attention = BackendStatus::NeedsAttention {
        problem: "The daemon is another build".to_string(),
        remedy: "Restart it".to_string(),
    };
    rig.launcher_says(LauncherEvent::UserSetup(with_key(attention)));
    assert!(rig.has_label("The task runner needs attention"));
    rig.click("Continue without specialists");
    assert!(rig.has_label("Continuing without specialists"));
    rig.click("Check again");
    assert_eq!(rig.launched_all(), [LauncherCommand::CheckAgain]);
    rig.launcher_says(LauncherEvent::UserSetup(with_key(ready_user().task_runner)));
    assert!(rig.has_label("Task runner ready"));
    assert!(!rig.app().prefs.without_specialists);
    // A fresh task runner only lacks a provider: it says so, and checks again.
    let short = BackendStatus::NeedsProvider {
        problem: "Specialists need a model provider.".to_string(),
        remedy: "Add an OpenRouter key.".to_string(),
    };
    rig.launcher_says(LauncherEvent::UserSetup(with_key(short)));
    assert!(rig.has_label("The task runner needs a provider"));
    assert!(rig.has_label_containing("ready once it has a model provider"));
    rig.click("Check again");
    assert_eq!(rig.launched_all(), [LauncherCommand::CheckAgain]);
}

/// A user with an OpenRouter key whose Leviath prefers Anthropic, leaving
/// OpenRouter out.
fn left_out_user() -> UserSetup {
    UserSetup {
        specialists: vec![openrouter_left_out()],
        ..with_key(ready_user().task_runner)
    }
}

/// The lowest "Let specialists use OpenRouter" on screen: the popover's,
/// once it is open.
fn confirm_letting_specialists_use(rig: &mut Rig) {
    let mut buttons: Vec<_> = rig
        .harness
        .query_all_by_label("Let specialists use OpenRouter")
        .filter(|node| node.accesskit_node().role() == Role::Button)
        .collect();
    assert_eq!(buttons.len(), 2, "the card's and the popover's");
    buttons.sort_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    buttons.pop().expect("the popover's button").click();
    rig.harness.step();
    rig.harness.step();
}

#[test]
fn get_connected_lets_specialists_use_a_provider_once_the_user_confirms() {
    let mut rig = connect_step(left_out_user());
    rig.click("Use it");
    assert!(rig.has_label("Specialists can’t use OpenRouter yet"));
    rig.click("Details");
    assert!(rig.has_label_containing("serves it: Anthropic."));
    rig.launched_all();
    rig.click("Let specialists use OpenRouter");
    assert!(rig.has_label_containing("This adds OpenRouter to the end"));
    assert!(rig.launched_all().is_empty(), "not before the confirmation");
    confirm_letting_specialists_use(&mut rig);
    assert_eq!(
        rig.launched_all(),
        [LauncherCommand::LetSpecialistsUse("openrouter".to_string())]
    );
    assert_eq!(
        rig.app().welcome.connect.preferring.as_deref(),
        Some("openrouter")
    );
    rig.launcher_says(LauncherEvent::UserSetup(left_out_user()));
    rig.launcher_says(LauncherEvent::Refused {
        about: LauncherSubject::Provider("openrouter".to_string()),
        message: "Leviath didn’t take the change.".to_string(),
    });
    assert!(rig.has_label("Leviath didn’t take the change."));
    assert_eq!(rig.app().welcome.connect.preferring, None);

    rig.click("Let specialists use OpenRouter");
    confirm_letting_specialists_use(&mut rig);
    assert_eq!(rig.app().welcome.connect.prefer_refusal, None);
    rig.launcher_says(LauncherEvent::UserSetup(with_key(ready_user().task_runner)));
    assert!(!rig.has_label("Specialists can’t use OpenRouter yet"));
}

#[test]
fn a_setting_that_cannot_be_saved_says_so() {
    let mut rig = window(Some(new_user()));
    to_summary(&mut rig);
    rig.click("Keep these settings");
    rig.launcher_says(LauncherEvent::Refused {
        about: LauncherSubject::UserSetup,
        message: "Couldn’t save that.".to_string(),
    });
    assert!(rig.has_label("Couldn’t save that."));
}

#[test]
fn a_missing_key_opens_the_sheet_until_one_is_connected() {
    let mut rig = window(Some(unconnected()));
    assert_eq!(
        rig.stage(),
        &Stage::Gate(Needs {
            key: true,
            runner: false
        })
    );
    assert!(rig.has_label("Finish setting up"));
    assert!(
        rig.has_label(crate::screens::start::TITLE),
        "the page is behind it"
    );
    rig.key(Key::Escape);
    assert!(rig.has_label("Finish setting up"), "it does not close");
    rig.type_into(
        Role::PasswordInput,
        "OpenRouter API key",
        "sk-or-v1-0123456789",
    );
    rig.click("Connect OpenRouter");
    rig.launcher_says(LauncherEvent::UserSetup(ready_user()));
    rig.launcher_says(done("openrouter"));
    rig.click("Continue");
    assert_eq!(rig.stage(), &Stage::Ready);
}

#[test]
fn a_missing_task_runner_opens_the_sheet_which_can_set_it_aside() {
    let mut rig = window(Some(with_key(missing())));
    assert!(rig.has_label("Install the task runner"));
    rig.click("Continue without specialists");
    rig.click("Continue");
    assert_eq!(rig.stage(), &Stage::Ready);
    assert!(rig.app().prefs.without_specialists);
}

#[test]
fn both_missing_ask_for_both() {
    let mut user = UserSetup {
        task_runner: BackendStatus::Unknown,
        ..unconnected()
    };
    let mut rig = window(Some(user.clone()));
    assert!(rig.has_label("Connect a model so the Project Agent can talk with you."));
    user.task_runner = missing();
    rig.launcher_says(LauncherEvent::UserSetup(user));
    assert!(rig.has_label("PolyWright needs two things before you start."));
    assert!(rig.has_label("Install the task runner"));
}

#[test]
fn setup_runs_again_from_settings() {
    let mut rig = window(Some(ready_user()));
    rig.harness.state_mut().open_settings(None);
    rig.harness.run();
    rig.harness.step();
    rig.reveal_and_click(crate::views::settings_view::general::SETUP_AGAIN);
    assert_eq!(rig.app().settings_section(), None);
    assert_eq!(rig.step(), Step::Desk);
    for _ in 0..5 {
        rig.click("Continue");
    }
    rig.click("Keep these settings");
    rig.click("Use it");
    rig.click("Continue");
    assert!(rig.has_label("Your settings are saved."));
    rig.click("Done");
    assert_eq!(rig.stage(), &Stage::Ready);
}

#[test]
fn setup_run_again_before_the_launcher_answered_waits_for_it() {
    let _trace = tracing_guard();
    let mut rig = window(None);
    for _ in 0..10 {
        rig.harness.step();
    }
    rig.harness.state_mut().run_setup_again();
    rig.harness.step();
    for _ in 0..5 {
        rig.key(Key::Num1);
        rig.click("Continue");
    }
    rig.click("Keep these settings");
    assert!(rig.has_label("Looking for a model connection on this computer…"));
    assert!(rig.has_label("Checking the task runner"));
}

#[test]
fn first_run_setup_covers_a_project_whose_service_still_runs() {
    let mut rig = Setup {
        user: Some(new_user()),
        ..Setup::default()
    }
    .build();
    rig.harness.step();
    rig.harness.step();
    assert!(rig.has_label("Welcome to PolyWright"));
    assert!(!rig.commands().is_empty(), "the project service was asked");
    assert!(!rig.has_label(crate::screens::project::toolbar::AGENT_BUTTON));
}

#[test]
fn general_settings_change_how_much_shows() {
    let mut rig = window(Some(ready_user()));
    rig.harness.state_mut().open_settings(None);
    rig.harness.run();
    rig.harness.step();
    rig.reveal_and_click("Everything");
    assert_eq!(rig.app().prefs.detail, DetailLevel::Everything);
    let results = rig
        .harness
        .query_all_by_label("Results")
        .next()
        .expect("Results");
    results.click_accesskit();
    rig.harness.step();
    rig.harness.step();
    assert_eq!(rig.app().prefs.agents, AgentView::Results);
}

#[test]
fn a_focused_desk_keeps_a_new_project_quiet() {
    let mut rig = Setup {
        user: Some(ready_user()),
        storage: Some(storage_with(DetailLevel::Focused, AgentView::Results)),
        ..Setup::default()
    }
    .build()
    .loaded();
    rig.harness.run();
    assert!(!rig.project_screen().ui_state.drawer_open);
    assert!(!rig.project_screen().ui_state.chat.show_reasoning);
    rig.emit(Event::Decisions(vec![crate::tests::fixtures::decision(
        "d1",
        "Use Tauri",
        10,
    )]));
    rig.harness.run();
    assert_eq!(rig.nav_value("Decisions"), "", "no count");
}

#[test]
fn everything_opens_reasoning_and_counts_decisions() {
    let mut rig = Setup {
        user: Some(ready_user()),
        storage: Some(storage_with(DetailLevel::Everything, AgentView::Everything)),
        ..Setup::default()
    }
    .build()
    .loaded();
    rig.harness.run();
    assert!(rig.project_screen().ui_state.drawer_open);
    assert!(rig.project_screen().ui_state.chat.show_reasoning);
    rig.emit(Event::Decisions(vec![crate::tests::fixtures::decision(
        "d1",
        "Use Tauri",
        10,
    )]));
    rig.harness.run();
    assert_eq!(rig.nav_value("Decisions"), "1");
}

/// A project window with these answers, a coder and its two sub-agents at
/// work at 42 actions a minute.
fn busy(detail: DetailLevel, agents: AgentView) -> Rig {
    let mut rig = Setup {
        storage: Some(storage_with(detail, agents)),
        ..Setup::default()
    }
    .build()
    .loaded();
    rig.harness.run_steps(24);
    let mut task = crate::tests::fixtures::task(
        "t1",
        "t1",
        polywright_core::TaskStatus::Running { stage: None },
    );
    task.specialist = "coder".to_string();
    task.sub_agents = 2;
    rig.emit(Event::Tasks(vec![task]));
    rig.emit(Event::Actions(42));
    rig.harness.step();
    rig.harness.step();
    rig
}

#[test]
fn everything_spells_out_who_is_working_beside_the_pill() {
    let rig = busy(DetailLevel::Everything, AgentView::Progress);
    assert!(rig.has_label("3 agents"));
    assert!(rig.has_label("coder (+2 sub-agents)"), "inline");
    assert!(rig.has_label("42 actions/min"));
}

#[test]
fn just_the_results_hides_the_pace() {
    let rig = busy(DetailLevel::Balanced, AgentView::Results);
    assert!(rig.has_label("3 agents"));
    assert!(!rig.has_label("42 actions/min"));
    assert!(
        !rig.has_label("coder (+2 sub-agents)"),
        "only in the tooltip"
    );
}

/// Saved preferences with these answers.
fn storage_with(detail: DetailLevel, agents: AgentView) -> polywright_testkit::FakeStorage {
    let mut storage = polywright_testkit::FakeStorage::default();
    let prefs = crate::prefs::Prefs {
        detail,
        agents,
        ..crate::prefs::Prefs::default()
    };
    prefs.save(&mut storage);
    storage
}

#[test]
fn the_install_command_is_leviath_s_own_installer_for_each_system() {
    use eframe::egui::os::OperatingSystem;
    assert_eq!(install_command(OperatingSystem::Mac), INSTALL_COMMAND);
    assert_eq!(install_command(OperatingSystem::Nix), INSTALL_COMMAND);
    assert_eq!(
        install_command(OperatingSystem::Windows),
        INSTALL_COMMAND_WINDOWS
    );
    assert!(INSTALL_COMMAND.contains("https://leviath.dev/install.sh"));
    assert!(INSTALL_COMMAND_WINDOWS.contains("https://leviath.dev/install.ps1"));
}

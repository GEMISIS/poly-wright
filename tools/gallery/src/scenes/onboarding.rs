//! First-run setup, step by step and state by state, and the start-up
//! check's sheet.

use eframe::egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::launcher::{LauncherEvent, LauncherSubject, UserSetup};
use polywright_core::setup::{BackendStatus, KeyOrigin, ProviderPreference};

use super::{Launch, Scene};
use crate::fixtures::{self, new_user, ready_user, runner_missing};
use crate::stage::Stage;

/// First-run setup's scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("onboarding-welcome", Launch::FirstRun, |_| {}),
        Scene::app("onboarding-desk", Launch::FirstRun, desk),
        Scene::app("onboarding-desk-chosen", Launch::FirstRun, desk_chosen),
        Scene::app("onboarding-hands", Launch::FirstRun, hands),
        Scene::app("onboarding-hands-chosen", Launch::FirstRun, hands_chosen),
        Scene::app("onboarding-watch", Launch::FirstRun, watch),
        Scene::app("onboarding-watch-chosen", Launch::FirstRun, watch_chosen),
        Scene::app("onboarding-look", Launch::FirstRun, look),
        Scene::app("onboarding-look-chosen", Launch::FirstRun, look_chosen),
        Scene::app("onboarding-sound", Launch::FirstRun, sound),
        Scene::app("onboarding-sound-chosen", Launch::FirstRun, sound_chosen),
        Scene::app("onboarding-summary", Launch::FirstRun, summary),
        Scene::app(
            "onboarding-hands-autonomous",
            Launch::FirstRun,
            hands_autonomous,
        ),
        Scene::app("onboarding-summary-risky", Launch::FirstRun, summary_risky),
        Scene::app("onboarding-view-settings", Launch::FirstRun, view_settings),
        Scene::app(
            "onboarding-view-settings-decisions",
            Launch::FirstRun,
            view_decisions,
        ),
        Scene::app(
            "onboarding-view-settings-commands",
            Launch::FirstRun,
            view_commands,
        ),
        Scene::app("onboarding-key-found", Launch::FirstRun, key_found),
        Scene::app("onboarding-key-paste", Launch::FirstRun, key_paste),
        Scene::app("onboarding-key-invalid", Launch::FirstRun, key_invalid),
        Scene::app("onboarding-key-saved", Launch::FirstRun, key_saved),
        Scene::app("onboarding-runner-missing", Launch::FirstRun, runner),
        Scene::app(
            "onboarding-runner-checked",
            Launch::FirstRun,
            runner_checked,
        ),
        Scene::app("onboarding-done", Launch::FirstRun, done),
        Scene::app("onboarding-meta-left-out", Launch::FirstRun, meta_left_out),
        Scene::app("onboarding-meta-confirm", Launch::FirstRun, meta_confirm),
        Scene::app("onboarding-meta-default", Launch::FirstRun, meta_default),
        Scene::app("gate-key", Launch::Returning, gate_key),
        Scene::app("gate-runner", Launch::Returning, gate_runner),
    ]
}

/// Click each control named in `names`, in order.
fn walk(stage: &mut Stage, names: &[&str]) {
    for name in names {
        stage.click(name);
    }
}

/// The answers, each followed by Continue, up to (not including) `upto`
/// of them.
fn answer(stage: &mut Stage, upto: usize) {
    stage.click("Get started");
    let answers = [
        "One big screen",
        "Ask about big decisions only",
        "Progress as it happens",
        "Match my system",
        "No, keep it silent",
    ];
    for name in answers.iter().take(upto) {
        walk(stage, &[name, "Continue"]);
    }
}

fn desk(stage: &mut Stage) {
    answer(stage, 0);
}

fn desk_chosen(stage: &mut Stage) {
    answer(stage, 0);
    stage.click("One big screen");
}

fn hands(stage: &mut Stage) {
    answer(stage, 1);
}

fn hands_chosen(stage: &mut Stage) {
    answer(stage, 1);
    stage.click("Ask about big decisions only");
}

fn watch(stage: &mut Stage) {
    answer(stage, 2);
}

fn watch_chosen(stage: &mut Stage) {
    answer(stage, 2);
    stage.click("Everything, including the agent’s reasoning");
}

fn look(stage: &mut Stage) {
    answer(stage, 3);
}

fn look_chosen(stage: &mut Stage) {
    answer(stage, 3);
    stage.click("Match my system");
}

fn sound(stage: &mut Stage) {
    answer(stage, 4);
}

fn sound_chosen(stage: &mut Stage) {
    answer(stage, 4);
    stage.click("Yes, play a soft chime");
}

fn summary(stage: &mut Stage) {
    answer(stage, 5);
}

fn hands_autonomous(stage: &mut Stage) {
    answer(stage, 1);
    stage.click("Just get it done, and show me what changed");
}

/// The summary, having answered Autonomous: the risky line shows.
fn summary_risky(stage: &mut Stage) {
    answer(stage, 1);
    walk(
        stage,
        &[
            "Just get it done, and show me what changed",
            "Continue",
            "Progress as it happens",
            "Continue",
            "Match my system",
            "Continue",
            "No, keep it silent",
            "Continue",
        ],
    );
}

fn view_settings(stage: &mut Stage) {
    summary_risky(stage);
    stage.click("View all settings");
}

fn view_decisions(stage: &mut Stage) {
    view_settings(stage);
    stage.click("Decisions & autonomy");
}

fn view_commands(stage: &mut Stage) {
    view_decisions(stage);
    let switch = stage
        .harness
        .query_all_by_label("Let agents run commands without asking")
        .find(|node| node.accesskit_node().role() == Role::Switch);
    if let Some(node) = switch {
        node.scroll_to_me();
    }
    stage.settle();
}

/// The user's setup with a key found and the task runner as `runner`.
fn with_key(runner: BackendStatus) -> UserSetup {
    UserSetup {
        task_runner: runner,
        credentials: ready_user().credentials,
        ..new_user()
    }
}

/// "Get connected", after the launcher said `user`.
fn connect(stage: &mut Stage, user: UserSetup) {
    answer(stage, 5);
    stage.launcher_says(LauncherEvent::UserSetup(user));
    stage.click("Keep these settings");
}

fn key_found(stage: &mut Stage) {
    connect(stage, with_key(ready_user().task_runner));
}

fn key_paste(stage: &mut Stage) {
    let user = UserSetup {
        task_runner: ready_user().task_runner,
        ..new_user()
    };
    connect(stage, user);
}

fn key_invalid(stage: &mut Stage) {
    key_paste(stage);
    stage.type_into(Role::PasswordInput, "API key", "sk live 1234");
    stage.click("Connect");
    stage.launcher_says(LauncherEvent::Refused {
        about: LauncherSubject::ApiKey,
        message: "That doesn’t look like an API key — it has spaces in it. Copy just the key \
                  and paste it again."
            .to_string(),
    });
}

fn key_saved(stage: &mut Stage) {
    key_paste(stage);
    stage.type_into(Role::PasswordInput, "API key", "mai-4f9c2e7a1b3d5f80");
    stage.click("Connect");
    let mut user = with_key(ready_user().task_runner);
    user.credentials.found = Some(KeyOrigin::PolyWrightKeychain);
    stage.launcher_says(LauncherEvent::UserSetup(user));
}

fn runner(stage: &mut Stage) {
    connect(stage, with_key(runner_missing()));
    stage.click("Use it");
}

fn runner_checked(stage: &mut Stage) {
    runner(stage);
    stage.click("Check again");
    stage.launcher_says(LauncherEvent::UserSetup(with_key(ready_user().task_runner)));
}

/// "Get connected" with the key found and used, while the user's Leviath
/// leaves Meta out of its provider preference.
fn meta_left_out(stage: &mut Stage) {
    let user = UserSetup {
        meta_preference: fixtures::meta_left_out(),
        ..with_key(ready_user().task_runner)
    };
    connect(stage, user);
    walk(stage, &["Use it", "Details"]);
}

/// The same, asking to confirm "Let specialists use Meta".
fn meta_confirm(stage: &mut Stage) {
    meta_left_out(stage);
    stage.click("Let specialists use Meta");
}

/// A key pasted and shared into a fresh Leviath, which made Meta the
/// default provider.
fn meta_default(stage: &mut Stage) {
    key_paste(stage);
    stage.type_into(Role::PasswordInput, "API key", "mai-4f9c2e7a1b3d5f80");
    stage.click("Connect");
    let mut user = with_key(ready_user().task_runner);
    user.credentials.found = Some(KeyOrigin::PolyWrightKeychain);
    user.meta_preference = ProviderPreference::Preferred { made_default: true };
    stage.launcher_says(LauncherEvent::UserSetup(user));
}

fn done(stage: &mut Stage) {
    key_found(stage);
    walk(stage, &["Use it", "Continue"]);
}

/// The start-up check with just the key missing.
fn gate_key(stage: &mut Stage) {
    let mut user = ready_user();
    user.credentials = new_user().credentials;
    stage.launcher_says(LauncherEvent::UserSetup(user));
}

/// The start-up check with just the task runner missing.
fn gate_runner(stage: &mut Stage) {
    let user = UserSetup {
        task_runner: runner_missing(),
        ..ready_user()
    };
    stage.launcher_says(LauncherEvent::UserSetup(user));
}

//! The Settings dialog.

use polywright_ui::SettingsSection;

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// Settings' scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("settings", Launch::Project, settings),
        Scene::app("settings-model", Launch::Project, settings_model),
        Scene::app("settings-setup", Launch::Project, settings_setup),
        Scene::app("settings-start", Launch::Start, settings_start),
    ]
}

/// Open the dialog at `section`.
fn open(stage: &mut Stage, section: SettingsSection) {
    stage.harness.state_mut().open_settings(Some(section));
    stage.settle();
}

fn settings_model(stage: &mut Stage) {
    common::answer(stage, Startup::default());
    open(stage, SettingsSection::Model);
}

fn settings_start(stage: &mut Stage) {
    stage.settle();
    open(stage, SettingsSection::General);
}

fn settings(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    open(stage, SettingsSection::General);
}

fn settings_setup(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            report: fixtures::missing_report(),
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    open(stage, SettingsSection::Setup);
}

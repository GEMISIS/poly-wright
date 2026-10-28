//! Whole panels: the Brand Assets master-detail (a row selected, then a
//! region), a sprite editor, a level editor, a check runner with its
//! approval, the outputs inbox, History's timeline, a panel whose spec has
//! problems with its Spec drawer open, and Settings > Workspace.

use polywright_ui::SettingsSection;

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// The panels' scenes.
pub fn scenes() -> Vec<Scene> {
    vec![Scene::app(
        "settings-workspace",
        Launch::Project,
        settings_workspace,
    )]
}

/// Settings > Workspace, where new panels' files go.
fn settings_workspace(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    stage
        .harness
        .state_mut()
        .open_settings(Some(SettingsSection::Workspace));
    stage.settle();
}

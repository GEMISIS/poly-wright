//! The Settings dialog, section by section, and the setup checklist in full
//! and compact.

use eframe::egui::accesskit::Role;
use eframe::egui::os::OperatingSystem;
use egui_kittest::kittest::Queryable;
use polywright_core::Event;
use polywright_core::settings::CredentialSource;
use polywright_core::setup::{BackendStatus, SetupReport};
use polywright_ui::SettingsSection;

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// Settings' scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("settings", Launch::Project, settings),
        Scene::app("settings-mac-hover", Launch::Project, settings_mac_hover),
        Scene::app("settings-windows", Launch::Project, settings_windows),
        Scene::app("settings-windows-hover", Launch::Project, settings_windows_hover),
        Scene::app("settings-linux", Launch::Project, settings_linux),
        Scene::app("settings-start", Launch::Start, settings_start),
        Scene::app("settings-start-advanced", Launch::Start, settings_start_advanced),
        Scene::app("settings-model", Launch::Project, settings_model),
        Scene::app("settings-model-missing", Launch::Project, settings_model_missing),
        Scene::app("settings-model-saving", Launch::Project, settings_model_saving),
        Scene::app("settings-model-saved", Launch::Project, settings_model_saved),
        Scene::app("settings-model-contributor", Launch::Project, settings_contributor),
        Scene::app("settings-project", Launch::Project, settings_project),
        Scene::app("settings-decisions", Launch::Project, settings_decisions),
        Scene::app("settings-setup", Launch::Project, settings_setup),
        Scene::app("settings-setup-ready", Launch::Project, settings_setup_ready),
        Scene::app("settings-setup-loading", Launch::Project, settings_setup_loading),
        Scene::app("settings-advanced", Launch::Project, settings_advanced),
        Scene::app("checklist-compact-partial", Launch::Project, compact_partial),
        Scene::app("checklist-compact-ready", Launch::Project, compact_ready),
        Scene::app("checklist-compact-loading", Launch::Project, compact_loading),
    ]
}

/// Open the dialog at `section`.
fn open(stage: &mut Stage, section: SettingsSection) {
    stage.harness.state_mut().open_settings(Some(section));
    stage.settle();
}

/// A project answered with `report`, the drawer closed so the page shows.
fn project(stage: &mut Stage, report: SetupReport) {
    common::answer(
        stage,
        Startup {
            report,
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
}

/// Type `text` at the end of the field named `name`.
fn type_into(stage: &mut Stage, role: Role, name: &str, text: &str) {
    let field = stage.harness.get_by_role_and_label(role, name);
    field.focus();
    field.type_text(text);
    stage.settle();
}

fn settings(stage: &mut Stage) {
    project(stage, fixtures::ready_report());
    open(stage, SettingsSection::General);
}

/// Settings on `os`, with the pointer over its close control when `hover`.
fn settings_on(stage: &mut Stage, os: OperatingSystem, hover: bool) {
    stage.harness.ctx.set_os(os);
    settings(stage);
    if hover {
        stage.hover("Close Settings");
    }
}

fn settings_mac_hover(stage: &mut Stage) {
    settings_on(stage, OperatingSystem::Mac, true);
}

fn settings_windows(stage: &mut Stage) {
    settings_on(stage, OperatingSystem::Windows, false);
}

fn settings_windows_hover(stage: &mut Stage) {
    settings_on(stage, OperatingSystem::Windows, true);
}

fn settings_linux(stage: &mut Stage) {
    settings_on(stage, OperatingSystem::Nix, false);
}

fn settings_start(stage: &mut Stage) {
    stage.settle();
    open(stage, SettingsSection::General);
}

fn settings_start_advanced(stage: &mut Stage) {
    stage.settle();
    open(stage, SettingsSection::Advanced);
}

fn settings_model(stage: &mut Stage) {
    project(stage, fixtures::ready_report());
    open(stage, SettingsSection::Model);
}

fn settings_model_missing(stage: &mut Stage) {
    project(stage, fixtures::missing_report());
    open(stage, SettingsSection::Model);
}

fn settings_model_saving(stage: &mut Stage) {
    project(stage, fixtures::missing_report());
    open(stage, SettingsSection::Model);
    type_into(stage, Role::PasswordInput, "API key", "sk-northstar-key");
    stage.click("Also use this key for specialists");
    stage.click("Save key");
}

fn settings_model_saved(stage: &mut Stage) {
    project(stage, fixtures::ready_report());
    open(stage, SettingsSection::Model);
    stage.click("PolyWright only");
    let mut report = fixtures::ready_report();
    report.credentials.source = CredentialSource::PolyWright;
    stage.emit(Event::Setup(report));
    stage.settle();
}

fn settings_contributor(stage: &mut Stage) {
    project(stage, fixtures::ready_report());
    open(stage, SettingsSection::Model);
    type_into(stage, Role::TextInput, "Model", "-contributor");
    stage.click("Save model");
}

fn settings_project(stage: &mut Stage) {
    project(stage, fixtures::ready_report());
    open(stage, SettingsSection::Project);
}

fn settings_decisions(stage: &mut Stage) {
    project(stage, fixtures::ready_report());
    open(stage, SettingsSection::Decisions);
}

fn settings_setup(stage: &mut Stage) {
    let report = SetupReport {
        git_repo: false,
        ..fixtures::missing_report()
    };
    project(stage, report);
    open(stage, SettingsSection::Setup);
}

fn settings_setup_ready(stage: &mut Stage) {
    project(stage, fixtures::ready_report());
    open(stage, SettingsSection::Setup);
}

fn settings_setup_loading(stage: &mut Stage) {
    let report = SetupReport {
        backend: BackendStatus::Unknown,
        ..fixtures::ready_report()
    };
    project(stage, report);
    open(stage, SettingsSection::Setup);
}

fn settings_advanced(stage: &mut Stage) {
    project(stage, fixtures::ready_report());
    open(stage, SettingsSection::Advanced);
}

fn compact_partial(stage: &mut Stage) {
    let report = SetupReport {
        git_repo: false,
        ..fixtures::missing_report()
    };
    project(stage, report);
}

fn compact_ready(stage: &mut Stage) {
    project(stage, fixtures::ready_report());
}

fn compact_loading(stage: &mut Stage) {
    stage.drain_commands();
    stage.settle();
    stage.click("Close the Project Agent");
}

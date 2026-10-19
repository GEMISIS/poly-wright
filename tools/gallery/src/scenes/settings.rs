//! The Settings dialog, section by section, and the setup checklist in full
//! and compact.

use eframe::egui::accesskit::Role;
use eframe::egui::os::OperatingSystem;
use egui_kittest::kittest::{NodeT, Queryable};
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
        Scene::app(
            "settings-windows-hover",
            Launch::Project,
            settings_windows_hover,
        ),
        Scene::app("settings-linux", Launch::Project, settings_linux),
        Scene::app("settings-start", Launch::Start, settings_start),
        Scene::app(
            "settings-start-advanced",
            Launch::Start,
            settings_start_advanced,
        ),
        Scene::app("settings-model", Launch::Project, settings_model),
        Scene::app(
            "settings-model-missing",
            Launch::Project,
            settings_model_missing,
        ),
        Scene::app(
            "settings-model-saving",
            Launch::Project,
            settings_model_saving,
        ),
        Scene::app(
            "settings-model-saved",
            Launch::Project,
            settings_model_saved,
        ),
        Scene::app(
            "settings-model-contributor",
            Launch::Project,
            settings_contributor,
        ),
        Scene::app("settings-project", Launch::Project, settings_project),
        Scene::app("settings-decisions", Launch::Project, settings_decisions),
        Scene::app("settings-unattended-off", Launch::Project, unattended_off),
        Scene::app("settings-unattended-on", Launch::Project, unattended_on),
        Scene::app(
            "settings-unattended-confirm",
            Launch::Project,
            unattended_confirm,
        ),
        Scene::app(
            "settings-start-decisions",
            Launch::Start,
            settings_start_decisions,
        ),
        Scene::app("settings-setup", Launch::Project, settings_setup),
        Scene::app(
            "settings-setup-ready",
            Launch::Project,
            settings_setup_ready,
        ),
        Scene::app(
            "settings-setup-loading",
            Launch::Project,
            settings_setup_loading,
        ),
        Scene::app("settings-setup-meta", Launch::Project, settings_setup_meta),
        Scene::app(
            "settings-setup-meta-confirm",
            Launch::Project,
            settings_setup_meta_confirm,
        ),
        Scene::app(
            "settings-setup-meta-adding",
            Launch::Project,
            settings_setup_meta_adding,
        ),
        Scene::app("settings-advanced", Launch::Project, settings_advanced),
        Scene::app(
            "checklist-compact-partial",
            Launch::Project,
            compact_partial,
        ),
        Scene::app("checklist-compact-ready", Launch::Project, compact_ready),
        Scene::app(
            "checklist-compact-loading",
            Launch::Project,
            compact_loading,
        ),
        Scene::app("checklist-compact-meta", Launch::Project, compact_meta),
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

/// Decisions & autonomy in a project window, scrolled to the switch for
/// running commands without asking, which is `on` or not.
fn unattended(stage: &mut Stage, on: bool) {
    let report = SetupReport {
        run_without_asking: on,
        ..fixtures::ready_report()
    };
    project(stage, report);
    open(stage, SettingsSection::Decisions);
    reveal(stage, "Let agents run commands without asking");
}

/// Scroll the control named `label` into view.
fn reveal(stage: &mut Stage, label: &str) {
    let control = stage
        .harness
        .query_all_by_label(label)
        .find(|node| node.accesskit_node().role() != Role::Label);
    if let Some(node) = control {
        node.scroll_to_me();
    }
    stage.settle();
}

fn unattended_off(stage: &mut Stage) {
    unattended(stage, false);
}

fn unattended_on(stage: &mut Stage) {
    unattended(stage, true);
}

fn unattended_confirm(stage: &mut Stage) {
    unattended(stage, false);
    stage.click("Let agents run commands without asking");
}

fn settings_start_decisions(stage: &mut Stage) {
    stage.settle();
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

/// Settings > Setup for a ready project whose Leviath leaves Meta out of
/// its provider preference, with the row's Details open.
fn settings_setup_meta(stage: &mut Stage) {
    project(stage, fixtures::meta_left_out_report());
    open(stage, SettingsSection::Setup);
    stage.click("Details");
}

/// Click the button named `label` that is highest on screen, or with
/// `lowest` the lowest: Settings' own rather than the compact checklist's
/// link behind it, then the confirming popover's under it.
fn press(stage: &mut Stage, label: &str, lowest: bool) {
    let mut buttons: Vec<_> = stage
        .harness
        .query_all_by_label(label)
        .filter(|node| node.accesskit_node().role() == Role::Button)
        .collect();
    buttons.sort_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    let button = match lowest {
        true => buttons.pop(),
        false => buttons.into_iter().next(),
    };
    match button {
        Some(node) => node.click(),
        None => eprintln!("    (no button named {label:?})"),
    }
    stage.settle();
}

/// The same, asking to confirm "Let specialists use Meta".
fn settings_setup_meta_confirm(stage: &mut Stage) {
    project(stage, fixtures::meta_left_out_report());
    open(stage, SettingsSection::Setup);
    press(stage, "Let specialists use Meta", false);
}

/// The same, confirmed: Meta is being added.
fn settings_setup_meta_adding(stage: &mut Stage) {
    settings_setup_meta_confirm(stage);
    press(stage, "Let specialists use Meta", true);
}

fn compact_meta(stage: &mut Stage) {
    project(stage, fixtures::meta_left_out_report());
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

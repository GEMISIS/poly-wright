//! The Settings dialog, section by section, and the setup checklist in full
//! and compact.

use eframe::egui::accesskit::Role;
use eframe::egui::os::OperatingSystem;
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::Event;
use polywright_core::capability::limits::{LimitSource, Limits, MediaLimit, note_take};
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
        Scene::app("settings-providers", Launch::Project, settings_providers),
        Scene::app(
            "settings-providers-missing",
            Launch::Project,
            settings_providers_missing,
        ),
        Scene::app(
            "settings-providers-add-key",
            Launch::Project,
            settings_providers_add_key,
        ),
        Scene::app(
            "settings-providers-saving",
            Launch::Project,
            settings_providers_saving,
        ),
        Scene::app(
            "settings-providers-signing-in",
            Launch::Project,
            settings_providers_signing_in,
        ),
        Scene::app(
            "settings-providers-remove",
            Launch::Project,
            settings_providers_remove,
        ),
        Scene::app(
            "settings-providers-check-again",
            Launch::Project,
            settings_providers_check_again,
        ),
        Scene::app(
            "settings-providers-stopped",
            Launch::Project,
            settings_providers_stopped,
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
        Scene::app(
            "settings-setup-left-out",
            Launch::Project,
            settings_setup_left_out,
        ),
        Scene::app(
            "settings-setup-left-out-adding",
            Launch::Project,
            settings_setup_left_out_adding,
        ),
        Scene::app(
            "settings-setup-left-out-elsewhere",
            Launch::Project,
            settings_setup_left_out_elsewhere,
        ),
        Scene::app("settings-advanced", Launch::Project, settings_advanced),
        Scene::app("settings-media-limit-found", Launch::Project, limit_found),
        Scene::app(
            "settings-media-limit-unknown",
            Launch::Project,
            limit_unknown,
        ),
        Scene::app(
            "settings-media-limit-corrected",
            Launch::Project,
            limit_corrected,
        ),
        Scene::app("settings-media-limit-seen", Launch::Project, limit_seen),
        Scene::app(
            "settings-media-limit-seen-end",
            Launch::Project,
            limit_seen_end,
        ),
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
        Scene::app(
            "checklist-compact-left-out",
            Launch::Project,
            compact_left_out,
        ),
    ]
}

/// Open the dialog at `section`.
pub(super) fn open(stage: &mut Stage, section: SettingsSection) {
    stage.harness.state_mut().open_settings(Some(section));
    stage.settle();
}

/// A project answered with `report`, the drawer closed so the page shows.
pub(super) fn project(stage: &mut Stage, report: SetupReport) {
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

/// Providers & model with an OpenRouter key from the environment and a
/// ChatGPT sign-in, ChatGPT the default.
fn settings_providers(stage: &mut Stage) {
    project(stage, fixtures::both_connected_report());
    open(stage, SettingsSection::Model);
}

/// Providers & model with nothing connected.
fn settings_providers_missing(stage: &mut Stage) {
    project(stage, fixtures::missing_report());
    open(stage, SettingsSection::Model);
}

/// The OpenRouter key form open, with a key too short to save.
fn settings_providers_add_key(stage: &mut Stage) {
    settings_providers_missing(stage);
    stage.click("Add a key for OpenRouter");
    type_into(stage, Role::PasswordInput, "OpenRouter API key", "sk-or-v1");
}

/// A key being saved.
fn settings_providers_saving(stage: &mut Stage) {
    settings_providers_add_key(stage);
    type_into(
        stage,
        Role::PasswordInput,
        "OpenRouter API key",
        "-4f9c2e7a1b3d5f80",
    );
    stage.click("Save the OpenRouter key");
}

/// Waiting for the user to finish signing in to ChatGPT in the browser.
fn settings_providers_signing_in(stage: &mut Stage) {
    project(stage, fixtures::ready_report());
    open(stage, SettingsSection::Model);
    stage.click("Sign in to ChatGPT (OpenAI)");
}

/// A key saved that the report does not show, with Check again.
fn settings_providers_check_again(stage: &mut Stage) {
    settings_providers_saving(stage);
    stage.emit(Event::Setup(fixtures::missing_report()));
    stage.emit(Event::ProviderDone {
        provider: "openrouter".to_string(),
        note: None,
    });
    stage.settle();
}

/// The user stopped waiting for a ChatGPT sign-in.
fn settings_providers_stopped(stage: &mut Stage) {
    settings_providers_signing_in(stage);
    stage.click("Stop waiting for ChatGPT (OpenAI)");
}

/// Asking to confirm removing the OpenRouter key.
fn settings_providers_remove(stage: &mut Stage) {
    project(stage, fixtures::ready_report());
    open(stage, SettingsSection::Model);
    stage.click("Remove the OpenRouter key");
}

fn settings_contributor(stage: &mut Stage) {
    project(stage, fixtures::ready_report());
    open(stage, SettingsSection::Model);
    type_into(
        stage,
        Role::TextInput,
        "Model override",
        "acme-coder-contributor",
    );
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
pub(super) fn reveal(stage: &mut Stage, label: &str) {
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

/// Settings > Setup for a ready project whose Leviath leaves OpenRouter out
/// of its provider preference, with the row's Details open.
fn settings_setup_left_out(stage: &mut Stage) {
    project(stage, fixtures::left_out_report());
    open(stage, SettingsSection::Setup);
    stage.click("Details");
}

/// Click the button named `label` that is highest on screen, or with
/// `lowest` the lowest: Settings' own rather than the compact checklist's
/// link behind it.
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

/// The same, once "Let specialists use it" was clicked: OpenRouter is
/// being added to the end of the order, with nothing to confirm.
fn settings_setup_left_out_adding(stage: &mut Stage) {
    project(stage, fixtures::left_out_report());
    open(stage, SettingsSection::Setup);
    press(stage, "Let specialists use it", false);
}

/// Settings > Setup for a project whose Leviath holds an xAI key the user
/// gave it themselves, left out of its provider order (the owner's config,
/// 2026-11-10): xAI isn't one of PolyWright's providers, and its row is
/// offered all the same, beside OpenRouter's.
fn settings_setup_left_out_elsewhere(stage: &mut Stage) {
    let report = SetupReport {
        specialists: vec![
            fixtures::left_out("openrouter", "OpenRouter"),
            fixtures::left_out("xai", "xAI"),
        ],
        ..fixtures::ready_report()
    };
    project(stage, report);
    open(stage, SettingsSection::Setup);
}

fn compact_left_out(stage: &mut Stage) {
    project(stage, fixtures::left_out_report());
}

/// Models & media told `limits`, scrolled to them.
fn media_limits(stage: &mut Stage, limits: Vec<MediaLimit>, web_research: bool) {
    project(stage, fixtures::ready_report());
    open(stage, SettingsSection::Media);
    let last = limits.last().map(|row| row.model.clone());
    stage.emit(Event::MediaLimits {
        limits,
        web_research,
    });
    stage.settle();
    if let Some(model) = last {
        let save = format!("Correct the limit of {model}");
        stage.harness.get_by_label(&save).scroll_to_me();
    }
    stage.settle();
}

/// A music model's limit found in its documentation.
fn limit_found(stage: &mut Stage) {
    let found = MediaLimit {
        model: "lyria-3-clip-preview".to_string(),
        seconds: Some(30.0),
        source: LimitSource::Documented {
            source_url: "https://ai.google.dev/gemini-api/docs/music-generation".to_string(),
        },
        least: None,
        landed: Vec::new(),
        learned: false,
    };
    let seen = MediaLimit {
        model: "stable-audio-2.5".to_string(),
        seconds: Some(47.0),
        source: LimitSource::Seen,
        least: None,
        landed: Vec::new(),
        learned: true,
    };
    media_limits(stage, vec![found, seen], true);
}

/// A music model being looked up, one not looked up yet, and a video
/// model whose documentation says nothing.
fn limit_unknown(stage: &mut Stage) {
    let unknown = |model: &str, source: LimitSource| MediaLimit {
        model: model.to_string(),
        seconds: None,
        source,
        least: None,
        landed: Vec::new(),
        learned: false,
    };
    let again =
        polywright_core::clock::Timestamp::now() + polywright_core::clock::Duration::days(29);
    let rows = vec![
        unknown("lyria-3-clip-preview", LimitSource::Looking),
        unknown("stable-audio-2.5", LimitSource::Unknown),
        unknown("veo-3.1-lite", LimitSource::NotSaid { again }),
    ];
    media_limits(stage, rows, true);
}

/// The user corrected a limit, over the page it came from, with another
/// correction typed.
fn limit_corrected(stage: &mut Stage) {
    let corrected = MediaLimit {
        model: "lyria-3-clip-preview".to_string(),
        seconds: Some(45.0),
        source: LimitSource::Corrected {
            source_url: Some("https://ai.google.dev/gemini-api/docs/music-generation".to_string()),
        },
        least: None,
        landed: Vec::new(),
        learned: false,
    };
    let documented = MediaLimit {
        model: "veo-3.1-lite".to_string(),
        seconds: Some(8.0),
        source: LimitSource::Documented {
            source_url: "https://ai.google.dev/gemini-api/docs/video".to_string(),
        },
        least: None,
        landed: Vec::new(),
        learned: false,
    };
    media_limits(stage, vec![corrected, documented], true);
    type_into(
        stage,
        Role::TextInput,
        "Seconds veo-3.1-lite makes at most",
        "6",
    );
}

/// [`limit_seen_end`], scrolled to its first row.
fn limit_seen(stage: &mut Stage) {
    limit_seen_end(stage);
    let first = "Forget what lyria-3-clip-preview was seen to make";
    stage.harness.get_by_label(first).scroll_to_me();
    stage.settle();
}

/// What takes showed: a model seen to make less than asked, one that made
/// a length as asked, one that made a length as asked and more than a
/// shorter ask, one seen both ways, and one held to its documentation with
/// nothing learned; each with something learned can forget it. Scrolled
/// to its last row.
fn limit_seen_end(stage: &mut Stage) {
    let row =
        |model: &str, seconds: Option<f64>, source: LimitSource, least: Option<f64>| MediaLimit {
            model: model.to_string(),
            seconds,
            source,
            least,
            landed: Vec::new(),
            learned: true,
        };
    // Rows of records the code makes, from takes in order: one that made
    // 48.2 s of 45 s and nothing else, and one that made 61 s of 60 s, then
    // 55 s of a 30 s ask, a miss the landed take does not show wrong.
    let learned = |model: &str, takes: &[(f64, f64)]| {
        let mut limits = Limits::new();
        let now = polywright_core::clock::Timestamp::now();
        for (n, take) in (0..).zip(takes) {
            note_take(
                &mut limits,
                model,
                *take,
                now + polywright_core::clock::Duration::minutes(n),
            );
        }
        MediaLimit::of(model, &limits[model])
    };
    let made = learned("lyria-3-pro-preview", &[(45.0, 48.17)]);
    let made_and_missed = learned("lyria-002", &[(60.0, 61.0), (30.0, 55.0)]);
    let documented = MediaLimit {
        model: "veo-3.1-lite".to_string(),
        seconds: Some(8.0),
        source: LimitSource::Documented {
            source_url: "https://ai.google.dev/gemini-api/docs/video".to_string(),
        },
        least: None,
        landed: Vec::new(),
        learned: false,
    };
    let rows = vec![
        row("lyria-3-clip-preview", Some(30.8), LimitSource::Seen, None),
        made,
        made_and_missed,
        row(
            "stable-audio-2.5",
            Some(62.7),
            LimitSource::Seen,
            Some(47.5),
        ),
        documented,
    ];
    media_limits(stage, rows, true);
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

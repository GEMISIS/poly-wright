//! A release build: no debug window, however it is asked for, and none of
//! the developer's tools in Settings > Advanced.

use eframe::egui::os::OperatingSystem;
use eframe::egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use polywright_audio::Cue;
use polywright_testkit::tracing_guard;

use super::{LaunchConfig, Rig, Setup, config};
use crate::debug;
use crate::menu::{MenuAction, MenuItem};
use crate::screens::settings::SettingsSection;
use crate::views::settings_view::advanced::{RUNNER, SHOW_DEBUG};

/// A release build's project window, asked for the debug window from the
/// first frame, with a fake native menu bar.
fn release() -> Rig {
    Setup {
        config: LaunchConfig {
            dev_build: false,
            debug_ui: true,
            ..config()
        },
        os: OperatingSystem::Mac,
        native_menu: true,
        tofu: true,
        ..Setup::default()
    }
    .build()
    .loaded()
}

#[test]
fn a_release_build_never_shows_the_debug_window() {
    let _trace = tracing_guard();
    let mut rig = release();
    assert!(!rig.has_label(debug::TITLE), "--debug-ui is ignored");
    assert!(!rig.app().prefs.debug_window);
    rig.harness.key_press(Key::F12);
    rig.harness.run();
    rig.harness.key_press_modifiers(
        Modifiers::COMMAND | Modifiers::MAC_CMD | Modifiers::ALT,
        Key::I,
    );
    rig.harness.run();
    assert!(!rig.has_label(debug::TITLE), "no shortcut opens it");
    rig.menu
        .try_lock()
        .expect("menu")
        .push(MenuAction::ToggleDebug);
    rig.harness.run();
    assert!(!rig.app().prefs.debug_window, "nor a stray menu command");
    assert!(!rig.has_label(debug::TITLE));
}

#[test]
fn a_release_build_s_view_menu_has_no_debug_window() {
    let _trace = tracing_guard();
    let rig = release();
    let synced = rig.synced.try_lock().expect("synced");
    let menus = synced.last().expect("the menu bar was synced");
    let view = menus
        .iter()
        .find(|menu| menu.label == "View")
        .expect("a View menu");
    assert!(view.items.iter().all(|item| !matches!(
        item,
        MenuItem::Action {
            action: MenuAction::ToggleDebug,
            ..
        }
    )));
}

#[test]
fn a_release_build_s_advanced_settings_keep_only_the_runner_and_storage() {
    let _trace = tracing_guard();
    let mut rig = release();
    rig.harness
        .state_mut()
        .open_settings(Some(SettingsSection::Advanced));
    rig.harness.run();
    assert!(rig.has_label(RUNNER));
    assert!(rig.has_label("Your settings"));
    assert!(!rig.has_label(SHOW_DEBUG));
    assert!(
        !rig.has_label_containing("No frame times yet."),
        "no timing"
    );
    let play = format!("Play {}", Cue::Done.label());
    assert!(rig.harness.query_by_label(&play).is_none(), "no cues");
}

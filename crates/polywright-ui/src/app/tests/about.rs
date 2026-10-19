//! The About dialog: what it says, where its buttons go, and the version
//! line it copies.

use eframe::egui::os::OperatingSystem;
use eframe::egui::{Event, Key, Modifiers, OutputCommand, PointerButton, Pos2, pos2};
use polywright_testkit::tracing_guard;

use super::{Rig, Setup};
use crate::screens::about::{
    CLOSE, COPIED, COPY, FONTS, LICENSE, TAGLINE, VERSION, authors, build_label, os_name,
    version_info,
};

/// Every platform a dialog's close control is drawn for.
pub(super) const PLATFORMS: [OperatingSystem; 3] = [
    OperatingSystem::Mac,
    OperatingSystem::Windows,
    OperatingSystem::Nix,
];

/// A loaded project window on `os`.
pub(super) fn rig_on(os: OperatingSystem) -> Rig {
    Setup {
        os,
        ..Setup::default()
    }
    .build()
    .loaded()
}

/// Point at `pos`, then press and release the primary button there.
pub(super) fn click_at(rig: &mut Rig, pos: Pos2) {
    rig.harness.hover_at(pos);
    rig.harness.run();
    for pressed in [true, false] {
        rig.harness.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    rig.harness.run();
}

/// The text the last frame put on the clipboard, if any.
fn copied(rig: &Rig) -> Option<String> {
    rig.harness
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|command| match command {
            OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
}

/// The URL the last frame asked to open, if any.
fn opened(rig: &Rig) -> Option<String> {
    rig.harness
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|command| match command {
            OutputCommand::OpenUrl(open) => Some(open.url.clone()),
            _ => None,
        })
}

#[test]
fn about_names_the_app_its_maker_and_its_licences() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.harness.state_mut().open_about();
    rig.harness.run();
    assert!(rig.app().about_open());
    assert!(rig.has_label(TAGLINE));
    assert!(rig.has_label("Made by Gerald McAlister"), "no email");
    assert!(!rig.has_label_containing("@"));
    assert!(rig.has_label(LICENSE));
    assert!(rig.has_label(FONTS));
    assert!(rig.has_label(&format!(
        "Version {VERSION} ({})",
        build_label(crate::screens::about::COMMIT)
    )));
}

#[test]
fn about_s_buttons_report_a_bug_open_github_and_copy_the_version() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.harness.state_mut().open_about();
    rig.harness.run();
    rig.control("GitHub").click();
    rig.harness.step();
    assert_eq!(opened(&rig).as_deref(), Some(crate::menu::REPOSITORY_URL));
    rig.control(COPY).click();
    rig.harness.step();
    let info = copied(&rig).expect("copied");
    assert!(
        info.starts_with(&format!("PolyWright {VERSION} (")),
        "{info}"
    );
    rig.harness.run();
    assert!(rig.has_label(COPIED));
    rig.harness.key_press(Key::Escape);
    rig.harness.run();
    assert!(!rig.app().about_open(), "Escape closes it");

    // Report a Bug opens Report a problem in its place.
    rig.harness.state_mut().open_about();
    rig.harness.run();
    rig.control("Report a Bug").click();
    rig.harness.run();
    assert!(!rig.app().about_open());
    assert!(rig.app().report_open());
}

#[test]
fn about_closes_with_its_own_control_on_every_platform() {
    let _trace = tracing_guard();
    for os in PLATFORMS {
        let mut rig = rig_on(os);
        rig.harness.state_mut().open_about();
        rig.harness.run();
        assert!(rig.app().about_open(), "{os:?}");
        rig.control(CLOSE).click();
        rig.harness.run();
        assert!(
            !rig.app().about_open(),
            "{os:?}: the close control closes it"
        );
    }
}

#[test]
fn a_click_outside_about_closes_it() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.harness.state_mut().open_about();
    rig.harness.run();
    click_at(&mut rig, pos2(20.0, 780.0));
    assert!(!rig.app().about_open());
}

#[test]
fn the_version_line_reads_like_a_bug_report_wants_it() {
    assert_eq!(
        version_info("macos", "aarch64", None),
        format!("PolyWright {VERSION} (macOS aarch64, development build)")
    );
    assert_eq!(
        version_info("windows", "x86_64", Some("0123456789abcdef")),
        format!("PolyWright {VERSION} (Windows x86_64, 0123456)")
    );
    assert_eq!(os_name("linux"), "Linux");
    assert_eq!(os_name("freebsd"), "freebsd");
    assert_eq!(build_label(Some("  ")), "development build");
}

#[test]
fn authors_lose_their_email_addresses() {
    assert_eq!(authors("Ada Lovelace <ada@example.com>"), "Ada Lovelace");
    assert_eq!(
        authors("Ada <a@x.org>:Grace Hopper:Alan <t@x.org>"),
        "Ada, Grace Hopper and Alan"
    );
    assert_eq!(authors(""), "the PolyWright authors");
}

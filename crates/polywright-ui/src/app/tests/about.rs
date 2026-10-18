//! The About dialog: what it says, where its buttons go, and the version
//! line it copies.

use eframe::egui::{Key, OutputCommand};
use polywright_testkit::tracing_guard;

use super::Rig;
use crate::screens::about::{
    COPIED, COPY, FONTS, LICENSE, TAGLINE, VERSION, authors, build_label, os_name, version_info,
};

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
    rig.control("Report a Bug").click();
    rig.harness.step();
    assert_eq!(opened(&rig).as_deref(), Some(crate::menu::REPORT_BUG_URL));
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

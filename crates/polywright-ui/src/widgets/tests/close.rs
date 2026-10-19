//! A dialog's close control on each platform: where it sits, what it is
//! called, and that pointing at it, pressing it and clicking it behave.

use eframe::egui;
use egui::os::OperatingSystem;
use egui::{Rect, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

use super::super::*;
use crate::tests::themed;

/// The dialog every test draws the control over.
const DIALOG: Rect = Rect::from_min_max(pos2(100.0, 80.0), pos2(520.0, 480.0));

/// A dialog's frame with the control over it, counting clicks.
fn dialog(ui: &mut Ui, clicks: &mut usize) {
    let p = crate::theme::colors(ui);
    ui.painter()
        .rect_filled(DIALOG, crate::theme::radius::DIALOG, p.overlay);
    if dialog_close(ui, DIALOG, "Close the dialog").clicked() {
        *clicks += 1;
    }
}

/// The dialog on `os`.
fn on(os: OperatingSystem) -> Harness<'static, usize> {
    let mut harness = themed(dialog, 0);
    harness.ctx.set_os(os);
    harness.run();
    harness
}

#[test]
fn each_platform_has_its_own_style() {
    assert_eq!(CloseStyle::for_os(OperatingSystem::Mac), CloseStyle::Mac);
    assert_eq!(CloseStyle::for_os(OperatingSystem::IOS), CloseStyle::Mac);
    assert_eq!(
        CloseStyle::for_os(OperatingSystem::Windows),
        CloseStyle::Windows
    );
    for other in [
        OperatingSystem::Nix,
        OperatingSystem::Android,
        OperatingSystem::Unknown,
    ] {
        assert_eq!(CloseStyle::for_os(other), CloseStyle::Gnome, "{other:?}");
    }
    assert!(CloseStyle::Mac.leading());
    assert!(!CloseStyle::Windows.leading());
    assert!(!CloseStyle::Gnome.leading());
}

#[test]
fn the_mac_close_button_leads_at_the_top_left() {
    let rect = CloseStyle::Mac.rect(DIALOG);
    assert_eq!(rect.size(), vec2(close::MAC_LIGHT, close::MAC_LIGHT));
    assert_eq!(rect.center(), pos2(120.0, 100.0));
    assert_eq!(CloseStyle::Mac.reach(), 26.0);
}

#[test]
fn the_windows_close_button_fills_the_top_right_corner() {
    let rect = CloseStyle::Windows.rect(DIALOG);
    assert_eq!(rect.size(), close::WINDOWS_BUTTON);
    assert_eq!(rect.right_top(), DIALOG.right_top());
    assert_eq!(CloseStyle::Windows.reach(), 32.0);
}

#[test]
fn the_gnome_close_button_is_round_at_the_top_right() {
    let rect = CloseStyle::Gnome.rect(DIALOG);
    assert_eq!(rect.size(), vec2(close::GNOME_BUTTON, close::GNOME_BUTTON));
    assert_eq!(rect.right_top(), DIALOG.right_top() + vec2(-12.0, 12.0));
    assert_eq!(CloseStyle::Gnome.reach(), 36.0);
}

#[test]
fn on_every_platform_it_is_a_named_button_where_its_style_puts_it() {
    for os in [
        OperatingSystem::Mac,
        OperatingSystem::Windows,
        OperatingSystem::Nix,
    ] {
        let mut harness = on(os);
        let node = harness.get_by_label("Close the dialog");
        assert_eq!(node.accesskit_node().role(), egui::accesskit::Role::Button);
        let bounds = node.accesskit_node().raw_bounds().expect("placed");
        let expected = CloseStyle::for_os(os).rect(DIALOG);
        assert_eq!(
            pos2(bounds.x0 as f32, bounds.y0 as f32),
            expected.min,
            "{os:?}"
        );
        node.hover();
        harness.run();
        harness.get_by_label("Close the dialog").click();
        harness.run();
        assert_eq!(*harness.state(), 1, "{os:?}: one click, one close");
    }
}

#[test]
fn pointing_at_the_mac_lights_shows_the_close_glyph_without_closing() {
    let mut harness = on(OperatingSystem::Mac);
    // Over the zoom light, which belongs to the group but is not the button.
    harness.hover_at(pos2(160.0, 100.0));
    harness.run();
    harness.get_by_label("Close the dialog").hover();
    harness.run();
    assert_eq!(*harness.state(), 0);
}

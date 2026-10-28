//! Menus and confirmations.

use eframe::egui;
use egui::PointerButton;
use egui_kittest::kittest::Queryable;

use super::super::*;
use super::themed;
use crate::icons::Icon;

/// What the menus under test change.
#[derive(Default)]
struct Desk {
    chosen: Vec<&'static str>,
    confirming: bool,
    deleting: bool,
    answers: Vec<(&'static str, bool)>,
}

fn desk_ui(ui: &mut Ui, desk: &mut Desk) {
    more_menu(ui, "Roadmap actions", |ui| {
        if menu_item(ui, Some(Icon::Plus), "Rename…", false).clicked() {
            desk.chosen.push("Rename");
        }
        if menu_item(ui, None, "Remove panel", true).clicked() {
            desk.chosen.push("Remove");
        }
        ui.add_enabled_ui(false, |ui| {
            menu_item(ui, None, "Unavailable", false);
            menu_item(ui, None, "Unavailable danger", true);
        });
    });
    let row = Button::ghost("Row").show(ui);
    context_menu(&row, |ui| {
        if menu_item(ui, None, "Move up", false).clicked() {
            desk.chosen.push("Move up");
        }
    });
    let apply = Button::primary("Apply changes").show(ui);
    if apply.clicked() {
        desk.confirming = true;
    }
    let ask = Confirm {
        title: "Apply these changes?",
        body: "This merges them into your branch.",
        confirm: "Apply",
        destructive: false,
    };
    if let Some(answer) = confirm_popover(&apply, &mut desk.confirming, ask) {
        desk.answers.push(("apply", answer));
    }
    let discard = Button::destructive("Discard").show(ui);
    if discard.clicked() {
        desk.deleting = true;
    }
    let ask = Confirm {
        title: "Discard these changes?",
        body: "This can't be undone.",
        confirm: "Discard changes",
        destructive: true,
    };
    if let Some(answer) = confirm_popover(&discard, &mut desk.deleting, ask) {
        desk.answers.push(("discard", answer));
    }
}

#[test]
fn a_more_menu_opens_and_its_items_act() {
    let mut harness = themed(desk_ui, Desk::default());
    assert!(harness.query_by_label("Rename…").is_none());
    harness.get_by_label("Roadmap actions").click();
    harness.run();
    harness.get_by_label("Rename…").hover();
    harness.run();
    harness.get_by_label("Rename…").click();
    harness.run();
    harness.get_by_label("Roadmap actions").click();
    harness.run();
    harness.get_by_label("Remove panel").hover();
    harness.run();
    harness.get_by_label("Remove panel").click();
    harness.run();
    assert_eq!(harness.state().chosen, ["Rename", "Remove"]);
}

#[test]
fn a_right_click_opens_the_context_menu() {
    let mut harness = themed(desk_ui, Desk::default());
    harness
        .get_by_label("Row")
        .click_button(PointerButton::Secondary);
    harness.run();
    harness.get_by_label("Move up").click();
    harness.run();
    assert_eq!(harness.state().chosen, ["Move up"]);
}

#[test]
fn a_confirmation_answers_once_and_closes() {
    let mut harness = themed(desk_ui, Desk::default());
    harness.get_by_label("Apply changes").click();
    harness.run();
    assert!(harness.query_by_label("Apply these changes?").is_some());
    harness.get_by_label("Apply").click();
    harness.run();
    assert!(!harness.state().confirming);
    assert!(harness.query_by_label("Apply these changes?").is_none());

    harness.get_by_label("Discard").click();
    harness.run();
    harness.get_by_label("Cancel").click();
    harness.run();
    assert!(!harness.state().deleting);

    harness.get_by_label("Discard").click();
    harness.run();
    harness.get_by_label("Discard changes").click();
    harness.run();
    assert_eq!(
        harness.state().answers,
        [("apply", true), ("discard", false), ("discard", true)]
    );
}

#[test]
fn escape_dismisses_a_confirmation_without_an_answer() {
    let mut harness = themed(desk_ui, Desk::default());
    harness.get_by_label("Apply changes").click();
    harness.run();
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(!harness.state().confirming);
    assert!(harness.state().answers.is_empty());
}

#[test]
fn a_popover_flips_to_stay_inside_the_bounds_it_is_given() {
    let bounds = egui::Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(500.0, 300.0));
    let mut harness = themed(
        move |ui: &mut Ui, open: &mut bool| {
            menu::set_popup_bounds(ui.ctx(), Some(bounds));
            let anchor = ui.put(
                egui::Rect::from_min_size(egui::pos2(480.0, 350.0), egui::vec2(100.0, 30.0)),
                |ui: &mut Ui| Button::primary("Save").show(ui),
            );
            let ask = Confirm {
                title: "Use this model?",
                body: "It trains on your data.",
                confirm: "Use it",
                destructive: false,
            };
            confirm_popover_end(&anchor, open, ask);
        },
        true,
    );
    harness.run();
    harness.run();
    let popover = harness.get_by_label("Use this model?").rect();
    assert!(bounds.contains_rect(popover), "{popover:?} in {bounds:?}");
}

#[test]
fn a_popover_with_no_side_that_fits_is_squeezed_in_on_the_preferred_one() {
    let bounds = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(100.0, 100.0));
    let anchor = egui::Rect::from_min_size(egui::pos2(40.0, 40.0), egui::vec2(20.0, 20.0));
    let corner = menu::place(
        egui::RectAlign::BOTTOM_START,
        bounds,
        anchor,
        egui::vec2(300.0, 300.0),
    );
    assert_eq!(corner, egui::pos2(0.0, 0.0));
}

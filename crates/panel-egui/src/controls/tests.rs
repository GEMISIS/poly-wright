use egui::Role;
use egui_kittest::kittest::{NodeT, Queryable};

use super::*;
use crate::tests::ui_harness;

#[test]
fn text_on_a_fill_reads() {
    assert_eq!(
        on(egui::Color32::from_rgb(0xf0, 0x4a, 0x5a)),
        egui::Color32::WHITE
    );
    assert_eq!(
        on(egui::Color32::from_rgb(0x20, 0x40, 0x90)),
        egui::Color32::WHITE
    );
    assert_ne!(
        on(egui::Color32::from_rgb(0xc0, 0xde, 0xff)),
        egui::Color32::WHITE
    );
}

#[derive(Default)]
struct State {
    clicked: u32,
    changed: u32,
    settled: u32,
    on: bool,
    number: f64,
    text: String,
    selected: Option<usize>,
    picked: Vec<bool>,
    tab: usize,
}

fn size() -> egui::Vec2 {
    egui::vec2(400.0, 300.0)
}

#[test]
fn buttons_click_unless_disabled() {
    let mut harness = ui_harness(State::default(), size(), |ui, s| {
        for (label, style, enabled) in [
            ("Go", ButtonStyle::Primary, true),
            ("Maybe", ButtonStyle::Secondary, true),
            ("Link", ButtonStyle::Plain, true),
            ("Off", ButtonStyle::Primary, false),
        ] {
            if button(ui, label, style, enabled).clicked() {
                s.clicked += 1;
            }
        }
    });
    harness.get_by_label("Go").click();
    harness.run_ok();
    harness.get_by_label("Link").click();
    harness.run_ok();
    harness.get_by_label("Maybe").click();
    harness.run_ok();
    assert_eq!(harness.state().clicked, 3);
    assert!(harness.get_by_label("Off").accesskit_node().is_disabled());
    assert_eq!(ButtonStyle::default(), ButtonStyle::Secondary);
}

#[test]
fn a_toggle_flips() {
    let mut harness = ui_harness(State::default(), size(), |ui, s| {
        if toggle(ui, "Approved", &mut s.on).changed() {
            s.changed += 1;
        }
    });
    harness.get_by_label("Approved").click();
    harness.run_ok();
    assert!(harness.state().on);
    assert_eq!(harness.state().changed, 1);
}

#[test]
fn numbers_are_a_field_or_a_slider() {
    let mut harness = ui_harness(State::default(), size(), |ui, s| {
        let field = NumberSpec {
            label: "Count",
            min: Some(0.0),
            max: None,
            step: None,
            slider: false,
            integer: true,
            unit: Some("pcs"),
        };
        number(ui, &field, &mut s.number);
        let mut other = 0.5;
        let slider = NumberSpec {
            label: "Amount",
            min: Some(0.0),
            max: Some(1.0),
            step: Some(0.25),
            slider: true,
            integer: false,
            unit: None,
        };
        number(ui, &slider, &mut other);
        let mut whole = 2.0;
        let whole_slider = NumberSpec {
            label: "Whole",
            min: Some(0.0),
            max: Some(5.0),
            step: None,
            slider: true,
            integer: true,
            unit: None,
        };
        number(ui, &whole_slider, &mut whole);
        let mut free = 0.3;
        let free_slider = NumberSpec {
            label: "Free",
            min: Some(0.0),
            max: Some(1.0),
            step: None,
            slider: true,
            integer: false,
            unit: None,
        };
        number(ui, &free_slider, &mut free);
        let mut loose = 1.5;
        let plain = NumberSpec {
            label: "Loose",
            min: None,
            max: None,
            step: Some(0.1),
            slider: false,
            integer: false,
            unit: None,
        };
        number(ui, &plain, &mut loose);
        // A table's cell: the field alone, its header says what it is.
        let bare = NumberSpec { label: "", ..plain };
        let at = ui.next_widget_position().x;
        let field = number(ui, &bare, &mut loose);
        assert!(field.rect.left() - at < 1.0, "no label before it");
        // Its caller names it (a cell, by its column and row).
        ui.ctx()
            .accesskit_node_builder(field.id, |node| node.set_label("Count 1"));
    });
    assert!(harness.query_by_label("Count").is_some());
    assert!(harness.query_all_by_role(Role::Slider).count() >= 2);
    // Keyboard on the focused drag value settles it.
    let spin = harness.get_all_by_role(Role::SpinButton).next().unwrap();
    spin.focus();
    harness.run_ok();
    assert!(harness.state().number >= 0.0);
}

#[test]
fn a_whole_number_slider_shows_no_decimals() {
    let harness = ui_harness(State::default(), size(), |ui, _| {
        let mut order = 2.0;
        let spec = NumberSpec {
            label: "Order",
            min: Some(1.0),
            max: Some(3.0),
            step: None,
            slider: true,
            integer: true,
            unit: None,
        };
        number(ui, &spec, &mut order);
    });
    let values: Vec<String> = harness
        .get_all_by_role(Role::SpinButton)
        .filter_map(|node| node.accesskit_node().value())
        .collect();
    assert_eq!(values, ["2"]);
}

#[test]
fn a_slider_with_a_long_unit_fits_a_narrow_column() {
    // Live run 11's SFX Duration, "0.40 seconds" in a column 280 wide:
    // the number ran past the card's edge.
    let width = 240.0;
    let harness = ui_harness(State::default(), egui::vec2(600.0, 200.0), move |ui, _| {
        // The app's spacing: its values are wider than egui's own.
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
        ui.spacing_mut().button_padding = egui::vec2(12.0, 4.0);
        ui.allocate_ui(egui::vec2(width, 100.0), |ui| {
            ui.set_width(width);
            let mut seconds = 0.4;
            let spec = NumberSpec {
                label: "Duration",
                min: Some(0.05),
                max: Some(10.0),
                step: Some(0.01),
                slider: true,
                integer: false,
                unit: Some("seconds"),
            };
            number(ui, &spec, &mut seconds);
        });
    });
    let right = harness
        .get_all_by_role(Role::SpinButton)
        .chain(harness.get_all_by_role(Role::Slider))
        .map(|node| node.rect().right())
        .fold(0.0_f32, f32::max);
    // The harness's own margin is where the column starts.
    let left = harness
        .get_by_role_and_label(Role::Label, "Duration")
        .rect()
        .left();
    assert!(
        right <= left + width + 0.5,
        "the number ends at {right}, past its column's {}",
        left + width
    );
}

#[test]
fn text_fields_are_single_or_multiline_and_labelled_or_not() {
    let mut harness = ui_harness(State::default(), size(), |ui, s| {
        let one = text_field(ui, Id::unique("one"), "Title", "", false, &mut s.text);
        if one.changed() {
            s.changed += 1;
        }
        if settled(&one) {
            s.settled += 1;
        }
        let mut notes = String::new();
        text_field(ui, Id::unique("two"), "Notes", "", true, &mut notes);
        let mut bare = String::new();
        text_field(
            ui,
            Id::unique("three"),
            "",
            "Say something",
            false,
            &mut bare,
        );
        // With neither a label nor a placeholder it still has a name, and
        // one filling its room says its placeholder.
        let mut unnamed = String::new();
        text_field(ui, Id::unique("four"), "", "", false, &mut unnamed);
        let mut filling = String::new();
        text_area_filling(ui, Id::unique("five"), "Write it", &mut filling);
    });
    assert!(harness.query_by_label(UNNAMED_TEXT).is_some());
    assert!(harness.query_by_label("Write it").is_some());
    assert!(harness.query_by_label("Title").is_some());
    assert!(harness.query_by_label("Notes").is_some());
    assert!(harness.query_by_label("Say something").is_some());
    let title = harness.get_by_role_and_label(Role::TextInput, "Title");
    title.focus();
    harness.run_ok();
    harness
        .get_by_role_and_label(Role::TextInput, "Title")
        .type_text("hello");
    harness.run_ok();
    assert_eq!(harness.state().text, "hello");
    assert!(harness.state().changed >= 1);
    harness.key_press(egui::Key::Enter);
    harness.run_ok();
    assert!(harness.state().settled >= 1);
}

#[test]
fn a_select_reports_the_option_picked() {
    let mut harness = ui_harness(State::default(), size(), |ui, s| {
        let options = vec!["red".to_owned(), "green".to_owned()];
        if select(ui, Id::unique("pick"), "Color", &options, &mut s.selected).changed() {
            s.changed += 1;
        }
        let mut none = None;
        select(ui, Id::unique("bare"), "", &options, &mut none);
        select_within(ui, Id::unique("narrow"), &options, &mut none, 60.0);
    });
    harness.get_by_label("Color").click();
    harness.run_ok();
    harness.get_by_label("green").click();
    harness.run_ok();
    assert_eq!(harness.state().selected, Some(1));
    assert_eq!(harness.state().changed, 1);
    assert_eq!(harness.query_all_by_label(CHOICE).count(), 2);
}

#[test]
fn chips_flip_one_option_each() {
    let mut harness = ui_harness(
        State {
            picked: vec![false, true],
            ..State::default()
        },
        size(),
        |ui, s| {
            let options = vec!["web".to_owned(), "print".to_owned()];
            let labelled = chips(ui, Id::unique("tags"), "Tags", &options, &mut s.picked);
            if labelled.changed() {
                s.changed += 1;
            }
            // Unlabelled, the chips alone: no blank line over them.
            let bare = chips(ui, Id::unique("bare"), "", &["x".to_owned()], &mut [false]);
            assert!(bare.rect.height() + 8.0 < labelled.rect.height());
        },
    );
    harness.get_by_label("web").click();
    harness.run_ok();
    assert_eq!(harness.state().picked, [true, true]);
    harness.get_by_label("print").click();
    harness.run_ok();
    assert_eq!(harness.state().picked, [true, false]);
    assert_eq!(harness.state().changed, 2);
}

#[test]
fn tabs_report_the_one_picked() {
    let mut harness = ui_harness(State::default(), size(), |ui, s| {
        let labels = vec!["One".to_owned(), "Two".to_owned()];
        if tabs(ui, Id::unique("tabs"), &labels, &mut s.tab).changed() {
            s.changed += 1;
        }
    });
    harness.get_by_label("Two").click();
    harness.run_ok();
    assert_eq!(harness.state().tab, 1);
    // Each is a tab to a reader.
    let tabs: Vec<String> = harness
        .query_all_by_role(Role::Tab)
        .map(|node| node.accesskit_node().label().unwrap_or_default())
        .collect();
    assert_eq!(tabs, ["One", "Two"]);
    // Picking the one already there changes nothing.
    harness.get_by_label("Two").click();
    harness.run_ok();
    assert_eq!(harness.state().changed, 1);
}

#[test]
fn a_box_of_text_is_as_tall_as_its_rows_say() {
    use serde_json::json;
    assert_eq!(Rows::of(None), Rows::DEFAULT);
    assert_eq!(
        Rows::of(Some(&json!({"min": 2, "max": 6}))),
        Rows { min: 2, max: 6 }
    );
    // One end given: the other is the default, never under the least.
    assert_eq!(
        Rows::of(Some(&json!({"min": 20}))),
        Rows { min: 20, max: 20 }
    );
    assert_eq!(Rows::of(Some(&json!({"max": 2}))), Rows { min: 2, max: 2 });
    assert_eq!(Rows::of(Some(&json!({"min": 3}))), Rows { min: 3, max: 14 });
    // Each end is kept to what a box can be, and nonsense is the default.
    assert_eq!(
        Rows::of(Some(&json!({"min": 0, "max": 9000}))),
        Rows { min: 1, max: 200 }
    );
    assert_eq!(Rows::of(Some(&json!({"min": "tall"}))), Rows::DEFAULT);
    assert_eq!(Rows::of(Some(&json!(7))), Rows::DEFAULT);

    let height = |rows: Rows, text: &str| {
        let state = State {
            text: text.to_owned(),
            ..State::default()
        };
        let harness = ui_harness(state, egui::vec2(400.0, 900.0), move |ui, s| {
            text_area(ui, Id::unique("box"), ("Notes", "Write"), rows, &mut s.text);
        });
        harness
            .get_by_role(Role::MultilineTextInput)
            .rect()
            .height()
    };
    // Empty, it is its least lines tall.
    let short = height(Rows { min: 2, max: 6 }, "");
    let tall = height(Rows { min: 8, max: 12 }, "");
    assert!(tall > short * 2.5, "{tall} over {short}");
    // It grows with its text.
    let long = "line\n".repeat(30);
    let grown = height(Rows { min: 2, max: 30 }, &long);
    assert!(grown > tall, "{grown} over {tall}");
}

#[test]
fn a_segmented_choice_shows_every_value_and_reports_the_one_picked() {
    let mut harness = ui_harness(State::default(), size(), |ui, s| {
        let options = vec!["Draft".to_owned(), "Final".to_owned()];
        if segmented(
            ui,
            Id::unique("status"),
            "Status",
            &options,
            &mut s.selected,
        )
        .changed()
        {
            s.changed += 1;
        }
        // With no label, the segments alone.
        let mut only = Some(0);
        segmented(ui, Id::unique("bare"), "", &options[..1], &mut only);
    });
    assert_eq!(harness.state().selected, None);
    assert!(harness.query_by_label("Status").is_some());
    // Each value is a radio button to a reader, all in view.
    let values: Vec<String> = harness
        .query_all_by_role(Role::RadioButton)
        .map(|node| node.accesskit_node().label().unwrap_or_default())
        .collect();
    assert_eq!(values, ["Draft", "Final", "Draft"]);
    harness.get_by_label("Final").click();
    harness.run_ok();
    assert_eq!(harness.state().selected, Some(1));
    // Picking the one already lit changes nothing.
    harness.get_by_label("Final").click();
    harness.run_ok();
    assert_eq!(harness.state().changed, 1);
}

//! Every widget, drawn on a bench in a themed harness and driven the way a
//! user and a screen reader drive it.

mod banner;
mod close;
mod display;
mod fade;
mod menus;
mod overflow;
mod template;

use eframe::egui;
use egui::accesskit::{Role, Toggled};
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

use super::*;
use crate::icons::Icon;
use crate::tests::themed;

/// Everything the controls under test read and change.
#[derive(Default)]
struct Bench {
    clicks: Vec<&'static str>,
    on: bool,
    quiet: bool,
    ticked: bool,
    tab: usize,
    volume: f32,
    name: String,
    secret: String,
    query: String,
    brief: String,
    message: String,
    submitted: Vec<String>,
    focus_message: bool,
    disabled: bool,
}

fn bench_ui(ui: &mut Ui, bench: &mut Bench) {
    ui.horizontal(|ui| {
        let buttons = [
            ("Primary", Button::primary("Primary").icon(Icon::Plus)),
            (
                "Secondary",
                Button::secondary("Secondary").trailing_icon(Icon::ArrowRight),
            ),
            ("Ghost", Button::ghost("Ghost").size(Size::Small)),
            (
                "Destructive",
                Button::destructive("Destructive").size(Size::Large),
            ),
            (
                "Named",
                Button::secondary("Remove").name("Named").min_width(120.0),
            ),
            ("Loading", Button::primary("Loading").loading(true)),
            ("Off", Button::primary("Off").enabled(false)),
            ("Wide", Button::secondary("Wide").fill_width()),
        ];
        for (name, button) in buttons {
            if button.show(ui).clicked() {
                bench.clicks.push(name);
            }
        }
    });
    ui.horizontal(|ui| {
        for button in [
            Button::secondary("Off secondary").enabled(false),
            Button::ghost("Off ghost").enabled(false),
            Button::destructive("Off destructive").enabled(false),
        ] {
            button.show(ui);
        }
        if icon_button(ui, Icon::Close, "Close").clicked() {
            bench.clicks.push("Close");
        }
        if IconButton::new(Icon::ArrowUp, "Send")
            .filled()
            .show(ui)
            .clicked()
        {
            bench.clicks.push("Send");
        }
        IconButton::new(Icon::ArrowUp, "Send nothing")
            .filled()
            .enabled(false)
            .show(ui);
        IconButton::new(Icon::Gear, "Tool")
            .selected(true)
            .color(crate::theme::DARK.accent)
            .size(Size::Regular)
            .show(ui);
        IconButton::new(Icon::Gear, "Unavailable")
            .enabled(false)
            .show(ui);
        if link(ui, "View all").clicked() {
            bench.clicks.push("View all");
        }
    });
    ui.add_enabled_ui(!bench.disabled, |ui| {
        ui.horizontal(|ui| {
            Button::ghost("Inside").show(ui);
            link(ui, "Quiet link");
            toggle(ui, &mut bench.quiet, "Quiet switch");
            checkbox(ui, &mut bench.quiet, "Quiet box");
            radio(ui, true, "Quiet", "Quiet radio");
            chip(ui, "Quiet chip", false, "Quiet chip");
            slider(ui, &mut bench.volume, 0.0..=1.0, "Quiet slider");
        });
    });
    ui.horizontal(|ui| {
        toggle(ui, &mut bench.on, "Power");
        switch(ui, &mut bench.on, "Bare switch");
        checkbox(ui, &mut bench.ticked, "Tick");
        for (index, name) in ["First radio", "Second radio"].into_iter().enumerate() {
            if radio(ui, bench.tab == index, "Pick", name).clicked() {
                bench.tab = index;
            }
        }
        segmented(ui, &mut bench.tab, &["Chat", "Tasks 2"], "Drawer tab");
        if chip(ui, "Electron", false, "Stack: Electron").clicked() {
            bench.clicks.push("Electron");
        }
        chip(ui, "Tauri", true, "Stack: Tauri");
    });
    slider(ui, &mut bench.volume, 0.0..=1.0, "Volume");
    text_field(ui, &mut bench.name, "Name", "Northstar");
    secret_field(ui, &mut bench.secret, "Key", "Paste a key");
    search_field(ui, &mut bench.query, "Search panels");
    text_area(ui, &mut bench.brief, "Brief", "Describe it", 2, 4);
    let focus = std::mem::take(&mut bench.focus_message);
    let out = TextArea::new(&mut bench.message, "Message")
        .placeholder("Write")
        .rows(1, 3)
        .submit_on_enter()
        .frameless()
        .focus(focus)
        .show(ui);
    if out.submitted {
        bench.submitted.push(std::mem::take(&mut bench.message));
    }
}

fn harness() -> Harness<'static, Bench> {
    themed(bench_ui, Bench::default())
}

/// Whether the switch, checkbox or choice named `name` shows as on.
fn is_on(harness: &Harness<'_, Bench>, name: &str) -> bool {
    harness.get_by_label(name).accesskit_node().toggled() == Some(Toggled::True)
}

#[test]
fn sizes_line_up_on_the_control_heights() {
    assert_eq!(Size::default(), Size::Regular);
    let heights = [Size::Small, Size::Regular, Size::Large].map(Size::height);
    assert_eq!(heights, [28.0, 34.0, 40.0]);
    let pads = [Size::Small, Size::Regular, Size::Large].map(Size::padding);
    assert!(pads[0] < pads[1] && pads[1] < pads[2]);
    assert!(Size::Small.icon() < Size::Large.icon());
}

#[test]
fn buttons_fire_once_per_click_unless_disabled_or_loading() {
    let mut harness = harness();
    for name in [
        "Primary",
        "Secondary",
        "Ghost",
        "Destructive",
        "Named",
        "Loading",
        "Off",
        "Close",
        "Send",
        "View all",
    ] {
        harness.get_by_label(name).click();
        harness.run();
    }
    assert_eq!(
        harness.state().clicks,
        [
            "Primary",
            "Secondary",
            "Ghost",
            "Destructive",
            "Named",
            "Close",
            "Send",
            "View all"
        ]
    );
    let off = harness.get_by_label("Off");
    assert!(off.accesskit_node().is_disabled());
    assert!(
        harness.query_by_label("Remove").is_none(),
        "named by its name"
    );
}

#[test]
fn hover_press_and_focus_show_without_firing() {
    let mut harness = harness();
    for name in ["Primary", "View all", "Close", "Send", "Tick", "Power"] {
        harness.get_by_label(name).hover();
        harness.run();
    }
    harness.get_by_label("Primary").focus();
    harness.run();
    assert!(harness.get_by_label("Primary").is_focused());
    harness.get_by_label("Tool").hover();
    harness.run();
    assert!(harness.state().clicks.is_empty());
}

#[test]
fn a_focused_button_fires_from_the_keyboard() {
    let mut harness = harness();
    harness.get_by_label("Ghost").focus();
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(harness.state().clicks, ["Ghost"]);
}

#[test]
fn switches_and_checkboxes_flip_and_report_their_state() {
    let mut harness = harness();
    assert!(!is_on(&harness, "Power"));
    harness.get_by_label("Power").click();
    harness.run();
    assert!(harness.state().on);
    assert!(is_on(&harness, "Power"));
    assert!(is_on(&harness, "Bare switch"), "bound to the same value");
    harness.get_by_label("Bare switch").click();
    harness.run();
    assert!(!harness.state().on);
    harness.get_by_label("Tick").click();
    harness.run();
    assert!(harness.state().ticked);
    assert!(is_on(&harness, "Tick"));
    assert_eq!(
        harness.get_by_label("Tick").accesskit_node().role(),
        Role::CheckBox
    );
    assert!(is_on(&harness, "First radio"));
    harness.get_by_label("Second radio").hover();
    harness.run();
    harness.get_by_label("Second radio").click();
    harness.run();
    assert_eq!(harness.state().tab, 1);
    assert!(is_on(&harness, "Second radio") && !is_on(&harness, "First radio"));
    assert_eq!(
        harness.get_by_label("First radio").accesskit_node().role(),
        Role::RadioButton
    );
}

#[test]
fn disabled_choices_ignore_clicks() {
    let mut harness = harness();
    harness.state_mut().disabled = true;
    harness.run();
    for name in [
        "Quiet switch",
        "Quiet box",
        "Quiet chip",
        "Inside",
        "Quiet link",
    ] {
        harness.get_by_label(name).click();
        harness.run();
    }
    assert!(!harness.state().quiet);
    harness.state_mut().quiet = true;
    harness.run();
    assert!(is_on(&harness, "Quiet switch"));
}

#[test]
fn a_segment_may_carry_a_note_named_with_it() {
    let tabs = |ui: &mut Ui, tab: &mut usize| {
        let running = SegmentNote {
            text: "2 running",
            tone: crate::theme::Tone::Info,
            pulsing: true,
        };
        let waiting = SegmentNote {
            text: "1 needs you",
            tone: crate::theme::Tone::Warning,
            pulsing: false,
        };
        let segments = [
            Segment {
                label: "Chat",
                note: None,
            },
            Segment {
                label: "Tasks",
                note: Some(running),
            },
            Segment {
                label: "Queue",
                note: Some(waiting),
            },
        ];
        segmented_with(ui, tab, &segments, "Tabs");
    };
    let mut harness = themed(tabs, 0usize);
    // The running dot breathes, so the harness steps rather than settles.
    harness.step();
    assert!(harness.query_by_label("Chat").is_some());
    assert!(harness.query_by_label("Queue, 1 needs you").is_some());
    harness.get_by_label("Tasks, 2 running").click();
    harness.step();
    harness.step();
    assert_eq!(*harness.state(), 1);
    assert_eq!(
        harness
            .get_by_label("Tasks, 2 running")
            .accesskit_node()
            .toggled(),
        Some(Toggled::True)
    );
}

#[test]
fn a_segmented_control_picks_one_segment() {
    let mut harness = harness();
    assert!(is_on(&harness, "Chat"));
    harness.get_by_label("Tasks 2").click();
    harness.run();
    assert_eq!(harness.state().tab, 1);
    assert!(is_on(&harness, "Tasks 2") && !is_on(&harness, "Chat"));
    harness.get_by_label("Tasks 2").click();
    harness.run();
    assert_eq!(harness.state().tab, 1, "the chosen segment stays chosen");
    harness.get_by_label("Chat").hover();
    harness.run();
    assert!(harness.query_by_label("Drawer tab").is_some());
}

#[test]
fn chips_are_named_and_show_selection() {
    let mut harness = harness();
    assert!(is_on(&harness, "Stack: Tauri"));
    assert!(!is_on(&harness, "Stack: Electron"));
    harness.get_by_label("Stack: Electron").click();
    harness.run();
    assert_eq!(harness.state().clicks, ["Electron"]);
}

#[test]
fn a_slider_follows_the_pointer_and_the_arrow_keys() {
    let mut harness = harness();
    let slider = harness.get_by_label("Volume");
    let rect = slider.rect();
    harness.drag_at(rect.right_center());
    harness.drop_at(rect.right_center());
    harness.run();
    assert!(harness.state().volume > 0.9, "{}", harness.state().volume);
    harness.get_by_label("Volume").focus();
    harness.run();
    harness.key_press(Key::ArrowLeft);
    harness.run();
    let after = harness.state().volume;
    assert!((0.85..=0.95).contains(&after), "{after}");
    harness.key_press(Key::ArrowUp);
    harness.run();
    assert!(harness.state().volume > after);
    harness.key_press(Key::Escape);
    harness.run();
    assert_eq!(
        harness.get_by_label("Volume").accesskit_node().role(),
        Role::Slider
    );
}

#[test]
fn fields_take_text_and_show_their_hint() {
    let mut harness = harness();
    for (role, name, text) in [
        (Role::TextInput, "Name", "North"),
        (Role::PasswordInput, "Key", "sk-1"),
        (Role::TextInput, "Search panels", "road"),
    ] {
        let field = harness.get_by_role_and_label(role, name);
        field.focus();
        field.type_text(text);
        harness.run();
    }
    assert_eq!(harness.state().name, "North");
    assert_eq!(harness.state().secret, "sk-1");
    assert_eq!(harness.state().query, "road");
    harness
        .get_by_role_and_label(Role::TextInput, "Name")
        .hover();
    harness.run();
    let brief = harness.get_by_label("Brief");
    brief.focus();
    brief.type_text("Line one");
    harness.run();
    assert_eq!(harness.state().brief, "Line one");
}

#[test]
fn a_composer_submits_on_enter_and_breaks_lines_on_shift_enter() {
    let mut harness = harness();
    harness.state_mut().focus_message = true;
    harness.run();
    let message = harness.get_by_label("Message");
    assert!(message.is_focused());
    message.type_text("Hello");
    harness.run();
    harness.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
    harness.run();
    harness.get_by_label("Message").type_text("there");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(harness.state().submitted, ["Hello\nthere"]);
    assert_eq!(harness.state().message, "");
}

#[test]
fn only_plain_enter_is_taken_from_the_input() {
    let key = |key, shift| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: if shift {
            Modifiers::SHIFT
        } else {
            Modifiers::NONE
        },
    };
    let mut input = egui::InputState::default();
    input.events = vec![key(Key::Enter, true), key(Key::A, false)];
    assert!(!take_plain(&mut input));
    input.events.push(key(Key::Enter, false));
    assert!(take_plain(&mut input));
    assert_eq!(input.events.len(), 2);
}

/// [`field::take_plain_enter`], under test.
fn take_plain(input: &mut egui::InputState) -> bool {
    field::take_plain_enter(input)
}

#[test]
fn tooltips_name_icon_buttons() {
    let mut harness = harness();
    harness.get_by_label("Close").hover();
    harness.run_steps(4);
    assert!(harness.query_all_by_label("Close").count() >= 1);
}

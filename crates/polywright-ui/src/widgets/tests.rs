use egui::accesskit::Toggled;
use egui::epaint::RectShape;
use egui::os::OperatingSystem;
use egui::{Key, Modifiers, Shape};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

use super::*;

/// The shortcuts the bench's Lamp switch answers to.
const LAMP_KEYS: [KeyboardShortcut; 2] = [
    KeyboardShortcut::new(Modifiers::NONE, Key::F9),
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::L),
];

/// Everything the widgets under test read and change.
struct Bench {
    feedback: Feedback,
    on: bool,
    lamp: bool,
    volume: f32,
    selected: bool,
    flavour: &'static str,
    clicks: u32,
    ticked: bool,
    name: String,
    secret: String,
    message: String,
    submitted: Vec<String>,
}

impl Default for Bench {
    fn default() -> Self {
        Self {
            feedback: Feedback::default(),
            on: false,
            lamp: false,
            volume: 0.5,
            selected: false,
            flavour: "Plain",
            clicks: 0,
            ticked: false,
            name: String::new(),
            secret: String::new(),
            message: String::new(),
            submitted: Vec::new(),
        }
    }
}

fn bench_ui(ui: &mut Ui, bench: &mut Bench) {
    if button(ui, &mut bench.feedback, "Press").clicked() {
        bench.clicks += 1;
    }
    if primary_button(ui, &mut bench.feedback, "Go", Cue::Confirm).clicked() {
        bench.clicks += 10;
    }
    checkbox(ui, &mut bench.feedback, &mut bench.ticked, "Tick");
    text_input(ui, &mut bench.name, "Name", "Your name");
    secret_input(ui, &mut bench.secret, "Key", "Paste a key");
    let (_, entered) = submit_area(ui, &mut bench.message, "Compose", "Write here", 2);
    if entered {
        bench.submitted.push(std::mem::take(&mut bench.message));
    }
    cue_button(ui, &mut bench.feedback, "Chime", Cue::Done);
    if selectable(ui, &mut bench.feedback, bench.selected, "Pick me").clicked() {
        bench.selected = true;
    }
    for group in ["Tea", "Coffee"] {
        ui.horizontal(|ui| {
            for flavour in ["Plain", "Sweet"] {
                let selected = group == "Tea" && bench.flavour == flavour;
                if choice(ui, &mut bench.feedback, selected, flavour, group).clicked() {
                    bench.flavour = flavour;
                }
            }
        });
    }
    icon_button(ui, &mut bench.feedback, RichText::new("42%"), "Level");
    toggle(ui, &mut bench.feedback, &mut bench.on, "Power");
    shortcut_toggle(ui, &mut bench.feedback, &mut bench.lamp, "Lamp", &LAMP_KEYS);
    slider(
        ui,
        &mut bench.feedback,
        &mut bench.volume,
        0.0..=1.0,
        "Amount",
    );
    collapsing(ui, &mut bench.feedback, "More", &mut |ui| {
        ui.label("Hidden detail");
    });
}

fn harness() -> Harness<'static, Bench> {
    Harness::new_ui_state(bench_ui, Bench::default())
}

/// Every pulse ring painted in the last frame: the rectangles outlined on
/// the outside at the pulse's width, which nothing else in the theme uses.
pub(crate) fn pulses(output: &egui::FullOutput) -> Vec<RectShape> {
    fn collect(shape: &Shape, found: &mut Vec<RectShape>) {
        match shape {
            Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, found);
                }
            }
            Shape::Rect(ring)
                if ring.stroke.width == PULSE_WIDTH && ring.stroke_kind == StrokeKind::Outside =>
            {
                found.push(ring.clone());
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    for clipped in &output.shapes {
        collect(&clipped.shape, &mut found);
    }
    found
}

/// The pulse ring around `rect` in the last frame, if one was painted.
pub(crate) fn pulse_around(output: &egui::FullOutput, rect: egui::Rect) -> Option<RectShape> {
    pulses(output)
        .into_iter()
        .find(|ring| ring.rect.contains_rect(rect))
}

/// The accent the pulse is painted in, at full strength.
fn accent(harness: &Harness<'_, Bench>) -> egui::Color32 {
    theme::palette(&harness.ctx.global_style().visuals).accent
}

fn now(harness: &Harness<'_, Bench>) -> f64 {
    harness.ctx.input(|input| input.time)
}

#[test]
fn feedback_queues_cues_in_order_and_hands_them_over() {
    let mut feedback = Feedback::default();
    feedback.push(Cue::Click);
    feedback.push(Cue::Error);
    assert_eq!(feedback.cues(), [Cue::Click, Cue::Error]);
    assert_eq!(feedback.take(), [Cue::Click, Cue::Error]);
    assert!(feedback.cues().is_empty());
}

#[test]
fn nothing_sounds_or_pulses_until_a_control_fires() {
    let harness = harness();
    assert!(harness.state().feedback.cues().is_empty());
    assert_eq!(pulses(harness.output()), []);
}

#[test]
fn a_button_clicks_and_pulses_then_the_pulse_fades_away() {
    // Short steps, so the fade is seen part of the way through.
    let mut harness = Harness::builder()
        .with_step_dt(0.05)
        .with_max_steps(20)
        .build_ui_state(bench_ui, Bench::default());
    let rect = harness.get_by_label("Press").rect();
    harness.get_by_label("Press").click();
    harness.step();
    assert_eq!(harness.state().clicks, 1);
    assert_eq!(harness.state().feedback.cues(), [Cue::Click]);

    // The frame it fires: a full-strength accent ring just outside it.
    let fired_at = now(&harness);
    let ring = pulse_around(harness.output(), rect).expect("a pulse on the click frame");
    assert_eq!(ring.stroke, Stroke::new(PULSE_WIDTH, accent(&harness)));
    assert_eq!(ring.rect, rect.expand(1.0));
    assert_eq!(pulses(harness.output()).len(), 1, "only the button pulses");

    // Then it grows fainter and wider.
    harness.run_steps(2);
    let fading = pulse_around(harness.output(), rect).expect("a fading pulse");
    let alpha = fading.stroke.color.a();
    assert!(0 < alpha && alpha < accent(&harness).a(), "{alpha}");
    assert!(fading.rect.contains_rect(ring.rect) && fading.rect != ring.rect);

    // Once PULSE_SECS have passed it is gone, and frames stop.
    harness.run();
    assert!(now(&harness) - fired_at >= f64::from(PULSE_SECS));
    assert_eq!(pulses(harness.output()), []);
    assert_eq!(harness.state().feedback.cues(), [Cue::Click]);
}

#[test]
fn hovering_a_control_shows_the_pointing_hand() {
    let mut harness = harness();
    harness.get_by_label("Press").hover();
    harness.run();
    assert_eq!(
        harness.output().platform_output.cursor_icon,
        egui::CursorIcon::PointingHand
    );
}

#[test]
fn a_cue_button_plays_its_own_cue() {
    let mut harness = harness();
    harness.get_by_label("Chime").click();
    harness.run();
    assert_eq!(harness.state().feedback.cues(), [Cue::Done]);
}

#[test]
fn a_selectable_shows_its_state_and_clicks() {
    let mut harness = harness();
    assert_eq!(
        harness.get_by_label("Pick me").accesskit_node().toggled(),
        Some(Toggled::False)
    );
    harness.get_by_label("Pick me").click();
    harness.run();
    assert!(harness.state().selected);
    assert_eq!(
        harness.get_by_label("Pick me").accesskit_node().toggled(),
        Some(Toggled::True)
    );
    assert_eq!(harness.state().feedback.cues(), [Cue::Click]);
}

#[test]
fn a_choice_is_named_by_its_group_and_shows_its_state() {
    let mut harness = harness();
    assert!(harness.query_by_label("Sweet").is_none(), "named by group");
    assert_eq!(
        harness
            .get_by_label("Tea: Plain")
            .accesskit_node()
            .toggled(),
        Some(Toggled::True)
    );
    assert_eq!(
        harness
            .get_by_label("Coffee: Plain")
            .accesskit_node()
            .toggled(),
        Some(Toggled::False)
    );
    harness.get_by_label("Tea: Sweet").click();
    harness.run();
    assert_eq!(harness.state().flavour, "Sweet");
    assert_eq!(
        harness
            .get_by_label("Tea: Sweet")
            .accesskit_node()
            .toggled(),
        Some(Toggled::True)
    );
    assert_eq!(harness.state().feedback.cues(), [Cue::Click]);
}

#[test]
fn an_icon_button_is_found_by_its_name_and_explains_itself() {
    let mut harness = harness();
    assert!(harness.query_by_label("42%").is_none());
    assert_eq!(
        harness.get_by_label("Level").value().as_deref(),
        Some("42%")
    );
    assert_eq!(harness.query_all_by_label("Level").count(), 1);
    harness.get_by_label("Level").hover();
    harness.run_steps(4);
    assert_eq!(harness.query_all_by_label("Level").count(), 2, "tooltip");
    harness.get_by_role_and_label(Role::Button, "Level").click();
    harness.run();
    assert_eq!(harness.state().feedback.cues(), [Cue::Click]);
}

#[test]
fn a_toggle_flips_and_plays_on_then_off() {
    let mut harness = harness();
    let switch = harness.get_by_role_and_label(Role::Switch, "Power");
    assert_eq!(switch.accesskit_node().toggled(), Some(Toggled::False));
    switch.click();
    harness.run();
    assert!(harness.state().on);
    assert_eq!(
        harness.get_by_label("Power").accesskit_node().toggled(),
        Some(Toggled::True)
    );
    harness.get_by_label("Power").click();
    harness.run();
    assert!(!harness.state().on);
    assert_eq!(
        harness.state().feedback.cues(),
        [Cue::ToggleOn, Cue::ToggleOff]
    );
}

#[test]
fn a_shortcut_flips_its_toggle_exactly_like_a_click() {
    let mut harness = harness();
    let rect = harness.get_by_label("Lamp").rect();
    // The frame the key goes down, the switch flips, sounds and pulses.
    harness.key_down(Key::F9);
    harness.step();
    assert!(harness.state().lamp);
    assert_eq!(harness.state().feedback.cues(), [Cue::ToggleOn]);
    let ring = pulse_around(harness.output(), rect).expect("the switch pulses");
    assert_eq!(ring.stroke, Stroke::new(PULSE_WIDTH, accent(&harness)));
    harness.key_up(Key::F9);
    harness.run();
    assert_eq!(
        harness.get_by_label("Lamp").accesskit_node().toggled(),
        Some(Toggled::True)
    );

    // Cmd+Shift+L, as a Mac sends it, flips it back; so does Ctrl+Shift+L,
    // as everything else sends it. The other switch is left alone.
    let mac = Modifiers::MAC_CMD | Modifiers::COMMAND | Modifiers::SHIFT;
    harness.key_press_modifiers(mac, Key::L);
    harness.run();
    assert!(!harness.state().lamp);
    let others = Modifiers::CTRL | Modifiers::COMMAND | Modifiers::SHIFT;
    harness.key_press_modifiers(others, Key::L);
    harness.run();
    assert!(harness.state().lamp);
    assert_eq!(
        harness.state().feedback.cues(),
        [Cue::ToggleOn, Cue::ToggleOff, Cue::ToggleOn]
    );
    assert!(!harness.state().on);

    // Clicking it still works.
    harness.get_by_label("Lamp").click();
    harness.run();
    assert!(!harness.state().lamp);
}

#[test]
fn keys_that_are_not_its_shortcut_leave_a_toggle_alone() {
    let mut harness = harness();
    harness.key_press(Key::L);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::L);
    harness.key_press_modifiers(Modifiers::CTRL, Key::F9);
    harness.run();
    assert!(!harness.state().lamp);
    assert!(harness.state().feedback.cues().is_empty());
}

#[test]
fn a_shortcut_toggle_names_its_shortcuts_on_hover() {
    let mut harness = harness();
    harness.get_by_label("Lamp").hover();
    harness.run_steps(4);
    assert!(
        harness
            .query_by_label("Shortcut: F9 or Ctrl+Shift+L")
            .is_some()
    );

    let mut mac = Harness::builder()
        .with_os(OperatingSystem::Mac)
        .build_ui_state(bench_ui, Bench::default());
    mac.get_by_label("Lamp").hover();
    mac.run_steps(4);
    assert!(mac.query_by_label("Shortcut: F9 or Shift+Cmd+L").is_some());
}

#[test]
fn shortcuts_are_spelled_the_platform_s_way_in_ascii() {
    assert_eq!(shortcut_text(&LAMP_KEYS, false), "F9 or Ctrl+Shift+L");
    assert_eq!(shortcut_text(&LAMP_KEYS, true), "F9 or Shift+Cmd+L");
    assert_eq!(shortcut_text(&LAMP_KEYS[..1], true), "F9");
    assert_eq!(shortcut_text(&[], true), "");
}

#[test]
fn letting_go_of_a_slider_clicks_once_and_dragging_it_is_quiet() {
    let mut harness = harness();
    let rect = harness.get_by_role_and_label(Role::Slider, "Amount").rect();
    let start = egui::pos2(rect.left() + 4.0, rect.center().y);
    let middle = egui::pos2(rect.left() + 30.0, rect.center().y);
    let end = egui::pos2(rect.left() + 20.0, rect.center().y);
    harness.hover_at(start);
    harness.drag_at(start);
    harness.hover_at(middle);
    harness.hover_at(end);
    harness.step();
    assert!(harness.state().volume < 0.5, "{}", harness.state().volume);
    assert!(
        harness.state().feedback.cues().is_empty(),
        "no cue while it moves"
    );
    harness.drop_at(end);
    harness.run();
    assert_eq!(harness.state().feedback.cues(), [Cue::Click]);
}

#[test]
fn clicking_a_slider_clicks_once() {
    let mut harness = harness();
    let slider = harness.get_by_role_and_label(Role::Slider, "Amount");
    let at = egui::pos2(slider.rect().left() + 4.0, slider.rect().center().y);
    harness.hover_at(at);
    harness.drag_at(at);
    harness.drop_at(at);
    harness.run();
    assert!(harness.state().volume < 0.5, "{}", harness.state().volume);
    assert_eq!(harness.state().feedback.cues(), [Cue::Click]);
}

#[test]
fn a_keyboard_or_screen_reader_step_on_a_slider_clicks_at_once() {
    let mut harness = harness();
    harness
        .get_by_role_and_label(Role::Slider, "Amount")
        .focus();
    harness.run();
    assert!(harness.state().feedback.cues().is_empty(), "focus is quiet");

    harness.key_down(Key::ArrowRight);
    harness.step();
    assert!(harness.state().volume > 0.5, "{}", harness.state().volume);
    assert_eq!(harness.state().feedback.cues(), [Cue::Click]);
    harness.key_up(Key::ArrowRight);
    harness.run();

    let before = harness.state().volume;
    harness
        .get_by_role_and_label(Role::Slider, "Amount")
        .decrement_accesskit();
    harness.run();
    assert!(
        harness.state().volume < before,
        "{}",
        harness.state().volume
    );
    assert_eq!(harness.state().feedback.cues(), [Cue::Click, Cue::Click]);
}

#[test]
fn a_collapsing_section_opens_and_closes_with_toggle_cues_and_a_pulse() {
    let mut harness = harness();
    assert!(harness.query_by_label("Hidden detail").is_none());
    let rect = harness.get_by_label("More").rect();

    harness.get_by_label("More").click();
    harness.step();
    assert_eq!(harness.state().feedback.cues(), [Cue::ToggleOn]);
    assert!(pulse_around(harness.output(), rect).is_some(), "it pulses");
    harness.run();
    assert!(harness.query_by_label("Hidden detail").is_some());

    harness.get_by_label("More").click();
    harness.run();
    assert!(harness.query_by_label("Hidden detail").is_none());
    assert_eq!(
        harness.state().feedback.cues(),
        [Cue::ToggleOn, Cue::ToggleOff]
    );
}

#[test]
fn a_primary_button_plays_its_cue_in_the_accent_tint() {
    let mut harness = harness();
    harness.get_by_label("Go").click();
    harness.run();
    assert_eq!(harness.state().clicks, 10);
    assert_eq!(harness.state().feedback.cues(), [Cue::Confirm]);
}

#[test]
fn a_checkbox_ticks_with_toggle_cues() {
    let mut harness = harness();
    harness.get_by_label("Tick").click();
    harness.run();
    assert!(harness.state().ticked);
    harness.get_by_label("Tick").click();
    harness.run();
    assert!(!harness.state().ticked);
    assert_eq!(
        harness.state().feedback.cues(),
        [Cue::ToggleOn, Cue::ToggleOff]
    );
}

#[test]
fn text_fields_are_named_and_take_typing_quietly() {
    let mut harness = harness();
    let name = harness.get_by_role_and_label(Role::TextInput, "Name");
    name.focus();
    name.type_text("Sam");
    harness.run();
    assert_eq!(harness.state().name, "Sam");
    let key = harness.get_by_role_and_label(Role::PasswordInput, "Key");
    key.focus();
    key.type_text("secret");
    harness.run();
    assert_eq!(harness.state().secret, "secret");
    assert!(harness.query_by_label("secret").is_none(), "masked");
    assert!(harness.state().feedback.cues().is_empty());
}

#[test]
fn enter_submits_a_submit_area_and_shift_enter_starts_a_line() {
    let mut harness = harness();
    let field = harness.get_by_role_and_label(Role::MultilineTextInput, "Compose");
    field.focus();
    field.type_text("one");
    harness.run();
    harness.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
    harness
        .get_by_role_and_label(Role::MultilineTextInput, "Compose")
        .type_text("two");
    harness.run();
    assert_eq!(harness.state().message, "one\ntwo");
    assert!(harness.state().submitted.is_empty());

    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(harness.state().submitted, ["one\ntwo"]);
    assert_eq!(harness.state().message, "");
}

#[test]
fn enter_elsewhere_does_not_submit() {
    let mut harness = harness();
    harness.key_press(Key::Enter);
    harness.run();
    assert!(harness.state().submitted.is_empty());
}

#[test]
fn only_a_plain_enter_press_is_taken() {
    let key = |key, pressed, modifiers| egui::Event::Key {
        key,
        pressed,
        modifiers,
        repeat: false,
        physical_key: None,
    };
    let mut input = egui::InputState::default();
    input.events = vec![
        key(Key::A, true, Modifiers::NONE),
        key(Key::Enter, true, Modifiers::SHIFT),
        key(Key::Enter, false, Modifiers::NONE),
    ];
    assert!(!take_plain_enter(&mut input));
    assert_eq!(input.events.len(), 3);
    input.events.push(key(Key::Enter, true, Modifiers::NONE));
    assert!(take_plain_enter(&mut input));
    assert_eq!(input.events.len(), 3);
}

#[test]
fn widgets_draw_in_the_light_theme_too() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .build_ui_state(bench_ui, Bench::default());
    harness.get_by_label("Power").click();
    harness.run();
    harness.get_by_label("Press").click();
    harness.step();
    let ring = pulse_around(harness.output(), harness.get_by_label("Press").rect())
        .expect("a pulse in the light theme");
    assert_eq!(ring.stroke.color, theme::LIGHT.accent);
    harness.run();
    assert_eq!(harness.state().feedback.cues(), [Cue::ToggleOn, Cue::Click]);
}

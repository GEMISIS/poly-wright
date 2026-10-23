//! pipeui's controls drawn with the shell's widgets.

use eframe::egui::accesskit::Role;
use eframe::egui::{Id, Key};
use egui_kittest::kittest::Queryable;
use pipeui_egui::{ButtonSpec, ButtonStyle, Controls, FieldSpec, NumberSpec};

use super::super::pipe::{CONFIRM, icon_named, number_text, snap};
use super::super::*;
use super::themed;

/// What the controls under test change.
#[derive(Default)]
struct Board {
    clicked: Vec<&'static str>,
    on: bool,
    flips: usize,
    port: f64,
    ports: usize,
    level: f64,
    levels: usize,
    count: f64,
    counts: usize,
    name: String,
    names: usize,
    secret: String,
    notes: String,
    env: Option<usize>,
    envs: usize,
    tab: usize,
    tabs: usize,
    picked: Vec<bool>,
    picks: usize,
    links: usize,
    confirming: bool,
    answers: Vec<bool>,
}

fn board_ui(ui: &mut Ui, board: &mut Board) {
    let c = PipeControls;
    ui.horizontal(|ui| {
        let styles = [
            ("Run", ButtonStyle::Primary, None),
            ("Stop", ButtonStyle::Secondary, None),
            ("Wipe", ButtonStyle::Danger, None),
            ("More", ButtonStyle::Plain, None),
            ("Busy", ButtonStyle::Primary, None),
            ("Zoom in", ButtonStyle::Plain, Some("plus")),
            ("Zoom out", ButtonStyle::Plain, Some("minus")),
            ("Fit graph", ButtonStyle::Secondary, Some("fit")),
            ("Odd", ButtonStyle::Plain, Some("sparkles")),
        ];
        for (label, style, icon) in styles {
            let spec = ButtonSpec {
                label,
                style,
                icon,
                busy: label == "Busy",
                enabled: true,
            };
            if c.button(ui, &spec).clicked() {
                board.clicked.push(label);
            }
        }
    });
    if c.toggle(ui, "Watch", &mut board.on).changed() {
        board.flips += 1;
    }
    let port = NumberSpec {
        label: "Port",
        min: Some(0.0),
        max: Some(100.0),
        step: Some(5.0),
        slider: false,
        integer: false,
        unit: Some("ms"),
    };
    if c.number(ui, &port, &mut board.port).changed() {
        board.ports += 1;
    }
    let level = NumberSpec {
        label: "Level",
        min: Some(0.0),
        max: Some(10.0),
        step: None,
        slider: true,
        integer: true,
        unit: Some("dB"),
    };
    if c.number(ui, &level, &mut board.level).changed() {
        board.levels += 1;
    }
    let count = NumberSpec {
        label: "",
        min: None,
        max: None,
        step: None,
        slider: false,
        integer: true,
        unit: None,
    };
    if c.number(ui, &count, &mut board.count).changed() {
        board.counts += 1;
    }
    let field = |id: &str, label: &'static str, multiline, secret| FieldSpec {
        id: Id::unique(id),
        label,
        placeholder: "",
        multiline,
        secret,
        max_length: Some(5),
    };
    if c.text_field(ui, &field("name", "Name", false, false), &mut board.name)
        .changed()
    {
        board.names += 1;
    }
    c.text_field(
        ui,
        &field("secret", "Token", false, true),
        &mut board.secret,
    );
    c.text_field(ui, &field("notes", "Notes", true, false), &mut board.notes);
    let options = ["dev".to_owned(), "prod".to_owned()];
    if c.select(
        ui,
        Id::unique("env"),
        "Environment",
        &options,
        &mut board.env,
    )
    .changed()
    {
        board.envs += 1;
    }
    // In a row, the dropdown sits beside its label.
    ui.horizontal(|ui| {
        let mut region = None;
        c.select(ui, Id::unique("region"), "Region", &options, &mut region);
    });
    let tabs = ["Logs".to_owned(), "Runs".to_owned()];
    if c.tabs(ui, Id::unique("tabs"), &tabs, &mut board.tab)
        .changed()
    {
        board.tabs += 1;
    }
    let kinds = ["fast".to_owned(), "tough".to_owned()];
    board.picked.resize(kinds.len(), false);
    if c.chips(
        ui,
        Id::unique("traits"),
        "Traits",
        &kinds,
        &mut board.picked,
    )
    .changed()
    {
        board.picks += 1;
    }
    // With no label, the chips stand alone.
    let mut loose = [false];
    c.chips(ui, Id::unique("loose"), "", &kinds[..1], &mut loose);
    if c.link(ui, "Docs").clicked() {
        board.links += 1;
    }
    let deploy = c.button(
        ui,
        &ButtonSpec {
            label: "Deploy",
            style: ButtonStyle::Primary,
            icon: None,
            busy: false,
            enabled: true,
        },
    );
    if deploy.clicked() {
        board.confirming = true;
    }
    if let Some(answer) = c.confirm(ui, &deploy, "Deploy now?", &mut board.confirming) {
        board.answers.push(answer);
    }
}

fn board() -> egui_kittest::Harness<'static, Board> {
    themed(board_ui, Board::default())
}

#[test]
fn a_dropdown_in_a_row_sits_beside_its_label() {
    let harness = board();
    let named: Vec<eframe::egui::Rect> = harness
        .get_all_by_label("Region")
        .map(|node| node.rect())
        .collect();
    let left = named
        .iter()
        .map(|rect| rect.left())
        .fold(f32::MAX, f32::min);
    let right = named
        .iter()
        .map(|rect| rect.left())
        .fold(f32::MIN, f32::max);
    // The label and the dropdown share a line, one after the other.
    assert!(named.len() >= 2 && right > left, "{named:?}");
    assert!(
        (named[0].center().y - named[1].center().y).abs() < 12.0,
        "{named:?}"
    );
}

#[test]
fn buttons_toggles_tabs_and_links_answer_like_the_shell_s() {
    let mut harness = board();
    let labels = [
        "Run",
        "Stop",
        "Wipe",
        "More",
        "Busy",
        "Zoom in",
        "Zoom out",
        "Fit graph",
        "Odd",
    ];
    for label in labels {
        harness.get_by_label(label).click();
        harness.run();
    }
    assert_eq!(
        harness.state().clicked,
        [
            "Run",
            "Stop",
            "Wipe",
            "More",
            "Zoom in",
            "Zoom out",
            "Fit graph",
            "Odd"
        ]
    );
    harness.get_by_label("Watch").click();
    harness.run();
    assert_eq!((harness.state().on, harness.state().flips), (true, 1));
    harness.get_by_label("Runs").click();
    harness.run();
    assert_eq!((harness.state().tab, harness.state().tabs), (1, 1));
    harness.get_by_label("Docs").click();
    harness.run();
    assert_eq!(harness.state().links, 1);
}

#[test]
fn chips_light_and_clear_a_choice_each() {
    let mut harness = board();
    harness.get_all_by_label("tough").next().unwrap().click();
    harness.run();
    assert_eq!(harness.state().picked, [false, true]);
    harness.get_all_by_label("fast").next().unwrap().click();
    harness.run();
    assert_eq!(harness.state().picked, [true, true]);
    harness.get_all_by_label("tough").next().unwrap().click();
    harness.run();
    assert_eq!(
        (harness.state().picked.clone(), harness.state().picks),
        (vec![true, false], 3)
    );
}

#[test]
fn a_number_is_taken_when_typed_and_committed() {
    let mut harness = board();
    let field = harness.get_by_label("Port (ms)");
    field.click();
    harness.run();
    harness.get_by_label("Port (ms)").type_text("42");
    harness.run();
    assert_eq!(harness.state().ports, 0, "nothing until it is committed");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(harness.state().port, 40.0, "snapped to its step");
    assert_eq!(harness.state().ports, 1);
    harness.get_by_label("Port (ms)").click();
    harness.run();
    harness.get_by_label("Port (ms)").type_text("x");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(harness.state().ports, 1, "not a number");
}

#[test]
fn an_unlabelled_number_has_no_label_above_it() {
    let mut harness = board();
    let field = harness.get_by_role_and_label(Role::TextInput, "Number");
    field.focus();
    field.type_text("7");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!((harness.state().count, harness.state().counts), (7.0, 1));
}

#[test]
fn a_slider_changes_only_when_its_snapped_value_moves() {
    let mut harness = board();
    harness.get_by_role_and_label(Role::Slider, "Level").click();
    harness.run();
    assert_eq!(harness.state().level, 5.0);
    assert_eq!(harness.state().levels, 1);
    harness.get_by_role_and_label(Role::Slider, "Level").click();
    harness.run();
    assert_eq!(harness.state().levels, 1, "the same place");
}

#[test]
fn fields_keep_to_their_length_and_kind() {
    let mut harness = board();
    harness
        .get_by_role_and_label(Role::TextInput, "Name")
        .click();
    harness.run();
    harness
        .get_by_role_and_label(Role::TextInput, "Name")
        .type_text("abcdefgh");
    harness.run();
    assert_eq!(harness.state().name, "abcde");
    assert!(harness.state().names >= 1);
    harness
        .get_by_role_and_label(Role::PasswordInput, "Token")
        .click();
    harness.run();
    harness
        .get_by_role_and_label(Role::PasswordInput, "Token")
        .type_text("s3");
    harness.run();
    assert_eq!(harness.state().secret, "s3");
    harness
        .get_by_role_and_label(Role::MultilineTextInput, "Notes")
        .click();
    harness.run();
    harness
        .get_by_role_and_label(Role::MultilineTextInput, "Notes")
        .type_text("hi");
    harness.run();
    assert_eq!(harness.state().notes, "hi");
}

#[test]
fn a_dropdown_changes_when_another_option_is_picked() {
    let mut harness = board();
    harness
        .get_by_role_and_label(Role::Button, "Environment")
        .click();
    harness.run();
    harness.get_by_label("prod").click();
    harness.run();
    assert_eq!((harness.state().env, harness.state().envs), (Some(1), 1));
    harness
        .get_by_role_and_label(Role::Button, "Environment")
        .click();
    harness.run();
    harness.get_by_label("prod").click();
    harness.run();
    assert_eq!(harness.state().envs, 1, "the same option");
}

#[test]
fn a_confirm_popover_answers() {
    let mut harness = board();
    harness.get_by_label("Deploy").click();
    harness.run();
    harness.get_by_label(CONFIRM).click();
    harness.run();
    assert_eq!(harness.state().answers, [true]);
}

#[test]
fn a_toast_keeps_clear_of_web_views() {
    use eframe::egui::{Rect, pos2, vec2};
    let view = Rect::from_min_max(pos2(0.0, 400.0), pos2(1024.0, 768.0));
    let mut harness = egui_kittest::Harness::builder()
        .with_size(vec2(1024.0, 768.0))
        .build_ui(move |ui| toast(ui.ctx(), "Saved", 1.0, &[view]));
    harness.run();
    let shown = harness
        .ctx
        .memory(|memory| memory.area_rect(super::super::toast::id()))
        .expect("a toast");
    assert!(!shown.intersects(view), "{shown:?}");
    assert!(harness.query_by_label("Saved").is_some());
}

#[test]
fn icons_are_the_shells_where_it_has_them() {
    let names = [
        "chevron-right",
        "chevron-down",
        "folder",
        "folder-open",
        "file",
        "file-code",
        "file-media",
        "plus",
        "rocket",
    ];
    let shell: Vec<bool> = names
        .iter()
        .map(|name| icon_named(name).is_some())
        .collect();
    assert_eq!(
        shell,
        [true, true, true, true, true, true, true, true, false]
    );
    // A name the shell has no icon for is pipeui's own line art.
    let paint = move |ui: &mut Ui, frames: &mut usize| {
        let rect =
            eframe::egui::Rect::from_min_size(ui.min_rect().min, eframe::egui::vec2(16.0, 16.0));
        for name in names {
            PipeControls.icon(ui.painter(), rect, name, eframe::egui::Color32::WHITE);
        }
        *frames += 1;
    };
    let harness = themed(paint, 0);
    assert!(*harness.state() > 0);
}

#[test]
fn a_label_too_long_for_its_panel_is_cut_short_and_shown_whole_on_hover() {
    const LONG: &str = "Export every sprite sheet and tile map to the build folder";
    let draw = |ui: &mut Ui, widths: &mut Vec<f32>| {
        ui.allocate_ui(eframe::egui::vec2(160.0, 40.0), |ui| {
            for label in [LONG, "Save"] {
                let spec = ButtonSpec {
                    label,
                    style: ButtonStyle::Secondary,
                    icon: Some("plus"),
                    busy: false,
                    enabled: true,
                };
                widths.push(PipeControls.button(ui, &spec).rect.width());
            }
        });
    };
    let mut harness = themed(draw, Vec::new());
    harness.run();
    let widths = harness.state().clone();
    assert!(widths.iter().all(|width| *width <= 160.0), "{widths:?}");
    assert!(widths[1] < 100.0, "a short label keeps its own width");
    // The button keeps its whole label as its name.
    harness.get_by_role_and_label(Role::Button, LONG).hover();
    harness.run_steps(4);
    assert!(harness.query_all_by_label(LONG).count() >= 2, "the tooltip");
    harness.get_by_label("Save").hover();
    harness.run_steps(4);
    assert_eq!(harness.query_all_by_label("Save").count(), 1, "no tooltip");
}

#[test]
fn numbers_snap_and_read_back() {
    let spec = |min, max, step, integer| NumberSpec {
        label: "n",
        min,
        max,
        step,
        slider: false,
        integer,
        unit: None,
    };
    assert_eq!(
        snap(&spec(Some(1.0), Some(9.0), Some(2.0), false), 4.2),
        5.0
    );
    assert_eq!(snap(&spec(None, None, None, true), 4.6), 5.0);
    assert_eq!(snap(&spec(None, Some(3.0), None, false), 4.6), 3.0);
    assert_eq!(snap(&spec(None, None, Some(0.0), false), 4.6), 4.6);
    assert_eq!(number_text(3.0), "3");
    assert_eq!(number_text(2.5), "2.5");
    assert_eq!(number_text(f64::NAN), "null");
}

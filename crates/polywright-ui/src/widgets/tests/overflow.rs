//! Single-line widgets fed text far too long for them: progress rows, key
//! and value rows, nav badges and tags stay on their line, cut with "…",
//! and say the whole text in a tooltip.

use eframe::egui;
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use super::super::*;
use crate::tests::themed;
use crate::theme::Tone;

/// A command far longer than any row, on several lines.
const COMMAND: &str = "npm pkg set devDependencies.vite=^5.4.10\n  && npm install --no-audit \
    --no-fund && npm test -- --run && npm run build && npx playwright install --with-deps";

/// The command as a single line shows it.
fn folded() -> String {
    COMMAND.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Draw `add` in a column `width` wide, counting its link's clicks.
fn narrow(width: f32, add: fn(&mut Ui) -> bool) -> Harness<'static, usize> {
    let mut harness = themed(
        move |ui: &mut Ui, clicks: &mut usize| {
            ui.allocate_ui(vec2(width, 400.0), |ui| {
                if add(ui) {
                    *clicks += 1;
                }
            });
        },
        0,
    );
    harness.run();
    harness
}

/// Rest the pointer on the node named `name` until its tooltip shows.
fn hover(harness: &mut Harness<'static, usize>, name: &str) {
    harness.get_by_label(name).hover();
    // Past the tooltip delay.
    for _ in 0..40 {
        harness.step();
    }
}

#[test]
fn a_long_progress_detail_is_cut_to_its_line_and_said_in_full_on_hover() {
    let mut harness = narrow(360.0, |ui| {
        progress_row(
            ui,
            "Scaffold the project",
            ProgressState::Running,
            Some(COMMAND),
        );
        false
    });
    let row = harness.get_by_label("Scaffold the project: running");
    assert_eq!(row.value().as_deref(), Some(folded().as_str()));
    assert_eq!(row.rect().width(), 360.0, "no wider than its column");
    assert!(harness.query_by_label(COMMAND).is_none());
    hover(&mut harness, "Scaffold the project: running");
    assert!(
        harness.query_by_label(COMMAND).is_some(),
        "the tooltip has the whole command"
    );
}

#[test]
fn a_long_step_is_cut_too_and_both_are_said_on_hover() {
    let mut harness = narrow(240.0, |ui| {
        let label = "Generate the workspace panels for every part of the roadmap";
        progress_row(ui, label, ProgressState::Failed, Some("timed out"));
        false
    });
    let name = "Generate the workspace panels for every part of the roadmap: failed";
    hover(&mut harness, name);
    assert!(harness.query_by_label("timed out").is_some());

    let label = "Generate the workspace panels for every part of the roadmap";
    let mut harness = narrow(240.0, |ui| {
        let label = "Generate the workspace panels for every part of the roadmap";
        progress_row(ui, label, ProgressState::Pending, None);
        false
    });
    hover(&mut harness, &format!("{label}: pending"));
    assert!(harness.query_by_label(label).is_some(), "the step in full");
}

#[test]
fn a_waiting_step_says_so_and_its_link_answers() {
    let mut harness = narrow(480.0, |ui| {
        let row = ProgressRow::new("Scaffold the project", ProgressState::Waiting)
            .detail(Some("Waiting for your OK"))
            .action("Review")
            .show(ui);
        row.action.is_some_and(|link| link.clicked())
    });
    let row = harness.get_by_label("Scaffold the project: waiting for you");
    assert_eq!(row.value().as_deref(), Some("Waiting for your OK"));
    harness.get_by_label("Review").click();
    harness.run();
    assert_eq!(*harness.state(), 1);
    assert_eq!(ProgressState::Waiting.words(), "waiting for you");
}

#[test]
fn a_long_value_is_cut_beside_its_key_and_said_on_hover() {
    let mut harness = narrow(320.0, |ui| {
        key_value(ui, "Last command", COMMAND, Tone::Info);
        false
    });
    let name = format!("Last command: {COMMAND}");
    assert_eq!(harness.query_all_by_label(&name).count(), 1, "the row");
    hover(&mut harness, &name);
    assert_eq!(
        harness.query_all_by_label(&name).count(),
        2,
        "and its tooltip"
    );
}

#[test]
fn a_long_badge_shares_the_row_and_both_are_said_on_hover() {
    let mut harness = narrow(220.0, |ui| {
        let item = NavItem {
            label: "Roadmap",
            badge: Some("12 goals · 4 blocked · 3 waiting on design review"),
            state: NavState::Updated,
            ..NavItem::default()
        };
        nav_row(ui, item).clicked()
    });
    hover(&mut harness, "Roadmap");
    let tip = "Roadmap · 12 goals · 4 blocked · 3 waiting on design review";
    assert!(harness.query_by_label(tip).is_some());
}

#[test]
fn a_short_badge_keeps_its_room_while_a_long_label_is_cut() {
    let label = "A panel with a name far too long for the nav";
    let mut harness = narrow(200.0, |ui| {
        let item = NavItem {
            label: "A panel with a name far too long for the nav",
            badge: Some("3"),
            ..NavItem::default()
        };
        nav_row(ui, item).clicked()
    });
    hover(&mut harness, label);
    assert_eq!(
        harness.query_all_by_label(label).count(),
        2,
        "row and tooltip"
    );
}

#[test]
fn a_long_tag_is_no_wider_than_its_space() {
    let mut harness = narrow(200.0, |ui| {
        tag(ui, COMMAND, Tone::Warning);
        false
    });
    let width = harness.get_by_label(COMMAND).rect().width();
    assert!(width <= 200.0, "{width}");
    hover(&mut harness, COMMAND);
    assert_eq!(harness.query_all_by_label(COMMAND).count(), 2);
}

#[test]
fn a_key_and_value_that_fit_alone_but_not_together_stack_instead_of_being_cut() {
    let mut harness = narrow(240.0, |ui| {
        key_value(
            ui,
            "Project configuration",
            "Saved with the project",
            Tone::Success,
        );
        false
    });
    let name = "Project configuration: Saved with the project";
    let row = harness.get_by_label(name).rect();
    assert!(row.height() > 40.0, "two lines: {row:?}");
    hover(&mut harness, name);
    assert_eq!(
        harness.query_all_by_label(name).count(),
        1,
        "nothing was cut, so there is no tooltip"
    );
}

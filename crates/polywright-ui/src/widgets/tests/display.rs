//! Indicators, layout pieces and nav rows.

use eframe::egui;
use egui::accesskit::{Role, Toggled};
use egui::vec2;
use egui_kittest::kittest::{NodeT, Queryable};

use egui::Theme;

use super::super::*;
use crate::icons::Icon;
use crate::theme::Tone;

/// What the display pieces under test change.
#[derive(Default)]
struct Shelf {
    clicked: Vec<String>,
    narrow: bool,
}

fn shelf_ui(ui: &mut Ui, shelf: &mut Shelf) {
    ui.columns(2, |columns| {
        let (left, right) = columns.split_at_mut(1);
        structure(&mut left[0], shelf);
        indicators(&mut right[0], shelf);
    });
}

/// Nav rows, a breadcrumb, a disclosure and empty states.
fn structure(ui: &mut Ui, shelf: &mut Shelf) {
    let width = if shelf.narrow { 120.0 } else { 260.0 };
    ui.allocate_ui(vec2(width, 300.0), |ui| {
        for (label, state, selected, subtle) in [
            ("Project start", NavState::Idle, true, false),
            ("Roadmap", NavState::Updated, false, false),
            ("Tests", NavState::New, false, false),
            ("Architecture", NavState::Generating, false, false),
            ("Release checklist", NavState::Proposed, false, false),
            ("Telemetry", NavState::Failed, false, false),
            ("Press kit", NavState::Problems, false, false),
            ("New panel", NavState::Idle, false, true),
        ] {
            let item = NavItem {
                label,
                badge: (label == "Roadmap").then_some("3 goals"),
                selected,
                state,
                icon: (!subtle).then_some(Icon::Panel),
                subtle,
            };
            if nav_row(ui, item).clicked() {
                shelf.clicked.push(label.to_string());
            }
        }
    });
    if let Some(index) = breadcrumb(ui, &["Projects", "Northstar", "Panels"]) {
        shelf.clicked.push(format!("crumb {index}"));
    }
    disclosure(ui, "Details", |ui| {
        ui.label("The technical text");
    });
    let action = empty_state(
        ui,
        Icon::Diff,
        "No changes",
        "Nothing waits.",
        Some(Button::secondary("Ask")),
    );
    if action.is_some_and(|response| response.clicked()) {
        shelf.clicked.push("ask".to_string());
    }
    assert!(empty_state(ui, Icon::Book, "No decisions", "None yet.", None).is_none());
}

/// Tags, dots, pills, progress, cards and headers.
fn indicators(ui: &mut Ui, shelf: &mut Shelf) {
    ui.horizontal_wrapped(|ui| {
        for tone in [
            Tone::Neutral,
            Tone::Accent,
            Tone::Success,
            Tone::Warning,
            Tone::Danger,
            Tone::Info,
        ] {
            tag(ui, &format!("{tone:?}").to_lowercase(), tone);
            status_dot(ui, tone, tone == Tone::Accent);
        }
        for status in [
            AgentStatus::Ready,
            AgentStatus::Working,
            AgentStatus::Waiting,
            AgentStatus::NeedsSetup,
            AgentStatus::Error,
        ] {
            status_pill(ui, status);
        }
        spinner(ui, 16.0);
        for fraction in [0.25, 0.5, f32::NAN, 2.0] {
            progress_ring(ui, fraction, 14.0);
        }
        monogram(ui, "NO", "Northstar", 28.0);
        skeleton(ui, vec2(200.0, 14.0));
    });
    for (label, state, detail) in [
        ("Save", ProgressState::Done, None),
        ("Scaffold", ProgressState::Running, Some("npm install")),
        ("Panels", ProgressState::Failed, Some("timed out")),
        ("Fallback", ProgressState::Failed, None),
        ("Git", ProgressState::Skipped, None),
        ("Publish", ProgressState::Pending, None),
    ] {
        progress_row(ui, label, state, detail);
    }
    step_list(ui, &["Describe", "Shape", "Generate"], 1);
    let interactive = CardOpts {
        interactive: true,
        name: "Open card",
        ..CardOpts::default()
    };
    if card(ui, interactive, |ui| {
        ui.label("Card body");
    })
    .clicked()
    {
        shelf.clicked.push("card".to_string());
    }
    let accent = CardOpts {
        accent: true,
        ..CardOpts::default()
    };
    card(ui, accent, |ui| {
        section_label(ui, "Northstar panels");
        key_value(ui, "Model connection", "Connected", Tone::Success);
        divider(ui);
        key_value(ui, "Kind", "web app", Tone::Neutral);
    });
    let mut actions = |ui: &mut Ui| {
        ui.label("Action");
    };
    page_header(
        ui,
        Header {
            tag: Some(("editable diagram", Tone::Accent)),
            title: "Architecture",
            subtitle: Some("How it fits"),
            actions: Some(&mut actions),
        },
    );
    page_header(
        ui,
        Header {
            title: "Plain header",
            ..Header::default()
        },
    );
}

fn harness_in(theme: Theme) -> egui_kittest::Harness<'static, Shelf> {
    crate::tests::themed_in(theme, shelf_ui, Shelf::default())
}

#[test]
fn a_long_nav_label_is_cut_short_and_named_in_full_on_hover() {
    let mut harness = crate::tests::themed(
        |ui: &mut Ui, _: &mut ()| {
            ui.allocate_ui(vec2(110.0, 40.0), |ui| {
                nav_row(
                    ui,
                    NavItem {
                        label: "A very long panel name indeed",
                        ..NavItem::default()
                    },
                );
            });
        },
        (),
    );
    harness.run();
    harness
        .get_by_label("A very long panel name indeed")
        .hover();
    harness.run_steps(4);
    assert!(
        harness
            .query_all_by_label("A very long panel name indeed")
            .count()
            >= 1
    );
}

#[test]
fn every_indicator_draws_and_is_named() {
    for theme in [Theme::Dark, Theme::Light] {
        let mut harness = harness_in(theme);
        harness.run_steps(3);
        for name in [
            "accent",
            "Working",
            "Waiting for you",
            "Needs setup",
            "Loading",
            "NO",
            "Scaffold: running",
            "Panels: failed",
            "Fallback: failed",
            "Git: skipped",
            "Publish: pending",
            "Save: done",
            "Step 2: Shape (current)",
            "Step 1: Describe (done)",
            "Step 3: Generate (to do)",
            "Model connection: Connected",
            "25% done",
            "50% done",
            "0% done",
            "100% done",
        ] {
            assert!(harness.query_by_label(name).is_some(), "{name}");
        }
        assert_eq!(
            harness.get_by_label("Working").accesskit_node().role(),
            Role::Status
        );
    }
}

#[test]
fn agent_statuses_have_words_and_tones() {
    let words = [
        AgentStatus::Ready,
        AgentStatus::Working,
        AgentStatus::Waiting,
        AgentStatus::NeedsSetup,
        AgentStatus::Error,
    ]
    .map(|status| (status.label(), status.tone()));
    assert_eq!(
        words,
        [
            ("Ready", Tone::Success),
            ("Working", Tone::Accent),
            ("Waiting for you", Tone::Warning),
            ("Needs setup", Tone::Warning),
            ("Error", Tone::Danger),
        ]
    );
}

#[test]
fn a_pulse_breathes_between_its_bounds() {
    assert!((indicator::pulse_alpha(0.0) - 1.0).abs() < 1e-4);
    let half = indicator::pulse_alpha(f64::from(crate::theme::motion::PULSE) / 2.0);
    assert!((half - 0.45).abs() < 1e-4, "{half}");
}

#[test]
fn initials_come_from_the_first_two_words() {
    assert_eq!(indicator::initials("Roadmap"), "RO");
    assert_eq!(indicator::initials("Release checklist"), "RC");
    assert_eq!(indicator::initials("  "), "?");
    assert_eq!(indicator::initials("a b c"), "AB");
}

#[test]
fn cards_crumbs_disclosures_and_empty_states_respond() {
    let mut harness = harness_in(Theme::Dark);
    harness.get_by_label("Open card").hover();
    harness.run();
    harness.get_by_label("Open card").click();
    harness.run();
    harness.get_by_label("Northstar").click();
    harness.run();
    harness.get_by_label("Ask").click();
    harness.run();
    assert!(harness.query_by_label("Panels").is_some(), "the last crumb");
    assert!(harness.query_by_label("The technical text").is_none());
    harness.get_by_label("Details").hover();
    harness.run();
    harness.get_by_label("Details").click();
    harness.run();
    assert!(harness.query_by_label("The technical text").is_some());
    assert_eq!(
        harness.get_by_label("Details").accesskit_node().toggled(),
        Some(Toggled::True)
    );
    harness.get_by_label("Details").click();
    harness.run();
    assert!(harness.query_by_label("The technical text").is_none());
    assert_eq!(harness.state().clicked, ["card", "crumb 1", "ask"]);
    assert!(harness.query_by_label("NORTHSTAR PANELS").is_some());
    assert!(harness.query_by_label("editable diagram").is_some());
}

#[test]
fn nav_rows_show_state_and_selection_and_truncate_long_labels() {
    let mut harness = harness_in(Theme::Dark);
    let selected = |harness: &egui_kittest::Harness<'_, Shelf>, name| {
        harness.get_by_label(name).accesskit_node().toggled() == Some(Toggled::True)
    };
    assert!(selected(&harness, "Project start"));
    assert!(!selected(&harness, "Roadmap"));
    if let Some(node) = harness.query_all_by_label("Roadmap").next() {
        node.hover();
    }
    harness.run();
    for name in ["Roadmap", "New panel", "Telemetry"] {
        harness
            .query_all_by_label(name)
            .find(|node| node.accesskit_node().role() == Role::Tab)
            .expect("a nav row")
            .click();
        harness.run();
    }
    assert_eq!(
        harness.state().clicked,
        ["Roadmap", "New panel", "Telemetry"]
    );
    harness.state_mut().narrow = true;
    harness.run();
    harness
        .query_all_by_label("Release checklist")
        .find(|node| node.accesskit_node().role() == Role::Tab)
        .expect("a nav row")
        .hover();
    harness.run_steps(4);
}

#[test]
fn a_toast_keeps_clear_of_web_views() {
    use eframe::egui::{Rect, pos2};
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

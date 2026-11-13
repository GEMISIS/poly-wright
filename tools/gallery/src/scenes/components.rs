//! The widgets library on its own: every component in its states.

use eframe::egui::{self, Ui, vec2};
use polywright_ui::icons::{self, Icon};
use polywright_ui::theme::{Text, Tone, colors, space};
use polywright_ui::widgets::{
    AgentStatus, Button, CardOpts, Header, IconButton, NavItem, NavState, ProgressState, Segment,
    SegmentNote, Size, breadcrumb, card, checkbox, chip, disclosure, empty_state, key_value,
    monogram, nav_row, page_header, progress_row, search_field, section_label, segmented,
    segmented_with, skeleton, slider, spinner, status_dot, status_pill, step_list, tag, text_area,
    text_field, toggle,
};

use super::{Kind, Scene};

/// The components scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene {
            name: "components",
            kind: Kind::Ui(components),
            shows_cut: false,
        },
        Scene {
            name: "components-type",
            kind: Kind::Ui(type_and_icons),
            shows_cut: false,
        },
    ]
}

/// Buttons, fields, choices, indicators, cards and rows.
fn components(ui: &mut Ui) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.columns(2, |columns| {
            left(&mut columns[0]);
            right(&mut columns[1]);
        });
    });
}

fn left(ui: &mut Ui) {
    section_label(ui, "Buttons");
    ui.horizontal(|ui| {
        Button::primary("Open Northstar")
            .trailing_icon(Icon::ArrowRight)
            .show(ui);
        Button::secondary("Change something").show(ui);
        Button::ghost("Skip").show(ui);
        Button::destructive("Discard").show(ui);
    });
    ui.horizontal(|ui| {
        Button::primary("Large").size(Size::Large).show(ui);
        Button::primary("Saving").loading(true).show(ui);
        Button::primary("Disabled").enabled(false).show(ui);
        Button::secondary("Small")
            .size(Size::Small)
            .icon(Icon::Plus)
            .show(ui);
    });
    ui.horizontal(|ui| {
        IconButton::new(Icon::ArrowLeft, "Back").show(ui);
        IconButton::new(Icon::More, "More").show(ui);
        IconButton::new(Icon::Gear, "Settings")
            .selected(true)
            .show(ui);
        IconButton::new(Icon::ArrowUp, "Send").filled().show(ui);
        IconButton::new(Icon::ArrowUp, "Send (empty)")
            .filled()
            .enabled(false)
            .show(ui);
        polywright_ui::widgets::link(ui, "View all");
    });
    ui.add_space(space::S16);
    section_label(ui, "Fields");
    let mut name = "Northstar".to_string();
    text_field(ui, &mut name, "Name", "Northstar");
    let mut empty = String::new();
    text_field(ui, &mut empty, "Empty", "A placeholder in tertiary text");
    search_field(ui, &mut String::new(), "Search panels");
    let mut brief =
        "A local-first planning app for small product teams.\nOffline first.".to_string();
    text_area(ui, &mut brief, "Brief", "Describe it", 3, 6);
    ui.add_space(space::S16);
    section_label(ui, "Choices");
    ui.horizontal(|ui| {
        toggle(ui, &mut true, "On");
        toggle(ui, &mut false, "Off");
        checkbox(ui, &mut true, "Checked");
        checkbox(ui, &mut false, "Unchecked");
    });
    ui.horizontal(|ui| {
        let running = SegmentNote {
            text: "2 running",
            tone: Tone::Info,
            pulsing: true,
        };
        let tabs = [
            Segment {
                label: "Chat",
                note: None,
            },
            Segment {
                label: "Tasks",
                note: Some(running),
            },
        ];
        segmented_with(ui, &mut 0, &tabs, "Tab");
        segmented(ui, &mut 1, &["System", "Light", "Dark"], "Appearance");
    });
    ui.horizontal(|ui| {
        chip(ui, "Tauri + TypeScript", true, "a");
        chip(ui, "Electron", false, "b");
        chip(ui, "Choose for me", false, "c");
    });
    slider(ui, &mut 0.6, 0.0..=1.0, "Volume");
    ui.add_space(space::S16);
    section_label(ui, "Nav rows");
    ui.allocate_ui(vec2(240.0, 0.0), |ui| {
        nav_row(
            ui,
            NavItem {
                label: "Project start",
                icon: Some(Icon::Home),
                selected: true,
                ..NavItem::default()
            },
        );
        nav_row(
            ui,
            NavItem {
                label: "Roadmap",
                icon: Some(Icon::Panel),
                badge: Some("3 goals"),
                state: NavState::Updated,
                ..NavItem::default()
            },
        );
        nav_row(
            ui,
            NavItem {
                label: "Architecture",
                icon: Some(Icon::Panel),
                state: NavState::Generating,
                ..NavItem::default()
            },
        );
        nav_row(
            ui,
            NavItem {
                label: "Release checklist",
                icon: Some(Icon::Panel),
                state: NavState::Proposed,
                ..NavItem::default()
            },
        );
        nav_row(
            ui,
            NavItem {
                label: "Telemetry",
                icon: Some(Icon::Panel),
                state: NavState::Failed,
                ..NavItem::default()
            },
        );
        nav_row(
            ui,
            NavItem {
                label: "New panel",
                icon: Some(Icon::Plus),
                subtle: true,
                ..NavItem::default()
            },
        );
    });
}

fn right(ui: &mut Ui) {
    section_label(ui, "Indicators");
    ui.horizontal(|ui| {
        tag(ui, "web app", Tone::Accent);
        tag(ui, "done", Tone::Success);
        tag(ui, "one-way door", Tone::Warning);
        tag(ui, "failed", Tone::Danger);
        tag(ui, "info", Tone::Info);
        tag(ui, "neutral", Tone::Neutral);
    });
    ui.horizontal(|ui| {
        status_pill(ui, AgentStatus::Ready);
        status_pill(ui, AgentStatus::Working);
        status_pill(ui, AgentStatus::Waiting);
        status_pill(ui, AgentStatus::Error);
    });
    ui.horizontal(|ui| {
        status_dot(ui, Tone::Success, false);
        status_dot(ui, Tone::Accent, true);
        status_dot(ui, Tone::Warning, false);
        status_dot(ui, Tone::Danger, false);
        spinner(ui, 16.0);
        monogram(ui, "NO", "Northstar", 28.0);
        monogram(ui, "LP", "Lumen Planner", 28.0);
        monogram(ui, "GF", "Glowfall", 28.0);
        icons::logo(ui, 28.0);
    });
    skeleton(ui, vec2(ui.available_width(), 14.0));
    skeleton(ui, vec2(ui.available_width() * 0.6, 14.0));
    ui.add_space(space::S16);
    section_label(ui, "Cards");
    card(ui, CardOpts::default(), |ui| {
        ui.label(Text::Headline.color("Project status", colors(ui).text));
        key_value(ui, "Model connection", "Connected", Tone::Success);
        polywright_ui::widgets::divider(ui);
        key_value(ui, "Task runner", "Not installed", Tone::Warning);
    });
    ui.add_space(space::S8);
    card(
        ui,
        CardOpts {
            interactive: true,
            accent: true,
            name: "New project",
            ..CardOpts::default()
        },
        |ui| {
            ui.label(Text::Headline.color("New project", colors(ui).text));
            ui.label(Text::Callout.color("An accent card", colors(ui).text_secondary));
        },
    );
    ui.add_space(space::S16);
    section_label(ui, "Progress");
    ui.columns(2, |columns| {
        step_list(
            &mut columns[0],
            &[
                "Describe the project",
                "Shape the approach",
                "Generate workspace",
            ],
            1,
        );
        let ui = &mut columns[1];
        progress_row(ui, "Save configuration", ProgressState::Done, None);
        progress_row(ui, "Set up", ProgressState::Running, Some("npm install"));
        progress_row(ui, "Panels", ProgressState::Failed, Some("timed out"));
        progress_row(ui, "Git", ProgressState::Skipped, None);
        progress_row(ui, "Publish", ProgressState::Pending, None);
    });
    ui.add_space(space::S16);
    section_label(ui, "Structure");
    breadcrumb(ui, &["Projects", "New project"]);
    let mut actions = |ui: &mut Ui| {
        Button::secondary("Edit").size(Size::Small).show(ui);
    };
    page_header(
        ui,
        Header {
            tag: Some(("editable diagram", Tone::Accent)),
            title: "System architecture",
            subtitle: Some("How the desktop client, store and sync fit together."),
            actions: Some(&mut actions),
        },
    );
    disclosure(ui, "Details", |ui| {
        ui.label("Hidden detail");
    });
    empty_state(
        ui,
        Icon::Diff,
        "Nothing has landed yet",
        "When a task's changes land in your project, they're listed here.",
        Some(Button::secondary("Ask the Project Agent")),
    );
}

/// The type scale and every icon.
fn type_and_icons(ui: &mut Ui) {
    let p = colors(ui);
    for style in Text::ALL {
        ui.label(style.color(format!("{style:?} — The quick brown fox · 0123"), p.text));
    }
    ui.add_space(space::S16);
    ui.horizontal_wrapped(|ui| {
        for icon in Icon::ALL {
            icons::show(ui, icon, 20.0, p.text_secondary);
            ui.add_space(space::S8);
        }
    });
    ui.add_space(space::S16);
    ui.horizontal(|ui| {
        icons::logo(ui, 20.0);
        icons::logo(ui, 28.0);
        icons::logo(ui, 64.0);
        icons::logo(ui, 128.0);
    });
}

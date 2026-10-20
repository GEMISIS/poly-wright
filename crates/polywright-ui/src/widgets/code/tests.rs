//! The code editor on its own: typing, its cached layout, the gutter, a
//! revealed line, a right click on a selection, and a read-only file.

use std::cell::Cell;
use std::rc::Rc;

use eframe::egui::{self, PointerButton};
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;

use super::*;
use crate::tests::{themed, themed_in};

/// What the editor under test holds and reported.
#[derive(Default)]
struct Bench {
    text: String,
    cursor: Option<CCursorRange>,
    reveal: Option<usize>,
    salt: u64,
}

fn id() -> Id {
    Id::unique("code-under-test")
}

fn lines(count: usize) -> String {
    (1..=count).map(|n| format!("line {n}\n")).collect()
}

#[test]
fn typing_changes_the_text_and_the_field_is_named() {
    let mut harness = themed(
        |ui, bench: &mut Bench| {
            let out = CodeEditor::new(&mut bench.text, id(), "notes.txt contents").show(ui);
            bench.cursor = out.cursor;
        },
        Bench {
            text: "one\ntwo".to_owned(),
            ..Bench::default()
        },
    );
    harness.run();
    let field = harness.get_by_role_and_label(Role::MultilineTextInput, "notes.txt contents");
    field.focus();
    field.type_text("!");
    harness.run();
    assert!(harness.state().text.contains('!'));
    assert!(harness.state().cursor.is_some());
}

#[test]
fn the_layout_is_made_once_until_the_text_or_its_salt_changes() {
    let made = Rc::new(Cell::new(0));
    let counter = Rc::clone(&made);
    let mut harness = themed(
        move |ui, bench: &mut Bench| {
            let count = Rc::clone(&counter);
            let job = move |text: &str| {
                count.set(count.get() + 1);
                plain(text, egui::Color32::WHITE)
            };
            CodeEditor::new(&mut bench.text, id(), "code")
                .layout(&job, bench.salt)
                .show(ui);
        },
        Bench {
            text: "let a = 1;".to_owned(),
            ..Bench::default()
        },
    );
    harness.run();
    let first = made.get();
    assert!(first >= 1);
    harness.run();
    assert_eq!(made.get(), first, "cached between frames");
    harness.state_mut().salt = 7;
    harness.run();
    assert_eq!(made.get(), first + 1, "a new salt lays it out again");
    harness.state_mut().text.push('\n');
    harness.run();
    assert_eq!(made.get(), first + 2, "so does new text");
}

#[test]
fn a_revealed_character_is_scrolled_into_view() {
    let mut harness = themed(
        |ui, bench: &mut Bench| {
            ui.set_max_height(300.0);
            CodeEditor::new(&mut bench.text, id(), "code")
                .reveal(bench.reveal.take())
                .show(ui);
        },
        Bench {
            text: lines(400),
            ..Bench::default()
        },
    );
    harness.run();
    let top = |harness: &egui_kittest::Harness<'_, Bench>| {
        harness
            .get_by_role_and_label(Role::MultilineTextInput, "code")
            .rect()
            .top()
    };
    let before = top(&harness);
    let at = harness.state().text.find("line 300").unwrap();
    harness.state_mut().reveal = Some(at);
    harness.run();
    assert!(
        before - top(&harness) > 4000.0,
        "{before} {}",
        top(&harness)
    );
}

#[test]
fn a_right_click_keeps_the_selection_it_lands_on() {
    let mut harness = themed(
        |ui, bench: &mut Bench| {
            let out = CodeEditor::new(&mut bench.text, id(), "code").show(ui);
            bench.cursor = out.cursor;
        },
        Bench {
            text: "alpha beta gamma\n".repeat(3),
            ..Bench::default()
        },
    );
    harness.run();
    let field = harness.get_by_role_and_label(Role::MultilineTextInput, "code");
    field.focus();
    harness.run();
    let selected = CCursorRange::two(CCursor::new(6), CCursor::new(10));
    let mut state = egui::TextEdit::load_state(&harness.ctx, id()).unwrap_or_default();
    state.cursor.set_char_range(Some(selected));
    state.store(&harness.ctx, id());
    harness.run();
    let field = harness.get_by_role_and_label(Role::MultilineTextInput, "code");
    let at = field.rect().left_top() + egui::vec2(120.0, 16.0);
    harness.hover_at(at);
    harness.event(egui::Event::PointerButton {
        pos: at,
        button: PointerButton::Secondary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    assert_eq!(harness.state().cursor, Some(selected), "while held");
    harness.event(egui::Event::PointerButton {
        pos: at,
        button: PointerButton::Secondary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    assert_eq!(harness.state().cursor, Some(selected), "once let go");
    let kept = egui::TextEdit::load_state(&harness.ctx, id()).and_then(|s| s.cursor.char_range());
    assert_eq!(kept, Some(selected));
}

#[test]
fn a_read_only_text_can_be_selected_but_not_changed() {
    let mut harness = themed_in(
        egui::Theme::Light,
        |ui, bench: &mut Bench| {
            let mut view: &str = &bench.text;
            let out = CodeEditor::new(&mut view, id(), "big.log contents").show(ui);
            bench.cursor = out.cursor;
            assert_eq!(
                crate::theme::syntax(ui),
                &crate::theme::syntax::LIGHT_SYNTAX
            );
        },
        Bench {
            text: "fixed".to_owned(),
            ..Bench::default()
        },
    );
    harness.run();
    let field = harness.get_by_role_and_label(Role::MultilineTextInput, "big.log contents");
    field.focus();
    field.type_text("x");
    harness.run();
    assert_eq!(harness.state().text, "fixed");
}

#[test]
fn code_is_set_in_mono_at_its_own_size_and_line_height() {
    let job = plain("a", egui::Color32::RED);
    assert_eq!(job.sections[0].format.font_id, code_font());
    assert_eq!(job.sections[0].format.line_height, Some(LINE_HEIGHT));
    assert_eq!(job.sections[0].format.color, egui::Color32::RED);
    assert!(job.wrap.max_width.is_infinite());
    assert_eq!(format(egui::Color32::BLUE).valign, Align::Center);
}

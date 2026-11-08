//! The prompt template editor: completion opens, filters, picks and takes
//! names; the preview follows the text.

use eframe::egui;
use egui::accesskit::Role;
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use panel_spec::template::Completion;
use serde_json::{Value, json};

use super::super::template::{TemplateEditor, highlight};
use super::themed;

/// What the editor under test edits and reports.
struct Bench {
    text: String,
    context: Value,
    preview: Result<String, String>,
}

/// A logo item, two sibling slots and no selection.
fn context() -> Value {
    json!({
        "item": {"title": "Logo", "type": "logo", "notes": ""},
        "items": [],
        "selection": {"asset": null},
        "slot": {"details": {"title": "Logo"}, "list": [{"title": "Logo"}]}
    })
}

fn bench_ui(ui: &mut egui::Ui, bench: &mut Bench) {
    let out = TemplateEditor::new(
        &mut bench.text,
        egui::Id::unique("template"),
        "Template",
        &bench.context,
    )
    .show(ui);
    bench.preview = out.preview;
}

fn harness(text: &str, context: Value) -> Harness<'static, Bench> {
    let mut h = themed(
        bench_ui,
        Bench {
            text: text.to_owned(),
            context,
            preview: Ok(String::new()),
        },
    );
    h.run_ok();
    h
}

fn field<'a>(h: &'a Harness<'static, Bench>) -> egui_kittest::Node<'a> {
    h.get_by_role_and_label(Role::MultilineTextInput, "Template")
}

/// The completion rows showing, by their full names.
fn rows(h: &Harness<'static, Bench>) -> Vec<String> {
    ["item", "items", "selection", "slot"]
        .into_iter()
        .chain([
            "item.title",
            "item.type",
            "item.notes",
            "slot.details",
            "slot.list",
            "slot.details.title",
            "slot.list.title",
        ])
        .filter(|name| h.query_by_role_and_label(Role::Button, name).is_some())
        .map(str::to_owned)
        .collect()
}

#[test]
fn the_preview_follows_the_text_and_says_why_it_cant_render() {
    let mut h = harness("Draw {{item.title}}!", context());
    assert_eq!(h.state().preview.as_deref(), Ok("Draw Logo!"));
    field(&h).focus();
    field(&h).type_text(" {{nope}}");
    h.run_ok();
    let why = h.state().preview.clone().unwrap_err();
    assert!(why.contains("{{nope}}"), "{why}");
    assert_eq!(h.state().text, "Draw {{item.title}}! {{nope}}");
}

#[test]
fn opening_a_tag_offers_the_roots_and_a_pick_goes_down_a_level() {
    let mut h = harness("Draw ", context());
    field(&h).focus();
    field(&h).type_text("{{");
    h.run_ok();
    assert_eq!(rows(&h), ["item", "items", "selection", "slot"]);
    // Enter takes the first: an object, so a `.` follows and its fields
    // are offered next.
    h.key_press(Key::Enter);
    h.run_ok();
    assert_eq!(h.state().text, "Draw {{item.");
    assert_eq!(rows(&h), ["item.title", "item.type", "item.notes"]);
    // Typing narrows; ↓ picks the second of what is left; Tab takes it.
    field(&h).type_text("t");
    h.run_ok();
    assert_eq!(rows(&h), ["item.title", "item.type"]);
    h.key_press(Key::ArrowDown);
    h.key_press(Key::ArrowDown);
    h.key_press(Key::ArrowUp);
    h.key_press(Key::ArrowDown);
    h.key_press(Key::Tab);
    h.run_ok();
    assert_eq!(h.state().text, "Draw {{item.type");
    // A leaf closes the list; closing the tag keeps it closed.
    assert!(rows(&h).is_empty());
    field(&h).type_text("}}");
    h.run_ok();
    assert!(rows(&h).is_empty());
    assert_eq!(h.state().preview.as_deref(), Ok("Draw logo"));
}

#[test]
fn ctrl_space_opens_the_list_where_the_cursor_is_and_escape_puts_it_away() {
    let mut h = harness("", context());
    field(&h).focus();
    field(&h).type_text("{{#slot.li");
    h.run_ok();
    // Typing inside a name (not after `{{` or `.`) opens nothing on its
    // own.
    assert!(rows(&h).is_empty());
    h.key_press_modifiers(Modifiers::CTRL, Key::Space);
    h.run_ok();
    assert_eq!(rows(&h), ["slot.list"]);
    h.key_press(Key::Escape);
    h.run_ok();
    assert!(rows(&h).is_empty());
    h.key_press_modifiers(Modifiers::COMMAND, Key::Space);
    h.run_ok();
    assert_eq!(rows(&h), ["slot.list"]);
    // A click on a row takes it, and a list of items goes on to its
    // fields.
    h.get_by_role_and_label(Role::Button, "slot.list").click();
    h.run_ok();
    assert_eq!(h.state().text, "{{#slot.list.");
    assert_eq!(rows(&h), ["slot.list.title"]);
    // Out of every tag, nothing is offered even when asked.
    field(&h).type_text("}}{{/slot.list}} after");
    h.run_ok();
    h.key_press_modifiers(Modifiers::CTRL, Key::Space);
    h.run_ok();
    assert!(rows(&h).is_empty());
}

#[test]
fn a_long_list_scrolls_its_window_with_the_pick() {
    let mut wide = serde_json::Map::new();
    for index in 0..12 {
        wide.insert(format!("f{index:02}"), json!(index));
    }
    let mut h = harness("", json!({"item": Value::Object(wide)}));
    field(&h).focus();
    field(&h).type_text("{{item.");
    h.run_ok();
    assert!(
        h.query_by_role_and_label(Role::Button, "item.f00")
            .is_some()
    );
    assert!(
        h.query_by_role_and_label(Role::Button, "item.f08")
            .is_none()
    );
    for _ in 0..10 {
        h.key_press(Key::ArrowDown);
    }
    h.run_ok();
    assert!(
        h.query_by_role_and_label(Role::Button, "item.f10")
            .is_some()
    );
    assert!(
        h.query_by_role_and_label(Role::Button, "item.f00")
            .is_none()
    );
    h.key_press(Key::Enter);
    h.run_ok();
    assert_eq!(h.state().text, "{{item.f10");
}

#[test]
fn tags_are_lit_and_the_tag_at_the_cursor_is_known() {
    let job = highlight("a {{b}} c {{#d", egui::Color32::WHITE, egui::Color32::RED);
    let colors: Vec<egui::Color32> = job
        .sections
        .iter()
        .map(|section| section.format.color)
        .collect();
    assert_eq!(
        colors,
        [
            egui::Color32::WHITE,
            egui::Color32::RED,
            egui::Color32::WHITE,
            egui::Color32::RED,
            egui::Color32::WHITE,
        ]
    );
    assert_eq!(job.text, "a {{b}} c {{#d");
    let prefix = |text: &str, at: usize| super::super::template::tag_prefix(text, at);
    assert_eq!(prefix("x {{item.ti", 11), Some("item.ti".to_owned()));
    assert_eq!(prefix("x {{item.ti}} y", 15), None);
    assert_eq!(
        prefix("x {{item\nmore", 13),
        None,
        "a tag never spans lines"
    );
    assert_eq!(prefix("plain", 5), None);
    assert_eq!(prefix("{{", 2), Some(String::new()));
    let mut text = "say {{#it".to_owned();
    let picked = Completion {
        name: "items".to_owned(),
        path: "items".to_owned(),
        nested: true,
        holds: "list of 2".to_owned(),
    };
    let moved = super::super::template::accept(&mut text, 9, "#it", &picked);
    assert_eq!(text, "say {{#items.");
    assert_eq!(moved, 13);
    let mut text = "{{item.ti}} tail".to_owned();
    let leaf = Completion {
        name: "title".to_owned(),
        path: "item.title".to_owned(),
        nested: false,
        holds: "Logo".to_owned(),
    };
    assert_eq!(
        super::super::template::accept(&mut text, 9, "item.ti", &leaf),
        12
    );
    assert_eq!(text, "{{item.title}} tail");
    // The themed harness is what the other benches use: the editor draws
    // in it without a context too.
    let mut h = themed(
        |ui, text: &mut String| {
            TemplateEditor::new(text, egui::Id::unique("bare"), "Bare", &Value::Null).show(ui);
        },
        "{{x}}".to_owned(),
    );
    h.run_ok();
    assert!(h.query_by_label("Bare").is_some());
}

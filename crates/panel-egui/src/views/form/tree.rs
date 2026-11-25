//! A structured value nobody edits in the form, read as a tree: an object
//! or a list opens to what is in it, each of those to what is in them, down
//! to the plain values at the ends.
//!
//! It is what a piece of any other shape falls back to (`data`), so it
//! takes any JSON: nothing is left out and nothing is shown as a line of
//! brackets. The first level is open; what is nested opens when pressed.

use egui::{Id, RichText, Ui};
use serde_json::Value;

use crate::fields::{count_of, json_text};
use crate::theme::Theme;

/// The most entries of one object or list a tree shows; the rest are
/// counted in a line after them.
pub const MOST: usize = 200;
/// What an object or a list with nothing in it reads as.
pub const EMPTY: &str = "empty";
/// What a value that is nothing reads as.
pub const NOTHING: &str = "-";

/// Whether `value` is read as a tree: an object or a list.
pub fn is_tree(value: &Value) -> bool {
    value.is_object() || value.is_array()
}

/// What is in `value`, each with what it is called: an object's values by
/// their names, a list's by their place from 1; nothing for a plain value.
fn children(value: &Value) -> Vec<(String, &Value)> {
    match value {
        Value::Object(map) => map
            .iter()
            .map(|(name, held)| (name.clone(), held))
            .collect(),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(at, held)| ((at + 1).to_string(), held))
            .collect(),
        _ => Vec::new(),
    }
}

/// A plain value as it is read at the end of a branch.
pub fn leaf_text(value: &Value) -> String {
    match value {
        Value::Null => NOTHING.to_owned(),
        Value::Bool(true) => "Yes".to_owned(),
        Value::Bool(false) => "No".to_owned(),
        Value::Object(_) | Value::Array(_) => EMPTY.to_owned(),
        other => json_text(other),
    }
}

/// What the branch `name` says of the `count` things in `value`: "3
/// values" for an object, "2 items" for a list.
pub fn heading(name: &str, value: &Value, count: usize) -> String {
    let noun = match value {
        Value::Array(_) => "item",
        _ => "value",
    };
    format!("{name} ({})", count_of(count, noun))
}

/// `value` as a tree called `name`: a line for a plain value, a branch
/// that opens for an object or a list with something in it, open already
/// at the first level (`depth` 0).
pub fn show(ui: &mut Ui, theme: &Theme, id: Id, name: &str, value: &Value, depth: usize) {
    let held = children(value);
    if held.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(name)
                    .size(theme.caption_size)
                    .color(theme.text_secondary),
            );
            ui.label(RichText::new(leaf_text(value)).color(theme.text));
        });
        return;
    }
    let title = RichText::new(heading(name, value, held.len())).color(theme.text);
    egui::CollapsingHeader::new(title)
        .id_salt(id)
        .default_open(depth == 0)
        .show(ui, |ui| {
            // Its lines stand as close as a list's, not a form's fields.
            ui.spacing_mut().item_spacing.y = theme.label_gap;
            for (name, child) in held.iter().take(MOST) {
                show(ui, theme, id.with(name), name, child, depth + 1);
            }
            if let Some(more) = held.len().checked_sub(MOST).filter(|more| *more > 0) {
                ui.label(
                    RichText::new(format!("and {more} more"))
                        .size(theme.caption_size)
                        .color(theme.text_tertiary),
                );
            }
        });
}

#[cfg(test)]
mod tests;

//! A link's picker, drawing what it holds apart from what can be added
//! (#269: a many-link drew every item of its kind as a chip, so a level's
//! Monsters read as if it held the player).
//!
//! What a link to many holds is a row of chips, each a name and a cross
//! that removes it; holding nothing, it says [`NONE_YET`]. What can be
//! added sits behind [`ADD`]: a menu of the items the link takes that it
//! doesn't hold yet, the first [`MENU_ROWS`] of them, with a search that
//! reaches every one when there are more than [`SEARCH_OVER`]. A held item
//! the link no longer takes (its `where`; see [`Pick::takes`]) is kept,
//! its chip flagged, and why is said beneath; a held key no item has is
//! flagged [`MISSING`]. A link to one is a dropdown of the items it takes,
//! and flags a held one it doesn't. A link whose `where` no longer fits
//! its kind says so in a line.

use egui::{Id, Sense, Ui, vec2};
use panel_spec::Pick;
use serde_json::{Value, json};

use super::{MISSING, NONE};
use crate::controls;
use crate::fields::{Field, json_text};
use crate::theme::Theme;

/// What a link to many that holds nothing says.
pub const NONE_YET: &str = "None yet";
/// The control that offers what can be added.
pub const ADD: &str = "Add";
/// What the Add menu says when the link holds every item it takes.
pub const NOTHING_TO_ADD: &str = "Nothing else to add";
/// The most choices the Add menu lists before it offers a search.
pub const SEARCH_OVER: usize = 8;
/// The most rows the Add menu draws at once; the search reaches the rest.
pub const MENU_ROWS: usize = 100;
/// What the Add menu says under its rows when more match than it draws.
pub const SEARCH_FOR_MORE: &str = "Search to find the rest";
/// What the search field says while it is empty.
pub const SEARCH_HINT: &str = "Search";
/// What marks a held item the link no longer takes.
pub const FLAG: &str = "!";
/// The side of a chip's cross, which removes it: a target a pointer hits.
pub const CROSS_SIDE: f32 = 20.0;

/// What a picker offers: the items of its kind, each marked whether the
/// link takes it, why it doesn't take a held one, and what is wrong with
/// the link's `where`, when something is.
pub(super) struct Choices<'a> {
    /// The items.
    pub picks: &'a [Pick],
    /// Why the link doesn't take the item of this key; asked only of a
    /// held one.
    pub note: &'a dyn Fn(&str) -> Option<String>,
    /// What is wrong with the link's `where`.
    pub problem: Option<&'a str>,
}

/// One held item, as its chip shows it.
struct Held<'a> {
    /// The key it holds.
    key: &'a Value,
    /// What the chip says.
    label: String,
    /// Why the link doesn't take it, when it doesn't.
    flag: Option<String>,
}

/// What `held` holds, each called by its item, else flagged missing.
fn held_items<'a>(held: &'a [Value], choices: &Choices<'_>) -> Vec<Held<'a>> {
    held.iter()
        .map(|key| {
            let text = json_text(key);
            match choices.picks.iter().find(|pick| pick.key == text) {
                Some(pick) => Held {
                    key,
                    label: pick.label.clone(),
                    flag: (!pick.takes).then(|| {
                        (choices.note)(&pick.key)
                            .unwrap_or_else(|| format!("{} isn't one it takes", pick.label))
                    }),
                },
                None => Held {
                    key,
                    flag: Some(format!("{text} {MISSING}")),
                    label: text,
                },
            }
        })
        .collect()
}

/// A link to many: its chips, then Add. The keys it holds after this
/// frame, when the user changed them.
pub(super) fn many(
    ui: &mut Ui,
    theme: &Theme,
    field: &Field,
    id: Id,
    choices: &Choices<'_>,
    held: &[Value],
) -> Option<Value> {
    let items = held_items(held, choices);
    let mut after: Option<Vec<Value>> = None;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = theme.label_gap;
        ui.label(&field.label);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(theme.gap, theme.gap);
            if items.is_empty() {
                ui.label(egui::RichText::new(NONE_YET).color(theme.text_tertiary));
            }
            for (at, item) in items.iter().enumerate() {
                if chip(ui, theme, id.with(at), item) {
                    let mut kept = held.to_vec();
                    kept.remove(at);
                    after = Some(kept);
                }
            }
            let open: Vec<&Pick> = choices
                .picks
                .iter()
                .filter(|pick| pick.takes && !held.contains(&json!(pick.key)))
                .collect();
            if let Some(key) = add(ui, theme, id.with("add"), &field.label, &open) {
                let mut more = held.to_vec();
                more.push(json!(key));
                after = Some(more);
            }
        });
        flags(ui, theme, &items, choices.problem);
    });
    after.map(Value::Array)
}

/// One held item's chip: its name, which only names it, and a cross that
/// removes it; whether the cross was pressed. Laid out as one widget, so a
/// row of chips and the Add button share a line.
fn chip(ui: &mut Ui, theme: &Theme, id: Id, item: &Held<'_>) -> bool {
    let visuals = ui.visuals().widgets.inactive;
    let (stroke, color) = match item.flag {
        Some(_) => (egui::Stroke::new(1.0, theme.warn), theme.warn),
        None => (visuals.bg_stroke, theme.text),
    };
    let words = match item.flag {
        Some(_) => format!("{FLAG} {}", item.label),
        None => item.label.clone(),
    };
    let font = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(words.clone(), font.clone(), color);
    let pad = ui.spacing().button_padding;
    // As tall as a button beside it.
    let height = (galley.size().y + 2.0 * pad.y).max(ui.spacing().interact_size.y);
    let size = vec2(pad.x + galley.size().x + 2.0 + CROSS_SIDE, height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let cross = egui::Rect::from_center_size(
        egui::pos2(rect.right() - CROSS_SIDE / 2.0 - 1.0, rect.center().y),
        vec2(CROSS_SIDE, CROSS_SIDE.min(height)),
    );
    // The name is its own area, left of the cross: pressing it only names.
    let named = egui::Rect::from_min_max(rect.min, egui::pos2(cross.left(), rect.bottom()));
    let name = ui.interact(named, id.with("name"), Sense::hover());
    name.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &words));
    let press = ui.interact(cross, id.with("remove"), Sense::click());
    let remove = format!("Remove {}", item.label);
    press.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &remove));
    let painter = ui.painter();
    painter.rect(
        rect,
        visuals.corner_radius,
        visuals.weak_bg_fill,
        stroke,
        egui::StrokeKind::Inside,
    );
    let at = egui::pos2(rect.left() + pad.x, rect.center().y - galley.size().y / 2.0);
    painter.galley(at, galley, color);
    let mark = match press.hovered() {
        true => theme.text,
        false => theme.text_secondary,
    };
    painter.text(
        cross.center(),
        egui::Align2::CENTER_CENTER,
        "\u{00d7}",
        font,
        mark,
    );
    if let Some(why) = &item.flag {
        name.on_hover_text(why);
    }
    press.clicked()
}

/// The Add control and its menu of `choices`; the key picked, if one was.
/// The search is the menu's own: drawn only when there are many to
/// search, and forgotten when the menu closes.
fn add(ui: &mut Ui, theme: &Theme, id: Id, label: &str, choices: &[&Pick]) -> Option<String> {
    let button = controls::button(ui, ADD, controls::ButtonStyle::Secondary, true);
    let name = format!("{ADD} to {label}");
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    let query_id = id.with("search");
    let mut picked = None;
    let shown = egui::Popup::from_toggle_button_response(&button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(180.0);
            if choices.is_empty() {
                ui.label(egui::RichText::new(NOTHING_TO_ADD).color(theme.text_tertiary));
                return;
            }
            let mut query = String::new();
            if choices.len() > SEARCH_OVER {
                query = ui.data(|data| data.get_temp(query_id)).unwrap_or_default();
                let field = query_id.with("field");
                controls::text_field(ui, field, "", SEARCH_HINT, false, &mut query);
                ui.data_mut(|data| data.insert_temp(query_id, query.clone()));
            }
            let needle = query.to_lowercase();
            let matching: Vec<&&Pick> = choices
                .iter()
                .filter(|pick| pick.label.to_lowercase().contains(&needle))
                .collect();
            egui::ScrollArea::vertical()
                .max_height(240.0)
                .show(ui, |ui| {
                    for pick in matching.iter().take(MENU_ROWS) {
                        if ui.selectable_label(false, &pick.label).clicked() {
                            picked = Some(pick.key.clone());
                            ui.close();
                        }
                    }
                    if matching.len() > MENU_ROWS {
                        ui.label(
                            egui::RichText::new(SEARCH_FOR_MORE)
                                .size(theme.caption_size)
                                .color(theme.text_tertiary),
                        );
                    }
                });
        });
    if shown.is_none() || picked.is_some() {
        ui.data_mut(|data| data.remove::<String>(query_id));
    }
    picked
}

/// Why each flagged chip is flagged, a line each, and what is wrong with
/// the link's `where`, beneath the chips.
fn flags(ui: &mut Ui, theme: &Theme, items: &[Held<'_>], problem: Option<&str>) {
    let lines = items.iter().filter_map(|item| item.flag.as_deref());
    for why in lines.chain(problem) {
        ui.label(
            egui::RichText::new(why)
                .size(theme.caption_size)
                .color(theme.warn),
        );
    }
}

/// A link to one: a dropdown of None and the items it takes, and the item
/// it holds even when it no longer takes it, flagged. The key it holds
/// after this frame (null for None), when the user picked one.
pub(super) fn one(
    ui: &mut Ui,
    theme: &Theme,
    field: &Field,
    id: Id,
    choices: &Choices<'_>,
    held: Option<&Value>,
) -> Option<Value> {
    let holds: Vec<Value> = held.cloned().into_iter().collect();
    let now = held_items(&holds, choices).pop();
    let mut options: Vec<Value> = vec![Value::Null];
    let mut shown = vec![NONE.to_owned()];
    for pick in choices.picks.iter().filter(|pick| pick.takes) {
        options.push(json!(pick.key));
        shown.push(pick.label.clone());
    }
    if let Some(now) = now.as_ref().filter(|now| now.flag.is_some()) {
        options.push(now.key.clone());
        shown.push(format!("{FLAG} {}", now.label));
    }
    let mut selected = Some(
        held.and_then(|key| options.iter().position(|option| option == key))
            .unwrap_or(0),
    );
    let mut picked = None;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = theme.label_gap;
        if controls::select(ui, id, &field.label, &shown, &mut selected).changed()
            && let Some(at) = selected
        {
            picked = Some(options[at].clone());
        }
        flags(ui, theme, now.as_slice(), choices.problem);
    });
    picked
}

#[cfg(test)]
mod tests;

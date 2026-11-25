//! A panel made or changed in the conversation, as a card: what it is
//! called, the panel itself drawn to be looked at, and Open
//! ([`polywright_core::conversation::MessageContent::PanelMade`]).
//!
//! ```text
//! ┌──────────────────────────────────────────────┐
//! │ ▣  Panel made                        [Open]  │
//! │    Storyboard                                │
//! │ ┌──────────────────────────────────────────┐ │
//! │ │ the panel, with the project's own items, │ │
//! │ │ at a fixed height: looked at, not used   │ │
//! │ └──────────────────────────────────────────┘ │
//! └──────────────────────────────────────────────┘
//! ```
//!
//! The panel is saved already: the card only shows it. The conversation
//! knows the panel's name, not its view, so the card leaves a room of a
//! fixed height ([`PREVIEW_HEIGHT`]) and says where it is ([`Preview`]);
//! the project window, which keeps the panels' views, draws the panel
//! into it look-only (`screens::project::panels::look`). Nothing done in
//! that room edits an item, starts an agent or runs a command.
//!
//! One view of a panel is drawn at a time, so the room is left only by
//! the latest card of a panel, and only while the workspace is showing
//! something else. Otherwise the card says where the panel is, and what
//! it shows in words.

use eframe::egui::{self, Align, Layout, Rect, Sense, Stroke, Ui, vec2};
use polywright_core::conversation::PanelMade;

use crate::icons::Icon;
use crate::model::Model;
use crate::theme::{Text, Tone, colors, radius, space};
use crate::views::messages::icon_tile;
use crate::views::{Page, UiState, common};
use crate::widgets::{Button, Size};

/// What the card of a new panel is headed.
pub(crate) const MADE: &str = "Panel made";
/// What the card of a panel that was there is headed.
pub(crate) const CHANGED: &str = "Panel changed";
/// The button that shows the panel in the workspace.
pub(crate) const OPEN: &str = "Open";
/// How tall the room a card leaves for its panel is.
pub(crate) const PREVIEW_HEIGHT: f32 = 220.0;
/// What a card says while the workspace shows its panel.
pub(crate) const OPENED: &str = "It is open in the workspace.";
/// What a card says once a later card shows the same panel.
pub(crate) const NEWER: &str = "It was changed again since: the latest is further down.";
/// What a card says of a panel the project no longer has.
pub(crate) const GONE: &str = "It is no longer in the project.";
/// The side of the card's icon.
const TILE: f32 = 32.0;

/// What a panel's card reads.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PanelCard<'a> {
    /// The panel, as the conversation was told of it.
    pub(crate) made: &'a PanelMade,
    /// Whether no later card of the conversation shows the same panel.
    pub(crate) latest: bool,
}

/// The room a card left for its panel this frame: whoever keeps the
/// panels' views draws the panel there, to be looked at.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Preview {
    /// The panel.
    pub(crate) panel: String,
    /// The room.
    pub(crate) rect: Rect,
    /// What of the room shows: the conversation scrolls.
    pub(crate) clip: Rect,
}

/// What a card shows under its heading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    /// The panel itself, to be looked at.
    Look,
    /// Words: the workspace is showing the panel.
    Opened,
    /// Words: a later card shows the panel.
    Newer,
    /// Words: the project has no such panel now.
    Gone,
}

/// What `card` shows under its heading: the panel, unless the project no
/// longer has it (`known`), a later card shows it, or the workspace's
/// `page` is the panel.
pub(crate) fn standing(card: &PanelCard<'_>, known: bool, page: &Page) -> Standing {
    let open = matches!(page, Page::Panel(shown) if *shown == card.made.panel);
    match (known, card.latest, open) {
        (false, _, _) => Standing::Gone,
        (true, false, _) => Standing::Newer,
        (true, true, true) => Standing::Opened,
        (true, true, false) => Standing::Look,
    }
}

/// Draw the card of a panel made or changed.
pub(crate) fn show(ui: &mut Ui, card: &PanelCard<'_>, model: &Model, ui_state: &mut UiState) {
    common::card(ui, &mut |ui| contents(ui, card, model, ui_state));
}

fn contents(ui: &mut Ui, card: &PanelCard<'_>, model: &Model, ui_state: &mut UiState) {
    let p = colors(ui);
    let made = card.made;
    let known =
        model.panels.get(&made.panel).is_some() || model.workspace.get(&made.panel).is_some();
    let mut open = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        icon_tile(ui, Icon::Panel, TILE, Tone::Accent);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let button = Button::secondary(OPEN)
                .size(Size::Small)
                .name(format!("{OPEN} {}", made.title))
                .enabled(known);
            open = button.show(ui).clicked();
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let heading = match made.changed {
                    true => CHANGED,
                    false => MADE,
                };
                ui.label(Text::Caption.color(heading, p.text_tertiary));
                let title = Text::BodyStrong.color(&made.title, p.text);
                ui.add(egui::Label::new(title).truncate());
            });
        });
    });
    // Opened here, the workspace draws the panel this very frame: the
    // card must not draw it too.
    if open {
        ui_state.page = Page::Panel(made.panel.clone());
    }
    ui.add_space(space::S8);
    let words = match standing(card, known, &ui_state.page) {
        Standing::Look => {
            let size = vec2(ui.available_width(), PREVIEW_HEIGHT);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let line = Stroke::new(1.0, p.border);
            ui.painter()
                .rect_stroke(rect, radius::CARD, line, egui::StrokeKind::Outside);
            ui_state.chat.previews.push(Preview {
                panel: made.panel.clone(),
                rect,
                clip: ui.clip_rect(),
            });
            None
        }
        Standing::Opened => Some(OPENED),
        Standing::Newer => Some(NEWER),
        Standing::Gone => Some(GONE),
    };
    if let Some(words) = words {
        ui.add(egui::Label::new(Text::Callout.color(words, p.text_secondary)).wrap());
        for line in &made.shows {
            ui.add(egui::Label::new(Text::Caption.color(line, p.text_tertiary)).wrap());
        }
    }
}

//! A panel drawn to be looked at in the room a card of the conversation
//! left for it ([`crate::views::conversation::panel_card`]).
//!
//! The conversation knows which panel was made and where its card is; the
//! panels' views are kept here. After the conversation is drawn, each room
//! is filled with its panel's own view, look-only for that draw
//! ([`panel_egui::PanelView::set_look_only`]): tabs, selections and
//! scrolling work, what would edit or start something is drawn off, and of
//! what its frame asks only the reads are sent on, as for a proposal's
//! draft ([`super::draft::body`]).

use eframe::egui::{Ui, UiBuilder};

use crate::screens::project::Ctx;
use crate::theme::{Text, colors, radius};

/// What a room says while its panel has no view yet: the worker has not
/// listed it, or it does not read.
pub(crate) const WAITING: &str = "Getting the panel ready...";

/// Fill each room the conversation's cards left this frame with its
/// panel, drawn to be looked at.
pub(crate) fn fill(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    for preview in std::mem::take(&mut ctx.ui_state.chat.previews) {
        let salt = ("polywright-panel-card", preview.panel.as_str());
        let builder = UiBuilder::new().max_rect(preview.rect).id_salt(salt);
        let mut room = ui.new_child(builder);
        room.set_clip_rect(preview.clip.intersect(preview.rect));
        let p = colors(&room);
        room.painter()
            .rect_filled(preview.rect, radius::CARD, p.base);
        if !look_only(ctx, &preview.panel, true) {
            room.centered_and_justified(|ui| {
                ui.label(Text::Callout.color(WAITING, p.text_tertiary));
            });
            continue;
        }
        super::draft::body(&mut room, ctx, &preview.panel);
        look_only(ctx, &preview.panel, false);
    }
}

/// Have the view of the panel `id` be only looked at, or not; whether
/// the panel has a view.
fn look_only(ctx: &mut Ctx<'_>, id: &str, on: bool) -> bool {
    let page = ctx.panels.pages.get_mut(id);
    page.map(|page| page.view.set_look_only(on)).is_some()
}

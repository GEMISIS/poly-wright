//! The controller packs of the catalog this crate draws: one
//! [`ControllerPack`] per catalog id, plus the small things they share.
//!
//! The media packs are here too: `ctl.pixel_edit`, `ctl.select_region`,
//! `ctl.sprite_frames`, `ctl.tile_paint` and `ctl.transport`.
//! `ctl.web_bridge` is the host's (it speaks to a web page), added with
//! [`crate::Registry::add_pack`].

mod arrange;
mod create;
mod edit;
pub mod frames;
pub(crate) mod invoke;
pub mod pixel;
pub mod region;
mod select;
pub mod tiles;
pub mod transport;

use panel_spec::slice::{SelectionValue, ViewState};
use panel_spec::spec::Cardinality;
use serde_json::{Value, json};

use crate::pack::{ControllerPack, PackCx, SelectionWrite};

pub use arrange::Arrange;
pub use create::Create;
pub use edit::{Annotate, FieldEdit, TextEdit};
pub use frames::{SpriteFrames, duplicate, sprite};
pub use invoke::{Invoke, Run};
pub use pixel::{PixelEdit, layer_mutation, target};
pub use region::{SelectRegion, describe, whole};
pub use select::{Navigate, Select};
pub use tiles::TilePaint;
pub use transport::Transport;

/// Every pack this crate draws.
pub fn builtin() -> Vec<Box<dyn ControllerPack>> {
    vec![
        Box::new(Navigate),
        Box::new(Select),
        Box::new(FieldEdit),
        Box::new(TextEdit),
        Box::new(Annotate),
        Box::new(Invoke),
        Box::new(Create),
        Box::new(Arrange),
        Box::new(Run),
        Box::new(PixelEdit),
        Box::new(SelectRegion),
        Box::new(SpriteFrames),
        Box::new(TilePaint),
        Box::new(Transport),
    ]
}

/// This pack's own persisted state: a JSON map under its key in the view
/// state's component states.
pub fn pack_state<'a>(state: &'a mut ViewState, cx: &PackCx<'_>) -> &'a mut Value {
    let slot = state.components.entry(cx.state_key()).or_insert(json!({}));
    if !slot.is_object() {
        *slot = json!({});
    }
    slot
}

/// The selection write for a click on `key` into the selection `name`:
/// `one` selects it; `many` flips it in the list.
pub fn pick(cx: &PackCx<'_>, state: &ViewState, name: &str, key: &str) -> SelectionWrite {
    let many = cx
        .decls
        .get(name)
        .is_some_and(|decl| decl.cardinality == Cardinality::Many);
    let mut keys = if many {
        state.selected(name).to_vec()
    } else {
        Vec::new()
    };
    match keys.iter().position(|have| have == key) {
        Some(at) if many => {
            keys.remove(at);
        }
        _ => keys.push(key.to_owned()),
    }
    SelectionWrite {
        name: name.to_owned(),
        value: SelectionValue::Items { items: keys },
    }
}

/// A quiet caption under a control: why it is off, or what it is for.
pub fn reason(ui: &mut egui::Ui, cx: &PackCx<'_>, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(cx.theme.caption_size)
            .color(cx.theme.text_tertiary),
    );
}

#[cfg(test)]
mod tests;

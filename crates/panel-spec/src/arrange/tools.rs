//! What a person does to a piece on its surface besides look at it: the
//! tools an option of the piece's component turns on or off.
//!
//! A surface ([`super::shown`]) shows a piece; a tool is a pack laid over
//! it that changes what it shows, in place. Which tools a piece has is its
//! component's own options (`shown.options`), each on or off
//! ([`OptionKind::Flag`](super::described::OptionKind::Flag)):
//!
//! | Component | Option | Left out | Attaches |
//! |---|---|---|---|
//! | `grid` | `paint` | on | `ctl.tile_paint`: paint cells with the linked tile set's tiles; place, move and take off the things the map's spec names |
//! | `image` | `edit` | off | `ctl.pixel_edit`: paint on the picture in layers, saved as a new version of its file |
//! | `image`, `audio`, `video` | `select` | off | `ctl.select_region`: drag out a rectangle of the picture, or a stretch of the sound's or clip's time |
//!
//! Zoom and pan on a picture, and play, pause and scrub on a sound or a
//! clip, are no tools: they are part of the component, carried by its
//! surface whatever its options say.
//!
//! What is dragged out is kept in a selection of its own
//! ([`REGION_PACK`], declared where the piece is placed), and the button
//! of each agent that makes the piece hands it over: the agent is asked
//! to work on that part alone.
//!
//! A tool is keyed to the view that draws the piece ([`Tool::view`]), so a
//! piece that chose nothing has the tools of what its data is drawn by: a
//! tile map made with nobody choosing can be painted. Nothing here knows
//! what a project is about. A tile map with no tile set linked is still
//! given its paint tool: the pack says what is missing where the person
//! would paint, which a panel with the tool left off could not.

use serde_json::Value;

use crate::piece::Piece;

/// One tool: the pack an option of a piece's component attaches to the
/// view that draws the piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Tool {
    /// The view it is laid over.
    pub view: &'static str,
    /// The option of the piece's component that turns it on or off.
    pub option: &'static str,
    /// Whether it is on when the option is left out.
    pub on: bool,
    /// The pack attached.
    pub pack: &'static str,
}

/// The pack that drags out a part of what a view shows. It writes into a
/// selection of its own, which compiling declares.
pub(super) const REGION_PACK: &str = "ctl.select_region";

/// Every tool.
pub(super) const TOOLS: [Tool; 5] = [
    Tool {
        view: "view.tile_grid",
        option: "paint",
        on: true,
        pack: "ctl.tile_paint",
    },
    Tool {
        view: "view.image_canvas",
        option: "edit",
        on: false,
        pack: "ctl.pixel_edit",
    },
    Tool {
        view: "view.image_canvas",
        option: "select",
        on: false,
        pack: REGION_PACK,
    },
    Tool {
        view: "view.audio",
        option: "select",
        on: false,
        pack: REGION_PACK,
    },
    Tool {
        view: "view.video",
        option: "select",
        on: false,
        pack: REGION_PACK,
    },
];

/// Whether `piece` has `tool`: what its option says, when it says on or
/// off; else what the tool is when the option is left out.
fn has(piece: &Piece, tool: &Tool) -> bool {
    let said = piece
        .shown
        .as_ref()
        .and_then(|shown| shown.options.get(tool.option))
        .and_then(Value::as_bool);
    said.unwrap_or(tool.on)
}

/// The packs of the tools `piece` has on `view`, the view that draws it,
/// in the order they are listed.
pub(super) fn attached(piece: &Piece, view: &str) -> Vec<&'static str> {
    TOOLS
        .iter()
        .filter(|tool| tool.view == view && has(piece, tool))
        .map(|tool| tool.pack)
        .collect()
}

#[cfg(test)]
mod tests;

//! An atlas: a picture cut into equal cells (a tileset), numbered row by
//! row from its top left, as `tile_grid` paints and `swatches` offers them.
//! Without a picture, cells are numbered swatches.

use egui::{Align2, Color32, Painter, Rect, TextureId, Ui, Vec2, pos2, vec2};

use crate::elements::{Cx, El};
use crate::host::ImageRequest;
use crate::media::{file_path, source};
use crate::theme::Theme;

/// How many numbered cells there are without a picture.
pub const PLAIN: i64 = 16;

/// An atlas as drawn: its texture, its size in pixels, a cell's size and
/// how many cells across and in all it holds.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Atlas {
    texture: TextureId,
    size: Vec2,
    cell: Vec2,
    columns: i64,
    /// How many cells it holds.
    pub count: i64,
}

/// The atlas `el` names, once decoded: its `port`'s picture or file
/// reference, else `path`, cut into cells of `cell` pixels.
pub(crate) fn load(
    ui: &Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    (port, path): (&str, Option<&str>),
    cell: [usize; 2],
) -> Option<Atlas> {
    let given = cx.value(el.node, port).cloned();
    let file = file_path(given.as_ref());
    let source = source(given.as_ref(), file.as_deref(), path)?;
    let request = ImageRequest {
        node: el.node,
        source,
        pixels: false,
    };
    let (texture, size) = cx.host.image(ui.ctx(), &request).ready()?;
    let cell = [cell[0].max(1), cell[1].max(1)];
    let columns = (size.x as usize / cell[0]).max(1) as i64;
    let rows = (size.y as usize / cell[1]).max(1) as i64;
    Some(Atlas {
        texture,
        size,
        cell: vec2(cell[0] as f32, cell[1] as f32),
        columns,
        count: columns * rows,
    })
}

/// Draw cell `index` in `rect`: its part of the atlas, or a numbered
/// swatch without one.
pub(crate) fn draw(painter: &Painter, theme: &Theme, atlas: Option<Atlas>, index: i64, rect: Rect) {
    match atlas {
        Some(set) => {
            let (column, row) = ((index % set.columns) as f32, (index / set.columns) as f32);
            let share = set.cell / set.size;
            let uv = Rect::from_min_size(pos2(column * share.x, row * share.y), share);
            painter.image(set.texture, rect, uv, Color32::WHITE);
        }
        None => {
            let fill = theme.series(index as usize).gamma_multiply(0.7);
            painter.rect_filled(rect, 0.0, fill);
            if rect.height() >= 14.0 {
                let font = theme.font((rect.height() * 0.4).min(theme.caption_size));
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    index,
                    font,
                    theme.text,
                );
            }
        }
    }
}

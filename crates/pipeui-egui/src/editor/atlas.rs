//! An atlas: a picture cut into equal cells (a tileset), numbered row by
//! row from its top left, or a list of pictures, one per cell in order (a
//! files value: a project's sprites as tiles), as `tile_grid` paints and
//! `swatches` offers them. Without a picture, cells are numbered swatches.

use egui::{Align2, Color32, Painter, Rect, TextureId, Ui, Vec2, pos2, vec2};
use pipeui_core::wellknown::{FILES, Files};

use crate::elements::{Cx, El};
use crate::host::{ImageRequest, ImageSource};
use crate::media::{file_path, source};
use crate::theme::Theme;

/// How many numbered cells there are without a picture.
pub const PLAIN: i64 = 16;

/// What an atlas's cells are drawn from.
#[derive(Debug, Clone, PartialEq)]
enum Cells {
    /// One picture: its texture, its size in pixels, a cell's size and how
    /// many cells across it holds.
    Sheet {
        texture: TextureId,
        size: Vec2,
        cell: Vec2,
        columns: i64,
    },
    /// One picture per cell: each one's texture, once it is loaded.
    Pictures(Vec<Option<TextureId>>),
}

/// An atlas as drawn.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Atlas {
    cells: Cells,
    /// How many cells it holds.
    pub count: i64,
}

/// The atlas `el` names, once decoded: its `port`'s list of pictures, or
/// its picture or file reference, else `path`, cut into cells of `cell`
/// pixels.
pub(crate) fn load(
    ui: &Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    (port, path): (&str, Option<&str>),
    cell: [usize; 2],
) -> Option<Atlas> {
    let given = cx.value(el.node, port).cloned();
    let listed = given
        .as_ref()
        .filter(|payload| payload.mime.essence() == FILES)
        .and_then(|payload| payload.from_json::<Files>().ok());
    if let Some(files) = listed {
        let textures: Vec<Option<TextureId>> = files
            .files
            .iter()
            .map(|file| {
                let request = ImageRequest {
                    node: el.node,
                    source: ImageSource::Path(&file.path),
                    pixels: false,
                };
                cx.host.image(ui.ctx(), &request).ready().map(|(id, _)| id)
            })
            .collect();
        let count = textures.len() as i64;
        return Some(Atlas {
            cells: Cells::Pictures(textures),
            count,
        });
    }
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
        cells: Cells::Sheet {
            texture,
            size,
            cell: vec2(cell[0] as f32, cell[1] as f32),
            columns,
        },
        count: columns * rows,
    })
}

/// Draw cell `index` in `rect`: its part of the atlas, its picture, or a
/// numbered swatch without one.
pub(crate) fn draw(
    painter: &Painter,
    theme: &Theme,
    atlas: Option<&Atlas>,
    index: i64,
    rect: Rect,
) {
    let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let drawn = match atlas.map(|set| &set.cells) {
        Some(Cells::Sheet {
            texture,
            size,
            cell,
            columns,
        }) => {
            let (column, row) = ((index % columns) as f32, (index / columns) as f32);
            let share = *cell / *size;
            let uv = Rect::from_min_size(pos2(column * share.x, row * share.y), share);
            Some((*texture, uv))
        }
        Some(Cells::Pictures(textures)) => usize::try_from(index)
            .ok()
            .and_then(|at| textures.get(at).copied().flatten())
            .map(|texture| (texture, full)),
        None => None,
    };
    match drawn {
        Some((texture, uv)) => {
            painter.image(texture, rect, uv, Color32::WHITE);
        }
        None => {
            let fill = theme.series(index.max(0) as usize).gamma_multiply(0.7);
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

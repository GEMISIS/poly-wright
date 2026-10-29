//! Moving a thing placed on a tile map ([`super::entities`]) by dragging
//! its marker, where the map can be painted: a press on a marker's cell
//! let go on another cell is one move, reported once when it ends
//! ([`ViewResponse::marker`]) and written by `ctl.tile_paint` as one
//! change of where the part holds it; let go on the cell it started on,
//! it is the press it would have been (a paint, with a tile in hand). The
//! marker is drawn where it is dragged, and stays drawn there until the
//! map shows the move.

use egui::{PointerButton, Stroke, Ui};

use super::{Grid, Layout, PAINTED_FOR, draw_entity};
use crate::view::{MarkerMove, ViewCx, ViewResponse};

/// A marker drag, kept in egui's memory for the instance.
#[derive(Debug, Clone, PartialEq)]
struct Held {
    /// Where the part holds the thing moved.
    pointer: String,
    /// The cell it was on.
    from: [u32; 2],
    /// The cell it is dragged to.
    over: [u32; 2],
    /// When it ended, in seconds of the app's clock.
    ended: Option<f64>,
    /// The item's version when it ended.
    version: Option<u64>,
}

/// Where the part holds the thing whose marker is being moved (or was,
/// until the map shows it), so the map draws it where it is dragged.
pub(super) fn moving(ui: &Ui, cx: &ViewCx<'_>) -> Option<String> {
    let held: Option<Held> = ui.ctx().data(|data| data.get_temp(cx.id.with("marker")));
    held.map(|held| held.pointer)
}

/// Follow a marker drag on the map (`response`, laid out as `layout`):
/// whether this frame's press is one, so it paints nothing. With `paints`
/// (a tile in hand), a press let go where it started paints that cell.
pub(super) fn follow(
    ui: &Ui,
    cx: &ViewCx<'_>,
    (grid, layout, response): (&Grid<'_>, &Layout, &egui::Response),
    paints: bool,
    out: &mut ViewResponse,
) -> bool {
    let key = cx.id.with("marker");
    let mut held: Option<Held> = ui.ctx().data(|data| data.get_temp(key));
    let now = ui.input(|input| input.time);
    let version = grid.item.map(|item| item.version);
    if let Some(Held {
        ended: Some(ended),
        version: then,
        ..
    }) = &held
        && (*then != version || now - ended > PAINTED_FOR)
    {
        held = None;
    }
    let down = response.is_pointer_button_down_on()
        && ui.input(|input| input.pointer.button_down(PointerButton::Primary));
    let at = response
        .interact_pointer_pos()
        .and_then(|at| layout.cell_at(at));
    let going = held.as_ref().is_some_and(|held| held.ended.is_none());
    let mut ours = going;
    if down && !going {
        let origin = ui.input(|input| input.pointer.press_origin());
        let start = origin.and_then(|at| layout.cell_at(at));
        let grabbed = start.and_then(|cell| {
            let on = [cell[0] as usize, cell[1] as usize];
            let entity = grid.entities.iter().rev().find(|one| one.cell == on)?;
            Some(Held {
                pointer: entity.placed.pointer.clone(),
                from: cell,
                over: at.unwrap_or(cell),
                ended: None,
                version: None,
            })
        });
        if grabbed.is_some() {
            held = grabbed;
            ours = true;
        }
    } else if let Some(going) = held.as_mut().filter(|_| going) {
        if let Some(cell) = at.filter(|_| down) {
            going.over = cell;
        }
        if !down {
            match going.over == going.from {
                true => {
                    if paints {
                        out.cells = vec![going.from];
                    }
                    held = None;
                }
                false => {
                    out.marker = Some(MarkerMove {
                        pointer: going.pointer.clone(),
                        to: going.over,
                    });
                    going.ended = Some(now);
                    going.version = version;
                }
            }
        }
    }
    draw(ui, cx, grid, layout, held.as_ref(), response.rect);
    if held.as_ref().is_some_and(|held| held.ended.is_some()) {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(PAINTED_FOR));
    }
    ui.ctx().data_mut(|data| match held {
        Some(held) => {
            data.insert_temp(key, held);
        }
        None => {
            data.remove::<Held>(key);
        }
    });
    ours
}

/// Draw the marker `held` moves where it is dragged, outlined while the
/// drag goes on.
fn draw(
    ui: &Ui,
    cx: &ViewCx<'_>,
    grid: &Grid<'_>,
    layout: &Layout,
    held: Option<&Held>,
    clip: egui::Rect,
) {
    let found = held.and_then(|held| {
        let mut entities = grid.entities.iter();
        Some((
            held,
            entities.find(|one| one.placed.pointer == held.pointer)?,
        ))
    });
    let Some((held, entity)) = found else {
        return;
    };
    let painter = ui.painter().with_clip_rect(clip);
    let rect = layout.rect(held.over[0] as usize, held.over[1] as usize);
    if held.ended.is_none() {
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(2.0, cx.theme.accent),
            egui::StrokeKind::Inside,
        );
    }
    draw_entity(&painter, cx.theme, &grid.entities, entity, rect);
}

#[cfg(test)]
mod tests;

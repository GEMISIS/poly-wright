//! A tile set, as maps, palettes and galleries draw from it: one item
//! whose part holds to `tile_sheet@1` ([`panel_spec::contract::tile_sheet`]).
//!
//! Its spec is the one legend: its tiles in order, each by its `name`,
//! which is what a map's cell holds. Its picture is exactly the spec's
//! grid ([`SheetSpec::size`]), tile `i` in the cell at
//! [`SheetSpec::cell`]`(i)`, and only then is it cut. A picture of any
//! other size is not cut by whatever fits: each tile shows as a swatch,
//! and the set says its sheet is not its spec's grid.

use egui::{Rect, pos2};
use panel_spec::contract::tile_sheet::SheetSpec;
use panel_spec::contract::{self, Contract, ContractError, ContractRef, Linked};
use panel_spec::slice::SliceItem;

use crate::media::contracted::{complete, id_of, sized, slot_holding};
use crate::media::is_made;

/// How far inside its cell a tile is sampled, in texels: drawn scaled, a
/// cell sampled to its very edge picks up its neighbour's pixels as a
/// seam.
pub const CELL_INSET: f32 = 0.5;

/// What a set's sheet picture is to its spec.
#[derive(Debug, Clone, PartialEq)]
pub enum Picture {
    /// Exactly the spec's grid: it is cut into its tiles.
    Cut,
    /// Not made yet.
    NotMade,
    /// Made, its size not known yet.
    Unknown,
    /// Not the spec's grid: why, and it is not cut.
    NotItsGrid(Vec<ContractError>),
}

/// A tile set's sheet: its spec, and its picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    /// The set item's key.
    pub item: String,
    /// The picture's address in the item.
    pub slot: String,
    /// Its spec: its tiles, their size and grid.
    pub spec: SheetSpec,
    /// What its picture is to the spec.
    pub picture: Picture,
}

impl Sheet {
    /// The sheet of `item`, its picture's size the host's (`size`):
    /// `None` when no part of it holds to `tile_sheet@1`; its spec's
    /// problems when the spec isn't complete.
    pub fn of(
        item: &SliceItem,
        size: &dyn Fn(&str, &str) -> Option<[u32; 2]>,
    ) -> Option<Result<Self, Vec<ContractError>>> {
        let (slot, found) = slot_holding(item, Contract::TileSheet)?;
        let want = ContractRef::current(Contract::TileSheet);
        let resolved = match complete(found, want) {
            Ok(resolved) => resolved,
            Err(errors) => return Some(Err(errors)),
        };
        let Some(spec) = SheetSpec::of(resolved) else {
            let error = ContractError::new("", "a tile_sheet@1 spec", "one it can't read")
                .fix("give the set's spec its tile size and tiles");
            return Some(Err(vec![error]));
        };
        let pictures = item.pictures(slot);
        let made = pictures.iter().find(|(_, part)| is_made(part));
        let (address, picture) = match made {
            None => (slot.to_owned(), Picture::NotMade),
            Some((address, _)) => {
                let picture = match size(&item.key, address) {
                    None => Picture::Unknown,
                    Some(size) => {
                        match contract::check(want, resolved, &sized(size), &Linked::default()) {
                            errors if errors.is_empty() => Picture::Cut,
                            errors => Picture::NotItsGrid(errors),
                        }
                    }
                };
                (address.clone(), picture)
            }
        };
        Some(Ok(Self {
            item: item.key.clone(),
            slot: address,
            spec,
            picture,
        }))
    }

    /// The id a map's `tileset` names it by.
    pub fn id(&self) -> &str {
        id_of(&self.item)
    }

    /// Its tiles' names, in order.
    pub fn names(&self) -> Vec<String> {
        self.spec.names()
    }

    /// Where tile `at` is in the picture, as texture coordinates
    /// ([`CELL_INSET`] inside its cell); `None` when the picture is not
    /// cut or has no such tile.
    pub fn uv(&self, at: usize) -> Option<Rect> {
        if self.picture != Picture::Cut || at >= self.spec.tiles.len() {
            return None;
        }
        let (w, h) = self.spec.size();
        let (x, y) = self.spec.cell(at);
        let side = self.spec.tile_size as f32;
        let (w, h) = (w as f32, h as f32);
        let (left, top) = (x as f32 + CELL_INSET, y as f32 + CELL_INSET);
        Some(Rect::from_min_max(
            pos2(left / w, top / h),
            pos2(
                (x as f32 + side - CELL_INSET) / w,
                (y as f32 + side - CELL_INSET) / h,
            ),
        ))
    }

    /// What is wrong with its picture, to say beside what it draws:
    /// none when it is cut, or not made or loaded yet.
    pub fn problem(&self) -> Option<&ContractError> {
        match &self.picture {
            Picture::NotItsGrid(errors) => errors.first(),
            _ => None,
        }
    }
}

/// One picture a gallery shows of an item: its file and the part of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    /// The item whose picture it is.
    pub item: String,
    /// The picture's address in the item (`tiles`, `tiles#3`).
    pub slot: String,
    /// Its part of the picture, as texture coordinates.
    pub uv: Rect,
    /// What the set calls it, when it is a tile of a sheet.
    pub name: Option<String>,
}

/// The whole of a picture, as texture coordinates.
pub fn whole() -> Rect {
    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))
}

/// The pictures `item` shows in `slot`: each tile of its sheet, when the
/// slot holds to `tile_sheet@1` and its picture is cut ([`Sheet`]); else
/// each of the slot's pictures.
pub fn tiles_of(
    item: &SliceItem,
    slot: &str,
    size: &dyn Fn(&str, &str) -> Option<[u32; 2]>,
) -> Vec<Tile> {
    let sheet = Sheet::of(item, size)
        .and_then(Result::ok)
        .filter(|sheet| sheet.picture == Picture::Cut);
    let in_slot = sheet.filter(|sheet| panel_spec::slice::split_slot(&sheet.slot).0 == slot);
    if let Some(sheet) = in_slot {
        let uvs = (0..sheet.spec.tiles.len()).filter_map(|at| sheet.uv(at));
        return sheet
            .spec
            .tiles
            .iter()
            .zip(uvs)
            .map(|(tile, uv)| Tile {
                item: item.key.clone(),
                slot: sheet.slot.clone(),
                uv,
                name: Some(tile.name.clone()),
            })
            .collect();
    }
    item.pictures(slot)
        .into_iter()
        .map(|(address, _)| Tile {
            item: item.key.clone(),
            slot: address,
            uv: whole(),
            name: None,
        })
        .collect()
}

#[cfg(test)]
mod tests;

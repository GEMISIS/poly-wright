//! What making a part that keeps several still pictures takes (a tile
//! set's tiles, a deck's cards), worked out in code before a model is
//! asked anything: how many pieces, which of them to draw, what each is
//! called and the file each lands as.
//!
//! A part keeps one file per piece ([`super::PartSlot::many`]), so each
//! piece is its own picture, drawn on its own and saved as its own file.
//! How many there are is what the dispatch asks for (its count), else the
//! names the item gives its pieces ([`TILE_NAMES`]), else the files the
//! part has (a remake redraws each), else one. Each piece's file is the
//! part's file of that place: the item's own file there, when it has one,
//! else the next name the kind's layout gives the part that no file of it
//! holds. A dispatch that asks only for what is missing draws just the
//! pieces whose file isn't there.
//!
//! The run hands its pictures back in a staging folder of its copy of the
//! project ([`STAGING`]), `<n>.png` for piece `n` (from 1); PolyWright
//! cuts each to the part's picture rules and puts it at its file.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use super::{KindId, Layout};

/// The folder of its copy of the project a run hands its pieces back in.
pub const STAGING: &str = ".pw-pieces";

/// The item field that names a set's pieces, in order: the names a tile
/// map's legend and a tile set's panels call its tiles by.
pub const TILE_NAMES: &str = "tile_names";

/// The most pieces one task draws.
pub const MAX_PIECES: u32 = 24;

/// One piece to draw.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    /// Its place in the part, from 1.
    pub n: u32,
    /// What the item calls it, when it names its pieces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The project file it lands as.
    pub path: String,
}

/// Making some of a part's pieces.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PiecesJob {
    /// The kind whose part it is.
    pub kind: KindId,
    /// The part's slot.
    pub slot: String,
    /// How many pieces the part has once they are made.
    pub count: u32,
    /// The pieces to draw, in order.
    pub pieces: Vec<Piece>,
    /// Every piece's file, in order: the part's files as they are kept,
    /// piece `n`'s the `n`th.
    pub files: Vec<String>,
    /// What the part's pictures must look like, in words (`pixel art,
    /// transparent background`); empty when it says nothing.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rules: String,
}

/// What a job is planned from: the part's place, what was asked and what
/// the item has.
#[derive(Debug, Clone, Copy)]
pub struct Planning<'a> {
    /// The kind and its part's slot.
    pub part: (&'a KindId, &'a str),
    /// The item's id.
    pub id: &'a str,
    /// Where the kind keeps its files, and the extension a piece is kept
    /// with.
    pub layout: (&'a Layout, &'a str),
    /// How many pieces the dispatch asked for.
    pub count: Option<u32>,
    /// What the item calls its pieces, in order.
    pub names: &'a [String],
    /// The part's files the item has, in order.
    pub held: &'a [String],
    /// Draw only the pieces whose file isn't there.
    pub missing: bool,
}

impl PiecesJob {
    /// The job `planning` describes; `on_disk` says whether a project file
    /// is there.
    pub fn plan(planning: Planning<'_>, on_disk: &dyn Fn(&str) -> bool) -> Result<Self, String> {
        let Planning {
            part: (kind, slot),
            id,
            layout: (layout, ext),
            names,
            held,
            ..
        } = planning;
        let count = planning
            .count
            .or_else(|| (!names.is_empty()).then_some(names.len() as u32))
            .or_else(|| (!held.is_empty()).then_some(held.len() as u32))
            .unwrap_or(1);
        if !(1..=MAX_PIECES).contains(&count) {
            return Err(format!(
                "one task makes 1 to {MAX_PIECES} of a part's files, one a piece, not {count}: \
                 ask for the rest in another task"
            ));
        }
        let suffix = format!(".{ext}");
        let mut planned: Vec<String> = Vec::new();
        let mut next = 1;
        for n in 1..=count as usize {
            let own = held.get(n - 1).filter(|path| path.ends_with(&suffix));
            let path = match own {
                Some(path) => path.clone(),
                None => loop {
                    let path = layout.path_for(id, slot, next, ext)?.as_str().to_owned();
                    next += 1;
                    if !held.contains(&path) && !planned.contains(&path) {
                        break path;
                    }
                },
            };
            planned.push(path);
        }
        let pieces: Vec<Piece> = planned
            .iter()
            .cloned()
            .zip(1..)
            .filter(|(path, _)| !(planning.missing && held.contains(path) && on_disk(path)))
            .map(|(path, n)| Piece {
                n,
                name: names
                    .get(n as usize - 1)
                    .map(|name| name.trim().to_owned())
                    .filter(|name| !name.is_empty()),
                path,
            })
            .collect();
        if pieces.is_empty() {
            return Err(format!(
                "every one of the {count} pieces of the {slot} part has its file already"
            ));
        }
        Ok(Self {
            kind: kind.clone(),
            slot: slot.to_owned(),
            count,
            pieces,
            files: planned,
            rules: String::new(),
        })
    }

    /// The staging file piece `n` is handed back as.
    #[must_use]
    pub fn staged(n: u32) -> String {
        format!("{STAGING}/{n}.png")
    }

    /// Which piece a staging file's `path` holds; `None` for anything
    /// else.
    #[must_use]
    pub fn unstage(path: &str) -> Option<u32> {
        let name = path.strip_prefix(STAGING)?.strip_prefix('/')?;
        name.strip_suffix(".png")?.parse().ok().filter(|n| *n > 0)
    }

    /// Piece `n` of the job, when it draws it.
    #[must_use]
    pub fn piece(&self, n: u32) -> Option<&Piece> {
        self.pieces.iter().find(|piece| piece.n == n)
    }

    /// Piece `piece` in words: `piece 3 (wooden-platform)`.
    #[must_use]
    pub fn called(piece: &Piece) -> String {
        match &piece.name {
            Some(name) => format!("piece {} ({name})", piece.n),
            None => format!("piece {}", piece.n),
        }
    }

    /// What the run is told about the job: the pieces to draw, what each
    /// is called and the files they are handed back as.
    #[must_use]
    pub fn brief(&self) -> String {
        let mut text = format!(
            "Part {} of a {} item: {} separate pictures, one a piece{}.\n",
            self.slot,
            self.kind,
            self.count,
            match self.rules.is_empty() {
                true => String::new(),
                false => format!(", each kept as {}", self.rules),
            }
        );
        if self.pieces.len() < self.count as usize {
            let _ = writeln!(
                text,
                "Draw only these {} of them; the others are made already, and these match them.",
                self.pieces.len()
            );
        }
        for piece in &self.pieces {
            let _ = writeln!(
                text,
                "- {}: save it as {}",
                Self::called(piece),
                Self::staged(piece.n)
            );
        }
        text.push_str(
            "Each piece is a picture of its own, one subject on the same plain background: \
             never a sheet, a grid or several pieces in one picture. Every piece keeps one \
             look (palette, outline, lighting, scale), so the set reads as one.",
        );
        text
    }
}

#[cfg(test)]
mod tests;

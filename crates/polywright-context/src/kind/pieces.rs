//! What making a part that keeps several still pictures takes (a tile
//! set's tiles, a deck's cards), worked out in code before a model is
//! asked anything: which pictures there are, which of them to draw, what
//! each is called and the file each lands as.
//!
//! A part keeps one file per piece ([`super::PartSlot::many`]), so each
//! piece is its own picture, drawn on its own and saved as its own file.
//! Which pieces there are is the part's spec, an `image@1`'s `pieces`
//! ([`panel_spec::contract::image`]): each a name and a look, in order.
//! Each piece's file is `<id>-<name>.<ext>` in the folder the kind's layout
//! keeps the part's files in ([`Layout::named_path_for`]), so a piece is
//! found by its name. A dispatch that asks only for what is missing draws
//! just the pieces whose file isn't there.
//!
//! The run hands its pictures back in a staging folder of its copy of the
//! project ([`STAGING`]), `<n>.png` for piece `n` (from 1); PolyWright
//! cuts each to the part's picture rules and puts it at its file.
//!
//! **A sheet.** A `tile_sheet@1` part keeps one picture, the grid of the
//! tiles its spec names ([`panel_spec::contract::tile_sheet`]). An image
//! model draws one picture well and a precise grid of them never (live run
//! 12's model drew twelve tiles as a 4 by 3 grid on a 1600 pixel square,
//! for a 128 pixel sheet of 16 pixel cells; run 14's drew a 4646x468
//! strip), so each tile is drawn as a piece of its own, told its shape and
//! its look from the spec, and PolyWright packs them into the sheet
//! ([`Sheet`], [`PiecesJob::packed`]): piece `n` is the spec's `n`th tile
//! and the sheet's `n`th cell, row by row.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use panel_spec::contract::image::PieceSpec;
use panel_spec::contract::tile_sheet::SheetSpec;

use super::{KindId, Layout};

/// The folder of its copy of the project a run hands its pieces back in.
pub const STAGING: &str = ".pw-pieces";

/// The most pieces one task draws: as many as a tile sheet holds
/// ([`panel_spec::contract::tile_sheet::MAX_TILES`]).
pub const MAX_PIECES: u32 = panel_spec::contract::tile_sheet::MAX_TILES;

/// A cell of a sheet at most this many pixels a side is drawn and cut as
/// pixel art, whatever its spec says: reduced that far, nothing else of a
/// picture survives. The live run that drew a 21 tile, 16 pixel set left
/// `pixel_art` unsaid, and its tiles, drawn as paintings 1,024 pixels
/// across and scaled smoothly to 16, landed as mud.
pub const SMALL_TILE: u32 = 64;

/// The one picture a part keeps its pieces in, a cell each: its size and
/// its cells' size, in pixels, as width and height.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sheet {
    /// The sheet's size.
    pub size: (u32, u32),
    /// A cell's size.
    pub tile: (u32, u32),
}

impl Sheet {
    /// The sheet of `size` cut into `tile` cells; `None` when a cell is
    /// empty or the sheet holds none.
    #[must_use]
    pub fn new(size: (u32, u32), tile: (u32, u32)) -> Option<Self> {
        let sheet = Self { size, tile };
        (tile.0 > 0 && tile.1 > 0 && sheet.cells() > 0).then_some(sheet)
    }

    /// How many cells a row holds.
    #[must_use]
    pub fn columns(&self) -> u32 {
        self.size.0 / self.tile.0
    }

    /// How many cells it holds.
    #[must_use]
    pub fn cells(&self) -> u32 {
        self.columns() * (self.size.1 / self.tile.1)
    }

    /// Where piece `n` (from 1) goes: its cell's left and top edges.
    #[must_use]
    pub fn cell(&self, n: u32) -> (u32, u32) {
        let at = n.saturating_sub(1);
        let columns = self.columns().max(1);
        ((at % columns) * self.tile.0, (at / columns) * self.tile.1)
    }
}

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
    /// Whether it fills its cell or stands on it, when its spec says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<PieceShape>,
    /// How it looks, as its spec says it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub look: String,
}

impl Piece {
    /// The look its spec gives it, when it gives one: a look of nothing
    /// but spaces is none.
    #[must_use]
    pub fn given_look(&self) -> Option<&str> {
        Some(self.look.trim()).filter(|look| !look.is_empty())
    }

    /// Whether its spec describes it fully, so a plan has nothing to say
    /// of it: it gives a look. A shape the spec gives is told to the
    /// picture model by [`PiecesJob::alone`]; an `image@1` piece's
    /// contract has no shape, and the picture is cut as what it shows.
    /// The live run of 2026-11-10 planned a tile set's 24 tiles, looks
    /// and shapes, for $0.02, and its draw's plan then wrote all 24 again
    /// for $0.58.
    #[must_use]
    pub fn described(&self) -> bool {
        self.given_look().is_some()
    }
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
    /// The sheet the pieces are packed into, when the part keeps one
    /// picture ([`PiecesJob::packed`]); its file is the one in `files`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<Sheet>,
    /// The color a subject's background is drawn in, as a model is told
    /// it (`magenta (#FF00FF)`): one the set doesn't use, chosen by
    /// PolyWright, which removes it. Empty when none was chosen.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub backdrop: String,
}

impl PiecesJob {
    /// The job of drawing each tile of the sheet `spec` describes as a
    /// piece, for `part`, a kind's slot that keeps them packed in that one
    /// sheet at `path`: piece `n` is the spec's `n`th tile and the sheet's
    /// `n`th cell, its grid the spec's ([`SheetSpec::size`]). Every piece is
    /// drawn: a sheet is remade whole. The spec, checked by its contract,
    /// holds 1 to [`MAX_PIECES`] tiles, each with a cell.
    #[must_use]
    pub fn packed(part: (&KindId, &str), path: &str, spec: &SheetSpec) -> Self {
        let (kind, slot) = part;
        let side = spec.tile_size;
        let sheet = Sheet {
            size: spec.size(),
            tile: (side, side),
        };
        let pieces: Vec<Piece> = spec
            .tiles
            .iter()
            .zip(1..)
            .map(|(tile, n)| Piece {
                n,
                name: Some(tile.name.clone()),
                path: path.to_owned(),
                shape: Some(tile.shape),
                look: tile.look.clone(),
            })
            .collect();
        Self {
            kind: kind.clone(),
            slot: slot.to_owned(),
            count: u32::try_from(pieces.len()).unwrap_or(MAX_PIECES),
            pieces,
            files: vec![path.to_owned()],
            rules: String::new(),
            sheet: Some(sheet),
            backdrop: String::new(),
        }
    }

    /// The job of drawing each picture of the set `specs` (an `image@1`
    /// spec's `pieces`) names, for the item `id`'s part `slot` of `kind`: a
    /// piece each, in the spec's order, saved as its own file
    /// `<id>-<name>.<ext>` where `layout` keeps the part's files, never
    /// packed. When `have` is given, a piece whose file it says is there
    /// is not drawn again (the others are made already, and these match
    /// them). The spec, checked by its contract, names 1 to
    /// [`MAX_PIECES`] pieces.
    pub fn named(
        part: (&KindId, &str),
        (id, layout, ext): (&str, &Layout, &str),
        specs: &[PieceSpec],
        have: Option<&dyn Fn(&str) -> bool>,
    ) -> Result<Self, String> {
        let (kind, slot) = part;
        let mut files = Vec::new();
        let mut pieces = Vec::new();
        for (spec, n) in specs.iter().zip(1..) {
            let path = layout.named_path_for(id, slot, &spec.name, ext)?;
            let path = path.as_str().to_owned();
            if !have.is_some_and(|there| there(&path)) {
                pieces.push(Piece {
                    n,
                    name: Some(spec.name.clone()),
                    path: path.clone(),
                    shape: None,
                    look: spec.look.clone(),
                });
            }
            files.push(path);
        }
        if pieces.is_empty() {
            return Err(format!(
                "every one of the {} pieces of the {slot} part has its file already",
                files.len()
            ));
        }
        Ok(Self {
            kind: kind.clone(),
            slot: slot.to_owned(),
            count: u32::try_from(files.len()).unwrap_or(MAX_PIECES),
            pieces,
            files,
            rules: String::new(),
            sheet: None,
            backdrop: String::new(),
        })
    }

    /// Draw only the pieces numbered in `numbers`, keeping the rest as the
    /// part has them: what the repair of pieces found wrong asks for. With
    /// none of them among its pieces, it is left as it is.
    pub fn only(&mut self, numbers: &[u32]) {
        if self.pieces.iter().any(|piece| numbers.contains(&piece.n)) {
            self.pieces.retain(|piece| numbers.contains(&piece.n));
        }
    }

    /// The cell a piece is kept in, when it is small enough to be pixel
    /// art whatever its spec says ([`SMALL_TILE`]).
    #[must_use]
    pub fn small_cell(&self) -> Option<(u32, u32)> {
        let cell = self.sheet.map(|sheet| sheet.tile);
        cell.filter(|(width, height)| *width.max(height) <= SMALL_TILE)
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

    /// What the picture model is told first when it draws `piece`, before
    /// the brief and the piece's own words: that it draws that one piece,
    /// alone. Live run 7's brief listed every tile's colours, and two of
    /// its six tiles came back as a sheet of all six.
    #[must_use]
    pub fn alone(&self, piece: &Piece) -> String {
        let what = match &piece.name {
            Some(name) => format!("the {name} piece of the {} part", self.slot),
            None => format!("the one piece of the {} part described below", self.slot),
        };
        let told = match piece.shape {
            Some(shape) => format!("It is a {}. ", shape.word()),
            None => format!(
                "Draw it as a {} or a {}, whichever its words below describe. ",
                PieceShape::Fill.word(),
                PieceShape::Subject.word()
            ),
        };
        // A small cell is pixel art: drawn as blocks, it is reduced to
        // blocks; drawn as a painting, to mud.
        let coarse = self
            .small_cell()
            .map_or_else(String::new, |(width, height)| {
                format!(
                    " It is kept at {width}x{height} pixels: draw it as pixel art on a grid that \
                 coarse, each pixel a clear square block of one colour, with hard edges and no \
                 gradients, soft shading or fine texture."
                )
            });
        // A piece drawn after others is shown them ([`STAGING`]).
        let first = self.pieces.first().is_none_or(|first| first.n == piece.n);
        let shown = match first {
            true => "",
            false => {
                " Any pictures you are shown of pieces already drawn are there for the set's \
                 look alone (its palette, the size of its pixels, its outlines and lighting): \
                 match that look, and draw this piece, never those again."
            }
        };
        let behind = match self.backdrop.is_empty() {
            true => "background of one colour it doesn't use".to_owned(),
            false => format!("{} background, a colour no part of it uses", self.backdrop),
        };
        format!(
            "Draw exactly one picture of {what}, and none of the set's other pieces: never a \
             sheet, a grid, a row or a set of several pieces. {told}A {FILL} (ground, dirt, stone, water, sky: a surface \
             the set repeats side by side) covers the whole picture edge to edge and tiles \
             seamlessly, with no frame, border, outline or margin around it. A {SUBJECT} (a \
             leaf, a sign, a platform: a thing placed on a surface) is drawn alone on a plain \
             flat {behind}, with no frame, border, square or \
             second colour behind it.{coarse}{shown}",
            FILL = PieceShape::Fill.word(),
            SUBJECT = PieceShape::Subject.word(),
        )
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
            let what = match (piece.shape, piece.given_look()) {
                (Some(shape), None) => format!(", a {}", shape.word()),
                (Some(shape), Some(look)) => format!(", a {}: {look}", shape.word()),
                (None, None) => String::new(),
                (None, Some(look)) => format!(": {look}"),
            };
            let _ = writeln!(
                text,
                "- {}{what}: save it as {}",
                Self::called(piece),
                Self::staged(piece.n)
            );
        }
        if let Some(sheet) = &self.sheet {
            let ((width, height), (tw, th)) = (sheet.size, sheet.tile);
            let _ = writeln!(
                text,
                "PolyWright packs them into the part's one {width}x{height} sheet, in this \
                 order, left to right and top to bottom, one {tw}x{th} cell a piece."
            );
        }
        text.push_str(
            "Each piece is a picture of its own: never a sheet, a grid or several pieces in \
             one picture. A fill (a surface the set repeats side by side) covers its picture \
             edge to edge; a subject stands alone on a plain flat background. Neither has a \
             frame or border drawn around it. Every piece keeps one look (palette, lighting, \
             scale), so the set reads as one.",
        );
        text
    }
}

/// What an agent button asks of a part of several pictures (its
/// `ctl.invoke` `pieces` param): which of its pieces to draw.
///
/// Live run 7's Tileset panel had Regenerate tiles and Request variant
/// buttons on the tiles part; both remade all six tiles, so asking for a
/// variant would have drawn over every tile. A variant is one more piece.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PiecesAsk {
    /// Draw each piece again, in place (the part's count stays).
    #[default]
    Remake,
    /// Draw only the pieces whose file is gone.
    Missing,
    /// Draw one more piece, after those the part has, keeping them.
    Add,
}

impl PiecesAsk {
    /// The words a `pieces` param is written in.
    pub const WORDS: [&str; 3] = ["remake", "missing", "add"];

    /// The ask a `pieces` param's `word` names; `None` for any other.
    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "remake" => Some(Self::Remake),
            "missing" => Some(Self::Missing),
            "add" => Some(Self::Add),
            _ => None,
        }
    }

    /// The dispatch's count and whether it draws only what is missing, for
    /// a part that holds `held` files: a remake asks for neither (the
    /// part's names, else its files, count it); an addition asks for one
    /// file more than it holds, only what is missing, so only the new one
    /// is drawn.
    #[must_use]
    pub fn asked(self, held: usize) -> (Option<u32>, bool) {
        match self {
            Self::Remake => (None, false),
            Self::Missing => (None, true),
            Self::Add => (Some(held as u32 + 1), true),
        }
    }
}

/// What a piece is: a surface its set repeats side by side, or a thing
/// placed on one, as a tile sheet's spec says each tile is. The picture
/// model draws a fill edge to edge and a subject on a plain background,
/// and landing cuts each as it is: a fill cropped of any frame drawn
/// around it, a subject cut out of its background.
pub use panel_spec::contract::tile_sheet::Shape as PieceShape;

#[cfg(test)]
mod tests;

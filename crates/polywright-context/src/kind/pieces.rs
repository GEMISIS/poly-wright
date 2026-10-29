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
//! else the next name the kind's layout gives the part's pieces that no
//! file of it holds, every one numbered from 1 (`<id>-tiles-1.png` to
//! `<id>-tiles-7.png`, [`Layout::piece_path_for`]); an item that holds its
//! first piece under the layout's bare name (`<id>-tiles.png`, from before)
//! keeps that scheme, so its files stay one set of names. A dispatch that
//! asks only for what is missing draws just the pieces whose file isn't
//! there.
//!
//! The run hands its pictures back in a staging folder of its copy of the
//! project ([`STAGING`]), `<n>.png` for piece `n` (from 1); PolyWright
//! cuts each to the part's picture rules and puts it at its file.
//!
//! **A sheet.** A part that keeps one picture bigger than a tile (a tile
//! set's atlas) is made the same way when its item names its tiles: an
//! image model draws one picture well and a precise grid of them never
//! (live run 12's model drew twelve tiles as a 4 by 3 grid on a 1600 pixel
//! square, for a 128 pixel sheet of 16 pixel cells). So each named tile is
//! drawn as a piece of its own, and PolyWright packs them into the sheet
//! ([`Sheet`], [`PiecesJob::packed`]): piece `n` is the sheet's `n`th cell
//! of the item's tile size, read left to right, top to bottom, the order
//! the tile editor and a game engine's atlas cut it in.
//!
//! The sheet's size is the part's own, when its picture rules give one,
//! else it is worked out from the tiles ([`sheet_of`]): one row of as many
//! cells as the item names, so it never hangs on the kind's author
//! remembering to declare a size (live run 14's kind declared none, and
//! its sheet landed as the picture model drew it, 4646 by 468 pixels). A
//! picture handed back for a sheet any other way is held to the same grid
//! when it lands ([`sheet_fit`]), and code that cuts the sheet is given
//! where each tile is ([`Sheet::index`]).

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use super::{KindId, Layout, MAX_IMAGE_SIDE};

/// The folder of its copy of the project a run hands its pieces back in.
pub const STAGING: &str = ".pw-pieces";

/// The item field that names a set's pieces, in order: the names a tile
/// map's legend and a tile set's panels call its tiles by.
pub const TILE_NAMES: &str = "tile_names";

/// The item field that says a set's tile size: a number of pixels (`16`)
/// or `<width>x<height>`.
pub const TILE_SIZE: &str = "tile_size";

/// The most pieces one task draws.
pub const MAX_PIECES: u32 = 24;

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
    /// empty or the sheet holds fewer than two.
    #[must_use]
    pub fn new(size: (u32, u32), tile: (u32, u32)) -> Option<Self> {
        let sheet = Self { size, tile };
        (tile.0 > 0 && tile.1 > 0 && sheet.cells() > 1).then_some(sheet)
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

    /// The sheet `count` tiles of `tile` are packed into when nothing
    /// says its size: one row, left to right, so a tile added later goes
    /// on the end and every other tile keeps its cell; a row wider than
    /// [`MAX_IMAGE_SIDE`] goes on below. `None` for no tiles, an empty
    /// tile, or a sheet that would be taller than [`MAX_IMAGE_SIDE`].
    #[must_use]
    pub fn laid_out(tile: (u32, u32), count: u32) -> Option<Self> {
        let (width, height) = tile;
        if count == 0 || width == 0 || height == 0 || width > MAX_IMAGE_SIDE {
            return None;
        }
        let columns = count.min(MAX_IMAGE_SIDE / width);
        let rows = count.div_ceil(columns);
        let size = (columns * width, rows.checked_mul(height)?);
        (size.1 <= MAX_IMAGE_SIDE).then_some(Self { size, tile })
    }

    /// How a picture of `size` is this sheet: `Ok(1)` when it is its
    /// size, `Ok(k)` when it is it drawn `k` times as big (each pixel a `k`
    /// by `k` block, as pixel art is shown), so scaled down `k` times it
    /// is; `Err` saying why not, for any other size.
    pub fn fit(&self, size: (u32, u32)) -> Result<u32, String> {
        let (width, height) = self.size;
        let times = (width > 0 && size.0 % width == 0 && size.1 == size.0 / width * height)
            .then(|| size.0 / width)
            .filter(|times| *times > 0);
        times.ok_or_else(|| {
            let (tw, th) = self.tile;
            format!(
                "it is {}x{} pixels, and a sheet of {} tiles of {tw}x{th} is {width}x{height}",
                size.0,
                size.1,
                self.cells()
            )
        })
    }

    /// Where each tile of the sheet is, for code that cuts it: its tile
    /// size, columns and rows, and each tile in order (named by `names`,
    /// `""` for one it doesn't name) with its cell's left and top edges.
    #[must_use]
    pub fn index(&self, names: &[String]) -> serde_json::Value {
        let (tw, th) = self.tile;
        let tiles: Vec<serde_json::Value> = names
            .iter()
            .zip(1..=self.cells())
            .map(|(name, n)| {
                let (x, y) = self.cell(n);
                serde_json::json!({"name": name, "x": x, "y": y})
            })
            .collect();
        serde_json::json!({
            "tile_size": format!("{tw}x{th}"),
            "columns": self.columns(),
            "rows": self.size.1 / th,
            "tiles": tiles,
        })
    }
}

/// The names an item's `fields` give its tiles ([`TILE_NAMES`]), in order,
/// trimmed (`""` for one that isn't text); empty when it gives none.
#[must_use]
pub fn names_of(fields: &serde_json::Map<String, serde_json::Value>) -> Vec<String> {
    let names = fields.get(TILE_NAMES).and_then(serde_json::Value::as_array);
    names
        .into_iter()
        .flatten()
        .map(|name| name.as_str().unwrap_or_default().trim().to_owned())
        .collect()
}

/// The sheet an item whose fields are `fields` keeps its tiles in, in a
/// part that keeps one picture whose rules give it the size `declared`:
/// that size cut into the item's tile size ([`TILE_SIZE`]), else, with
/// none declared, the layout of as many tiles as it names
/// ([`Sheet::laid_out`]). The size is never left to the kind's author:
/// live run 14's tile set kind declared none, and its sheet landed as the
/// image model drew it. `None` when the item says no tile size, when the
/// size declared holds fewer than two tiles (the picture is one tile), and,
/// with no size declared, when it names no tiles.
#[must_use]
pub fn sheet_of(
    fields: &serde_json::Map<String, serde_json::Value>,
    declared: Option<(u32, u32)>,
) -> Option<Sheet> {
    let tile = fields.get(TILE_SIZE).and_then(tile_of)?;
    match declared {
        Some(size) => Sheet::new(size, tile),
        None => {
            let count = names_of(fields).len();
            Sheet::laid_out(tile, u32::try_from(count).ok()?)
        }
    }
}

/// Whether a picture of `size` can be kept as the sheet of an item whose
/// fields are `fields`, in a part whose rules declare the size
/// `declared`: `None` when the item keeps no sheet (it says no tile size,
/// or the size declared is one tile's, a picture cut to fit as any is);
/// `Some(Ok(k))` when it is the sheet drawn `k` times as big
/// ([`Sheet::fit`]), or, for an item that names no tiles and a part of no
/// declared size, any whole number of tiles (`k` is 1); `Some(Err)`
/// saying why it can't be, for any other picture. A picture of any size is
/// never a sheet: code that cuts it by its tile size would cut nonsense.
#[must_use]
pub fn sheet_fit(
    fields: &serde_json::Map<String, serde_json::Value>,
    declared: Option<(u32, u32)>,
    size: (u32, u32),
) -> Option<Result<u32, String>> {
    let tile = fields.get(TILE_SIZE).and_then(tile_of)?;
    if let Some(sheet) = sheet_of(fields, declared) {
        return Some(sheet.fit(size));
    }
    if declared.is_some() {
        return None;
    }
    let whole = size.0 > 0 && size.1 > 0 && size.0 % tile.0 == 0 && size.1 % tile.1 == 0;
    Some(match whole {
        true => Ok(1),
        false => Err(format!(
            "it is {}x{} pixels, which is no whole number of tiles of {}x{}",
            size.0, size.1, tile.0, tile.1
        )),
    })
}

/// The tile size a [`TILE_SIZE`] field's `value` says, as width and
/// height; `None` when it says none.
#[must_use]
pub fn tile_of(value: &serde_json::Value) -> Option<(u32, u32)> {
    let side = |side: u64| u32::try_from(side).ok().filter(|side| *side > 0);
    match value {
        serde_json::Value::Number(number) => number.as_u64().and_then(side).map(|s| (s, s)),
        serde_json::Value::String(text) => {
            let (width, height) = text.split_once(['x', 'X'])?;
            let parse = |text: &str| text.trim().parse::<u64>().ok().and_then(side);
            Some((parse(width)?, parse(height)?))
        }
        _ => None,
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
    /// What the item calls the pieces it keeps as they are, in order: the
    /// set a new piece joins, so its plan names it apart from them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
    /// The sheet the pieces are packed into, when the part keeps one
    /// picture ([`PiecesJob::packed`]); its file is the one in `files`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<Sheet>,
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
        let bare = layout.path_for(id, slot, 1, ext).ok();
        let numbered = !bare.is_some_and(|bare| held.iter().any(|path| path == bare.as_str()));
        let place = |n: usize| match numbered {
            true => layout.piece_path_for(id, slot, n, ext),
            false => layout.path_for(id, slot, n, ext),
        };
        let mut planned: Vec<String> = Vec::new();
        let mut next = 1;
        for n in 1..=count as usize {
            let own = held.get(n - 1).filter(|path| path.ends_with(&suffix));
            let path = match own {
                Some(path) => path.clone(),
                None => loop {
                    let path = place(next)?.as_str().to_owned();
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
        let drawn = |n: usize| pieces.iter().any(|piece| piece.n as usize == n);
        let kept = (1..=planned.len())
            .filter(|n| !drawn(*n))
            .filter_map(|n| names.get(n - 1).map(|name| name.trim().to_owned()))
            .filter(|name| !name.is_empty())
            .collect();
        Ok(Self {
            kind: kind.clone(),
            slot: slot.to_owned(),
            count,
            pieces,
            files: planned,
            rules: String::new(),
            kept,
            sheet: None,
        })
    }

    /// The job of drawing each of the tiles `names` names as a piece, for
    /// `part`, a kind's slot that keeps them packed in one `sheet` at
    /// `path`: piece `n` is the `n`th name and the sheet's `n`th cell.
    /// Every piece is drawn: a sheet is remade whole.
    pub fn packed(
        part: (&KindId, &str),
        path: &str,
        names: &[String],
        sheet: Sheet,
    ) -> Result<Self, String> {
        let (kind, slot) = part;
        let count = u32::try_from(names.len()).unwrap_or(u32::MAX);
        if !(1..=MAX_PIECES).contains(&count) {
            return Err(format!(
                "one task draws 1 to {MAX_PIECES} of a sheet's tiles, one a piece, not {count}"
            ));
        }
        if count > sheet.cells() {
            let ((width, height), (tw, th)) = (sheet.size, sheet.tile);
            return Err(format!(
                "the {slot} sheet of {width}x{height} pixels holds {} tiles of {tw}x{th}, not \
                 the {count} its item names",
                sheet.cells()
            ));
        }
        let pieces = names
            .iter()
            .zip(1..)
            .map(|(name, n)| Piece {
                n,
                name: Some(name.trim().to_owned()).filter(|name| !name.is_empty()),
                path: path.to_owned(),
            })
            .collect();
        Ok(Self {
            kind: kind.clone(),
            slot: slot.to_owned(),
            count,
            pieces,
            files: vec![path.to_owned()],
            rules: String::new(),
            kept: Vec::new(),
            sheet: Some(sheet),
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
        format!(
            "Draw exactly one picture of {what}, and none of the set's other pieces: never a \
             sheet, a grid, a row or a set of several pieces. Its words below say whether it \
             is a {FILL} or a {SUBJECT}. A {FILL} (ground, dirt, stone, water, sky: a surface \
             the set repeats side by side) covers the whole picture edge to edge and tiles \
             seamlessly, with no frame, border, outline or margin around it. A {SUBJECT} (a \
             leaf, a sign, a platform: a thing placed on a surface) is drawn alone on a plain \
             flat background of one colour it doesn't use, with no frame, border, square or \
             second colour behind it.",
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
        if !self.kept.is_empty() {
            let _ = writeln!(
                text,
                "The set has these pieces already: {}.",
                self.kept.join(", ")
            );
        }
        for piece in &self.pieces {
            let new = match (&piece.name, self.kept.is_empty()) {
                (None, false) => ", new to the set (give it a name of its own, none of those)",
                _ => "",
            };
            let _ = writeln!(
                text,
                "- {}{new}: save it as {}",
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

/// The most words a piece's name has.
pub const MAX_NAME_WORDS: usize = 4;

/// The name the words written for a piece begin with: what is before the
/// first colon of their first line, past a leading `piece 3`, in lowercase
/// words joined by dashes (`grass-top: a full ground tile` is
/// `grass-top`, as is `piece 1 (grass top): ...`). `None` when there is no
/// colon, or what is before it is no short name (1 to
/// [`MAX_NAME_WORDS`] words of letters and digits, one a letter).
#[must_use]
pub fn name_in(text: &str) -> Option<String> {
    let line = text.lines().find(|line| !line.trim().is_empty())?;
    let (head, _) = line.split_once(':')?;
    let head = head.trim();
    let head = match (head.get(..5), head.get(5..)) {
        (Some(word), Some(rest)) if word.eq_ignore_ascii_case("piece") => rest
            .trim_start()
            .trim_start_matches(|c: char| c.is_ascii_digit()),
        _ => head,
    };
    let words: Vec<String> = head
        .split(|c: char| c.is_whitespace() || matches!(c, '-' | '_' | '(' | ')'))
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    let plain = words
        .iter()
        .all(|word| word.chars().all(|c| c.is_ascii_alphanumeric()));
    let lettered = words
        .iter()
        .any(|word| word.chars().any(|c| c.is_ascii_alphabetic()));
    ((1..=MAX_NAME_WORDS).contains(&words.len()) && plain && lettered).then(|| words.join("-"))
}

/// What a piece is: a surface its set repeats side by side, or a thing
/// placed on one. The plan says which in the words it writes for the
/// piece ([`shape_in`]), so the picture model draws a [`PieceShape::Fill`]
/// edge to edge and a [`PieceShape::Subject`] on a plain background, and
/// landing cuts each as it is: a fill cropped of any frame drawn around
/// it, a subject cut out of its background.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PieceShape {
    /// A surface that tiles edge to edge: ground, dirt, stone, water, sky.
    Fill,
    /// A thing placed on a surface: a leaf, a flower, a sign, a platform.
    Subject,
}

impl PieceShape {
    /// The word the plan writes for it.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Fill => "fill",
            Self::Subject => "subject",
        }
    }
}

/// What the words written for a piece say it is: the first word after the
/// colon that ends its name (`dirt: fill. Packed earth ...`), when that is
/// [`PieceShape::word`] of one; `None` otherwise.
#[must_use]
pub fn shape_in(text: &str) -> Option<PieceShape> {
    let line = text.lines().find(|line| !line.trim().is_empty())?;
    let (_, rest) = line.split_once(':')?;
    let word = rest
        .split(|c: char| !c.is_ascii_alphabetic())
        .find(|word| !word.is_empty())?
        .to_ascii_lowercase();
    [PieceShape::Fill, PieceShape::Subject]
        .into_iter()
        .find(|shape| shape.word() == word)
}

/// The name a piece gets when nothing names it, so that a set whose
/// other pieces are named names every piece: its part and place
/// (`tiles-7`).
#[must_use]
pub fn unnamed(slot: &str, n: usize) -> String {
    format!("{slot}-{n}")
}

/// Whether an item of `kind` in `catalog`, its fields `fields`, may keep
/// `names` as its [`TILE_NAMES`] field: they break its kind's field schema
/// no more than its fields do (a kind whose fields take nothing they
/// don't list, `additionalProperties: false`, and list no `tile_names`,
/// refuses them).
#[must_use]
pub fn names_fit(
    catalog: &super::KindCatalog,
    kind: &str,
    fields: &serde_json::Map<String, serde_json::Value>,
    names: &[String],
) -> bool {
    let mut named = fields.clone();
    named.insert(TILE_NAMES.to_owned(), serde_json::json!(names));
    let before = catalog.field_errors(kind, &serde_json::Value::Object(fields.clone()));
    let after = catalog.field_errors(kind, &serde_json::Value::Object(named));
    after.len() <= before.len()
}

#[cfg(test)]
mod tests;

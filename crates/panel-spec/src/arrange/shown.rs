//! How a piece of an item is drawn: in the item's form, or on a surface of
//! its own.
//!
//! A piece names the component that shows it (`shown.component`), and
//! [`COMPONENTS`] is the one table from those ids to what draws them. A
//! piece that names none, or one that can't show its data, is drawn by
//! what its data is: any value in the form (long text too, as the form's
//! multiline field), a file on the surface its contract ([`CONTRACTS`]),
//! its type ([`TYPES`]) or its type's family ([`FAMILIES`]) has. A file is put on a surface only when
//! that view takes the type the kind's slot says first, as the catalog
//! has it, so what is compiled always passes validation.
//!
//! A file none of those shows (an archive, a slot that takes any type)
//! is on the surface that shows any file ([`FILE`]): what it is called,
//! its name, type and size, and its first lines when it is text. So every
//! piece of an item is drawn somewhere.

use serde_json::{Map, Value};

use crate::catalog::{Catalog, FRAMES_BOTH, FRAMES_SHOW, Names};
use crate::piece::{DataType, Piece, PieceSource};
use crate::schema;
use crate::shape::{self, Shape};

/// What a surface is bound to of its piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Takes {
    /// The item, told which text field to show (`field`), and editing it.
    TextField,
    /// The item, told which text field to draw (`field`) and editing it,
    /// under what the piece is called.
    DrawnText,
    /// The file in the piece's slot.
    File,
    /// The file in the piece's slot, told what the piece is called
    /// (`label`).
    NamedFile,
    /// The item, told which slot holds its map (`part`).
    MapFile,
}

/// A view that shows one piece by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Surface {
    /// The view component.
    pub view: &'static str,
    /// What it is bound to.
    pub takes: Takes,
    /// The packs it carries.
    pub packs: &'static [&'static str],
    /// The props it is given when the piece sets none for them: what the
    /// component shows by default, where the view alone (as an old panel
    /// file names it) shows less.
    pub defaults: &'static [(&'static str, &'static str)],
}

impl Surface {
    /// Whether it shows text someone writes at length: a document or a
    /// diagram, of a text field.
    pub(super) fn is_document(self) -> bool {
        matches!(self.takes, Takes::TextField | Takes::DrawnText)
    }
}

/// How a piece is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Draw {
    /// In the item's form, as one of its fields.
    Form,
    /// On a surface of its own.
    Surface(Surface),
}

/// A document or code: a text field, edited in place.
const DOC: Surface = Surface {
    view: "view.text_doc",
    takes: Takes::TextField,
    packs: &["ctl.text_edit"],
    defaults: &[],
};

/// A diagram drawn from a text field, its source written in place.
const DIAGRAM: Surface = Surface {
    view: "view.diagram",
    takes: Takes::DrawnText,
    packs: &["ctl.text_edit", "ctl.navigate"],
    defaults: &[],
};

/// A picture.
const IMAGE: Surface = Surface {
    view: "view.image_canvas",
    takes: Takes::File,
    packs: &["ctl.navigate"],
    defaults: &[],
};

/// A picture's frames, in one component: the sheet as it is, its cells
/// outlined, over the frames played with a tab for each state. A pick in
/// one shows in the other.
const FRAMES: Surface = Surface {
    view: "view.animation",
    takes: Takes::File,
    packs: &["ctl.transport", "ctl.navigate"],
    defaults: &[(FRAMES_SHOW, FRAMES_BOTH)],
};

/// One item's tile sheet, as its named tiles.
const TILES: Surface = Surface {
    view: "view.tile_set",
    takes: Takes::File,
    packs: &[],
    defaults: &[],
};

/// A file of any type: what it is, and its first lines when it is text.
const FILE: Surface = Surface {
    view: "view.file",
    takes: Takes::NamedFile,
    packs: &[],
    defaults: &[],
};

/// A file of rows: a CSV or TSV, as a table.
const TABLE: Surface = Surface {
    view: "view.table_file",
    takes: Takes::NamedFile,
    packs: &[],
    defaults: &[],
};

/// A paged document: a PDF, a page at a time.
const DOCUMENT: Surface = Surface {
    view: "view.document",
    takes: Takes::NamedFile,
    packs: &[],
    defaults: &[],
};

/// A tile map.
const GRID: Surface = Surface {
    view: "view.tile_grid",
    takes: Takes::MapFile,
    packs: &["ctl.navigate"],
    defaults: &[],
};

/// A sound.
const AUDIO: Surface = Surface {
    view: "view.audio",
    takes: Takes::File,
    packs: &["ctl.transport"],
    defaults: &[],
};

/// A video.
const VIDEO: Surface = Surface {
    view: "view.video",
    takes: Takes::File,
    packs: &["ctl.transport"],
    defaults: &[],
};

/// A 3D model.
const MODEL: Surface = Surface {
    view: "view.model3d",
    takes: Takes::File,
    packs: &[],
    defaults: &[],
};

/// Every component a piece may choose, with what draws it.
pub(super) const COMPONENTS: [(&str, Draw); 26] = [
    ("text.line", Draw::Form),
    ("text.area", Draw::Form),
    ("text.doc", Draw::Surface(DOC)),
    ("text.code", Draw::Surface(DOC)),
    ("text.diagram", Draw::Surface(DIAGRAM)),
    ("image", Draw::Surface(IMAGE)),
    ("image.frames", Draw::Surface(FRAMES)),
    ("image.tiles", Draw::Surface(TILES)),
    ("grid", Draw::Surface(GRID)),
    ("audio", Draw::Surface(AUDIO)),
    ("video", Draw::Surface(VIDEO)),
    ("model3d", Draw::Surface(MODEL)),
    ("table.file", Draw::Surface(TABLE)),
    ("document", Draw::Surface(DOCUMENT)),
    ("file", Draw::Surface(FILE)),
    ("choice", Draw::Form),
    ("tags", Draw::Form),
    ("number", Draw::Form),
    ("toggle", Draw::Form),
    ("date", Draw::Form),
    ("color", Draw::Form),
    ("url", Draw::Form),
    ("link", Draw::Form),
    ("rows", Draw::Form),
    ("text.list", Draw::Form),
    ("data", Draw::Form),
];

/// The surface a file has by its contract's id, when it chooses none.
const CONTRACTS: [(&str, Surface); 3] = [
    ("sprite_animation", FRAMES),
    ("tile_map", GRID),
    ("tile_sheet", TILES),
];

/// The surface a file has by the type its slot says first, when it
/// chooses none and its contract has none.
const TYPES: [(&str, Surface); 3] = [
    ("text/csv", TABLE),
    ("text/tab-separated-values", TABLE),
    ("application/pdf", DOCUMENT),
];

/// The surface a file has by its type's family, when it chooses none and
/// neither its contract nor its type has one.
const FAMILIES: [(&str, Surface); 4] = [
    ("image", IMAGE),
    ("audio", AUDIO),
    ("video", VIDEO),
    ("model", MODEL),
];

/// The type the kind's slot says first, as validation knows a file piece:
/// any type when it says none.
pub(super) fn first_type(accepts: &[String]) -> &str {
    accepts.first().map_or("*/*", String::as_str)
}

/// Whether `piece` holds a picture: a file whose slot says an image type
/// first.
pub(super) fn is_picture(piece: &Piece) -> bool {
    match &piece.data {
        DataType::File { accepts, .. } => family(first_type(accepts)) == "image",
        _ => false,
    }
}

/// Whether `piece` holds a sound or a clip: a file whose slot says an
/// audio or a video type first, which runs for a length.
pub(super) fn is_timed(piece: &Piece) -> bool {
    match &piece.data {
        DataType::File { accepts, .. } => ["audio", "video"].contains(&family(first_type(accepts))),
        _ => false,
    }
}

/// Whether `piece` is one of its kind's text fields.
pub(super) fn is_text_field(piece: &Piece) -> bool {
    piece.source == PieceSource::Field
        && matches!(piece.data, DataType::ShortText | DataType::LongText)
}

/// The family of a mime pattern: the `image` of `image/png`.
fn family(pattern: &str) -> &str {
    pattern.split('/').next().unwrap_or_default()
}

/// How the component `piece` chose is drawn, when it chose one the table
/// has.
fn chosen(piece: &Piece) -> Option<Draw> {
    let id = &piece.shown.as_ref()?.component;
    COMPONENTS
        .iter()
        .find(|(known, _)| known == id)
        .map(|(_, draw)| *draw)
}

/// The surface `table` has for `name`.
fn listed(table: &[(&str, Surface)], name: &str) -> Option<Surface> {
    table
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, surface)| *surface)
}

/// Whether `surface` can show `piece`: a text surface a text field, a
/// file surface a file its view takes.
fn fits(surface: Surface, piece: &Piece, catalog: &Catalog) -> bool {
    match (surface.takes, &piece.data) {
        (Takes::TextField | Takes::DrawnText, _) => is_text_field(piece),
        (Takes::MapFile, DataType::File { .. }) => true,
        (Takes::File | Takes::NamedFile, DataType::File { accepts, .. }) => {
            let file = Shape::asset(first_type(accepts));
            catalog
                .component(surface.view)
                .is_some_and(|view| shape::matches(&view.accepts, &file).is_ok())
        }
        _ => false,
    }
}

/// How `piece` is drawn in an item's area. See the module docs.
pub(super) fn draw(piece: &Piece, catalog: &Catalog) -> Draw {
    let asked = match chosen(piece) {
        Some(Draw::Surface(surface)) => Some(surface),
        _ => None,
    };
    let DataType::File {
        accepts, contract, ..
    } = &piece.data
    else {
        return match asked.filter(|surface| fits(*surface, piece, catalog)) {
            Some(surface) => Draw::Surface(surface),
            None => Draw::Form,
        };
    };
    let contract = contract.as_deref().unwrap_or_default();
    let by_contract = listed(&CONTRACTS, contract.split('@').next().unwrap_or_default());
    let by_type = listed(&TYPES, first_type(accepts));
    let by_family = listed(&FAMILIES, family(first_type(accepts)));
    let fitting = [asked, by_contract, by_type, by_family]
        .into_iter()
        .flatten()
        .find(|surface| fits(*surface, piece, catalog));
    Draw::Surface(fitting.unwrap_or(FILE))
}

/// The component a piece drawn as a field of its item's form is shown by,
/// with its options: the one it chose, when that is a form's and can show
/// the piece's data ([`super::described::check`]), else the one its data
/// gets when nobody chooses. It is what the form is told
/// ([`crate::catalog::FIELDS_SHOWN`]), so it draws that component and not
/// what the field's schema alone would get. `None` only for data no
/// component of a form shows.
pub(super) fn in_form(piece: &Piece) -> Option<Value> {
    let form = |id: &str| COMPONENTS.contains(&(id, Draw::Form));
    let chosen = piece.shown.as_ref().filter(|shown| {
        form(&shown.component) && super::described::check(&piece.data, shown).is_ok()
    });
    if let Some(shown) = chosen {
        return Some(serde_json::json!(shown));
    }
    let fitting = super::described::candidates(&piece.data);
    let default = fitting.iter().find(|info| form(info.id));
    default.map(|info| serde_json::json!({"component": info.id}))
}

/// The component whose text is code, and the view's prop that says which
/// language it is in.
const CODE: (&str, &str) = ("text.code", "language");
/// The language of code that says none: plain text, in the fixed-width
/// face, with nothing coloured.
pub const NO_LANGUAGE: &str = "text";

/// The options `piece` set for its component that `view` takes as props:
/// the ones the view declares, whose value fits, and that name nothing of
/// the kind (compiling sets those itself). Any other is dropped. Code that
/// names no language is told it has none ([`NO_LANGUAGE`]): a view told no
/// language at all reads its text as prose.
pub(super) fn options(piece: &Piece, view: &str, catalog: &Catalog) -> Map<String, Value> {
    let mut props = declared_options(piece, view, catalog);
    let code = piece
        .shown
        .as_ref()
        .is_some_and(|shown| shown.component == CODE.0);
    if code && view == DOC.view {
        let language = props.entry(CODE.1.to_owned());
        language.or_insert_with(|| Value::from(NO_LANGUAGE));
    }
    props
}

/// The options of `piece` that `view` declares as props.
fn declared_options(piece: &Piece, view: &str, catalog: &Catalog) -> Map<String, Value> {
    let declared = catalog
        .component(view)
        .and_then(|view| view.props.get("properties"))
        .and_then(Value::as_object);
    let given = piece.shown.iter().flat_map(|shown| &shown.options);
    given
        .filter(|(name, value)| {
            declared
                .and_then(|props| props.get(*name))
                .is_some_and(|prop| {
                    Names::of(prop).is_none() && schema::validate(prop, value).is_empty()
                })
        })
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

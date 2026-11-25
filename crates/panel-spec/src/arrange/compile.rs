//! Compiling an arrangement to a panel spec.
//!
//! Every problem is collected, each said in the arrangement's words with
//! what would be right, and a spec is given only when there is none. What
//! is given passes [`crate::validate()`] against the model it was compiled
//! for, also as a panel being written ([`crate::ValidateOptions::writing`]).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use super::shown;
use super::{Area, ArrangeKind, ArrangeModel, ArrangeProblem, Arrangement, LAYOUTS, NESTING};
use crate::binding::{Binding, ItemRef, LogFilter, Source};
use crate::catalog::{
    CARDS_ITEMS, COPY_ROWS, Catalog, GALLERY_CARDS, LEAD_COLUMN, PART_LENGTH_COLUMN,
};
use crate::path;
use crate::piece::{DataType, Piece, PieceSource};
use crate::schema::{humanize, plural};
use crate::spec::{
    ComponentInstance, Direction, Layout, PackRef, PanelSpec, SelectionDecl, SelectionDefault,
    Split, Tab,
};

mod item;
mod many;

#[cfg(test)]
pub(super) use item::make_label;

/// The revision of this compiler, written into every panel it makes
/// ([`PanelSpec::arranged`]). It goes up by one whenever the same
/// arrangement over the same kinds would compile to a panel that draws or
/// behaves differently, so a panel kept from before can be told apart
/// ([`outdated`]) and offered to be compiled again. Nothing compiles one
/// again because of it: a person asks.
///
/// - 1: the compiler as it first kept arrangements. It wrote no revision,
///   so a panel that says none is one of its.
/// - 2: a list is one card for each item; a sprite is one part, its sheet
///   over its frames played; a tile set is its named tiles; a piece that
///   feeds a file's spec stands with its file; a button says what it
///   makes; a form is told the component each piece chose; a diagram's
///   source is written in place; rows drag into order and duplicate; an
///   agent's button says where its agent stands. Some of these were
///   compiled for a while with no revision written, so those panels read
///   as revision 1 and are offered the update too.
/// - 3: a file of rows (CSV, TSV) is a table and a PDF a document to
///   read, where each was a plain file; a file's part has an Open button;
///   a board's cards drag into another order within a column.
/// - 4: a tile map is painted where it is shown (its cells, and the
///   things placed on it), and pans and zooms; a picture carries its paint
///   tools when its piece says `edit`; a picture, a sound or a clip whose
///   piece says `select` has a part dragged out into a selection of its
///   own, which the buttons of the agents that make the piece hand over.
pub const REVISION: u32 = 4;

/// Whether `spec`, a panel compiled from an arrangement, was made by an
/// older compiler than this one, so compiling its arrangement again would
/// change it. A panel that says no revision was compiled before revisions
/// were kept.
pub fn outdated(spec: &PanelSpec) -> bool {
    spec.arranged.unwrap_or(1) < REVISION
}

/// The share of a row a list takes beside anything that is no list.
const LIST_SHARE: f64 = 0.28;

/// How much more of a stack a component that wants the room gets (a
/// canvas, a document) than one that doesn't (a form).
const MAIN_SHARE: f64 = 2.0;

/// The most columns a table shows when it is told none.
const COLUMNS: usize = 4;

/// The entries a history shows.
const HISTORY: u64 = 50;

/// The fields that name an item, the first a kind has as a line of text
/// being what names its items ([`named_by`]).
const NAMES: [&str; 2] = ["title", "name"];

/// The fields a table takes to say which item a row is, as the view
/// reads an item's title: with one of these (or its key) among its
/// columns it puts no title in front.
const TITLES: [&str; 4] = ["title", "name", "label", "summary"];

/// The piece a kind keeps its items' places in: a number named this. The
/// store lists a kind's items by it, so a list whose kind has it can be
/// dragged into another order, and one whose kind has none can't.
pub(super) const ORDER: &str = "order";

/// Whether `kind` keeps its items' places: it has a number among its
/// fields named [`ORDER`].
fn is_ordered(kind: &ArrangeKind) -> bool {
    kind.piece(ORDER).is_some_and(|piece| {
        piece.source == PieceSource::Field && matches!(piece.data, DataType::Number { .. })
    })
}

/// How a list is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ListWay {
    /// Rows, with the shown pieces as columns.
    Table,
    /// Thumbnails, captioned.
    Gallery,
    /// A tree, by path.
    Tree,
    /// Anything else: the view takes no props.
    Plain,
    /// Cards in columns, by a choice piece.
    Board,
    /// Number pieces plotted across the items.
    Chart,
}

/// The ways a list may be shown, each with its view.
pub(super) const LIST_VIEWS: [(&str, (ListWay, &str)); 7] = [
    ("table", (ListWay::Table, "view.table")),
    ("gallery", (ListWay::Gallery, "view.gallery")),
    ("tree", (ListWay::Tree, "view.tree")),
    ("timeline", (ListWay::Plain, "view.lanes")),
    ("graph", (ListWay::Plain, "view.graph")),
    ("board", (ListWay::Board, "view.board")),
    ("chart", (ListWay::Chart, "view.chart")),
];

/// The ways an item's plain values may be shown, each with its view.
pub(super) const ITEM_VIEWS: [(&str, &str); 2] =
    [("form", "view.field_grid"), ("card", "view.item_card")];

/// What one area came to: its place in the layout, its tab's title, and
/// whether it is a list.
struct Node {
    /// Its layout.
    layout: Layout,
    /// What its tab is called.
    title: String,
    /// Whether it is a list, which takes less of a row.
    list: bool,
}

/// One compile in progress.
struct Build<'a> {
    /// The model.
    model: &'a ArrangeModel,
    /// The catalog what is compiled is drawn from.
    catalog: Catalog,
    /// The problems so far.
    problems: Vec<ArrangeProblem>,
    /// Each kind's selection, by the kind's id.
    picked: BTreeMap<String, String>,
    /// The selections declared.
    selections: BTreeMap<String, SelectionDecl>,
    /// The entries above the layout.
    header: Vec<ComponentInstance>,
    /// The components, each in its slot.
    components: Vec<ComponentInstance>,
    /// The slots taken.
    slots: BTreeSet<String>,
    /// The buttons made, each by what it does, so none is made twice.
    buttons: BTreeSet<String>,
    /// The `action` areas, each with where it is: made once every area is
    /// read, when the selections they may work on are known.
    actions: Vec<(String, String)>,
}

/// `arrangement` as a panel spec over `model`'s kinds, or everything that
/// is wrong with it. See the module docs of [`super`] for what each area
/// compiles to.
pub fn compile(
    arrangement: &Arrangement,
    model: &ArrangeModel,
) -> Result<PanelSpec, Vec<ArrangeProblem>> {
    let mut build = Build {
        model,
        catalog: Catalog::builtin(),
        problems: Vec::new(),
        picked: BTreeMap::new(),
        selections: BTreeMap::new(),
        header: Vec::new(),
        components: Vec::new(),
        slots: BTreeSet::new(),
        buttons: BTreeSet::new(),
        actions: Vec::new(),
    };
    build.basics(arrangement);
    let top = build.group(&arrangement.layout, &arrangement.areas, "", 0);
    build.actions();
    build.unpicked();
    match top {
        Some(top) if build.problems.is_empty() => Ok(PanelSpec {
            panel_id: arrangement.id.clone(),
            title: arrangement.title.clone(),
            description: arrangement.description.clone(),
            arranged: Some(REVISION),
            layout: top.layout,
            selections: build.selections,
            bindings: BTreeMap::new(),
            header: build.header,
            components: build.components,
        }),
        _ => Err(build.problems),
    }
}

/// `words` as a choice: `a, b or c`.
fn either(words: &[&str]) -> String {
    let (head, last) = words.split_at(words.len().saturating_sub(1));
    format!("{} or {}", head.join(", "), last.join(""))
}

/// `names` as a list, or `none` when there are none.
fn listed(names: &[&str], none: &str) -> String {
    match names.is_empty() {
        true => none.to_owned(),
        false => names.join(", "),
    }
}

/// `id` as a name with nothing a selection or a slot can't hold: a letter,
/// a digit or an underscore for each character.
fn plain(id: &str) -> String {
    id.chars()
        .map(|letter| match letter.is_alphanumeric() {
            true => letter,
            false => '_',
        })
        .collect()
}

/// `base`, or `base_2`, `base_3` and so on: the first that isn't `taken`.
fn unique(base: &str, taken: impl Fn(&str) -> bool) -> String {
    let numbered = (2..).map(|n| format!("{base}_{n}"));
    std::iter::once(base.to_owned())
        .chain(numbered)
        .find(|name| !taken(name))
        .unwrap_or_default()
}

/// `first` then `rest` sharing a row (or a stack), each with the share of
/// the room its weight is of all of them.
fn share(
    first: (Layout, f64),
    rest: impl IntoIterator<Item = (Layout, f64)>,
    direction: Direction,
) -> Layout {
    let (mut layout, mut weight) = first;
    for (next, own) in rest {
        let ratio = (weight / (weight + own) * 100.0).round() / 100.0;
        layout = Layout::Split(Split {
            direction,
            ratio: ratio.clamp(0.05, 0.95),
            a: Box::new(layout),
            b: Box::new(next),
        });
        weight += own;
    }
    layout
}

/// The pieces of `from` that link to items of the kind `to`, by name: the
/// ones the kind keeps among its links.
fn links<'a>(from: &'a ArrangeKind, to: &str) -> Vec<&'a str> {
    let joins = |piece: &&Piece| {
        piece.source == PieceSource::Link
            && matches!(&piece.data, DataType::Link { kind: Some(kind), .. } if kind == to)
    };
    let pieces = from.pieces.iter().filter(joins);
    pieces.map(|piece| piece.name.as_str()).collect()
}

/// How a list of one kind's items follows the picked item of another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Follow<'a> {
    /// Each listed item points at the picked one, by this link of its own
    /// (each frame's `beat`).
    Points(&'a str),
    /// The picked item links to the listed ones, by this link of its own
    /// (a beat's `frames`).
    Holds(&'a str),
}

/// How a list of `kind`'s items follows the selected `of`: by the link
/// `via` names, on whichever of the two has it; else by the one link
/// `kind` has to `of`; else by the one `of` has to `kind`. Else what is
/// wrong, with the links there are.
fn follow<'a>(
    kind: &'a ArrangeKind,
    of: &'a ArrangeKind,
    via: Option<&str>,
) -> Result<Follow<'a>, String> {
    let (own, held) = (links(kind, &of.id), links(of, &kind.id));
    let (list, picked) = (&kind.id, &of.id);
    let there_are = format!(
        "`{list}` links to `{picked}` by {}, and `{picked}` to `{list}` by {}",
        listed(&own, "no piece"),
        listed(&held, "no piece")
    );
    if let Some(via) = via {
        let named = |names: &[&'a str]| names.iter().copied().find(|name| *name == via);
        return match (named(&own), named(&held)) {
            (Some(link), _) => Ok(Follow::Points(link)),
            (None, Some(link)) => Ok(Follow::Holds(link)),
            (None, None) => Err(format!(
                "`via: {via}` is no link between `{list}` and `{picked}`; {there_are}"
            )),
        };
    }
    match (own.as_slice(), held.as_slice()) {
        ([link], _) => Ok(Follow::Points(link)),
        ([], [link]) => Ok(Follow::Holds(link)),
        ([], []) => Err(format!(
            "nothing links `{list}` and `{picked}`, so `of: {picked}` has nothing to follow; \
             give `{list}` a piece that links to its `{picked}`, or leave out `of`"
        )),
        _ => Err(format!(
            "more than one piece links `{list}` and `{picked}`; name one with `via:` \
             ({there_are})"
        )),
    }
}

/// Whether `piece` is a line of text among its kind's fields.
fn is_line(piece: &&Piece) -> bool {
    piece.source == PieceSource::Field && piece.data == DataType::ShortText
}

/// The piece that names an item of `kind` where it is shown: its title or
/// name when it has one as a line of text, else the first line of text it
/// has; none when it has no line of text.
fn named_by(kind: &ArrangeKind) -> Option<&Piece> {
    let known = NAMES
        .into_iter()
        .find_map(|name| kind.piece(name).filter(is_line));
    known.or_else(|| kind.pieces.iter().find(is_line))
}

/// The field a prompt calls an item of `kind` by: its title or name when
/// it has one as a line of text, else its id.
fn called_by(kind: &ArrangeKind) -> &'static str {
    NAMES
        .into_iter()
        .find(|name| kind.piece(name).as_ref().is_some_and(is_line))
        .unwrap_or("id")
}

/// The columns of a table of `kind`'s items: `shown`, or when it shows
/// none the first few short pieces (never a value of a file's spec, such
/// as a clip's width: those belong to the file, and are shown with it),
/// then how long its sound or clip runs, when it has one. A row always
/// says which item it is:
/// when no column is one of its title fields ([`TITLES`]; every column is
/// a piece, so none is the built-in key), the piece that names the kind's
/// items
/// ([`named_by`]) is put in front, and named as the table's lead so the
/// view puts no title before it. With the columns, that lead.
fn table_columns<'a>(kind: &'a ArrangeKind, shown: &[&Piece]) -> (Vec<String>, Option<&'a str>) {
    let mut columns: Vec<String> = match shown.is_empty() {
        true => kind
            .pieces
            .iter()
            .filter(|piece| is_short(piece) && piece.tunes.is_none())
            .take(COLUMNS)
            .map(column)
            .collect(),
        false => shown.iter().map(|piece| column(piece)).collect(),
    };
    let titled = columns
        .iter()
        .any(|column| TITLES.contains(&column.as_str()));
    let lead = named_by(kind)
        .map(|piece| piece.name.as_str())
        .filter(|_| !titled);
    if let Some(lead) = lead
        && !columns.iter().any(|column| column == lead)
    {
        columns.insert(0, lead.to_owned());
        // Told none, a table keeps to its few.
        columns.truncate(match shown.is_empty() {
            true => COLUMNS,
            false => columns.len(),
        });
    }
    // Told none, a list of sounds or clips says how long each runs.
    let timed = kind.pieces.iter().find(|piece| shown::is_timed(piece));
    if let Some(timed) = timed.filter(|_| shown.is_empty()) {
        columns.push(format!("{PART_LENGTH_COLUMN}{}", timed.name));
    }
    (columns, lead)
}

/// `text` as words in a prompt: lowercase, with none of a template's
/// braces.
fn words(text: &str) -> String {
    text.replace(['{', '}'], "").to_lowercase()
}

/// A pack `id` with `params`, leaving out the ones that are `None`.
fn pack<const N: usize>(id: &str, params: [(&str, Option<Value>); N]) -> PackRef {
    let mut pack = PackRef::new(id);
    for (name, value) in params {
        pack.params
            .extend(value.map(|value| (name.to_owned(), value)));
    }
    pack
}

/// The column a table shows `piece` in: the piece, or for a file whether
/// it is made.
fn column(piece: &Piece) -> String {
    match &piece.data {
        DataType::File { .. } => format!("{}{}", crate::catalog::PART_STATUS_COLUMN, piece.name),
        _ => piece.name.clone(),
    }
}

/// Whether `piece` is short enough for a table's column.
fn is_short(piece: &Piece) -> bool {
    matches!(
        piece.data,
        DataType::ShortText
            | DataType::Number { .. }
            | DataType::Toggle
            | DataType::Choice { .. }
            | DataType::Link { many: false, .. }
    )
}

impl<'a> Build<'a> {
    /// Record a problem at `at`.
    fn problem(&mut self, at: &str, message: String) {
        self.problems.push(ArrangeProblem {
            at: at.to_owned(),
            message,
        });
    }

    /// The arrangement's id and title.
    fn basics(&mut self, arrangement: &Arrangement) {
        let id = &arrangement.id;
        if !path::is_panel_id(id) {
            self.problem(
                "",
                format!(
                    "`id: {id}` is not a panel id; use 1-64 lowercase letters, digits and \
                     dashes, such as {}",
                    super::panel_id(id)
                ),
            );
        }
        if arrangement.title.trim().is_empty() {
            self.problem(
                "",
                "the arrangement needs a `title`, shown in its tab".to_owned(),
            );
        }
    }

    /// The areas of the arrangement (`depth` 0, `at` empty) or of the area
    /// at `at`, `depth` levels down, laid out as `word` says.
    fn group(&mut self, word: &str, areas: &[Area], at: &str, depth: usize) -> Option<Node> {
        let before = self.problems.len();
        if !LAYOUTS.contains(&word) {
            self.problem(
                at,
                format!("`layout: {word}` is not a layout; use {}", either(&LAYOUTS)),
            );
        }
        let mut nodes = Vec::new();
        for (index, area) in areas.iter().enumerate() {
            let here = match depth {
                0 => format!("areas[{index}]"),
                _ => format!("{at}.areas[{index}]"),
            };
            nodes.extend(self.area(area, &here, depth));
        }
        if nodes.is_empty() && self.problems.len() == before {
            self.problem(
                at,
                "nothing here is shown; give it at least one list, item, live, web or history \
                 area"
                    .to_owned(),
            );
        }
        let mixed = nodes.iter().any(|node| node.list) && nodes.iter().any(|node| !node.list);
        let mut nodes = nodes.into_iter();
        let first = nodes.next()?;
        let title = first.title.clone();
        let across = |node: Node| {
            let weight = match (mixed, node.list) {
                (true, true) => LIST_SHARE,
                (true, false) => 1.0 - LIST_SHARE,
                (false, _) => 1.0,
            };
            (node.layout, weight)
        };
        let layout = match word {
            "tabs" => Layout::Tabs(
                std::iter::once(first)
                    .chain(nodes)
                    .map(|node| Tab {
                        title: node.title,
                        content: node.layout,
                    })
                    .collect(),
            ),
            "rows" => share(
                (first.layout, 1.0),
                nodes.map(|node| (node.layout, 1.0)),
                Direction::Vertical,
            ),
            _ => share(across(first), nodes.map(across), Direction::Horizontal),
        };
        Some(Node {
            layout,
            title,
            list: false,
        })
    }

    /// One area, at `at`, `depth` levels down (0 for the arrangement's
    /// own).
    fn area(&mut self, area: &Area, at: &str, depth: usize) -> Option<Node> {
        let heads: Vec<&str> = [
            area.list.as_ref().map(|_| "list"),
            area.item.as_ref().map(|_| "item"),
            area.action.as_ref().map(|_| "action"),
            area.live.then_some("live"),
            area.web.as_ref().map(|_| "web"),
            area.history.then_some("history"),
            area.layout.as_ref().map(|_| "layout"),
        ]
        .into_iter()
        .flatten()
        .collect();
        if heads.len() > 1 {
            self.problem(
                at,
                format!(
                    "an area is one thing, and this one is {}; give each an area of its own",
                    heads.join(" and ")
                ),
            );
            return None;
        }
        let node = if let Some(kind) = &area.list {
            self.list(area, kind, at)
        } else if let Some(kind) = &area.item {
            self.item(area, kind, at)
        } else if let Some(id) = &area.action {
            self.actions.push((id.clone(), at.to_owned()));
            None
        } else if area.live {
            Some(self.lone("live", "view.preview_frame", None, Map::new()))
        } else if let Some(entry) = &area.web {
            self.web(entry, at)
        } else if area.history {
            let filter = LogFilter {
                limit: Some(HISTORY),
                ..LogFilter::default()
            };
            let bind = Binding::new(Source::Log(filter));
            Some(self.lone("history", "view.log", Some(bind), Map::new()))
        } else if let Some(word) = &area.layout {
            self.nested(area, word, at, depth)
        } else {
            self.problem(
                at,
                "this area shows nothing; give it one of list, item, action, live, web or \
                 history, or a layout with areas"
                    .to_owned(),
            );
            None
        };
        let mut node = node?;
        node.title = area.title.clone().unwrap_or(node.title);
        Some(node)
    }

    /// An area that holds areas, `depth` levels down: laid out when its
    /// areas are at most [`NESTING`] levels down, a problem when it is
    /// itself that deep.
    fn nested(&mut self, area: &Area, word: &str, at: &str, depth: usize) -> Option<Node> {
        if depth >= NESTING {
            self.problem(
                at,
                "areas nest two levels deep, and this one is inside two others; put its areas \
                 beside it, or in a panel of their own"
                    .to_owned(),
            );
            return None;
        }
        self.group(word, &area.areas, at, depth + 1)
    }

    /// A web page's area.
    fn web(&mut self, entry: &str, at: &str) -> Option<Node> {
        if entry.trim().is_empty() {
            self.problem(
                at,
                "`web:` needs the path of a page the project has, such as web/index.html"
                    .to_owned(),
            );
            return None;
        }
        let mut props = Map::new();
        props.insert("entry".to_owned(), json!(entry));
        Some(self.lone("web", "view.web", None, props))
    }

    /// A component that shows nothing of a kind, in a slot named `name`.
    fn lone(
        &mut self,
        name: &str,
        view: &str,
        bind: Option<Binding>,
        props: Map<String, Value>,
    ) -> Node {
        let slot = self.slot(name);
        self.components.push(ComponentInstance {
            slot: Some(slot.clone()),
            component: Some(view.to_owned()),
            bind,
            props,
            controllers: Vec::new(),
        });
        Node {
            layout: Layout::Single(slot),
            title: humanize(name),
            list: false,
        }
    }

    /// The kind `id`, or a problem at `at`.
    fn kind(&mut self, id: &str, at: &str) -> Option<&'a ArrangeKind> {
        let model = self.model;
        let found = model.kind(id);
        if found.is_none() {
            let known: Vec<&str> = model.kinds.iter().map(|kind| kind.id.as_str()).collect();
            self.problem(
                at,
                format!(
                    "no kind `{id}`; the project has {}",
                    listed(&known, "no kinds yet")
                ),
            );
        }
        found
    }

    /// The pieces of `kind` that `area` names to show, with a problem for
    /// each name that is none of them.
    fn pieces(&mut self, kind: &'a ArrangeKind, area: &Area, at: &str) -> Vec<&'a Piece> {
        let mut found = Vec::new();
        for name in area.show.iter().flatten() {
            match kind.piece(name) {
                Some(piece) => found.push(piece),
                None => {
                    let has: Vec<&str> = kind.pieces.iter().map(|p| p.name.as_str()).collect();
                    self.problem(
                        at,
                        format!(
                            "`{}` has no piece `{name}`; it has {}",
                            kind.id,
                            listed(&has, "no pieces")
                        ),
                    );
                }
            }
        }
        found
    }

    /// How `area` asks to be shown, when it asks and it is one of `ways`
    /// to show `what`; a problem when it asks for any other.
    fn asked<T: Copy>(
        &mut self,
        area: &Area,
        ways: &[(&'static str, T)],
        what: &str,
        at: &str,
    ) -> Option<T> {
        let word = area.shown_as.as_deref()?;
        let found = ways.iter().find(|(way, _)| *way == word);
        if found.is_none() {
            let words: Vec<&str> = ways.iter().map(|(way, _)| *way).collect();
            self.problem(
                at,
                format!(
                    "`as: {word}` is not a way to show {what}; use {}",
                    either(&words)
                ),
            );
        }
        found.map(|(_, way)| *way)
    }

    /// The selection that holds the picked item of `kind`, declared the
    /// first time it is asked for.
    fn selection(&mut self, kind: &ArrangeKind) -> String {
        if let Some(name) = self.picked.get(&kind.id) {
            return name.clone();
        }
        let name = unique(&plain(&kind.id), |name| self.selections.contains_key(name));
        self.picked.insert(kind.id.clone(), name.clone());
        self.selections.insert(
            name.clone(),
            SelectionDecl {
                kind: Some(kind.id.clone()),
                default: SelectionDefault::First,
                ..SelectionDecl::default()
            },
        );
        name
    }

    /// A slot of its own, named `base` or the nearest name free.
    fn slot(&mut self, base: &str) -> String {
        let name = unique(&plain(base), |name| self.slots.contains(name));
        self.slots.insert(name.clone());
        name
    }

    /// A list of the items of the kind `id`.
    fn list(&mut self, area: &Area, id: &str, at: &str) -> Option<Node> {
        let before = self.problems.len();
        let kind = self.kind(id, at);
        let way = self.asked(area, &LIST_VIEWS, "a list", at);
        let of = match &area.of {
            Some(of) => self.kind(of, at),
            None => None,
        };
        let kind = kind?;
        let shown = self.pieces(kind, area, at);
        let follows = match of.map(|of| follow(kind, of, area.via.as_deref())) {
            Some(Ok(follows)) => Some(follows),
            Some(Err(why)) => {
                self.problem(at, why);
                None
            }
            None => None,
        };
        // A board's columns are a choice piece's values.
        let by = match way {
            Some((ListWay::Board, _)) => match many::board_by(kind, area.by.as_deref()) {
                Ok(by) => Some(by),
                Err(why) => {
                    self.problem(at, why);
                    None
                }
            },
            _ => None,
        };
        // A chart plots number pieces.
        let chart = match way {
            Some((ListWay::Chart, _)) => match many::chart_props(kind, area) {
                Ok(props) => props,
                Err(whys) => {
                    for why in whys {
                        self.problem(at, why);
                    }
                    Map::new()
                }
            },
            _ => Map::new(),
        };
        if self.problems.len() > before {
            return None;
        }
        let pictured = kind.pieces.iter().any(shown::is_picture);
        let (way, view) = way.unwrap_or(match pictured {
            true => LIST_VIEWS[1].1,
            false => LIST_VIEWS[0].1,
        });
        let selection = self.selection(kind);
        // What it lists, and how the item its New button makes is linked
        // to the picked one: the button's `link`, or its `links`.
        let from = of.map(|of| self.selection(of)).zip(follows);
        let mut filter = Map::new();
        let (source, linked) = match from {
            Some((picked, Follow::Holds(link))) => (
                Source::Linked {
                    from: ItemRef::Selection(picked.clone()),
                    link: link.to_owned(),
                },
                Some(("link", json!(format!("${picked}.{link}")))),
            ),
            Some((picked, Follow::Points(link))) => {
                filter.insert(link.to_owned(), json!(format!("${picked}")));
                let kind = kind.id.clone();
                let links = Some(("links", Value::Object(filter.clone())));
                (Source::Items { kind, filter }, links)
            }
            None => {
                let kind = kind.id.clone();
                (Source::Items { kind, filter }, None)
            }
        };
        let mut props = Map::new();
        let mut set = |name: &str, value: Option<Value>| {
            props.extend(value.map(|value| (name.to_owned(), value)));
        };
        match way {
            ListWay::Table => {
                let (columns, lead) = table_columns(kind, &shown);
                set("columns", (!columns.is_empty()).then(|| json!(columns)));
                set(LEAD_COLUMN, lead.map(|lead| json!(lead)));
            }
            ListWay::Gallery => {
                let picture = shown
                    .iter()
                    .copied()
                    .chain(&kind.pieces)
                    .find(|piece| shown::is_picture(piece));
                // Told none, a card is called by what names the item,
                // where the view wouldn't find it (a `claim`, a `term`).
                let names = named_by(kind).filter(|piece| !TITLES.contains(&piece.name.as_str()));
                let caption = shown
                    .iter()
                    .copied()
                    .find(|piece| !matches!(piece.data, DataType::File { .. }))
                    .or(names);
                set("asset", picture.map(|piece| json!(piece.name)));
                set("caption", caption.map(|piece| json!(piece.name)));
                // A card for each item, whatever its picture's slot
                // holds (a tile sheet's tiles, an animated part's files).
                set(GALLERY_CARDS, Some(json!(CARDS_ITEMS)));
            }
            ListWay::Tree => {
                let path = shown.iter().find(|piece| shown::is_text_field(piece));
                set("path", path.map(|piece| json!(piece.name)));
            }
            ListWay::Plain => {}
            ListWay::Chart => props.extend(chart),
            ListWay::Board => {
                props.extend(
                    by.into_iter()
                        .flat_map(|by| many::board_props(kind, by, &shown)),
                );
            }
        }
        let mut controllers = vec![pack("ctl.select", [("into", Some(json!(selection)))])];
        // Dragging a card to another column sets the piece.
        controllers
            .extend(by.map(|by| pack("ctl.field_edit", [("fields", Some(json!([by.name])))])));
        let (how, to) = linked.unzip();
        let made = format!("create {} {}", kind.id, to.clone().unwrap_or_default());
        if self.buttons.insert(made) {
            controllers.push(pack(
                "ctl.create",
                [
                    ("kind", Some(json!(kind.id))),
                    ("select", Some(json!(selection))),
                    (how.unwrap_or("link"), to),
                ],
            ));
        }
        // Rows and cards drag into another order when the kind keeps one
        // (a board's within their column), and a table's and a gallery's
        // each offer to duplicate their item.
        if matches!(way, ListWay::Table | ListWay::Gallery | ListWay::Board) && is_ordered(kind) {
            controllers.push(pack("ctl.arrange", [("field", Some(json!(ORDER)))]));
        }
        if matches!(way, ListWay::Table | ListWay::Gallery) {
            controllers.push(pack(
                "ctl.copy",
                [
                    (COPY_ROWS, Some(json!(true))),
                    ("select", Some(json!(selection))),
                ],
            ));
        }
        let slot = self.slot(&format!("{selection}_list"));
        self.components.push(ComponentInstance {
            slot: Some(slot.clone()),
            component: Some(view.to_owned()),
            bind: Some(Binding::new(source)),
            props,
            controllers,
        });
        Some(Node {
            layout: Layout::Single(slot),
            title: plural(&kind.called()),
            // A board or a chart is as wide as what it stands beside.
            list: !matches!(way, ListWay::Board | ListWay::Chart),
        })
    }

    /// The `action` areas' buttons, above the panel: an agent's works on
    /// the picked item of the first kind it makes a piece of that the
    /// panel has a selection for, and says beside it where the agent
    /// stands; a command's runs it. One for each, and a problem for an id
    /// that is neither.
    fn actions(&mut self) {
        let model = self.model;
        for (id, at) in std::mem::take(&mut self.actions) {
            let command = id.strip_prefix("command/").unwrap_or(&id);
            let runs = |known: &String| known.strip_prefix("command/").unwrap_or(known) == command;
            let button = if let Some(agent) = model.agents.iter().find(|agent| agent.id == id) {
                let on = agent.makes.iter().find_map(|(kind, piece)| {
                    let selection = self.picked.get(kind)?;
                    let made = model.kind(kind).and_then(|kind| kind.piece(piece));
                    Some((model.kind(kind).map_or("id", called_by), selection, made))
                });
                let prompt = match on {
                    Some((name, _, _)) => format!("Work on {{{{item.{name}}}}}."),
                    None => "Start your work on this project.".to_owned(),
                };
                let name = match agent.name.trim().is_empty() {
                    true => humanize(&agent.id),
                    false => agent.name.clone(),
                };
                // Over a panel, an agent's name alone doesn't say what
                // its button makes: it says that, and who on hover.
                let made = on.and_then(|(_, _, made)| made).map(item::make_label);
                let (label, tip) = match made {
                    Some(made) => (made, Some(json!(name))),
                    None => (name, None),
                };
                pack(
                    "ctl.invoke",
                    [
                        ("agent", Some(json!(agent.id))),
                        (
                            "item",
                            on.map(|(_, selection, _)| json!(format!("${selection}"))),
                        ),
                        ("prompt", Some(json!(prompt))),
                        ("label", Some(json!(label))),
                        ("tip", tip),
                        // No part of the panel says where the agent
                        // stands: its button does.
                        ("status", Some(json!(true))),
                    ],
                )
            } else if model.commands.iter().any(runs) {
                pack(
                    "ctl.run",
                    [
                        ("command", Some(json!(format!("command/{command}")))),
                        (
                            "label",
                            Some(json!(format!("Run {}", words(&humanize(command))))),
                        ),
                    ],
                )
            } else {
                let agents: Vec<&str> = model.agents.iter().map(|a| a.id.as_str()).collect();
                let commands: Vec<&str> = model.commands.iter().map(String::as_str).collect();
                self.problem(
                    &at,
                    format!(
                        "`action: {id}` is neither an agent nor a command; the project's agents \
                         are {}, and its commands {}",
                        listed(&agents, "none"),
                        listed(&commands, "none")
                    ),
                );
                continue;
            };
            // One button for each thing done, however its area names it.
            if self.buttons.insert(format!("action {}", button.to_value())) {
                self.header.push(ComponentInstance {
                    controllers: vec![button],
                    ..ComponentInstance::default()
                });
            }
        }
    }

    /// Take the picking out of each list whose selection nothing on the
    /// panel follows: no part is bound to it and no button works on it, so
    /// a pick there would change nothing a person could see.
    fn unpicked(&mut self) {
        let follows = |instance: &ComponentInstance, name: &str| {
            let bound = instance
                .bind
                .iter()
                .any(|binding| binding.selections().contains(&name));
            let named = instance
                .controllers
                .iter()
                .flat_map(|pack| pack.params.values())
                .filter_map(Value::as_str)
                .any(|text| ItemRef::parse(text).selection() == Some(name));
            bound || named
        };
        let followed: BTreeSet<&String> = self
            .selections
            .keys()
            .filter(|name| {
                self.header
                    .iter()
                    .chain(&self.components)
                    .any(|instance| follows(instance, name))
            })
            .collect();
        let kept = |pack: &PackRef| {
            pack.id != "ctl.select"
                || pack
                    .param_str("into")
                    .is_some_and(|into| followed.iter().any(|name| *name == into))
        };
        for component in &mut self.components {
            component.controllers.retain(kept);
        }
    }
}

//! An item's area: the selected item's pieces in order, the plain values
//! together in forms and each other piece on a surface of its own.
//!
//! The components it comes to are the parts of one area, and say so
//! ([`SECTION`]): a panel draws them as one column that scrolls together,
//! names the item once over it, and says once that nothing is picked. The
//! first part is `headed` (the item's name stands over it, read from the
//! piece that names the kind's items) unless it shows that piece itself,
//! as a form's field or a card's title; every later part is `next`. A
//! surface that doesn't say what its piece is called is told
//! ([`SECTION_LABEL`]).
//!
//! An agent that makes a piece gets a button on that piece's component,
//! which says what it does (`Generate picture`, `Generate sprite sheet`,
//! `Write summary`) and, on hover, who does it.
//!
//! # The order, when the arrangement names none
//!
//! Told which pieces to show, an area shows them as listed. Told none, it
//! shows them all in the kind's order, but for two things ([`arranged`]):
//!
//! - **A value of a file's spec follows its file.** An item's own frame
//!   size, tile size or width is a field of the kind
//!   ([`Piece::tunes`]), and among the kind's fields it read as the
//!   item's: a character's `Width 256` stood under its 16 x 16 sprite,
//!   and was its reference picture's. Each file's values are a form right
//!   under it, in the order its contract gives them
//!   ([`Contract::params`]): a width beside its height, a sprite's states
//!   last.
//! - **Text written at length comes last.** A document is as tall as what
//!   is written in it: a beat's screenplay stood over its clip, which was
//!   900 points down. Its plain values, its pictures, sounds and clips
//!   come first; its documents follow.

use serde_json::{Map, Value, json};

use super::super::shown::{self, Draw, Surface, Takes};
use super::super::tools;
use super::super::{Area, ArrangeAgent, ArrangeKind};
use super::{
    Build, ITEM_VIEWS, MAIN_SHARE, Node, called_by, named_by, pack, plain, share, unique, words,
};
use crate::binding::{Binding, ItemRef, Source};
use crate::catalog::Catalog;
use crate::catalog::{
    FIELDS_SHOWN, SECTION, SECTION_FIRST, SECTION_HEADED, SECTION_LABEL, SECTION_NEXT,
    SECTION_TITLE,
};
use crate::contract::Contract;
use crate::piece::{DataType, Piece};
use crate::spec::{ComponentInstance, Direction, Layout, PackRef, SelectionDecl};

/// The view an item's plain values share that names the item itself: a
/// card is headed by its item's title.
const CARD: &str = ITEM_VIEWS[1].1;

/// What a button that makes a file says it makes, by the family of the
/// type its slot says first: `Generate picture`.
const GENERATED: [(&str, &str); 4] = [
    ("image", "picture"),
    ("audio", "sound"),
    ("video", "video"),
    ("model", "3D model"),
];

/// What a button that makes a file says it makes, by the contract its
/// file holds to, when that says more than its type does: a character's
/// sprite and its reference are both pictures, and both buttons said
/// `Generate picture`.
const CONTRACTED: [(Contract, &str); 3] = [
    (Contract::SpriteAnimation, "sprite sheet"),
    (Contract::TileSheet, "tile set"),
    (Contract::TileMap, "map"),
];

/// The pack that edits a text field in place.
const TEXT_EDIT: &str = "ctl.text_edit";

/// The contract the file piece `piece` holds to, when it names one.
fn contract_of(piece: &Piece) -> Option<Contract> {
    match &piece.data {
        DataType::File { contract, .. } => {
            Contract::from_id(contract.as_deref()?.split('@').next().unwrap_or_default())
        }
        _ => None,
    }
}

/// The pieces of `kind` in the order an item's area shows them when the
/// arrangement names none. See the module docs.
fn arranged<'a>(kind: &'a ArrangeKind, catalog: &Catalog) -> Vec<&'a Piece> {
    // The file a piece tunes, when the kind has it.
    let tuned = |piece: &Piece| {
        let file = kind.piece(piece.tunes.as_deref()?)?;
        matches!(file.data, DataType::File { .. }).then_some(file)
    };
    let written = |piece: &&Piece| match shown::draw(piece, catalog) {
        Draw::Surface(surface) => surface.is_document(),
        Draw::Form => false,
    };
    let own = kind.pieces.iter().filter(|piece| tuned(piece).is_none());
    let (documents, others): (Vec<&Piece>, Vec<&Piece>) = own.partition(written);
    let mut order = Vec::with_capacity(kind.pieces.len());
    for piece in others.into_iter().chain(documents) {
        order.push(piece);
        let params = contract_of(piece).map_or(&[][..], Contract::params);
        // A value's parameter is its field's name, or that with its
        // file's name before it when two files share the name.
        let place = |value: &&Piece| {
            let own = format!("{}_", piece.name);
            let param = value.name.strip_prefix(&own).unwrap_or(&value.name);
            let at = |name: &str| params.iter().position(|known| *known == name);
            at(&value.name)
                .or_else(|| at(param))
                .unwrap_or(params.len())
        };
        let mut values: Vec<&Piece> = kind
            .pieces
            .iter()
            .filter(|value| tuned(value).is_some_and(|file| file.name == piece.name))
            .collect();
        values.sort_by_key(place);
        order.extend(values);
    }
    order
}

/// One part of an item's area before it is placed: its component, the
/// name its slot is made from, and the fields it shows when it is a form.
struct Part {
    /// The component, with no slot yet.
    component: ComponentInstance,
    /// What its slot is named after.
    name: String,
    /// The fields of a form (none named is every field); `None` for a
    /// surface.
    fields: Option<Vec<String>>,
    /// The selection that holds the part of it a person drags out, when
    /// its piece has that tool: it selects in this part's slot.
    region: Option<String>,
}

/// The pieces of an item's area that share one form.
#[derive(Default)]
struct Group {
    /// Their names, in order.
    fields: Vec<String>,
    /// The buttons of the agents that make them.
    buttons: Vec<PackRef>,
    /// The component each chose, by name, for the ones that chose one
    /// ([`shown::in_form`]).
    shown: Map<String, Value>,
}

/// What the button of an agent that makes `piece` says: `Generate` what
/// its file is, by its contract when that says more than its type (a
/// sprite sheet, a tile set, a map), else by its type (a picture, sound,
/// video or 3D model); `Write` a text, `Make` anything else.
pub(in crate::arrange) fn make_label(piece: &Piece) -> String {
    let what = words(&piece.label);
    match &piece.data {
        DataType::File { accepts, .. } => {
            let family = shown::first_type(accepts).split('/').next();
            let held = contract_of(piece);
            let contracted = CONTRACTED
                .iter()
                .find(|(known, _)| Some(*known) == held)
                .map(|(_, made)| *made);
            let made = contracted.or_else(|| {
                GENERATED
                    .iter()
                    .find(|(known, _)| Some(*known) == family)
                    .map(|(_, made)| *made)
            });
            match (made, family) {
                (Some(made), _) => format!("Generate {made}"),
                (None, Some("text")) => format!("Write {what}"),
                (None, _) => format!("Make {what}"),
            }
        }
        DataType::ShortText | DataType::LongText => format!("Write {what}"),
        _ => format!("Make {what}"),
    }
}

impl Build<'_> {
    /// The selected item of the kind `id`: its shown pieces in order, as
    /// the parts of one area. See the module docs.
    pub(super) fn item(&mut self, area: &Area, id: &str, at: &str) -> Option<Node> {
        let before = self.problems.len();
        let kind = self.kind(id, at);
        let form = self.asked(area, &ITEM_VIEWS, "an item", at);
        let kind = kind?;
        let shown = match area.show.is_some() {
            true => self.pieces(kind, area, at),
            false => arranged(kind, &self.catalog),
        };
        if self.problems.len() > before {
            return None;
        }
        let form = form.unwrap_or(ITEM_VIEWS[0].1);
        let selection = self.selection(kind);
        let item = Binding::new(Source::Item(ItemRef::Selection(selection.clone())));
        let mut parts: Vec<Part> = Vec::new();
        let mut open: Option<Group> = None;
        for piece in shown {
            let draw = shown::draw(piece, &self.catalog);
            let region = match draw {
                Draw::Surface(surface) => self.region(&selection, piece, surface),
                Draw::Form => None,
            };
            let buttons = self.makers(kind, &selection, piece, region.as_deref());
            match draw {
                Draw::Form => {
                    let group = open.get_or_insert_with(Default::default);
                    group.fields.push(piece.name.clone());
                    group.buttons.extend(buttons);
                    let chosen = shown::in_form(piece);
                    group
                        .shown
                        .extend(chosen.map(|chosen| (piece.name.clone(), chosen)));
                }
                Draw::Surface(surface) => {
                    let group = open.take();
                    parts.extend(group.map(|group| Self::form(form, &selection, &item, group)));
                    let tools = (buttons, region);
                    parts.push(self.surface(surface, &selection, piece, tools));
                }
            }
        }
        parts.extend(open.map(|group| Self::form(form, &selection, &item, group)));
        if parts.is_empty() {
            parts.push(Self::form(form, &selection, &item, Default::default()));
        }
        // The first part is under the item's name, unless it says it.
        let named = named_by(kind);
        let says_name = |part: &Part| {
            let shows = |fields: &Vec<String>| {
                fields.is_empty() || named.is_some_and(|piece| fields.contains(&piece.name))
            };
            part.component.component.as_deref() == Some(CARD)
                || (named.is_some() && part.fields.as_ref().is_some_and(shows))
        };
        let mut placed = Vec::new();
        for (index, mut part) in parts.into_iter().enumerate() {
            let section = match (index, says_name(&part)) {
                (0, true) => SECTION_FIRST,
                (0, false) => SECTION_HEADED,
                _ => SECTION_NEXT,
            };
            let props = &mut part.component.props;
            props.insert(SECTION.to_owned(), json!(section));
            if let (SECTION_HEADED, Some(piece)) = (section, named) {
                props.insert(SECTION_TITLE.to_owned(), json!(piece.name));
            }
            placed.push(self.place(&part.name, part.component, part.region));
        }
        let first = placed.remove(0);
        Some(Node {
            layout: share(first, placed, Direction::Vertical),
            title: kind.called(),
            list: false,
        })
    }

    /// A form of the picked item's `fields`, edited in place, with the
    /// `buttons` of the agents that make them; every field when it is told
    /// none.
    fn form(view: &str, selection: &str, item: &Binding, group: Group) -> Part {
        let Group {
            fields,
            buttons,
            shown,
        } = group;
        let named = (!fields.is_empty()).then(|| json!(fields));
        let mut props = Map::new();
        props.extend(named.clone().map(|fields| ("fields".to_owned(), fields)));
        if !shown.is_empty() {
            props.insert(FIELDS_SHOWN.to_owned(), Value::Object(shown));
        }
        let mut controllers = vec![pack("ctl.field_edit", [("fields", named)])];
        controllers.extend(buttons);
        Part {
            component: ComponentInstance {
                slot: None,
                component: Some(view.to_owned()),
                bind: Some(item.clone()),
                props,
                controllers,
            },
            name: format!("{selection}_form"),
            fields: Some(fields),
            region: None,
        }
    }

    /// The selection that holds the part of `piece` a person drags out on
    /// `surface`, when the piece has that tool ([`tools`]): named after the
    /// piece, and kept from here on, to select in the slot the piece's
    /// part is placed in ([`Build::place`]). It says the shape of what
    /// its view selects (a rectangle, a stretch of time), so what the
    /// panel says with nothing dragged out is about the right thing.
    fn region(&mut self, selection: &str, piece: &Piece, surface: Surface) -> Option<String> {
        let tools = tools::attached(piece, surface.view);
        if !tools.contains(&tools::REGION_PACK) {
            return None;
        }
        let base = plain(&format!("{selection}_{}_part", piece.name));
        let name = unique(&base, |name| self.selections.contains_key(name));
        let view = self.catalog.component(surface.view);
        let decl = SelectionDecl {
            shape: view.and_then(|view| view.selectors.first().copied()),
            ..SelectionDecl::default()
        };
        self.selections.insert(name.clone(), decl);
        Some(name)
    }

    /// `piece` of the picked item on `surface`, under what the piece is
    /// called, with its tools: the `buttons` of the agents that make it
    /// and the selection its dragged out part is kept in, when it has one.
    fn surface(
        &self,
        surface: Surface,
        selection: &str,
        piece: &Piece,
        (buttons, region): (Vec<PackRef>, Option<String>),
    ) -> Part {
        let picked = ItemRef::Selection(selection.to_owned());
        let name = json!(piece.name);
        let mut bind = Binding::new(Source::Item(picked.clone()));
        let mut props = shown::options(piece, surface.view, &self.catalog);
        for (prop, value) in surface.defaults {
            props.entry((*prop).to_owned()).or_insert(json!(value));
        }
        let mut told = None;
        // What the piece is called stands over its surface, but for a
        // document, which says its field's name beside its tabs.
        let mut captioned = true;
        match surface.takes {
            Takes::File => bind.asset = Some(piece.name.clone()),
            Takes::NamedFile => {
                bind.asset = Some(piece.name.clone());
                let label = props.entry("label".to_owned());
                label.or_insert(json!(piece.label));
            }
            Takes::MapFile => {
                props.insert("part".to_owned(), name);
            }
            Takes::TextField => {
                props.insert("field".to_owned(), name.clone());
                told = Some(name);
                captioned = false;
            }
            Takes::DrawnText => {
                props.insert("field".to_owned(), name.clone());
                told = Some(name);
            }
        }
        if captioned {
            // A file told another name is called that.
            let said = props.get("label").cloned();
            let said = said.unwrap_or_else(|| json!(piece.label));
            props.insert(SECTION_LABEL.to_owned(), said);
        }
        // Its tools first: what a drag does is theirs before it pans.
        let tools = tools::attached(piece, surface.view);
        let into = region.as_ref().map(|name| json!(name));
        let tool = |id: &str| match id == tools::REGION_PACK {
            true => pack(id, [("into", into.clone())]),
            false => PackRef::new(id),
        };
        let mut controllers: Vec<PackRef> = tools.into_iter().map(tool).collect();
        controllers.extend(surface.packs.iter().map(|id| {
            // Only the pack that edits the text is told which it is.
            let field = told.clone().filter(|_| *id == TEXT_EDIT);
            pack(id, [("field", field)])
        }));
        controllers.extend(buttons);
        Part {
            component: ComponentInstance {
                slot: None,
                component: Some(surface.view.to_owned()),
                bind: Some(bind),
                props,
                controllers,
            },
            name: format!("{selection}_{}", piece.name),
            fields: None,
            region,
        }
    }

    /// `component` in a slot of its own named `name`: its place in a
    /// stack, with the weight its view wants. The selection `region`
    /// holds what is dragged out in it.
    fn place(
        &mut self,
        name: &str,
        mut component: ComponentInstance,
        region: Option<String>,
    ) -> (Layout, f64) {
        let slot = self.slot(name);
        if let Some(decl) = region.and_then(|region| self.selections.get_mut(&region)) {
            decl.of = Some(slot.clone());
        }
        let wants_room = component
            .component
            .as_deref()
            .and_then(|view| self.catalog.component(view))
            .is_some_and(|view| view.hints.prefers_main);
        let weight = match wants_room {
            true => MAIN_SHARE,
            false => 1.0,
        };
        component.slot = Some(slot.clone());
        self.components.push(component);
        (Layout::Single(slot), weight)
    }

    /// A button for each agent that makes `piece` of `kind`, working on
    /// the item `selection` holds; none for a button the panel has. It
    /// says what it does ([`make_label`]) and, on hover, the agent's name;
    /// where several agents make the piece, each says its name too. With
    /// a `region` (the selection a part of the piece is dragged out into),
    /// the agent is handed that part to work on.
    fn makers(
        &mut self,
        kind: &ArrangeKind,
        selection: &str,
        piece: &Piece,
        region: Option<&str>,
    ) -> Vec<PackRef> {
        let model = self.model;
        let makes = |agent: &&ArrangeAgent| {
            agent
                .makes
                .iter()
                .any(|(of, made)| *of == kind.id && *made == piece.name)
        };
        let slot = matches!(piece.data, DataType::File { .. }).then(|| json!(piece.name));
        let what = words(&piece.label);
        let does = make_label(piece);
        let several = model.agents.iter().filter(makes).count() > 1;
        let mut buttons = Vec::new();
        for agent in model.agents.iter().filter(makes) {
            if !self
                .buttons
                .insert(format!("make {} {} {}", agent.id, kind.id, piece.name))
            {
                continue;
            }
            let name = Some(agent.name.trim()).filter(|name| !name.is_empty());
            let label = match (several, name) {
                (true, Some(name)) => format!("{does} ({name})"),
                _ => does.clone(),
            };
            let prompt = format!("Make {{{{item.{}}}}}'s {what}.", called_by(kind));
            buttons.push(pack(
                "ctl.invoke",
                [
                    ("agent", Some(json!(agent.id))),
                    ("item", Some(json!(format!("${selection}")))),
                    ("slot", slot.clone()),
                    ("slice", region.map(|region| json!(format!("${region}")))),
                    ("prompt", Some(json!(prompt))),
                    ("label", Some(json!(label))),
                    ("tip", name.map(|name| json!(name))),
                ],
            ));
        }
        buttons
    }
}

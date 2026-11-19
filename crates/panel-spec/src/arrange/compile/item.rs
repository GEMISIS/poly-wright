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
//! which says what it does (`Generate picture`, `Write summary`) and, on
//! hover, who does it.

use serde_json::{Map, json};

use super::super::shown::{self, Draw, Surface, Takes};
use super::super::{Area, ArrangeAgent, ArrangeKind};
use super::{Build, ITEM_VIEWS, MAIN_SHARE, Node, called_by, named_by, pack, share, words};
use crate::binding::{Binding, ItemRef, Source};
use crate::catalog::{
    SECTION, SECTION_FIRST, SECTION_HEADED, SECTION_LABEL, SECTION_NEXT, SECTION_TITLE,
};
use crate::piece::{DataType, Piece};
use crate::pointer;
use crate::spec::{ComponentInstance, Direction, Layout, PackRef};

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
}

/// What the button of an agent that makes `piece` says: `Generate` what a
/// picture, sound, video or 3D model file is, `Write` a text, `Make`
/// anything else.
pub(in crate::arrange) fn make_label(piece: &Piece) -> String {
    let what = words(&piece.label);
    match &piece.data {
        DataType::File { accepts, .. } => {
            let family = shown::first_type(accepts).split('/').next();
            let made = GENERATED
                .iter()
                .find(|(known, _)| Some(*known) == family)
                .map(|(_, made)| *made);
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
            false => kind.pieces.iter().collect(),
        };
        if self.problems.len() > before {
            return None;
        }
        let form = form.unwrap_or(ITEM_VIEWS[0].1);
        let selection = self.selection(kind);
        let item = Binding::new(Source::Item(ItemRef::Selection(selection.clone())));
        let mut parts: Vec<Part> = Vec::new();
        let mut open: Option<(Vec<String>, Vec<PackRef>)> = None;
        for piece in shown {
            let buttons = self.makers(kind, &selection, piece);
            match shown::draw(piece, &self.catalog) {
                Draw::Form => {
                    let (fields, makers) = open.get_or_insert_with(Default::default);
                    fields.push(piece.name.clone());
                    makers.extend(buttons);
                }
                Draw::Surface(surface) => {
                    let group = open.take();
                    parts.extend(group.map(|group| Self::form(form, &selection, &item, group)));
                    parts.push(self.surface(surface, &selection, piece, buttons));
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
            placed.push(self.place(&part.name, part.component));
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
    fn form(
        view: &str,
        selection: &str,
        item: &Binding,
        (fields, buttons): (Vec<String>, Vec<PackRef>),
    ) -> Part {
        let named = (!fields.is_empty()).then(|| json!(fields));
        let mut props = Map::new();
        props.extend(named.clone().map(|fields| ("fields".to_owned(), fields)));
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
        }
    }

    /// `piece` of the picked item on `surface`, with the `buttons` of the
    /// agents that make it.
    fn surface(
        &self,
        surface: Surface,
        selection: &str,
        piece: &Piece,
        buttons: Vec<PackRef>,
    ) -> Part {
        let picked = ItemRef::Selection(selection.to_owned());
        let name = json!(piece.name);
        let mut bind = Binding::new(Source::Item(picked.clone()));
        let mut props = shown::options(piece, surface.view, &self.catalog);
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
            Takes::TextValue => {
                bind.source = Source::Field {
                    item: picked,
                    path: pointer::push("", &piece.name),
                };
            }
        }
        if captioned {
            // A file told another name is called that.
            let said = props.get("label").cloned();
            let said = said.unwrap_or_else(|| json!(piece.label));
            props.insert(SECTION_LABEL.to_owned(), said);
        }
        let mut controllers: Vec<PackRef> = surface
            .packs
            .iter()
            .map(|id| pack(id, [("field", told.clone())]))
            .collect();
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
        }
    }

    /// `component` in a slot of its own named `name`: its place in a
    /// stack, with the weight its view wants.
    fn place(&mut self, name: &str, mut component: ComponentInstance) -> (Layout, f64) {
        let slot = self.slot(name);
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
    /// where several agents make the piece, each says its name too.
    fn makers(&mut self, kind: &ArrangeKind, selection: &str, piece: &Piece) -> Vec<PackRef> {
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
                    ("prompt", Some(json!(prompt))),
                    ("label", Some(json!(label))),
                    ("tip", name.map(|name| json!(name))),
                ],
            ));
        }
        buttons
    }
}

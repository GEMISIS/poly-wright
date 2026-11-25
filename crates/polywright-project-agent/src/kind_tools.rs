//! set_kind: the Project Agent makes a kind, or changes the pieces of one
//! the project has.
//!
//! A kind is one list of pieces ([`polywright_core::kind::KindDef::pieces`]).
//! The tool adds a piece, puts one in place of another, takes one out or
//! orders them, and registers the kind as it then is: the same check and
//! the same History entry as any other change to a kind. A piece that
//! items hold something in is taken out only when the caller says the user
//! agreed.

use panel_spec::piece::{DataType, Piece, PieceSource, Shown};
use panel_spec::slice::{Mutation, Origin};
use polywright_backend::tools::{PieceArg, PieceType, SetKindArgs};
use polywright_context::store::Envelope;
use polywright_core::item::ItemRecord;
use polywright_core::kind::contracts::maps;
use polywright_core::kind::{DEFAULT_LAYOUT_FILE, KindCatalog, KindDef, KindId, Layout};

use crate::Service;
use crate::item_tools::project_agent;

impl Service {
    /// set_kind: make or change the kind `args` names, and say what its
    /// pieces now are, or why nothing changed.
    pub(crate) fn set_kind(&self, args: &SetKindArgs) -> Result<String, String> {
        let id = kind_id(args)?;
        let kinds = self
            .store
            .load_kinds()
            .map_err(|error| format!("PolyWright couldn't read this project's kinds: {error}"))?;
        let before = kinds.iter().find(|kind| kind.id == id).cloned();
        let held = match (args.remove.is_empty() || args.drop_values, &before) {
            (false, Some(_)) => self.held_values(&id, &args.remove)?,
            _ => Vec::new(),
        };
        if !held.is_empty() {
            return Err(format!(
                "Nothing was changed: {}. Taking a piece out loses what items hold in it. Ask \
                 the user, and call again with drop_values only when they agree.",
                held.join("; ")
            ));
        }
        let kind = planned(before.as_ref(), args)?;
        if before.as_ref() == Some(&kind) {
            return Ok(format!(
                "{} is already like that. {}",
                kind.name,
                pieces_line(&kind)
            ));
        }
        let mut would: Vec<KindDef> = kinds.iter().filter(|kept| kept.id != id).cloned().collect();
        would.push(kind.clone());
        let maps = new_maps_as_data(&kinds, &would);
        if !maps.is_empty() {
            return Err(format!("Nothing was changed: {}", maps.join(" ")));
        }
        let register = Mutation::RegisterType {
            kind: id.to_string(),
            definition: serde_json::to_value(&kind).unwrap_or_default(),
        };
        self.model()
            .apply(Envelope::new(register, project_agent(), Origin::System))
            .map_err(|refusal| format!("Nothing was changed: {}", refusal.panel_error().message))?;
        // Its panels follow: a new kind gets one of its own, and a changed
        // kind's are compiled again. Neither is in the way of the kind.
        let (verb, panels) = match before {
            Some(_) => ("Changed", self.rearrange(id.as_str())),
            None => {
                let made = match self.automatic_panel(id.as_str()) {
                    Ok(Some(panel)) => format!("It has a panel of its own, \"{panel}\"."),
                    Ok(None) => String::new(),
                    Err(why) => format!("It has no panel yet: {why}"),
                };
                ("Made", vec![made])
            }
        };
        let panels: String = panels
            .iter()
            .filter(|line| !line.is_empty())
            .map(|line| format!(" {line}"))
            .collect();
        Ok(format!(
            "{verb} the kind {}. {}{panels}",
            kind.name,
            pieces_line(&kind)
        ))
    }

    /// Which of `pieces` the kind `id`'s items hold something in, each as
    /// "3 frames hold a shot".
    fn held_values(&self, id: &KindId, pieces: &[String]) -> Result<Vec<String>, String> {
        let items = self
            .store
            .load_items(id)
            .map_err(|error| format!("PolyWright couldn't read the {id} items: {error}"))?;
        Ok(pieces
            .iter()
            .filter_map(|piece| {
                let count = items.iter().filter(|item| holds(item, piece)).count();
                match count {
                    0 => None,
                    1 => Some(format!("1 {id} item holds its {piece}")),
                    more => Some(format!("{more} {id} items hold their {piece}")),
                }
            })
            .collect())
    }
}

/// A line for each tile map `would` (the project's kinds as they would be)
/// keeps as free-form data that `had` (as they are) did not
/// ([`maps::kept_as_data`]): a kind being made or changed is sent back to
/// the contract its panel draws, and one the project already keeps that
/// way is left alone.
pub(crate) fn new_maps_as_data(had: &[KindDef], would: &[KindDef]) -> Vec<String> {
    let known = maps::kept_as_data(had);
    let mut lines = maps::kept_as_data(would);
    lines.retain(|line| !known.contains(line));
    lines
}

/// The id of the kind `args` names: one a project may have, never one of
/// PolyWright's own.
pub(crate) fn kind_id(args: &SetKindArgs) -> Result<KindId, String> {
    let id = KindId::new(&args.kind)?;
    match KindCatalog::is_core(id.as_str()) {
        true => Err(format!(
            "{} is one of PolyWright's own kinds, which a project can't change; pick another \
             id.",
            args.kind
        )),
        false => Ok(id),
    }
}

/// The kind `args` asks for: `before` with its pieces added, changed,
/// ordered and taken out, or a new kind when there is none. Nothing is
/// read or written; what its items hold is the caller's to ask.
pub(crate) fn planned(before: Option<&KindDef>, args: &SetKindArgs) -> Result<KindDef, String> {
    let id = kind_id(args)?;
    let mut kind = match (before, &args.name) {
        (Some(kind), _) => kind.clone(),
        (None, Some(name)) => KindDef::new(id.clone(), name),
        (None, None) => {
            return Err(format!(
                "There is no kind {:?} yet: give a new kind its name.",
                args.kind
            ));
        }
    };
    if let Some(name) = &args.name {
        name.clone_into(&mut kind.name);
    }
    if let Some(description) = &args.description {
        description.clone_into(&mut kind.description);
    }
    let was: Vec<String> = kind.pieces().into_iter().map(|piece| piece.name).collect();
    for name in &args.remove {
        kind = kind.without_piece(name)?;
    }
    for arg in &args.pieces {
        let mut piece = piece_of(arg);
        if let Some(kept) = kind.piece(&arg.name) {
            piece.hint = piece.hint.or(kept.hint);
            // The component it had is kept while it still shows what
            // the piece now holds.
            piece.shown = piece.shown.or(kept
                .shown
                .filter(|shown| panel_spec::arrange::check(&piece.data, shown).is_ok()));
        }
        if let Some(shown) = &piece.shown {
            panel_spec::arrange::check(&piece.data, shown)
                .map_err(|why| format!("Nothing was changed: {}'s component: {why}", arg.name))?;
        }
        kind = kind.with_piece(&piece)?;
    }
    // Pieces stay where they were put: the ones the kind had, then the
    // new ones as given, unless the call orders them itself.
    let mut order = args.order.clone();
    if order.is_empty() && !args.pieces.is_empty() {
        order = was
            .into_iter()
            .filter(|name| !args.remove.contains(name))
            .collect();
        for arg in &args.pieces {
            if !order.contains(&arg.name) {
                order.push(arg.name.clone());
            }
        }
    }
    if !order.is_empty() {
        kind = kind.with_order(&order)?;
    }
    match (&args.folder, &mut kind.layout, kind.parts.is_empty()) {
        (Some(folder), Some(layout), _) => folder.clone_into(&mut layout.folder),
        (Some(folder), None, _) => kind.layout = Some(Layout::new(folder, DEFAULT_LAYOUT_FILE)),
        (None, None, false) => {
            kind.layout = Some(Layout::new(id.as_str(), DEFAULT_LAYOUT_FILE));
        }
        _ => {}
    }
    Ok(kind)
}

/// Whether `item` holds something in its piece `name`: a field that isn't
/// null, a link, or a file.
fn holds(item: &ItemRecord, name: &str) -> bool {
    item.fields.get(name).is_some_and(|value| !value.is_null())
        || item.refs.iter().any(|link| link.name == name)
        || item.parts.iter().any(|part| part.slot == name)
}

/// The mime pattern a file piece takes for `mime`, as `arg` gives it: a
/// picture, sound or clip a model makes (the piece names a contract) takes
/// its whole family, since each model picks its own format. Live, a level's
/// music was declared `audio/wav`, its composer's model made an MP3, and
/// the track was paid for and never kept.
fn taken(mime: &str, arg: &PieceArg) -> String {
    let family = mime
        .split_once('/')
        .map(|(family, _)| family)
        .filter(|family| ["image", "audio", "video"].contains(family));
    match (family, &arg.contract) {
        (Some(family), Some(_)) => format!("{family}/*"),
        _ => mime.to_owned(),
    }
}

/// The piece a tool call describes.
fn piece_of(arg: &PieceArg) -> Piece {
    let data = match arg.holds {
        PieceType::ShortText => DataType::ShortText,
        PieceType::LongText => DataType::LongText,
        PieceType::Number => DataType::Number { whole: false },
        PieceType::WholeNumber => DataType::Number { whole: true },
        PieceType::Toggle => DataType::Toggle,
        PieceType::Choice => DataType::Choice {
            values: arg.options.clone(),
        },
        PieceType::Tags => DataType::Tags {
            values: arg.options.clone(),
        },
        PieceType::List => DataType::TextList,
        PieceType::Rows => DataType::Rows,
        PieceType::Data => DataType::Data,
        PieceType::Date => DataType::Date { time: false },
        PieceType::DateTime => DataType::Date { time: true },
        PieceType::Color => DataType::Color,
        PieceType::Url => DataType::Url,
        PieceType::Link => DataType::Link {
            kind: arg.kind.clone(),
            many: arg.many,
        },
        PieceType::File => DataType::File {
            accepts: match arg.accepts.is_empty() {
                true => vec!["*/*".to_owned()],
                false => arg.accepts.iter().map(|mime| taken(mime, arg)).collect(),
            },
            many: arg.many,
            contract: arg.contract.clone(),
            spec: arg.spec.clone(),
        },
    };
    let mut piece = Piece::new(&arg.name, data, PieceSource::Field);
    if let Some(label) = &arg.label {
        label.clone_into(&mut piece.label);
    }
    if let Some(description) = &arg.description {
        description.clone_into(&mut piece.description);
    }
    piece.hint.clone_from(&arg.hint);
    piece.shown = arg.component.as_ref().map(|component| Shown {
        component: component.clone(),
        options: arg.component_options.clone(),
    });
    piece
}

/// The kind's pieces in a line: "Its pieces: name (short text), image
/// (image file)."
fn pieces_line(kind: &KindDef) -> String {
    let pieces: Vec<String> = kind
        .pieces()
        .iter()
        .map(|piece| match &piece.shown {
            Some(shown) => format!(
                "{} ({}, shown as {})",
                piece.name,
                piece.data.said(),
                shown.component
            ),
            None => format!("{} ({})", piece.name, piece.data.said()),
        })
        .collect();
    match pieces.is_empty() {
        true => "It has no pieces yet.".to_owned(),
        false => format!("Its pieces: {}.", pieces.join(", ")),
    }
}

#[cfg(test)]
mod tests;

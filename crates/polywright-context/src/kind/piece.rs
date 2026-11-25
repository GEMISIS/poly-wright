//! A kind as one ordered list of pieces ([`panel_spec::piece`]), and the
//! kind with a piece added, changed, moved or taken out.
//!
//! A kind keeps its fields, its links and its file slots apart. Whoever
//! shapes a project (a person, the Project Agent) works with one list:
//! [`KindDef::pieces`] reads it, and [`KindDef::with_piece`],
//! [`KindDef::without_piece`], [`KindDef::with_note`] and
//! [`KindDef::with_order`] each give the kind as it would be, for
//! [`panel_spec::slice::Mutation::RegisterType`] to check and keep. Nothing
//! here writes, and none of it looks at the kind's items: whether a piece
//! that is taken out holds anything is the caller's to ask.

use panel_spec::contract::{self, ContractRef};
use panel_spec::piece::{self, DataType, Note, Piece, PieceSource};
use serde_json::{Map, Value, json};

use super::{KindDef, KindId, PartSlot, RefDef};

impl KindDef {
    /// Its pieces, in the order they are shown: the ones its fields schema
    /// lists first (`x-order`, which may name links and file slots too),
    /// then its other fields, its links and its file slots.
    pub fn pieces(&self) -> Vec<Piece> {
        let schema = self.fields.as_ref();
        let notes = piece::notes(schema);
        let mut all = piece::field_pieces(schema);
        all.extend(self.refs.iter().map(|link| {
            let data = DataType::Link {
                kind: link.kind.as_ref().map(ToString::to_string),
                many: link.many,
            };
            Piece::new(&link.name, data, PieceSource::Link)
                .described(&link.description)
                .noted(notes.get(&link.name))
        }));
        all.extend(self.parts.iter().map(|slot| {
            let data = DataType::File {
                accepts: slot.accepts.clone(),
                many: slot.many,
                contract: slot.contract.as_ref().map(ToString::to_string),
                spec: slot.spec.clone(),
            };
            Piece::new(&slot.name, data, PieceSource::Part)
                .described(&slot.description)
                .noted(notes.get(&slot.name))
        }));
        let mut ordered = Vec::with_capacity(all.len());
        for name in piece::listed_order(schema) {
            if let Some(at) = all.iter().position(|piece| piece.name == name) {
                ordered.push(all.remove(at));
            }
        }
        ordered.extend(all);
        ordered
    }

    /// Its piece named `name`.
    pub fn piece(&self, name: &str) -> Option<Piece> {
        self.pieces().into_iter().find(|piece| piece.name == name)
    }

    /// The kind with `new` among its pieces: added, or in place of the
    /// piece of that name when that one is kept in the same place (a field
    /// for a field). Where it is kept follows from its data: a file in a
    /// slot, a link among the links, anything else in a field.
    pub fn with_piece(&self, new: &Piece) -> Result<Self, String> {
        check_name(&new.name)?;
        let before = self.piece(&new.name);
        if let Some(held) = &before
            && held.source != source_of(&new.data)
        {
            return Err(format!(
                "{} already has a piece named {:?} that holds a {}; take that one out first, or \
                 pick another name",
                self.name,
                new.name,
                held.data.said()
            ));
        }
        let mut kind = self.clone();
        match &new.data {
            DataType::File {
                accepts,
                many,
                contract,
                spec,
            } => {
                let contract = contract.as_deref().map(ContractRef::parse).transpose()?;
                let held = kind.parts.iter().position(|slot| slot.name == new.name);
                let slot = PartSlot {
                    name: new.name.clone(),
                    accepts: accepts.clone(),
                    many: *many,
                    description: new.description.clone(),
                    purpose: held.and_then(|at| kind.parts[at].purpose.clone()),
                    contract,
                    // Kept in the one form its contract's schema takes,
                    // however it was written (a map's entities as bare
                    // names).
                    spec: match (spec.is_empty(), held, contract) {
                        (true, Some(at), _) => kind.parts[at].spec.clone(),
                        (_, _, Some(named)) => contract::tidied(named.contract, spec),
                        _ => spec.clone(),
                    },
                };
                match held {
                    Some(at) => kind.parts[at] = slot,
                    None => kind.parts.push(slot),
                }
            }
            DataType::Link { kind: to, many } => {
                let to = to.as_deref().map(KindId::new).transpose()?;
                let held = kind.refs.iter().position(|link| link.name == new.name);
                let link = RefDef {
                    name: new.name.clone(),
                    kind: to,
                    many: *many,
                    description: new.description.clone(),
                    filter: held
                        .map(|at| kind.refs[at].filter.clone())
                        .unwrap_or_default(),
                };
                match held {
                    Some(at) => kind.refs[at] = link,
                    None => kind.refs.push(link),
                }
            }
            data => {
                let mut property = property_of(data);
                if new.label != panel_spec::schema::humanize(&new.name) {
                    property.insert("title".to_owned(), Value::String(new.label.clone()));
                }
                if !new.description.is_empty() {
                    property.insert(
                        "description".to_owned(),
                        Value::String(new.description.clone()),
                    );
                }
                in_properties(&mut kind, |properties| {
                    properties.insert(new.name.clone(), Value::Object(property));
                });
            }
        }
        if before.is_none() {
            in_schema(&mut kind, |schema| {
                if let Some(Value::Array(order)) = schema.get_mut("x-order") {
                    order.push(Value::String(new.name.clone()));
                }
            });
        }
        let note = Note {
            hint: new.hint.clone(),
            shown: new.shown.clone(),
        };
        Ok(kind.noted(&new.name, &note))
    }

    /// The kind without its piece `name`.
    pub fn without_piece(&self, name: &str) -> Result<Self, String> {
        let held = self.held(name)?;
        let mut kind = self.clone();
        match held.source {
            PieceSource::Part => {
                kind.parts.retain(|slot| slot.name != name);
                if let Some(layout) = &mut kind.layout {
                    layout.parts.remove(name);
                }
            }
            PieceSource::Link => kind.refs.retain(|link| link.name != name),
            PieceSource::Field => in_properties(&mut kind, |properties| {
                properties.remove(name);
            }),
        }
        kind.identity.retain(|field| field != name);
        in_schema(&mut kind, |schema| {
            for list in ["required", "x-order"] {
                if let Some(Value::Array(names)) = schema.get_mut(list) {
                    names.retain(|listed| listed.as_str() != Some(name));
                }
            }
        });
        Ok(kind.noted(name, &Note::default()))
    }

    /// The kind with `note` kept for its piece `name`: its hint and the
    /// component that shows it.
    pub fn with_note(&self, name: &str, note: &Note) -> Result<Self, String> {
        self.held(name)?;
        Ok(self.clone().noted(name, note))
    }

    /// The kind with its pieces shown in the order `names` gives; a piece
    /// they leave out follows, where it was.
    pub fn with_order(&self, names: &[String]) -> Result<Self, String> {
        for name in names {
            self.held(name)?;
        }
        let mut kind = self.clone();
        in_schema(&mut kind, |schema| {
            schema.insert("x-order".to_owned(), json!(names));
        });
        Ok(kind)
    }

    /// Its piece `name`, or why there is none: the pieces it has.
    fn held(&self, name: &str) -> Result<Piece, String> {
        self.piece(name).ok_or_else(|| {
            let have: Vec<String> = self.pieces().into_iter().map(|piece| piece.name).collect();
            match have.is_empty() {
                true => format!("{} has no pieces yet", self.name),
                false => format!(
                    "{} has no piece named {name:?}; it has {}",
                    self.name,
                    have.join(", ")
                ),
            }
        })
    }

    /// The kind keeping `note` for the piece `name`.
    fn noted(mut self, name: &str, note: &Note) -> Self {
        in_schema(&mut self, |schema| piece::set_note(schema, name, note));
        self
    }
}

/// Where a piece holding `data` is kept.
fn source_of(data: &DataType) -> PieceSource {
    match data {
        DataType::File { .. } => PieceSource::Part,
        DataType::Link { .. } => PieceSource::Link,
        _ => PieceSource::Field,
    }
}

/// Whether `name` can name a piece: lowercase letters, digits and `_`,
/// starting with a letter.
fn check_name(name: &str) -> Result<(), String> {
    let starts = name.starts_with(|first: char| first.is_ascii_lowercase());
    let rest = name
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    match starts && rest {
        true => Ok(()),
        false => Err(format!(
            "a piece's name is lowercase letters, digits and _, starting with a letter, such as \
             shot_notes; {name:?} is not"
        )),
    }
}

/// The schema property that holds `data` in a field.
fn property_of(data: &DataType) -> Map<String, Value> {
    let property = match data {
        DataType::LongText => json!({"type": "string", "format": "textarea"}),
        DataType::Number { whole: true } => json!({"type": "integer"}),
        DataType::Number { whole: false } => json!({"type": "number"}),
        DataType::Toggle => json!({"type": "boolean"}),
        DataType::Choice { values } => json!({"type": "string", "enum": values}),
        DataType::Tags { values } => {
            json!({"type": "array", "items": {"type": "string", "enum": values}})
        }
        DataType::TextList => json!({"type": "array", "items": {"type": "string"}}),
        DataType::Rows => json!({"type": "array", "items": {"type": "object"}}),
        DataType::Data => json!({"type": "object"}),
        DataType::Date { .. } | DataType::Color | DataType::Url => {
            json!({"type": "string", "format": piece::format_of(data)})
        }
        _ => json!({"type": "string"}),
    };
    property.as_object().cloned().unwrap_or_default()
}

/// Change the kind's fields schema as an object: `change` gets the one it
/// has, or a new one. A schema left as it would be made for nothing (no
/// fields, no annotation) is not kept on a kind that had none.
fn in_schema(kind: &mut KindDef, change: impl FnOnce(&mut Map<String, Value>)) {
    let had = kind.fields.is_some();
    let mut schema = match kind.fields.take() {
        Some(Value::Object(schema)) => schema,
        _ => Map::new(),
    };
    schema
        .entry("type")
        .or_insert_with(|| Value::String("object".to_owned()));
    change(&mut schema);
    if had || schema.len() > 1 {
        kind.fields = Some(Value::Object(schema));
    }
}

/// Change the kind's fields schema's properties, made when it has none.
fn in_properties(kind: &mut KindDef, change: impl FnOnce(&mut Map<String, Value>)) {
    in_schema(kind, |schema| {
        let mut properties = match schema.remove("properties") {
            Some(Value::Object(properties)) => properties,
            _ => Map::new(),
        };
        change(&mut properties);
        schema.insert("properties".to_owned(), Value::Object(properties));
    });
}

#[cfg(test)]
mod tests;

//! The ways to show many items that need a piece of a particular shape:
//! a board, whose columns are the values of a choice piece, and a chart,
//! which plots number pieces.
//!
//! Each says what is wrong in the arrangement's words when the kind has
//! no piece that fits, with the pieces that would.

use serde_json::{Map, Value, json};

use super::{Area, ArrangeKind, either, is_short, listed, named_by};
use crate::arrange::CHART_KINDS;
use crate::piece::{DataType, Piece, PieceSource};

/// The number piece a kind's items are kept in order by, when it has one.
const ORDER: &str = "order";

/// The most pieces a board's card shows under what names its item.
const CARD_PIECES: usize = 2;

/// Whether `piece` is one of its kind's fields holding one of a fixed set
/// of values.
fn is_choice(piece: &&Piece) -> bool {
    piece.source == PieceSource::Field && matches!(piece.data, DataType::Choice { .. })
}

/// The choice piece a board of `kind`'s items has its columns by: the one
/// `by` names, or the kind's only one when it names none. Else what is
/// wrong, with the kind's choice pieces.
pub(super) fn board_by<'a>(kind: &'a ArrangeKind, by: Option<&str>) -> Result<&'a Piece, String> {
    let choices: Vec<&Piece> = kind.pieces.iter().filter(is_choice).collect();
    let names: Vec<&str> = choices.iter().map(|piece| piece.name.as_str()).collect();
    let id = &kind.id;
    let there_are = format!(
        "`{id}`'s choice pieces are {}",
        listed(
            &names,
            "none: give it one (a status, a stage), or show it `as: table`"
        )
    );
    match (by, choices.as_slice()) {
        (Some(by), _) => match (
            choices.iter().find(|piece| piece.name == by),
            kind.piece(by),
        ) {
            (Some(piece), _) => Ok(piece),
            (None, Some(other)) => Err(format!(
                "`by: {by}` is a {}, and a board's columns are the values of a choice piece; \
                 {there_are}",
                other.data.said()
            )),
            (None, None) => Err(format!("`{id}` has no piece `{by}`; {there_are}")),
        },
        (None, [only]) => Ok(only),
        (None, _) => Err(format!(
            "`as: board` needs `by:` naming the choice piece its columns are the values of; \
             {there_are}"
        )),
    }
}

/// The props of a board of `kind`'s items in columns by the piece `by`:
/// what each card is called, the pieces under it (`shown`'s first short
/// ones, or the kind's when it shows none) and the piece the cards of a
/// column are ordered by, when the kind has one.
pub(super) fn board_props(kind: &ArrangeKind, by: &Piece, shown: &[&Piece]) -> Map<String, Value> {
    let names = named_by(kind);
    let on_card = |piece: &&Piece| {
        piece.source == PieceSource::Field
            && is_short(piece)
            && piece.tunes.is_none()
            && piece.name != by.name
            && names.is_none_or(|names| names.name != piece.name)
    };
    let told = shown.iter().copied().filter(on_card);
    let own = kind
        .pieces
        .iter()
        .filter(on_card)
        .filter(|piece| piece.name != ORDER);
    let fields: Vec<&str> = match shown.is_empty() {
        true => own.take(CARD_PIECES).map(|p| p.name.as_str()).collect(),
        false => told.take(CARD_PIECES).map(|p| p.name.as_str()).collect(),
    };
    let ordered = kind.piece(ORDER).filter(|piece| {
        matches!(
            (piece.source, &piece.data),
            (PieceSource::Field, DataType::Number { .. })
        )
    });
    let mut props = Map::new();
    props.insert("by".to_owned(), json!(by.name));
    props.extend(names.map(|piece| ("caption".to_owned(), json!(piece.name))));
    if !fields.is_empty() {
        props.insert("fields".to_owned(), json!(fields));
    }
    props.extend(ordered.map(|piece| ("order".to_owned(), json!(piece.name))));
    props
}

/// Whether `piece` is one of its kind's fields holding a number.
fn is_number(piece: &&Piece) -> bool {
    matches!(
        (piece.source, &piece.data),
        (PieceSource::Field, DataType::Number { .. })
    )
}

/// Whether `piece` can label a chart's x axis: one of its kind's fields,
/// short enough to say under a mark.
fn is_label(piece: &&Piece) -> bool {
    piece.source == PieceSource::Field && is_short(piece)
}

/// The props of a chart of `kind`'s items as `area` asks: how it is drawn
/// (`kind`), the piece along its x axis (`x`, or what names the kind's
/// items) and the number pieces plotted (`y`, or the kind's first number
/// piece that is not its x). Else everything that is wrong, each with the
/// pieces that would do.
pub(super) fn chart_props(
    kind: &ArrangeKind,
    area: &Area,
) -> Result<Map<String, Value>, Vec<String>> {
    let id = &kind.id;
    let names = |fits: fn(&&Piece) -> bool| -> Vec<&str> {
        let fitting = kind.pieces.iter().filter(fits);
        fitting.map(|piece| piece.name.as_str()).collect()
    };
    let numbers = names(is_number);
    let numbers_are = format!(
        "`{id}`'s number pieces are {}",
        listed(&numbers, "none: give it one, or show it `as: table`")
    );
    let mut wrong = Vec::new();
    let mut props = Map::new();
    if let Some(way) = &area.kind {
        if CHART_KINDS.contains(&way.as_str()) {
            props.insert("kind".to_owned(), json!(way));
        } else {
            wrong.push(format!(
                "`kind: {way}` is not a way to draw a chart; use {}",
                either(&CHART_KINDS)
            ));
        }
    }
    let x = match &area.x {
        Some(x) => match (kind.piece(x).filter(is_label), kind.piece(x)) {
            (Some(piece), _) => Some(piece),
            (None, Some(other)) => {
                wrong.push(format!(
                    "`x: {x}` is a {}, and a chart's x axis is a short piece (a line of text, \
                     a number, a choice); `{id}` has {}",
                    other.data.said(),
                    listed(&names(is_label), "none")
                ));
                None
            }
            (None, None) => {
                wrong.push(format!(
                    "`{id}` has no piece `{x}` for a chart's x axis; its short pieces are {}",
                    listed(&names(is_label), "none")
                ));
                None
            }
        },
        None => named_by(kind),
    };
    let mut y = Vec::new();
    for name in area.y.iter().flatten() {
        match (kind.piece(name).filter(is_number), kind.piece(name)) {
            (Some(piece), _) => y.push(piece.name.as_str()),
            (None, Some(other)) => wrong.push(format!(
                "`y: {name}` is a {}, and a chart plots number pieces; {numbers_are}",
                other.data.said()
            )),
            (None, None) => wrong.push(format!("`{id}` has no piece `{name}`; {numbers_are}")),
        }
    }
    if area.y.as_ref().is_none_or(Vec::is_empty) {
        let first = numbers
            .iter()
            .find(|name| x.is_none_or(|x| x.name != **name));
        match first {
            Some(first) => y.push(*first),
            None => wrong.push(format!(
                "`as: chart` needs a number piece to plot (`y:`); {numbers_are}"
            )),
        }
    }
    if !wrong.is_empty() {
        return Err(wrong);
    }
    props.extend(x.map(|piece| ("x".to_owned(), json!(piece.name))));
    props.insert("y".to_owned(), json!(y));
    Ok(props)
}

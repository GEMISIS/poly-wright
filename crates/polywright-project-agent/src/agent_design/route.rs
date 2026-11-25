//! Which of the two creators sets an agent up: the rule, in one place.
//!
//! The agent maker hooks an agent up to one block. A run of such an agent
//! lands what its block hands back on one piece, through the landing every
//! piece gets ([`crate::run`]). So one block serves an agent exactly when
//! what it is asked to make is one piece that keeps a picture, a sound or a
//! clip, or a set a set block makes ([`crate::run::sets`]): an animated
//! sprite's frames, a part of several pictures, or a sound or clip longer
//! than one request, made in segments. That is read from the piece's own
//! contract, never from the request's words:
//!
//! | The piece the agent makes | Set up by |
//! |---|---|
//! | one picture (`image@1`, one file) | the agent maker, as a hookup |
//! | one sound or clip (`audio@1`, `video@1`) within one request's length | the agent maker, as a hookup |
//! | one file of pictures, sounds or clips alone, with no contract | the agent maker, as a hookup |
//! | a sheet of frames (`sprite_animation@1`) | the agent maker, as a hookup of `polywright-make-frames` |
//! | a sheet of tiles (`tile_sheet@1`), or many pictures (`image@1`, many files) | the agent maker, as a hookup of `polywright-make-pieces` |
//! | a sound or clip longer than one request makes, in at most ten segments | the agent maker, as a hookup of the long block for its purpose |
//! | any other piece that keeps many files | the agent creator, whole |
//! | a sound longer than one request whose purpose no long block makes, or that would take more than ten segments | the agent creator, whole |
//! | a file piece a field of its kind shares a name with | the agent creator, whole |
//! | a map, data, values, text, code or a 3D model | the agent creator, whole |
//! | no piece, or more than one | the agent creator, whole |
//!
//! An agent asked to only read, and one asked for under the id of an
//! agent saved with a graph of its own, go to the agent creator too: the
//! first hands back no file to land, and the second is a design of that
//! agent again, which is the creator's to make.
//!
//! [`Whole::why`] says which row held, so a block added for one of them
//! has one line here to change.

use panel_spec::piece::PieceSource;
use polywright_agents::blocks;
use polywright_backend::tools::CreateSpecialistArgs;
use polywright_core::capability::limits::{Ceiling, slot_purpose};
use polywright_core::kind::contracts::{MOST_SEGMENTS, segments_for};
use polywright_core::kind::{Contract, KindCatalog, KindDef, KindId, PartSlot};

/// The media families a block hands back a file of.
const MADE: [&str; 3] = ["image", "audio", "video"];

/// The piece an agent one block serves makes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Aim {
    /// The kind an item is picked from.
    pub(crate) kind: KindId,
    /// The file piece of it the block's file lands on.
    pub(crate) piece: String,
    /// The set block it must be, by id, when what it makes is a set
    /// ([`blocks::Workers`]); `None` when any block that hands back one
    /// file of its kind serves it.
    pub(crate) set: Option<&'static str>,
}

impl Aim {
    /// It as a hookup names it: `kind.piece`.
    pub(crate) fn said(&self) -> String {
        format!("{}.{}", self.kind, self.piece)
    }
}

/// Why no one block serves an agent, so the agent creator designs it
/// whole.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Whole {
    /// It was asked to only read: it hands back no file to land.
    ReadOnly,
    /// It names no piece it makes.
    NoPiece,
    /// It makes more than one piece: these.
    Several(Vec<String>),
    /// It names a kind or a piece the project doesn't have: this.
    Unknown(String),
    /// The piece keeps many files.
    ManyFiles(String),
    /// The piece holds to a contract no block makes, or, with none, takes
    /// files no block makes.
    Contract(String, Option<Contract>),
    /// The piece asks more seconds than one request makes, and no long
    /// block can make it in segments.
    Long(String, f64, f64),
    /// A field of the kind has the piece's name, so a hookup's `kind.piece`
    /// names the field, never the file.
    Shadowed(String),
    /// The id asked for is an agent's saved with a graph of its own.
    Saved(String),
}

impl Whole {
    /// Why, in a sentence.
    pub(crate) fn why(&self) -> String {
        match self {
            Self::ReadOnly => "it only reads, so it hands back no file to land".to_owned(),
            Self::NoPiece => "it names no file piece it makes".to_owned(),
            Self::Several(pieces) => format!(
                "it makes more than one piece ({}), and a block hands back one file",
                pieces.join(", ")
            ),
            Self::Unknown(named) => format!("it names {named}, which the project's kinds lack"),
            Self::ManyFiles(piece) => {
                format!("{piece} keeps many files, and a block hands back one")
            }
            Self::Contract(piece, Some(contract)) => {
                format!("{piece} is kept as {}, which no block makes", contract.id())
            }
            Self::Contract(piece, None) => {
                format!("{piece} takes files that are not one picture, sound or clip")
            }
            Self::Long(piece, seconds, limit) => format!(
                "{piece} asks {seconds} s and one request makes at most {limit} s, and no long \
                 block makes it in at most {MOST_SEGMENTS} segments for what it is for"
            ),
            Self::Shadowed(piece) => format!(
                "a field of its kind is also named as {piece}, so a hookup can't name the file"
            ),
            Self::Saved(id) => format!("\"{id}\" is an agent saved with a graph of its own"),
        }
    }
}

/// The media family every type `slot` takes is of, when it is one a block
/// hands back a file of.
fn family(slot: &PartSlot) -> Option<&'static str> {
    let of = |family: &&str| {
        let all = |pattern: &String| pattern.split('/').next() == Some(*family);
        !slot.accepts.is_empty() && slot.accepts.iter().all(all)
    };
    MADE.into_iter().find(of)
}

/// The piece the agent `args` asks for makes, when one block serves it;
/// else why none does ([`Whole`]). `id` is the id it was asked for under,
/// when it was; `graphs` the ids of the agents saved with a graph of their
/// own, and `ceilings` the most one request of the connected models makes.
pub(crate) fn route(
    (args, id): (&CreateSpecialistArgs, Option<&str>),
    catalog: &KindCatalog,
    ceilings: &[Ceiling],
    graphs: &[String],
) -> Result<Aim, Whole> {
    if args.read_only {
        return Err(Whole::ReadOnly);
    }
    if let Some(id) = id.filter(|id| graphs.iter().any(|saved| saved == id)) {
        return Err(Whole::Saved(id.to_owned()));
    }
    let mut made: Vec<(Aim, &PartSlot)> = Vec::new();
    for named in &args.produces {
        let kind = named.kind.as_str();
        let slot = named.slot.as_deref();
        let known = catalog.get(kind).is_some();
        if !known || slot.is_some_and(|slot| catalog.slot(kind, slot).is_none()) {
            return Err(Whole::Unknown(named.to_string()));
        }
        for slot in named.slots(catalog) {
            let aim = Aim {
                kind: named.kind.clone(),
                piece: slot.name.clone(),
                set: None,
            };
            if made.iter().all(|(known, _)| *known != aim) {
                made.push((aim, slot));
            }
        }
    }
    let (mut aim, slot) = match made.as_slice() {
        [] => return Err(Whole::NoPiece),
        [only] => only.clone(),
        several => {
            let pieces = several.iter().map(|(aim, _)| aim.said()).collect();
            return Err(Whole::Several(pieces));
        }
    };
    let piece = aim.said();
    let def = catalog
        .get(aim.kind.as_str())
        .expect("a kind it names is known");
    let field = def.piece(&slot.name).map(|piece| piece.source);
    if field != Some(PieceSource::Part) {
        return Err(Whole::Shadowed(piece));
    }
    let contract = slot.contract.map(|held| held.contract);
    aim.set = match (contract, slot.many) {
        (Some(Contract::Image), true) => Some(blocks::MAKE_PIECES_ID),
        (_, true) => return Err(Whole::ManyFiles(piece)),
        (Some(Contract::Image), false) => None,
        (Some(Contract::SpriteAnimation), _) => Some(blocks::MAKE_FRAMES_ID),
        (Some(Contract::TileSheet), _) => Some(blocks::MAKE_PIECES_ID),
        (Some(Contract::Audio | Contract::Video), _) => {
            let over = crate::segments::over_one_request(ceilings, def, slot);
            match over {
                Some((seconds, limit, _)) => match long_block(def, slot, (seconds, limit)) {
                    Some(long) => Some(long),
                    None => return Err(Whole::Long(piece, seconds, limit)),
                },
                None => None,
            }
        }
        (None, _) if family(slot).is_some() => None,
        (other, _) => return Err(Whole::Contract(piece, other)),
    };
    Ok(aim)
}

/// The long block that makes `slot` of `def` in segments, `seconds` long
/// where one request makes at most `limit`: the one for what it is for,
/// when there is one and the length takes no more segments than a part is
/// made in.
fn long_block(
    def: &KindDef,
    slot: &PartSlot,
    (seconds, limit): (f64, f64),
) -> Option<&'static str> {
    let family = family(slot)?;
    let purpose = slot_purpose(def, slot, &format!("{family}/*"));
    let long = match (family, purpose.as_deref()) {
        ("video", _) => blocks::MAKE_LONG_VIDEO_ID,
        ("audio", Some("music")) => blocks::MAKE_LONG_MUSIC_ID,
        ("audio", Some("speech")) => blocks::MAKE_LONG_SPEECH_ID,
        ("audio", Some("sound_effect")) => blocks::MAKE_LONG_SOUND_ID,
        _ => return None,
    };
    (segments_for(seconds, limit) <= MOST_SEGMENTS).then_some(long)
}

#[cfg(test)]
mod tests;

//! Which block serves an agent: the rule, in one place.
//!
//! Every project agent is a hookup of a block ([`polywright_core::hookup`]).
//! A run of one that makes a piece lands what its block hands back on that
//! piece, through the landing every piece gets ([`crate::run`]): a file the
//! block hands back, or for the text and data blocks the answer itself,
//! written where the piece keeps its file. So which block serves an agent
//! is read from the piece's own contract, never from the request's words:
//!
//! | The piece the agent makes | Its block |
//! |---|---|
//! | one picture (`image@1`, one file) | the picture block for what it is for |
//! | one sound or clip (`audio@1`, `video@1`) within one request's length | the block for what it is for |
//! | one file of pictures, sounds or clips alone, with no contract | the block for what it is for |
//! | a sheet of frames (`sprite_animation@1`) | `polywright-make-frames` |
//! | a sheet of tiles (`tile_sheet@1`), or many pictures (`image@1`, many files) | `polywright-make-pieces` |
//! | a sound or clip longer than one request makes, in at most ten segments | the long block for its purpose |
//! | text or code (`text@1`, `code@1`, or text files with no contract) | `polywright-make-text`, its answer landed |
//! | a map, values or data (`tile_map@1`, `values@1`, `data@1`, or JSON with no contract) | `polywright-make-data`, its answer landed |
//!
//! A file piece a field of its kind shares a name with is named with its
//! file mark (`tileset.tiles:file`), so it is served like any other.
//!
//! An agent that makes no piece works on the project as a whole
//! ([`Work`]): one asked to only read is a hookup of the text block, whose
//! answer goes to whoever asked; one that changes the project's files, of
//! the code block, whose changes land as the coder's do.
//!
//! Nothing else is served, and the ask is refused, saying why
//! ([`Whole::why`]): a 3D model, a piece of many files that are not
//! pictures, a sound longer than any long block makes, a kind or piece the
//! project lacks, or several pieces a blueprint of the agent's own can't
//! make ([`super::own::several`]).

use polywright_agents::blocks;
use polywright_backend::tools::CreateSpecialistArgs;
use polywright_core::capability::limits::{Ceiling, slot_purpose};
use polywright_core::hookup::PieceRef;
use polywright_core::kind::contracts::{MOST_SEGMENTS, segments_for};
use polywright_core::kind::{Contract, KindCatalog, KindDef, KindId, PartSlot};

use crate::hookup::check::written;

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
    /// The block whose answer is the piece, by id, when it is written whole
    /// as text ([`blocks::Block::writes_answer`]): it lands under the
    /// output name [`polywright_core::hookup::ANSWER`].
    pub(crate) writes: Option<&'static str>,
    /// Whether a field of its kind shares the piece's name, so a hookup
    /// names it with its file mark ([`polywright_core::hookup::FILE_MARK`]).
    pub(crate) file: bool,
}

impl Aim {
    /// It as a hookup names it: `kind.piece`, or `kind.piece:file` where a
    /// field shares its name.
    pub(crate) fn said(&self) -> String {
        self.piece_ref().to_string()
    }

    /// The piece it lands on, as a hookup's output names it.
    pub(crate) fn piece_ref(&self) -> PieceRef {
        PieceRef::own(&self.kind, &self.piece).as_file(self.file)
    }

    /// The block it must be, by id, when only one serves it: its set block,
    /// or the block whose answer it is.
    pub(crate) fn block(&self) -> Option<&'static str> {
        self.set.or(self.writes)
    }
}

/// Work on the project as a whole, by an agent that makes no piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Work {
    /// It reads the project and reports: a hookup of the text block,
    /// whose answer goes to whoever asked.
    Reads,
    /// It changes the project's files: a hookup of the code block, whose
    /// changes land as the coder's do.
    Edits,
}

impl Work {
    /// The block it is a hookup of, by id.
    pub(crate) fn block(self) -> &'static str {
        match self {
            Self::Reads => blocks::MAKE_TEXT_ID,
            Self::Edits => blocks::MAKE_CODE_ID,
        }
    }
}

/// What serves an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Routed {
    /// A block that makes the one piece it makes.
    Piece(Aim),
    /// A block that works on the project as a whole.
    Project(Work),
}

/// Why no block serves an agent, so it is refused.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Whole {
    /// It makes more than one piece: these.
    Several(Vec<String>),
    /// It names a kind or a piece the project doesn't have: this.
    Unknown(String),
    /// What it names to make keeps no file piece, only fields: these.
    Fields(String),
    /// The piece keeps many files.
    ManyFiles(String),
    /// The piece holds to a contract no block makes, or, with none, takes
    /// files no block makes.
    Contract(String, Option<Contract>),
    /// The piece asks more seconds than one request makes, and no long
    /// block can make it in segments.
    Long(String, f64, f64),
}

impl Whole {
    /// Why, in a sentence.
    pub(crate) fn why(&self) -> String {
        match self {
            Self::Several(pieces) => format!(
                "it makes more than one piece ({}), and no blueprint of its own can hand each \
                 to a block: set up one agent for each piece",
                pieces.join(", ")
            ),
            Self::Unknown(named) => format!("it names {named}, which the project's kinds lack"),
            Self::Fields(named) => format!(
                "it names {named} to make, which keeps no file piece to land on, only fields: \
                 the Project Agent sets an item's fields itself"
            ),
            Self::ManyFiles(piece) => {
                format!(
                    "{piece} keeps many files, and a block hands back one: only a part kept as \
                     image@1 is made as a set, a picture a piece"
                )
            }
            Self::Contract(piece, Some(contract)) => {
                format!("{piece} is kept as {}, which no block makes", contract.id())
            }
            Self::Contract(piece, None) => format!(
                "{piece} takes files that are not one picture, sound, clip, text or JSON file"
            ),
            Self::Long(piece, seconds, limit) => format!(
                "{piece} asks {seconds} s and one request makes at most {limit} s, and no long \
                 block makes it in at most {MOST_SEGMENTS} segments for what it is for"
            ),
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

/// The block whose answer a file kept as `contract` is: the text block's
/// for text and code, the data block's for a map, values and data.
fn writer(contract: Contract) -> &'static str {
    match contract {
        Contract::Text | Contract::Code => blocks::MAKE_TEXT_ID,
        _ => blocks::MAKE_DATA_ID,
    }
}

/// The block whose answer a file of `slot`, which names no contract, is:
/// the text block's when every type it takes is text, the data block's
/// when every one is JSON.
fn untyped_writer(slot: &PartSlot) -> Option<&'static str> {
    let every = |test: &dyn Fn(&str) -> bool| {
        !slot.accepts.is_empty() && slot.accepts.iter().all(|pattern| test(pattern))
    };
    let json = |pattern: &str| pattern == "application/json" || pattern.ends_with("+json");
    match (every(&|pattern| pattern.starts_with("text/")), every(&json)) {
        (true, _) => Some(blocks::MAKE_TEXT_ID),
        (_, true) => Some(blocks::MAKE_DATA_ID),
        _ => None,
    }
}

/// What serves the agent `args` asks for: the block that makes the one
/// piece it makes, or for one that makes none, the block for its work on
/// the project as a whole; else why nothing does ([`Whole`]). `ceilings`
/// are the most one request of the connected models makes.
pub(crate) fn route(
    args: &CreateSpecialistArgs,
    catalog: &KindCatalog,
    ceilings: &[Ceiling],
) -> Result<Routed, Whole> {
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
                writes: None,
                file: false,
            };
            if made.iter().all(|(known, _)| *known != aim) {
                made.push((aim, slot));
            }
        }
    }
    let (mut aim, slot) = match made.as_slice() {
        [] if args.produces.is_empty() => {
            let work = if args.read_only {
                Work::Reads
            } else {
                Work::Edits
            };
            return Ok(Routed::Project(work));
        }
        [] => {
            let named: Vec<String> = args.produces.iter().map(ToString::to_string).collect();
            return Err(Whole::Fields(named.join(", ")));
        }
        [only] => only.clone(),
        several => {
            let pieces = several.iter().map(|(aim, _)| aim.said()).collect();
            return Err(Whole::Several(pieces));
        }
    };
    let def = catalog
        .get(aim.kind.as_str())
        .expect("a kind it names is known");
    aim.file = crate::hookup::shadowed(def, &slot.name);
    let piece = aim.said();
    let contract = slot.contract.map(|held| held.contract);
    match (contract, slot.many) {
        (Some(Contract::Image), true) => aim.set = Some(blocks::MAKE_PIECES_ID),
        (_, true) => return Err(Whole::ManyFiles(piece)),
        (Some(Contract::Image), false) => {}
        (Some(Contract::SpriteAnimation), _) => aim.set = Some(blocks::MAKE_FRAMES_ID),
        (Some(Contract::TileSheet), _) => aim.set = Some(blocks::MAKE_PIECES_ID),
        (Some(timed @ (Contract::Audio | Contract::Video)), _) => {
            let over = crate::segments::over_one_request(ceilings, (def, slot), timed);
            if let Some((seconds, limit, _)) = over {
                match long_block(def, slot, (seconds, limit)) {
                    Some(long) => aim.set = Some(long),
                    None => return Err(Whole::Long(piece, seconds, limit)),
                }
            }
        }
        (Some(kept), _) if written(kept) => aim.writes = Some(writer(kept)),
        (None, _) if family(slot).is_some() => {}
        (None, _) if let Some(writes) = untyped_writer(slot) => aim.writes = Some(writes),
        (other, _) => return Err(Whole::Contract(piece, other)),
    }
    Ok(Routed::Piece(aim))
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

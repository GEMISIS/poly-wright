//! Parts by their contracts, over MCP: what a run is told of a part it
//! makes (`describe_part`), and the check a part's file passes before a
//! slot is pointed at it (`propose_set_asset`).
//!
//! A run that writes a level's map reads `describe_part` first: the map's
//! contract, its spec (its size, its entity kinds), its file's JSON Schema
//! and the tiles of the tile set it is drawn from, by name. When it points
//! the slot at the file it wrote, the file is measured and checked against
//! all of it ([`files::check_file`], the check landing and the gap review
//! make too); a file that breaks it, a picture of the wrong size or a
//! track of the wrong length as much as a map naming a tile its set lacks,
//! is refused with each problem (where, what was expected, what was there,
//! how to fix it), for the run to fix and propose again. A tile sheet is
//! never proposed whole: PolyWright packs it from its tiles, each drawn
//! alone, so pointing a sheet slot at a file is refused as landing refuses
//! a sheet handed back. A run holds a file it wrote to a part's contract
//! before it hands it back or judges it (`check_part`), by the same check,
//! so "I could not verify it" is never its finding.

use leviath_core::mime::MimeRegistry;
use panel_spec::contract::{Contract, ContractError, FileFacts, media};
use panel_spec::error::{ErrorCode, PanelError};
use polywright_context::Envelope;
use polywright_context::item::{ItemKey, ItemRecord, detect_mime};
use polywright_context::kind::project_registry;
use polywright_context::measure;
use polywright_context::stage::Staged;
use polywright_core::kind::animation::files as animation;
use polywright_core::kind::contracts::feeds::{self, Reader};
use polywright_core::kind::contracts::files;
use polywright_core::kind::{KindCatalog, PartSpec};
use serde_json::{Value, json};

use super::{Run, answered, args, failed, item_arg, string};
use crate::made_desk::{self, MADE_POLL};

/// `key`'s record as the run's staged proposals leave it (an item it
/// proposed, with its fields; a field it proposed changing, changed), as
/// landing will hold its files to it: the store's record with them
/// rehearsed on top ([`polywright_context::store::rehearsed_item`]), else
/// a new item of its kind with no fields.
pub(super) fn record_of(run: &Run, key: &str) -> Result<ItemRecord, PanelError> {
    let parsed = ItemKey::parse(key)
        .map_err(|message| PanelError::new(ErrorCode::BindingUnresolvable, message))?;
    let staged = staged(run)?;
    let files = run.desk.workspace.as_deref();
    let found = run.store.rehearsed_item(files, &staged, &parsed);
    let found = found.map_err(failed)?;
    Ok(found.unwrap_or_else(|| ItemRecord::new(parsed.kind, parsed.id)))
}

/// The run's staged proposals, in the order it made them.
pub(super) fn staged(run: &Run) -> Result<Vec<Envelope>, PanelError> {
    let entries = run.staged.entries().map_err(failed)?;
    let proposals = entries.into_iter().filter_map(|staged| match staged {
        Staged::Proposal { envelope, .. } => Some(*envelope),
        Staged::Record { .. } => None,
    });
    Ok(proposals.collect())
}

/// `key`'s item, as the store has it.
pub(super) fn lookup(run: &Run, key: &ItemKey) -> Option<ItemRecord> {
    run.store.backend().load_item(key).ok().flatten()
}

/// `errors` as one refusal: every problem on a line, the first's expected
/// and actual, and each fix as a suggestion.
fn refusal(what: &str, errors: &[ContractError]) -> PanelError {
    let mut error = PanelError::new(
        ErrorCode::SchemaViolation,
        format!("{what}:\n{}", panel_spec::contract::lines(errors)),
    );
    error.expected = errors.first().map(|first| first.expected.clone());
    error.actual = errors.first().map(|first| first.actual.clone());
    error.suggestions = errors
        .iter()
        .filter(|e| !e.fix.is_empty())
        .map(|e| e.fix.clone())
        .collect();
    error
}

/// describe_part: the contract `item`'s part `slot` holds to, its spec,
/// its file's schema and, for a map, its tile set's tiles.
pub(super) fn describe_part(run: &Run, args: &Value) -> Result<Value, PanelError> {
    let key = item_arg(args)?;
    let slot = string(args, "slot")?;
    let catalog = run.store.catalog().map_err(failed)?;
    let record = record_of(run, &key)?;
    match files::part_context(&catalog, &record, &slot, &|key| lookup(run, key)) {
        Some(Ok(context)) => Ok(answered(context)),
        Some(Err(errors)) => Err(refusal(
            &format!("{key}'s {slot} spec isn't complete, so it can't be made yet"),
            &errors,
        )),
        None => Err(PanelError::new(
            ErrorCode::BindingUnresolvable,
            format!("{key} has no part {slot:?} that names a contract"),
        )),
    }
}

/// check_made: the file `made` the run's own media stage made, measured
/// and held to the contract of `item`'s part `slot`, as landing will hold
/// it: what it is, every problem, and what can't be measured (a loop is
/// heard, not measured). The file comes through the run's made desk
/// ([`made_desk::ask`]), within `wait`.
pub(super) fn check_made(
    run: &Run,
    args: &Value,
    wait: std::time::Duration,
) -> Result<Value, PanelError> {
    let args::CheckMade { made, item, slot } = args::parse(args)?;
    let catalog = run.store.catalog().map_err(failed)?;
    let record = record_of(run, &item)?;
    let spec = contracted(&catalog, &record, (&item, &slot))?;
    let bytes = made_desk::ask(run.staged.dir(), &made, wait, MADE_POLL)
        .map_err(|why| PanelError::new(ErrorCode::AssetUnavailable, why))?;
    let mime = detect_mime(&bytes, &made, &registry(run));
    let load = |key: &ItemKey| lookup(run, key);
    // What the file is, whether or not it holds: the agent sees the length
    // it made beside the length asked for.
    let facts = measure::facts(bytes.as_slice(), mime.as_str()).ok();
    // A picture is held as landing keeps it, cut out and scaled to its
    // part's size first, so the size its model drew it at is never what
    // fails it. Live, a storyboard picture of 1360x768 was refused three
    // times over for a 1280x720 part it would have landed in.
    let rules = spec.picture_rules().filter(|_| mime.kind() == "image");
    let landed = rules.map(|rules| crate::outputs::as_landed(&bytes, &rules, &mime));
    let fits = landed.as_ref().map(|landed| match landed {
        Ok(_) => format!(
            "It was made as {}. PolyWright has fitted it to its part's size, exactly as it \
             does when the picture lands: `is`, `holds` and `errors` are of that fitted \
             picture, so the size it was made at is not a finding and needs no retry.",
            facts.as_ref().map(FileFacts::describe).unwrap_or_default()
        ),
        Err(why) => why.clone(),
    });
    let unfit = matches!(landed, Some(Err(_)));
    let (bytes, mime) = match landed {
        Some(Ok(kept)) => kept,
        _ => (bytes, mime),
    };
    let facts = match unfit {
        true => facts,
        false => measure::facts(bytes.as_slice(), mime.as_str()).ok(),
    };
    let file = (bytes.as_slice(), mime.as_str());
    let errors = match files::check_file(&catalog, &record, &slot, file, None, &load) {
        Some(Err(errors)) => errors,
        _ => Vec::new(),
    };
    let looping = spec.contract.contract == Contract::Audio && spec.spec["loop"] == true;
    let unmeasured = looping.then(|| {
        json!({"loop": format!(
            "not measured: the spec says it loops, and whether its end meets its start is \
             heard, not measured; listen, and if it doesn't, report this finding: {}",
            serde_json::to_string(&media::not_a_loop()).expect("an error is JSON")
        )})
    });
    // Who sets each value it is held to, never how: the value is not the
    // run's to change.
    let set_by = feeds::told_of(&catalog, &record, &slot, &errors, Reader::Run);
    Ok(answered(json!({
        "made": made,
        "contract": spec.contract.to_string(),
        "mime": mime.as_str(),
        "is": facts.as_ref().map(FileFacts::describe),
        "fits": fits,
        "holds": errors.is_empty() && !unfit,
        "errors": errors,
        "set_by": set_by,
        "unmeasured": unmeasured,
    })))
}

/// The contract and spec `record`'s part `slot` holds to (`item` names
/// the record), or why nothing can be held to it: the part names no
/// contract, or its spec isn't complete.
fn contracted(
    catalog: &KindCatalog,
    record: &ItemRecord,
    (item, slot): (&str, &str),
) -> Result<PartSpec, PanelError> {
    let spec = catalog
        .part_spec(record.kind.as_str(), slot, &record.fields)
        .ok_or_else(|| {
            PanelError::new(
                ErrorCode::BindingUnresolvable,
                format!("{item} has no part {slot:?} that names a contract"),
            )
        })?;
    spec.map_err(|errors| {
        refusal(
            &format!("{item}'s {slot} spec isn't complete, so nothing can be held to it"),
            &errors,
        )
    })
}

/// What `check_part` says is wrong with a file that holds to its contract
/// and lacks what its spec asks of a part made now.
pub(super) const LACKS: &str = "the file holds to its contract, but not yet to what its spec asks \
    of a part made now; fix each of these before handing it back";

/// check_part: the file the run wrote at `path` in its copy of the
/// project, measured and held to the contract of `item`'s part `slot`, as
/// the run's proposals leave the item ([`record_of`]), by the one check a
/// proposal makes and landing makes too ([`held`]): what it is, the spec
/// it was held to, whether it holds, what is wrong and each problem with
/// how to fix it. It reads only inside the run's copy ([`in_copy`]).
/// Landing still makes its own check.
pub(super) fn check_part(run: &Run, args: &Value) -> Result<Value, PanelError> {
    let args::CheckPart { path, item, slot } = args::parse(args)?;
    let catalog = run.store.catalog().map_err(failed)?;
    let record = record_of(run, &item)?;
    let spec = contracted(&catalog, &record, (&item, &slot))?;
    let bytes = in_copy(run, &path)?;
    let mime = mime_of(run, &path, &bytes);
    let facts = measure::facts(bytes.as_slice(), mime.as_str()).ok();
    let held = held(run, (&catalog, &record), (&item, &slot), (&path, &bytes));
    // A file that holds is held to what its spec asks of a part made now
    // too, as landing will ([`files::review_made`]): a map too empty, or a
    // marker in the ground, is said while the run can still put it right.
    let lacks = |facts: &FileFacts| {
        files::review_made(&catalog, &record, &slot, facts, &|key| lookup(run, key)).lacks
    };
    let (problem, errors) = match held {
        Ok(()) => match facts.as_ref().map(lacks).filter(|lacks| !lacks.is_empty()) {
            Some(lacks) => (Some(LACKS.to_owned()), lacks),
            None => (None, Vec::new()),
        },
        Err(broken) => (Some(broken.what), broken.errors),
    };
    // Who sets each value it is held to, never how: the value is not the
    // run's to change.
    let set_by = feeds::told_of(&catalog, &record, &slot, &errors, Reader::Run);
    Ok(answered(json!({
        "path": path,
        "contract": spec.contract.to_string(),
        "spec": spec.spec,
        "mime": mime.as_str(),
        "is": facts.as_ref().map(FileFacts::describe),
        "holds": problem.is_none(),
        "problem": problem,
        "errors": errors,
        "set_by": set_by,
    })))
}

/// Why a file can't be an item's part, as a proposal refuses it and
/// landing does not keep it: what is wrong, the code it is refused with,
/// and each problem with its fix (none for a file refused whole).
pub(super) struct Broken {
    /// The code a proposal is refused with.
    code: ErrorCode,
    /// What is wrong, in a sentence.
    what: String,
    /// Each problem, with its fix.
    errors: Vec<ContractError>,
}

impl Broken {
    /// It as a proposal is refused.
    fn refusal(self) -> PanelError {
        match self.errors.is_empty() {
            true => PanelError::new(self.code, self.what),
            false => refusal(&self.what, &self.errors),
        }
    }
}

/// `path`'s type, by its bytes and its name.
fn mime_of(run: &Run, path: &str, bytes: &[u8]) -> leviath_core::mime::MimeType {
    let name = path.rsplit('/').next().unwrap_or(path);
    detect_mime(bytes, name, &registry(run))
}

/// The one check a file the run wrote at `path` (`bytes`) passes to be
/// `record`'s part `slot` (`item` names the record), which a proposal
/// ([`holds_contract`]) and [`check_part`] share and landing makes too:
/// a tile sheet is never pointed at whole; the file holds to the part's
/// contract and spec ([`files::check_file`]), a sprite's index inside the
/// sheet it names ([`sheet_beside`]); and, as the part's only file, it
/// completes the set of pictures the part holds ([`files::check_pieces`]).
fn held(
    run: &Run,
    (catalog, record): (&KindCatalog, &ItemRecord),
    (item, slot): (&str, &str),
    (path, bytes): (&str, &[u8]),
) -> Result<(), Broken> {
    let sheet = catalog
        .slot(record.kind.as_str(), slot)
        .is_some_and(|slot| slot.holds(Contract::TileSheet));
    if sheet {
        return Err(Broken {
            code: ErrorCode::OutOfScope,
            what: format!(
                "{item}'s {slot} is a tile sheet, which PolyWright packs from its tiles, each \
                 drawn alone: a whole sheet is never pointed at"
            ),
            errors: Vec::new(),
        });
    }
    let mime = mime_of(run, path, bytes);
    let load = |key: &ItemKey| lookup(run, key);
    let file = (bytes, mime.as_str());
    let measured = sheet_beside(run, (catalog, record), slot, (path, bytes));
    if let Some(Err(errors)) = files::check_file(catalog, record, slot, file, measured, &load) {
        return Err(Broken {
            code: ErrorCode::SchemaViolation,
            what: format!(
                "the file breaks the contract of {item}'s {slot}; fix it and propose again"
            ),
            errors,
        });
    }
    // Pointing the part at a file makes it the part's only file, so a set
    // of pictures that file doesn't complete is refused, as landing and the
    // gap review say it.
    let mut alone = record.clone();
    alone.parts.retain(|part| part.slot != slot);
    match files::check_pieces(catalog, &alone, slot, &[path]) {
        Some(Err(errors)) => Err(Broken {
            code: ErrorCode::SchemaViolation,
            what: format!(
                "the file alone isn't the set {item}'s {slot} holds to its contract; the \
                 pieces are drawn together by a task, not pointed at one at a time"
            ),
            errors,
        }),
        _ => Ok(()),
    }
}

/// The measured size of the sheet a sprite's index names, when `bytes`
/// (the file at `path`) is the index of `record`'s sprite part `slot` and
/// that sheet is beside it in the run's copy: what landing gives an index
/// from the project ([`crate::data_parts::findings_of`]). `None` otherwise.
fn sheet_beside(
    run: &Run,
    (catalog, record): (&KindCatalog, &ItemRecord),
    slot: &str,
    (path, bytes): (&str, &[u8]),
) -> Option<(u32, u32)> {
    let sprite = catalog
        .slot(record.kind.as_str(), slot)
        .is_some_and(|slot| slot.holds(Contract::SpriteAnimation));
    let index = sprite.then(|| serde_json::from_slice::<animation::Index>(bytes).ok());
    let name = index.flatten().and_then(|index| index.sheet)?;
    let beside = path
        .rsplit_once('/')
        .map_or(name.clone(), |(dir, _)| format!("{dir}/{name}"));
    let sheet = in_copy(run, &beside).ok()?;
    match measure::facts(&sheet, mime_of(run, &beside, &sheet).as_str()) {
        Ok(FileFacts::Image { width, height, .. }) => Some((width, height)),
        _ => None,
    }
}

/// The bytes of the file at the project path `path` in the run's copy of
/// the project: a path that leaves it (absolute, `..`, or through a link
/// out of it) is refused in words, as is one with no file there.
fn in_copy(run: &Run, path: &str) -> Result<Vec<u8>, PanelError> {
    let outside = || {
        PanelError::new(
            ErrorCode::OutOfScope,
            format!(
                "{path} is outside this run's copy of the project: check a file you wrote \
                 there, by its path from the project's top"
            ),
        )
    };
    let at = panel_spec::path::ProjectPath::new(path).map_err(|_| outside())?;
    let copy = run.desk.workspace.as_deref().ok_or_else(|| {
        PanelError::new(
            ErrorCode::AssetUnavailable,
            "this run has no copy of the project to read files from",
        )
    })?;
    let missing = || {
        PanelError::new(
            ErrorCode::AssetUnavailable,
            format!("there is no file {path} in this run's copy of the project"),
        )
    };
    let root = copy.canonicalize().map_err(|_| missing())?;
    let file = root.join(at.as_str()).canonicalize();
    let file = file.map_err(|_| missing())?;
    if !file.starts_with(&root) {
        return Err(outside());
    }
    std::fs::read(&file).map_err(|_| missing())
}

/// The project's mime types, as the run's store has them, the built-in
/// ones alone when its rows don't load.
pub(super) fn registry(run: &Run) -> MimeRegistry {
    let builtin = MimeRegistry::builtin();
    let rows = run.store.backend().load_mime_rows().ok();
    rows.and_then(|rows| project_registry(&builtin, &rows).ok())
        .unwrap_or(builtin)
}

/// Whether the file the run wrote at `path` (`bytes`) holds to the
/// contract of `item`'s part `slot`, measured as what its bytes are
/// ([`held`]): nothing to check for a part with no contract, a sheet
/// refused whole, else each problem refused.
pub(super) fn holds_contract(
    run: &Run,
    (item, slot): (&str, &str),
    (path, bytes): (&str, &[u8]),
) -> Result<(), PanelError> {
    let catalog = run.store.catalog().map_err(failed)?;
    let record = record_of(run, item)?;
    held(run, (&catalog, &record), (item, slot), (path, bytes)).map_err(Broken::refusal)
}

#[cfg(test)]
mod tests;

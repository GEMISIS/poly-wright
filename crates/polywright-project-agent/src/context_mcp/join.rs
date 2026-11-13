//! `media_join`: a part longer than its model makes in one request, made
//! in segments and joined by PolyWright ([`polywright_context::join`]).
//!
//! An agent whose part asks for more than its model makes a request (the
//! design check holds it to that: [`crate::segments`]) makes the part in
//! segments, one after another, into the [`SEGMENTS`] region, then calls
//! this tool from its join stage with each segment's sha256, in order, and
//! the item and part they are of.
//!
//! - **Fetched.** A segment is a part the run's context holds, so it is
//!   fetched by its sha256 from the run's stored parts (Leviath's
//!   `/blobs/{sha256}`, any region), through the made desk as `check_made`
//!   fetches a file ([`made_desk`]). Every request is left first, so the
//!   service fetches them together, then each is waited for with a wait of
//!   its own; one not fetched in time can be asked again. The run's result
//!   reads only the `made` region, so a segment never lands.
//! - **Scoped.** The join writes only for an item the run may change, as
//!   the proposals do.
//! - **Joined.** At the length the part's spec asks for, as one WAV for a
//!   sound (a short crossfade at each seam) or cut to cut for a clip, where
//!   the platform can, from a scratch folder of the call's own.
//! - **Landed.** The joined file is written in the run's copy, in
//!   [`JOINED`] under the item and named for the part
//!   (`.pw-joined/level/one/music.wav`), where landing takes it as that
//!   item's part ([`crate::outputs`]). The answer is the report: each
//!   segment's length and each seam.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use panel_spec::contract::Contract;
use panel_spec::contract::media::{AudioSpec, VideoSpec};
use panel_spec::error::{ErrorCode, PanelError};
use polywright_context::RunScope;
use polywright_context::item::{ItemKey, detect_mime};
use polywright_context::join::{self, Media};
use serde_json::{Value, json};

use super::parts::{lookup, record_of, registry};
use super::{Run, answered, args, failed};
use crate::made_desk::{self, MADE_POLL};

/// Where, in a run's copy, a joined part is written, under its item and
/// named for its slot (`.pw-joined/level/one/music.wav`): never a project
/// file of its own, since landing moves it to where its kind keeps the
/// part.
pub(crate) const JOINED: &str = ".pw-joined";

/// The region a join stage's segments are routed to: never `made`, whose
/// parts land.
pub(crate) const SEGMENTS: &str = "segments";

/// The tool's name.
pub(crate) const JOIN_TOOL: &str = "media_join";

/// The most segments one call joins.
const MOST: usize = polywright_context::kind::contracts::MOST_SEGMENTS as usize;

/// What a part whose contract is `contract` is joined as, and the length
/// its `spec` asks for; `None` for a part that is no sound or clip.
fn joined_as(contract: Contract, spec: &Value) -> Option<(Media, Option<f64>, &'static str)> {
    match contract {
        Contract::Audio => Some((Media::Audio, AudioSpec::of(spec)?.seconds, "wav")),
        Contract::Video => Some((Media::Video, VideoSpec::of(spec)?.seconds, "mp4")),
        _ => None,
    }
}

/// A refusal of the call, saying `why`.
fn refused(code: ErrorCode, why: String) -> PanelError {
    PanelError::new(code, why)
}

/// Whether `scope` lets a run change `key`, which is there already
/// (`exists`) or not: an item it may change, one of a kind whose items it
/// may change, or a new item of a kind it may make.
fn may_change(scope: &RunScope, key: &ItemKey, exists: bool) -> bool {
    let kind = key.kind.as_str();
    scope.mutate_items.contains(&key.to_string())
        || scope.mutate_kinds.contains(kind)
        || (!exists && scope.create_kinds.contains(kind))
}

/// Whether `made` is a sha256: 64 hex digits.
fn is_sha(made: &str) -> bool {
    made.len() == 64 && made.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A name of its own for one call's scratch folder, for `slot`: two
/// joins at once never share one.
fn scratch_name(slot: &str) -> String {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    format!("join-{slot}-{}-{call}", std::process::id())
}

/// media_join: the segments the run made of `item`'s part `slot`, joined
/// into the part's file in the run's copy, each waited for up to `wait`;
/// the report.
pub(super) fn media_join(run: &Run, args: &Value, wait: Duration) -> Result<Value, PanelError> {
    let args::MediaJoin {
        item,
        slot,
        segments,
    } = args::parse(args)?;
    if segments.is_empty() || segments.len() > MOST {
        let why = format!(
            "join 1 to {MOST} segments, in order: {} were named",
            segments.len()
        );
        return Err(refused(ErrorCode::SchemaViolation, why));
    }
    if let Some(at) = segments.iter().position(|made| !is_sha(made)) {
        let why = format!(
            "segment {} is {:?}: name each segment by its sha256, as context_list lists the \
             {SEGMENTS} region",
            at + 1,
            segments[at]
        );
        return Err(refused(ErrorCode::SchemaViolation, why));
    }
    let record = record_of(run, &item)?;
    let key = record.key();
    let exists = lookup(run, &key).is_some();
    if !may_change(&run.desk.scope, &key, exists) {
        let why = format!("this run may not change {key}, so it can't join its {slot}");
        return Err(refused(ErrorCode::OutOfScope, why));
    }
    let catalog = run.store.catalog().ok();
    let spec = catalog.and_then(|catalog| {
        let spec = catalog.part_spec(record.kind.as_str(), &slot, &record.fields);
        spec.and_then(Result::ok)
    });
    let unjoinable = || {
        let why = format!("{key}'s {slot} is no sound or clip with a complete spec to join into");
        refused(ErrorCode::BindingUnresolvable, why)
    };
    let spec = spec.ok_or_else(unjoinable)?;
    let (media, target, extension) =
        joined_as(spec.contract.contract, &spec.spec).ok_or_else(unjoinable)?;
    let Some(copy) = run.desk.workspace.clone() else {
        let why = "this run has no copy of the project to write the joined file in".to_owned();
        return Err(refused(ErrorCode::MutationNotPermitted, why));
    };
    let folder = format!("{JOINED}/{key}");
    std::fs::create_dir_all(copy.join(&folder)).map_err(failed)?;
    let staged = run.staged.dir();
    // Every request first, so the service fetches them together; a request
    // that can't be left is asked again, and said, below.
    let left: Vec<bool> = segments
        .iter()
        .map(|made| made_desk::post(staged, made).is_ok())
        .collect();
    let scratch = staged.join(scratch_name(&slot));
    let fetched = fetch(run, (&segments, &left), (&scratch, media, extension), wait);
    let report = fetched.and_then(|files| {
        let out = copy.join(format!("{folder}/{slot}.{extension}"));
        join::join(media, &files, &out, target)
            .map_err(|why| refused(ErrorCode::AssetUnavailable, why))
    });
    let _ = std::fs::remove_dir_all(&scratch);
    Ok(answered(json!({
        "joined": format!("{folder}/{slot}.{extension}"),
        "part": format!("{key}'s {slot}"),
        "report": report?,
        "next": "The joined file lands as the part when the run ends. Report what was joined, \
                 with the seams; make no more segments.",
    })))
}

/// Each of `segments` fetched through the made desk, each waited for up
/// to `wait`, and kept in `scratch` in order, named for the type its bytes
/// are when that is of the `media` joined, else as the joined file is
/// (`extension`): a segment is named by its hash, and a clip's bytes don't
/// say what they are, while the system reads a clip by its name.
fn fetch(
    run: &Run,
    (segments, left): (&[String], &[bool]),
    (scratch, media, extension): (&std::path::Path, Media, &str),
    wait: Duration,
) -> Result<Vec<PathBuf>, PanelError> {
    let family = match media {
        Media::Audio => "audio",
        Media::Video => "video",
    };
    let types = registry(run);
    let mut files = Vec::new();
    for (at, made) in segments.iter().enumerate() {
        // A request the join left (`left`) is waited for, not asked again:
        // asking clears an answer that has come in since.
        let staged = run.staged.dir();
        let bytes = if left[at] {
            made_desk::wait_answer(staged, made, wait, MADE_POLL)
        } else {
            made_desk::ask(staged, made, wait, MADE_POLL)
        }
        .map_err(|why| {
            refused(
                ErrorCode::AssetUnavailable,
                format!("segment {}: {why}", at + 1),
            )
        })?;
        let mime = detect_mime(&bytes, made, &types);
        let info = types.info(&mime);
        let ours = info.extensions.first().filter(|_| mime.kind() == family);
        let ext = ours.map_or(extension, String::as_str);
        let file = scratch.join(format!("{}.{ext}", at + 1));
        polywright_context::files::write_atomic(&file, &bytes).map_err(failed)?;
        files.push(file);
    }
    Ok(files)
}

#[cfg(test)]
mod tests;

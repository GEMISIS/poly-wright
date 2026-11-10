//! `media_join`: a part longer than its model makes in one request, made
//! in segments and joined by PolyWright ([`polywright_context::join`]).
//!
//! An agent whose part asks for more than its model makes a request (the
//! design check holds it to that: [`crate::segments`]) makes the part in
//! segments, one after another, into a region of their own, then calls
//! this tool from its join stage with the segments (made entries, by name
//! or sha256), in order, and the part they are of. Each segment is fetched
//! from the run as `check_made` fetches a file, through the made desk
//! ([`made_desk::ask`]), all within the one wait an MCP call has; they are
//! joined at the length the part's spec asks for, as one WAV for a sound
//! (a short crossfade at each seam) or cut to cut for a clip, where the
//! platform can; and the joined file is written in the run's copy, in
//! [`JOINED`] named for the part, where landing takes it as the part's file
//! ([`crate::outputs`]). The answer is the report: each segment's length
//! and each seam.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use panel_spec::contract::Contract;
use panel_spec::contract::media::{AudioSpec, VideoSpec};
use panel_spec::error::{ErrorCode, PanelError};
use polywright_context::item::detect_mime;
use polywright_context::join::{self, Media};
use serde_json::{Value, json};

use super::parts::{record_of, registry};
use super::{Run, answered, args, failed};
use crate::made_desk::{self, MADE_POLL};

/// Where, in a run's copy, a joined part is written, named for its slot
/// (`.pw-joined/music.wav`): never a project file of its own, since
/// landing moves it to where its kind keeps the part.
pub(crate) const JOINED: &str = ".pw-joined";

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

/// media_join: the segments the run made of `item`'s part `slot`, joined
/// into the part's file in the run's copy, each fetched within `wait` in
/// all; the report.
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
    let record = record_of(run, &item)?;
    let catalog = run.store.catalog().ok();
    let spec = catalog.and_then(|catalog| {
        let spec = catalog.part_spec(record.kind.as_str(), &slot, &record.fields);
        spec.and_then(Result::ok)
    });
    let unjoinable = || {
        let why = format!("{item}'s {slot} is no sound or clip with a complete spec to join into");
        refused(ErrorCode::BindingUnresolvable, why)
    };
    let spec = spec.ok_or_else(unjoinable)?;
    let (media, target, extension) =
        joined_as(spec.contract.contract, &spec.spec).ok_or_else(unjoinable)?;
    let Some(copy) = run.desk.workspace.clone() else {
        let why = "this run has no copy of the project to write the joined file in".to_owned();
        return Err(refused(ErrorCode::MutationNotPermitted, why));
    };
    std::fs::create_dir_all(copy.join(JOINED)).map_err(failed)?;
    let staged = run.staged.dir();
    let scratch = staged.join("join");
    let types = registry(run);
    let deadline = Instant::now() + wait;
    let mut files: Vec<PathBuf> = Vec::new();
    for (at, made) in segments.iter().enumerate() {
        let left = deadline.saturating_duration_since(Instant::now());
        let bytes = made_desk::ask(staged, made, left, MADE_POLL).map_err(|why| {
            refused(
                ErrorCode::AssetUnavailable,
                format!("segment {}: {why}", at + 1),
            )
        })?;
        let mime = detect_mime(&bytes, made, &types);
        let info = types.info(&mime);
        let ext = info.extensions.first().map_or("bin", String::as_str);
        let file = scratch.join(format!("{}.{ext}", at + 1));
        polywright_context::files::write_atomic(&file, &bytes).map_err(failed)?;
        files.push(file);
    }
    let named = format!("{JOINED}/{slot}.{extension}");
    let out = copy.join(&named);
    let report = join::join(media, &files, &out, target);
    let _ = std::fs::remove_dir_all(&scratch);
    let report = report.map_err(|why| refused(ErrorCode::AssetUnavailable, why))?;
    Ok(answered(json!({
        "joined": named,
        "part": format!("{item}'s {slot}"),
        "report": report,
        "next": "The joined file lands as the part when the run ends. Report what was joined, \
                 with the seams; make no more segments.",
    })))
}

#[cfg(test)]
mod tests;

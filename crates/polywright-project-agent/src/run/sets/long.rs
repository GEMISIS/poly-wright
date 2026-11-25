//! The long blocks ([`polywright_agents::blocks::MAKE_LONG_MUSIC_ID`] and
//! the rest): one sound or clip longer than a request of its model makes,
//! a worker a segment, joined by PolyWright.
//!
//! How many segments is worked out from the length the piece's spec asks
//! and the most one request of the models connected was seen to make
//! ([`crate::limits`]), at most [`MOST_SEGMENTS`], each as long as the
//! others, sent one record each under the id `segment-<n>`.
//!
//! When the run ends each segment is read from the run of the worker that
//! made it, and they are joined in order in process
//! ([`polywright_context::join`]): a sound as one WAV with a short
//! crossfade at each seam, a clip cut to cut, the whole stopped at the
//! length asked. The joined file goes where a join's file always goes
//! ([`JOINED`]), from where it lands on its piece and is held to its
//! contract ([`crate::outputs`]). A segment that came to nothing is said,
//! and the rest are joined without it.

use std::path::{Path, PathBuf};

use polywright_agents::blocks::{Joined, SETS_FOLDER};
use polywright_backend::{InputValue as Sent, TaskInput};
use polywright_context::item::detect_mime;
use polywright_context::join::{self, Media, Report};
use polywright_core::capability::limits::{Ceiling, ceiling_of};
use polywright_core::hookup::HookedRun;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::KindCatalog;
use polywright_core::kind::contracts::{MOST_SEGMENTS, segments_for};
use polywright_core::task::ItemPlan;
use serde_json::Value;

use super::{Asked, Handed, Item, Job, Ran, record};
use crate::context_mcp::JOINED;
use crate::service::Service;

/// The segments of the piece `asked` names, aimed `at` its item, with
/// `ceilings` the most each kind of media was seen made in one request;
/// why it can't be made in segments, in words.
pub(super) fn plan(
    (catalog, _, item): (&KindCatalog, Option<&ItemKey>, Option<&ItemRecord>),
    ceilings: &[Ceiling],
    asked: &Asked<'_>,
) -> Result<Job, String> {
    let (kind, piece) = (asked.target.kind.as_str(), asked.piece);
    let fields = item.map(|item| item.fields.clone()).unwrap_or_default();
    let spec = catalog.part_spec(kind, piece, &fields).and_then(Result::ok);
    let seconds = spec.and_then(|spec| spec.spec.get("seconds").and_then(Value::as_f64));
    let Some(seconds) = seconds.filter(|seconds| *seconds > 0.0) else {
        return Err(asked.cant(&format!(
            "its `{piece}` asks no length, so there is nothing to make in segments: give its \
             spec one, or hook the agent up to the block that makes one of the length its model \
             makes"
        )));
    };
    let def = catalog.get(kind).zip(catalog.slot(kind, piece));
    let limit = def.and_then(|(def, slot)| ceiling_of(ceilings, def, slot));
    let count = limit.map_or(1, |limit| segments_for(seconds, limit));
    if count > MOST_SEGMENTS {
        return Err(asked.cant(&format!(
            "its `{piece}` asks {seconds} s, {count} segments of the most one request was seen to \
             make, and a part is made in at most {MOST_SEGMENTS}: ask for a shorter one"
        )));
    }
    let each = (seconds / f64::from(count)).ceil() as u32;
    let segments = (1..=count).map(|n| (format!("segment-{n}"), each));
    Ok(Job::Long(segments.collect()))
}

/// What a run of `segments` is sent.
pub(super) fn hand(segments: Vec<(String, u32)>) -> Handed {
    let of = Sent::Int(segments.len() as i64);
    let mut sent = Vec::new();
    let mut items = Vec::new();
    for ((id, seconds), n) in segments.into_iter().zip(1..) {
        sent.push(record(vec![
            ("id", Sent::text(&id)),
            ("n", Sent::Int(n)),
            ("of", of.clone()),
            ("seconds", Sent::Int(i64::from(seconds))),
        ]));
        items.push(id);
    }
    Handed {
        inputs: vec![TaskInput::new("segments", Sent::List(sent))],
        items,
    }
}

/// What a join made, in a line: how long the whole is, where each seam
/// falls and how, and what was cut or is missing.
pub(super) fn joined_line(said: &str, count: usize, report: &Report) -> String {
    let seams: Vec<String> = report
        .seams
        .iter()
        .map(|seam| match seam.crossfade_ms {
            0 => format!("{:.1} s (a cut)", seam.at),
            ms => format!("{:.1} s ({ms} ms crossfade)", seam.at),
        })
        .collect();
    let seams = match seams.is_empty() {
        true => String::new(),
        false => format!(", its seams at {}", seams.join(", ")),
    };
    let target = report.target.unwrap_or(report.seconds);
    let cut = match (report.trimmed > 0.0, report.short > 0.0) {
        (true, _) => format!(", cut by {:.1} s to stop at {target} s", report.trimmed),
        (_, true) => format!(", {:.1} s short of the {target} s asked", report.short),
        _ => String::new(),
    };
    format!(
        "Joined {said} from {count} segments in order: {:.1} s{seams}{cut}.",
        report.seconds
    )
}

impl Service {
    /// Join the segments the long block's workers made (`ran`) for the
    /// task whose plan and hookup are `plan` and `hooked`, in their order,
    /// as one `joined` file where landing takes it, in the task's copy at
    /// `dir`. What was joined, and each segment that came to nothing, is
    /// said on `notes`. The segments handed out.
    pub(super) fn join_segments(
        &self,
        dir: &Path,
        (plan, hooked): (&ItemPlan, &HookedRun),
        (joined, ran): (Joined, &Ran<'_>),
        notes: &mut Vec<String>,
    ) -> Vec<Item> {
        let (media, family, extension) = match joined {
            Joined::Audio => (Media::Audio, "audio", "wav"),
            Joined::Video => (Media::Video, "video", "mp4"),
        };
        let registry = self.kept_registry();
        let scratch = dir.join(SETS_FOLDER).join("joining");
        let mut files: Vec<PathBuf> = Vec::new();
        let mut handed = Vec::new();
        for (id, n) in hooked.items.iter().zip(1..) {
            let item = (id.clone(), format!("segment {n}"));
            match self.fetched((&item.0, &item.1), ran) {
                Ok(bytes) => {
                    // A clip is read by its name: each segment is named for
                    // the type its bytes are.
                    let mime = detect_mime(&bytes, id, &registry);
                    let info = registry.info(&mime);
                    let ours = info.extensions.first().filter(|_| mime.kind() == family);
                    let name = format!("{n}.{}", ours.map_or(extension, String::as_str));
                    let before = notes.len();
                    super::put(&scratch, &name, &bytes, notes);
                    if notes.len() == before {
                        files.push(scratch.join(name));
                    }
                }
                Err(why) => notes.push(why),
            }
            handed.push(item);
        }
        let target = plan
            .target
            .as_ref()
            .expect("a hooked-up agent is aimed at an item");
        let slot = plan.slot.clone().unwrap_or_default();
        let length = self.asked_seconds(target, &slot);
        let out = dir
            .join(JOINED)
            .join(target.to_string())
            .join(format!("{slot}.{extension}"));
        let said = format!("{target}'s {slot}");
        // A folder that can't be made is said by the join, which can't
        // write there.
        let _ = std::fs::create_dir_all(dir.join(JOINED).join(target.to_string()));
        match join::join(media, &files, &out, length) {
            Ok(report) => notes.push(joined_line(&said, files.len(), &report)),
            Err(why) => notes.push(format!("{said} wasn't joined from its segments: {why}")),
        }
        let _ = std::fs::remove_dir_all(&scratch);
        handed
    }

    /// The length the piece `slot` of `target` asks for, in seconds, as its
    /// spec resolves now; `None` when it asks none.
    fn asked_seconds(&self, target: &ItemKey, slot: &str) -> Option<f64> {
        let item = self.item(target).ok().flatten();
        let fields = item.map(|item| item.fields).unwrap_or_default();
        let spec = self.kinds().ok().and_then(|(catalog, _)| {
            let spec = catalog.part_spec(target.kind.as_str(), slot, &fields);
            spec.and_then(Result::ok)
        });
        spec.and_then(|spec| spec.spec.get("seconds").and_then(Value::as_f64))
    }
}

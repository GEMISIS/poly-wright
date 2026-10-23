//! An animated part's frames, landed ([`crate::animate`]).
//!
//! The run hands its pictures back in the staging folder of its copy
//! ([`STAGING`]): the key pose and each frame, named by state and number.
//! Each is cut out of its background and scaled to the frame size as the
//! part's picture rules say ([`super::cutout`]), put in its place in the
//! part's animation (a state drawn whole replaces its frames; a frame
//! drawn alone replaces that one), and the animation is written as the
//! part keeps it, with its index ([`files::write`]), on the item the
//! dispatch named (or the single handed one of the kind), else a new one.
//! The staging folder is removed, so only the part's files land.

use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::animation::files::{self, Animation};
use polywright_core::kind::animation::job::{AnimationJob, STAGING};
use polywright_core::kind::{AnimationSpec, DEFAULT_LAYOUT_FILE, ImageSpec, Layout};
use polywright_core::store::ItemStore;
use polywright_core::task::RunOutput;

use super::{Landing, cutout, item_key, record};

/// The picture rules a frame is made to fit: the frame size, and the
/// part's own background and pixel-art rules (a transparent background
/// when it says none).
fn frame_rules(spec: &AnimationSpec, own: Option<&ImageSpec>) -> ImageSpec {
    ImageSpec {
        size: Some(spec.frame_size.clone()),
        alpha: own.is_none_or(|own| own.alpha),
        pixel_art: own.is_some_and(|own| own.pixel_art),
    }
}

/// What a staged picture is: the key pose (`None`), or a state's frame.
type Staged = Option<(String, u32)>;

/// Put `picture` in `animation` where `staged` says, as `job` draws it.
fn place(
    animation: &mut Animation,
    (job, spec): (&AnimationJob, &AnimationSpec),
    staged: Staged,
    picture: image::RgbaImage,
) {
    let Some((state, n)) = staged else {
        animation.key = Some(picture);
        return;
    };
    let count = job
        .states
        .iter()
        .find(|plan| plan.name == state)
        .map_or(n, |plan| plan.count.max(n));
    let strip = animation.strip(&state, spec);
    let blank = image::RgbaImage::new(picture.width(), picture.height());
    strip.frames.resize(count as usize, blank);
    strip.frames[n as usize - 1] = picture;
}

impl crate::service::Service {
    /// Land the frames `landing`'s run staged for `job` on the item they
    /// are for; a line saying what was kept, or `None` (with a note on
    /// `notes`) when nothing was.
    pub(super) fn land_animation(
        &self,
        landing: &Landing<'_>,
        job: &AnimationJob,
        notes: &mut Vec<String>,
    ) -> Option<String> {
        let dir = &landing.workspace.dir;
        let mut staged: Vec<(Staged, &String, std::io::Result<Vec<u8>>)> = landing
            .added
            .iter()
            .filter_map(|path| AnimationJob::unstage(path).map(|what| (what, path)))
            .map(|(what, path)| (what, path, std::fs::read(dir.join(path))))
            .collect();
        // The key pose first, then each state's frames in order.
        staged.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
        // Only the part's files land, never the staging folder (gone
        // already is as good as removed).
        let _ = std::fs::remove_dir_all(dir.join(STAGING));
        let slot = landing.catalog.slot(job.kind.as_str(), &job.slot);
        let Some((slot, spec)) = slot.and_then(|slot| slot.animation.as_ref().map(|a| (slot, a)))
        else {
            notes.push(format!(
                "{}'s part {} is no longer animated, so its frames weren't kept.",
                job.kind, job.slot
            ));
            return None;
        };
        if staged.is_empty() {
            notes.push(format!(
                "The run handed back no frames for {}'s {} (none in {STAGING}).",
                job.kind, job.slot
            ));
            return None;
        }
        let output = RunOutput {
            name: String::new(),
            path: String::new(),
            mime: String::new(),
            sha256: None,
            size: None,
        };
        let key: ItemKey = item_key(landing, &job.kind, &output, &[]);
        let mut item = match landing.store.load_item(&key) {
            Ok(found) => found.unwrap_or_else(|| ItemRecord::new(key.kind.clone(), key.id.clone())),
            Err(error) => {
                notes.push(format!("PolyWright couldn't read {key}: {error}"));
                return None;
            }
        };
        let mut animation = files::read(dir, &item, &slot.name, spec);
        // A state drawn whole is replaced, so a cheap first version has
        // only the frames it drew.
        for plan in job.states.iter().filter(|plan| plan.whole()) {
            animation.strip(&plan.name, spec).frames.clear();
        }
        let rules = frame_rules(spec, slot.image.as_ref());
        for (what, path, read) in staged {
            let fitted = read
                .map_err(|error| error.to_string())
                .and_then(|bytes| image::load_from_memory(&bytes).map_err(|e| e.to_string()))
                .and_then(|picture| cutout::fit(&picture, &rules));
            match fitted {
                Ok(picture) => place(&mut animation, (job, spec), what, picture.to_rgba8()),
                Err(problem) => notes.push(format!("{path} wasn't kept: {problem}")),
            }
        }
        let kind = key.kind.as_str();
        let layout = landing.catalog.get(kind).and_then(|def| def.layout.clone());
        let layout = layout.unwrap_or_else(|| Layout::new(kind, DEFAULT_LAYOUT_FILE));
        let at = (slot.name.as_str(), spec);
        let written = files::write(dir, &mut item, at, &layout, &animation, &landing.registry);
        if let Err(problem) = written {
            notes.push(format!("{key}'s frames weren't kept: {problem}"));
            return None;
        }
        let frames: usize = animation.states.iter().map(|s| s.frames.len()).sum();
        let states = animation.states.len();
        record(landing, key.clone(), item, notes).then(|| {
            format!("Kept as {key}: {frames} frames in {states} states, with their index.")
        })
    }
}

#[cfg(test)]
mod tests;

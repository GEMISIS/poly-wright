//! The frames block ([`polywright_agents::blocks::MAKE_FRAMES_ID`]): an
//! animated part's frames, a worker a frame.
//!
//! The job is planned as it is for any agent ([`crate::animate`]): the key
//! pose drawn or kept, each state's frames and, for a common motion, their
//! poses, a change redrawing what the part has. What PolyWright stages for
//! a run to draw from (the key pose kept, the frame before a frame redrawn
//! alone, the pictures a change redraws) is moved under
//! [`SETS_FOLDER`], where the block's workers are pointed at it by path,
//! and the frames are sent one record each, under the id `<state>-<n>`.
//!
//! When the run ends, the key pose it drew is read from its own artifact,
//! and each frame from the run of the worker that drew it, into the folder
//! the landing of any animation reads ([`STAGING`]): from there the frames
//! are cut out, seated on one scale and baseline, laid out as the part's
//! sheet with its index and held to its contract, exactly as for any
//! agent. A frame no worker drew keeps the frame the part had, and each is
//! said.

use std::path::Path;

use polywright_agents::blocks::SETS_FOLDER;
use polywright_backend::tools::DispatchArgs;
use polywright_backend::{InputValue as Sent, RunFile, RunOutputs, TaskInput};
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::KindCatalog;
use polywright_core::kind::animation::job::{AnimationJob, KEY, KeyPose, PREVIOUS, STAGING};
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::task::ItemPlan;

use super::{Asked, Handed, Item, Job, Ran, drawn_from, put, record};
use crate::service::Service;

/// The artifact the block hands back the key pose it drew under.
const KEY_POSE: &str = "key_pose";

/// The job `specialist`'s dispatch `args` asks for, aimed `at` an item,
/// planned on the project at `root`; with `copy`, its pictures staged in
/// that copy as for any agent ([`crate::animate::prepare`]). `asked` says
/// why it can't be planned.
pub(super) fn plan(
    (specialist, args): (&ProjectSpecialist, &DispatchArgs),
    at: (&KindCatalog, Option<&ItemKey>, Option<&ItemRecord>),
    (root, copy): (&Path, Option<&Path>),
    asked: &Asked<'_>,
) -> Result<Job, String> {
    let planned = match copy {
        Some(copy) => crate::animate::prepare(specialist, args, at, (root, copy)),
        None => crate::animate::job(specialist, args, at, root).map(|job| job.map(|(job, _)| job)),
    };
    match planned {
        Ok(Some(job)) => Ok(Job::Frames(Box::new(job))),
        Ok(None) => Err(asked.not("an animated sprite's frames")),
        Err(why) => Err(asked.cant(&why.to_string())),
    }
}

/// What a run of `job` is sent, its pictures staged in the task's copy at
/// `copy` and moved where its workers draw from; `plan` takes the job.
pub(super) fn hand(job: AnimationJob, copy: &Path, plan: &mut ItemPlan) -> Handed {
    // A picture that can't be moved is left out, as one that can't be
    // staged is: only a file that is there is named to a worker below.
    let _ = std::fs::rename(copy.join(STAGING), copy.join(SETS_FOLDER));
    let exists = |path: &str| copy.join(path).is_file();
    let ours = |path: &str| drawn_from(path, STAGING);
    // The frame before the first frame drawn, of the one state drawn in
    // part ([`AnimationJob::seeds`]).
    let alone = job.states.iter().position(|state| !state.whole());
    let previous = ours(&format!("{STAGING}/{PREVIOUS}"));
    let mut frames = Vec::new();
    let mut items = Vec::new();
    for (index, state) in job.states.iter().enumerate() {
        for (at, n) in state.frames.iter().enumerate() {
            let id = format!("{}-{n}", state.name);
            let mut fields = vec![
                ("id", Sent::text(&id)),
                ("state", Sent::text(&state.name)),
                ("frame", Sent::Int(i64::from(*n))),
                (
                    "save_as",
                    Sent::text(&ours(&AnimationJob::staged(&state.name, *n))),
                ),
            ];
            if let Some(pose) = state.poses.get(at) {
                fields.push(("pose", Sent::text(pose)));
            }
            if alone == Some(index) && at == 0 && exists(&previous) {
                fields.push(("before", Sent::text(&previous)));
            }
            let had = ours(&AnimationJob::had(&state.name, *n));
            if job.change && exists(&had) {
                fields.push(("redraw_from", Sent::text(&had)));
            }
            frames.push(record(fields));
            items.push(id);
        }
    }
    let brief = job.brief().replace(STAGING, SETS_FOLDER);
    let mut inputs = vec![
        TaskInput::new("animation", Sent::text(&brief)),
        TaskInput::new("frames", Sent::List(frames)),
    ];
    let key = ours(&format!("{STAGING}/{KEY}"));
    if job.key == KeyPose::Keep && exists(&key) {
        inputs.push(TaskInput::new("key_pose", Sent::Path(key)));
    }
    let from = ours(&AnimationJob::had_key());
    if job.change && job.key == KeyPose::Draw && exists(&from) {
        inputs.push(TaskInput::new("key_from", Sent::Path(from)));
    }
    plan.animation = Some(job);
    Handed { inputs, items }
}

impl Service {
    /// Put what the run `run` of the frames block drew for `job` where the
    /// landing of an animation reads it, in the task's copy at `dir`: the
    /// key pose it drew, from its own artifact (`root` says whether it
    /// handed one back), and each frame from the worker that drew it
    /// (`ran`). Each frame that came to nothing is said on `notes`. The
    /// frames handed out.
    pub(super) fn stage_frames(
        &self,
        dir: &Path,
        job: &AnimationJob,
        (run, root): (&str, &RunOutputs),
        ran: &Ran<'_>,
        notes: &mut Vec<String>,
    ) -> Vec<Item> {
        if job.key == KeyPose::Draw && root.artifact(KEY_POSE).is_some() {
            let file = RunFile::Artifact(KEY_POSE.to_owned());
            let fetched = self.backend.run_file(run.to_owned(), file);
            match self.runtime.block_on(fetched) {
                Ok(bytes) => put(dir, &format!("{STAGING}/{KEY}"), &bytes, notes),
                Err(error) => notes.push(format!(
                    "PolyWright couldn't fetch the key pose the run drew: {error}"
                )),
            }
        }
        let mut handed = Vec::new();
        for state in &job.states {
            for n in &state.frames {
                let item = (
                    format!("{}-{n}", state.name),
                    format!("{} frame {n}", state.name),
                );
                match self.fetched((&item.0, &item.1), ran) {
                    Ok(bytes) => put(dir, &AnimationJob::staged(&state.name, *n), &bytes, notes),
                    Err(why) => notes.push(why),
                }
                handed.push(item);
            }
        }
        handed
    }
}

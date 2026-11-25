//! Running a set block: a hooked-up agent whose blueprint hands each of
//! many pictures or segments to a worker of its own
//! ([`polywright_agents::blocks::Workers`]), PolyWright planning before the
//! run and putting together after it.
//!
//! ```mermaid
//! flowchart LR
//!   plan["planned in code: the frames, the pieces or the segments"] --> start["the set block started, its items sent as a list of records"]
//!   start --> workers["each item handed to a worker of the item's block, by its id"]
//!   workers --> read["each worker's file read back from its own run, by the item's id"]
//!   read --> compare["the items handed against the items run: one never run or that failed is said"]
//!   compare --> land["the existing landing: a sheet laid out, pieces packed, segments joined"]
//! ```
//!
//! Three things differ from a block that hands back its own file:
//!
//! - **Before the run** ([`Service::hand_set`]) the job is planned by the
//!   code that plans it for any agent ([`crate::animate`],
//!   [`crate::pieces`], and here the segments), and sent as typed inputs:
//!   one record an item, each with the id its worker is handed it under.
//!   The pictures the run draws from (the key pose a part keeps, the frame
//!   before one redrawn alone, what a change redraws) are put in the
//!   working directory, which the workers share, under [`SETS_FOLDER`]: a
//!   fan-out item can carry no file, only a path.
//! - **After it** ([`Service::set_outputs`]) every run below the task's is
//!   read with the work item it ran, and each item's file is fetched by
//!   name from the run of the worker that made it, never from a file the
//!   run left behind: workers that share a folder write beside each other.
//!   The files go where the landing of any agent's job reads them, so the
//!   frames are seated on one scale, the tiles share one palette and a
//!   sound's seams are crossfaded exactly as they are for any agent.
//! - **When it ends** ([`Service::clear_sets`]) the folder the run drew
//!   from goes, unless the run is continued with what its landing found,
//!   which draws from it again.

use std::collections::BTreeMap;
use std::path::Path;

use polywright_agents::blocks::{self, Block, SETS_FOLDER, Set, Workers};
use polywright_backend::tools::DispatchArgs;
use polywright_backend::{
    ChildOutputs, InputValue as Sent, RunFile, RunOutputs, RunStanding, TaskInput,
};
use polywright_core::capability::lookup::ModelSnapshot;
use polywright_core::hookup::{HookedRun, Hookup};
use polywright_core::item::ItemKey;
use polywright_core::kind::KindCatalog;
use polywright_core::kind::animation::job::AnimationJob;
use polywright_core::kind::pieces::PiecesJob;
use polywright_core::task::{ItemPlan, TaskRecord};

use crate::service::Service;

mod frames;
mod long;
mod pieces;

/// The workers of the set block installed as `blueprint`; `None` for any
/// other blueprint.
pub(crate) fn workers(blueprint: &str) -> Option<Workers> {
    super::block_named(blueprint).and_then(Block::workers)
}

/// Whether `hookup`'s agent makes its piece `slot` in segments and joins
/// them: a long block's, landing on that piece.
pub(crate) fn joins(hookup: &Hookup, slot: &str) -> bool {
    let set = workers(&hookup.blueprint).map(|workers| workers.set);
    let long = matches!(set, Some(Set::Long(_)));
    long && hookup.outputs.values().any(|at| at.piece == slot)
}

/// What a set block's start adds: its typed inputs, and the work items it
/// hands out, by id, in order. Nothing for any other block.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Handed {
    /// Its typed inputs.
    pub(crate) inputs: Vec<TaskInput>,
    /// The work items, by id.
    pub(crate) items: Vec<String>,
}

/// One work item: its id, and what it is in words (`walk frame 2`).
type Item = (String, String);

/// What a set block's run is planned from.
#[derive(Debug)]
enum Job {
    /// An animated part's frames.
    Frames(Box<AnimationJob>),
    /// A part's still pieces.
    Pieces(Box<PiecesJob>),
    /// The segments of one sound or clip, each its id and length in whole
    /// seconds.
    Long(Vec<(String, u32)>),
}

/// Who asked for a set job, for its refusals: the agent and its
/// blueprint, and the item and piece it was aimed at.
struct Asked<'a> {
    agent: &'a str,
    blueprint: &'a str,
    target: &'a ItemKey,
    piece: &'a str,
}

impl Asked<'_> {
    /// That the piece is no `what`, which the block makes.
    fn not(&self, what: &str) -> String {
        format!(
            "\"{}\" runs {}, which makes {what}, and {}'s `{}` is none: hook it up to a piece \
             that is.",
            self.agent, self.blueprint, self.target, self.piece
        )
    }

    /// That it can't start, and `why`.
    fn cant(&self, why: &str) -> String {
        format!("\"{}\" can't start on {}: {why}", self.agent, self.target)
    }
}

/// `staged`, a path where the landing of any agent's job reads it (under
/// `staging`), as the run of a set block draws from it: the same file
/// under [`SETS_FOLDER`].
fn drawn_from(staged: &str, staging: &str) -> String {
    let rest = staged.strip_prefix(staging).unwrap_or(staged);
    format!("{SETS_FOLDER}{rest}")
}

/// Write `bytes` at `path` in the task's copy at `dir`, where landing
/// reads it; why it can't be is said on `notes`.
fn put(dir: &Path, path: &str, bytes: &[u8], notes: &mut Vec<String>) {
    let written = polywright_core::files::write_atomic(&dir.join(path), bytes);
    if let Err(error) = written {
        notes.push(format!("PolyWright couldn't keep {path}: {error}"));
    }
}

/// `fields` as one record of a list of records.
fn record(fields: Vec<(&str, Sent)>) -> Sent {
    let fields = fields.into_iter();
    Sent::Record(
        fields
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    )
}

/// Why a worker's run, whose outputs are `outputs`, came to no `artifact`,
/// `said` being its item in words.
fn none_from(said: &str, artifact: &str, outputs: &RunOutputs) -> String {
    let why = match &outputs.standing {
        RunStanding::Failed(Some(error)) => format!(": it failed ({error})"),
        RunStanding::Failed(None) => ": it failed".to_owned(),
        RunStanding::Cancelled => ": it was stopped".to_owned(),
        RunStanding::Running | RunStanding::Done => String::new(),
    };
    format!("{said}'s worker handed back no {artifact}{why}.")
}

/// The runs below a set block's that its workers ran, each by the item it
/// was handed: the last run of an item that ran more than once (a run
/// continued hands an item found wrong out again).
struct Ran<'a> {
    /// What the workers make.
    workers: Workers,
    /// Each item's run.
    by_item: BTreeMap<&'a str, &'a ChildOutputs>,
}

impl<'a> Ran<'a> {
    /// The runs among `children` of `workers`' block.
    fn of(children: &'a [ChildOutputs], workers: Workers) -> Self {
        let name = blocks::block(workers.block).map(Block::blueprint_name);
        let theirs = children
            .iter()
            .filter(|child| Some(&child.blueprint) == name.as_ref());
        let by_item = theirs
            .filter_map(|child| Some((child.work_item.as_deref()?, child)))
            .collect();
        Self { workers, by_item }
    }

    /// Each item a worker ran that is none of `handed`, said as left out.
    fn strays(&self, handed: &[Item]) -> Vec<String> {
        let asked = |id: &str| handed.iter().any(|(item, _)| item == id);
        let strays = self.by_item.keys().filter(|id| !asked(id));
        let said =
            |id: &&str| format!("A worker made {id}, which wasn't asked for, so it was left out.");
        strays.map(said).collect()
    }
}

impl Service {
    /// Plan the job of `hookup`'s agent for the dispatch `args`, aimed as
    /// `plan` says on `catalog`'s kinds, when its blueprint is a set block:
    /// its items, the inputs that send them, and the plan its landing
    /// follows; the pictures the run draws from go in the task's copy at
    /// `copy`. Nothing for any other blueprint. The message says why it
    /// can't be planned: the piece is none the block makes, its spec is not
    /// complete, or nothing is left to make.
    pub(crate) fn hand_set(
        &self,
        (hookup, args): (&Hookup, &DispatchArgs),
        (plan, catalog): (&mut ItemPlan, &KindCatalog),
        copy: &Path,
    ) -> Result<Handed, String> {
        match self.set_job((hookup, args), (plan, catalog), Some(copy))? {
            None => Ok(Handed::default()),
            Some(Job::Frames(job)) => Ok(frames::hand(*job, copy, plan)),
            Some(Job::Pieces(job)) => Ok(pieces::hand(*job, plan)),
            Some(Job::Long(segments)) => Ok(long::hand(segments)),
        }
    }

    /// Why the dispatch `args` of `hookup`'s agent can't be planned as
    /// [`Service::hand_set`] plans it, before anything is asked or spent;
    /// `None` when it can, or its blueprint is no set block.
    pub(crate) fn set_problem(
        &self,
        (hookup, args): (&Hookup, &DispatchArgs),
        (plan, catalog): (&ItemPlan, &KindCatalog),
    ) -> Option<String> {
        self.set_job((hookup, args), (plan, catalog), None).err()
    }

    /// The job of `hookup`'s set block on `args`, aimed as `plan` says on
    /// `catalog`'s kinds; `None` for any other blueprint. With `copy`, the
    /// pictures a run draws from are put in that copy of the project.
    fn set_job(
        &self,
        (hookup, args): (&Hookup, &DispatchArgs),
        (plan, catalog): (&ItemPlan, &KindCatalog),
        copy: Option<&Path>,
    ) -> Result<Option<Job>, String> {
        let Some(workers) = workers(&hookup.blueprint) else {
            return Ok(None);
        };
        let target = plan
            .target
            .as_ref()
            .expect("a hooked-up agent is aimed at an item");
        let piece = plan.slot.clone().unwrap_or_default();
        let asked = Asked {
            agent: &hookup.id,
            blueprint: &hookup.blueprint,
            target,
            piece: &piece,
        };
        let record = self.item(target).ok().flatten();
        let at = (catalog, Some(target), record.as_ref());
        let aimed = DispatchArgs {
            slot: Some(piece.clone()),
            ..args.clone()
        };
        let specialist = super::as_specialist(hookup, catalog);
        let root = self.project.root.as_path();
        let job = match workers.set {
            Set::Frames => frames::plan((&specialist, &aimed), at, (root, copy), &asked),
            Set::Pieces => pieces::plan((&specialist, &aimed), at, root, &asked),
            Set::Long(_) => long::plan(at, &self.ceilings(), &asked),
        };
        job.map(Some)
    }

    /// Make sure the block `block`'s workers run is installed, as the
    /// machine `machine` describes renders it, before its run hands them
    /// anything: a fan-out names its worker only when it is called, so
    /// nothing else installs it. A copy that can't be made sure of is
    /// said: its workers may not start. Nothing for any other block.
    pub(crate) fn ensure_workers(&self, block: &Block, machine: &ModelSnapshot) {
        let worker = block
            .workers()
            .and_then(|workers| blocks::block(workers.block));
        let Some(worker) = worker else {
            return;
        };
        let settings = self.user_settings();
        let mut wrote = Vec::new();
        let ensured = self.runtime.block_on(crate::blocks::ensure_some(
            self.backend.as_ref(),
            (machine, &settings),
            &mut |shipped, digest| wrote.push((shipped.clone(), digest.to_owned())),
            &[worker],
        ));
        for (shipped, digest) in wrote {
            self.record_installed(&shipped, &digest);
        }
        for ensured in ensured {
            let Some(why) = ensured.copy.problem() else {
                continue;
            };
            self.warn(format!(
                "The {} block hands its work to {}, which PolyWright couldn't make sure is \
                 installed in Leviath, so its workers may not start: {why}",
                block.id, ensured.name
            ));
        }
    }

    /// For a task of a set block whose workers `workers` say what they
    /// make, whose plan and hookup are `plan` and `hooked` and whose copy
    /// of the project is `dir`, its run `run` having handed back `root`:
    /// read each item's file from the worker that made it, and put it
    /// where landing takes it, saying on `notes` each item that came to
    /// nothing and why.
    pub(crate) fn set_outputs(
        &self,
        (dir, plan, hooked): (&Path, &ItemPlan, &HookedRun),
        (run, root): (&str, &RunOutputs),
        workers: Workers,
        notes: &mut Vec<String>,
    ) {
        let read = self.backend.child_outputs(run.to_owned());
        let children = match self.runtime.block_on(read) {
            Ok(children) => children,
            Err(error) => {
                let problem =
                    format!("PolyWright couldn't read what the run's workers handed back: {error}");
                return notes.push(problem);
            }
        };
        // What each worker's run wrote in the shared folder is that run's
        // own: what lands is fetched from it.
        let project = self.project.root.as_path();
        for child in &children {
            crate::outputs::clear_copies(dir, project, &child.outputs.artifacts);
        }
        let ran = Ran::of(&children, workers);
        let handed = match workers.set {
            Set::Frames => plan
                .animation
                .as_ref()
                .map(|job| self.stage_frames(dir, job, (run, root), &ran, notes)),
            Set::Pieces => plan
                .pieces
                .as_ref()
                .map(|job| self.stage_pieces(dir, job, &ran, notes)),
            Set::Long(joined) => {
                Some(self.join_segments(dir, (plan, hooked), (joined, &ran), notes))
            }
        };
        notes.extend(ran.strays(&handed.unwrap_or_default()));
    }

    /// The file the worker that ran the item `id` made, fetched by name
    /// from its run; or why there is none, in words, the item said as
    /// `said`.
    fn fetched(&self, (id, said): (&str, &str), ran: &Ran<'_>) -> Result<Vec<u8>, String> {
        let artifact = ran.workers.artifact;
        let Some(child) = ran.by_item.get(id) else {
            return Err(format!(
                "{said} was never handed to a worker, so nothing was made of it."
            ));
        };
        let outputs = &child.outputs;
        if outputs.artifact(artifact).is_none() {
            return Err(none_from(said, artifact, outputs));
        }
        let file = RunFile::Artifact(artifact.to_owned());
        let fetched = self.backend.run_file(outputs.run_id.clone(), file);
        self.runtime.block_on(fetched).map_err(|error| {
            format!("PolyWright couldn't fetch the {artifact} {said}'s worker made: {error}")
        })
    }

    /// Remove the folder `record`'s run drew from, when it ran a set
    /// block: its run is over, and is not continued.
    pub(crate) fn clear_sets(&self, record: &TaskRecord) {
        let landing = record.landing.as_ref();
        let hooked = landing.and_then(|landing| landing.hookup.as_ref());
        let set = hooked.is_some_and(|hooked| workers(&hooked.blueprint).is_some());
        // Gone already is as good as removed.
        if let (true, Some(workspace)) = (set, self.lander.find(&record.id)) {
            let _ = std::fs::remove_dir_all(workspace.dir.join(SETS_FOLDER));
        }
    }
}

#[cfg(test)]
mod tests;

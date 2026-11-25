//! Running an agent that is a hookup of an installed blueprint
//! ([`polywright_core::hookup`]).
//!
//! An agent saved in the whole-graph format carries its graph, which is
//! rewritten for each task and sent inline ([`crate::tasks`]). A hooked-up
//! agent carries no graph: it names an installed blueprint (a block
//! PolyWright ships, or one the user installed) and says which piece of
//! the picked item fills each input and which piece each output lands on.
//! Which path a dispatch takes is decided by what the saved agent is, and
//! nothing else: the two formats share one file per id.
//!
//! ```mermaid
//! flowchart TD
//!   dispatch["dispatch of a hooked-up agent on an item"] --> check["hookup checked against the kinds and the blueprint"]
//!   check -->|unsound, or a required piece is empty| refuse["refused before anything starts, saying what is valid"]
//!   check --> fill["inputs filled from the item's pieces, files attached"]
//!   fill --> install["the block's copy in Leviath settled: installed, brought up to date, or asked about"]
//!   install --> start["started by name with typed inputs"]
//!   start --> watch["followed like any task: card, questions, approvals"]
//!   watch --> land["each declared artifact landed on its piece: fitted, cut out, held to its contract"]
//!   land -->|holds| done["landed"]
//!   land -->|breaks its contract| again["the same run continued with what was found, twice at most"]
//!   again --> watch
//!   again -->|still breaks it| report["a detailed report to whoever asked"]
//! ```
//!
//! Everything a task is stays as it is for any agent: its record, its
//! card, its questions and approvals, the user's autonomy setting, plans
//! in order ([`crate::chains`]) and the pieces that must exist first
//! ([`crate::prereqs`]). What differs is in three places:
//!
//! - what the task is handed ([`begin`]): typed inputs and attachments
//!   read from the item's pieces by the hookup, in place of the `items`
//!   context and the context tools;
//! - what its run hands back (`crate::outputs::hooked`): the artifacts
//!   the blueprint declares, each landed on the piece the hookup names
//!   through the same fitting, cutting out and contract check as any
//!   piece;
//! - what a broken contract does ([`shortfall`]): the same run goes on
//!   with the findings, where a whole-graph agent is sent a repair task.

use polywright_agents::blocks::{self, Answer, Block};
use polywright_core::clock::Timestamp;
use polywright_core::hookup::{Hookup, InputPieces, PieceRef};
use polywright_core::kind::{KindCatalog, KindRef};
use polywright_core::specialist::{ProjectSpecialist, SPECIALIST_SCHEMA};
use polywright_core::task::TaskRecord;

use crate::service::Service;

pub(crate) mod begin;
pub(crate) mod params;
pub(crate) mod project;
pub(crate) mod sets;
pub(crate) mod shortfall;
pub(crate) mod tool;

/// Where a hooked-up agent's dispatch is kept on the graph its task holds
/// until it starts, which is never sent: the blueprint it starts by name,
/// and for one the user installed, the revision read at dispatch.
pub(crate) const HOOKED_KEY: &str = "polywright_hooked";

/// The block installed as `blueprint`, when it is one of PolyWright's.
pub(crate) fn block_named(blueprint: &str) -> Option<&'static Block> {
    blocks::all()
        .iter()
        .find(|block| block.blueprint_name() == blueprint)
}

/// Whether `record` is a task of a hooked-up agent.
pub(crate) fn is_hooked(record: &TaskRecord) -> bool {
    let landing = record.landing.as_ref();
    landing.is_some_and(|landing| landing.hookup.is_some())
}

/// What `record`'s run answers with, when it is a hooked-up agent's whose
/// blueprint is a block ([`Block::answer`]).
fn answers(record: &TaskRecord) -> Option<Answer> {
    let landing = record.landing.as_ref();
    let hooked = landing.and_then(|landing| landing.hookup.as_ref())?;
    block_named(&hooked.blueprint).map(Block::answer)
}

/// Whether `record`'s run answers with a verdict on its own work
/// ([`polywright_core::report::CheckedReport`]): a hooked-up agent's whose
/// blueprint is a block that does. The text and data blocks answer with
/// what they wrote, and the code block as the coder does ([`codes`]).
pub(crate) fn reports(record: &TaskRecord) -> bool {
    answers(record) == Some(Answer::Checked)
}

/// Whether `record`'s run answers as the coder does
/// ([`polywright_core::report::CodeReport`]): a hooked-up agent's whose
/// blueprint is the code block.
pub(crate) fn codes(record: &TaskRecord) -> bool {
    answers(record) == Some(Answer::Code)
}

/// The kind and piece `at` reads or fills, as the parts of PolyWright that
/// ask only what an agent works from and makes name one: the picked
/// kind's own piece, the piece of the kind a link leads to, or the piece of
/// the kind whose items link back. `None` when the link is not one of
/// `catalog`'s, or leads to no one kind.
fn named(at: &PieceRef, catalog: &KindCatalog) -> Option<KindRef> {
    let kind = match (&at.back, &at.link) {
        (Some(back), _) => back.clone(),
        (None, None) => at.kind.clone(),
        (None, Some(link)) => {
            let picked = catalog.get(at.kind.as_str())?;
            let link = picked.refs.iter().find(|def| def.name == *link)?;
            link.kind.clone()?
        }
    };
    Some(KindRef {
        kind,
        slot: Some(at.piece.clone()),
    })
}

/// `hookup` as the parts of PolyWright that ask only what an agent works
/// from and makes see an agent ([`crate::prereqs`], [`crate::items`]): it
/// consumes the pieces its inputs read and produces the pieces its outputs
/// land on, and it only reads when it is the text block's for the whole
/// project. It has no graph: nothing runs this.
pub(crate) fn as_specialist(hookup: &Hookup, catalog: &KindCatalog) -> ProjectSpecialist {
    let named = |pieces: &mut dyn Iterator<Item = &PieceRef>| -> Vec<KindRef> {
        let mut found: Vec<KindRef> = Vec::new();
        for kind in pieces.filter_map(|at| named(at, catalog)) {
            if !found.contains(&kind) {
                found.push(kind);
            }
        }
        found
    };
    // An agent for the whole project that only reads and reports.
    let reads = blocks::block(blocks::MAKE_TEXT_ID).map(Block::blueprint_name);
    let reads = hookup.for_kind.is_none() && reads.as_ref() == Some(&hookup.blueprint);
    ProjectSpecialist {
        schema: SPECIALIST_SCHEMA,
        id: hookup.id.clone(),
        name: hookup.name.clone(),
        description: hookup.description.clone(),
        read_only: reads,
        focus: None,
        needs: Vec::new(),
        // Every piece of every input, an input filled from several too.
        consumes: named(&mut hookup.inputs.values().flat_map(InputPieces::pieces)),
        produces: named(&mut hookup.outputs.values()),
        regions: Vec::new(),
        route: None,
        model_reason: String::new(),
        graph: serde_json::Value::Null,
        stages: Vec::new(),
        roles: Vec::new(),
        created_at: Timestamp::now(),
    }
}

impl Service {
    /// The project's hooked-up agents; none without project state, and
    /// none (with a warning) when they cannot be read.
    pub(crate) fn hooked_agents(&self) -> Vec<Hookup> {
        if !self.store.exists() {
            return Vec::new();
        }
        self.store.load_hookups().unwrap_or_else(|error| {
            self.warn(format!(
                "Could not read this project's hooked-up agents: {error}"
            ));
            Vec::new()
        })
    }

    /// The hooked-up agent `id`, if there is one.
    pub(crate) fn hooked(&self, id: &str) -> Option<Hookup> {
        let mut hooked = self.hooked_agents().into_iter();
        hooked.find(|hookup| hookup.id == id)
    }

    /// The project's own agents by what each works from and makes: those
    /// saved whole, then the hooked-up ones ([`as_specialist`]).
    pub(crate) fn makers(&self) -> Vec<ProjectSpecialist> {
        let mut makers = self.project_specialists();
        let hooked = self.hooked_agents();
        if let (false, Ok((catalog, _))) = (hooked.is_empty(), self.kinds()) {
            makers.extend(hooked.iter().map(|hookup| as_specialist(hookup, &catalog)));
        }
        makers
    }

    /// The project's own agent `id` by what it works from and makes.
    pub(crate) fn maker(&self, id: &str) -> Option<ProjectSpecialist> {
        self.makers().into_iter().find(|maker| maker.id == id)
    }
}

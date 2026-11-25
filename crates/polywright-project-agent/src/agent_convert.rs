//! Bringing an agent saved with a whole graph of its own
//! ([`ProjectSpecialist`], `schema = 1`) to the new kind of agent: a hookup
//! of one block PolyWright ships ([`polywright_core::hookup`]).
//!
//! The conversion is done by code, never by a model, and only on the
//! user's own click: listing or opening a project converts nothing, it
//! only says what each old agent can become ([`AgentUpdate`]). What it
//! becomes is read from the old file alone:
//!
//! | From the old file | To the hookup |
//! |---|---|
//! | the piece it `produces`, and that piece's contract | `for`, the output, and the block: the one [`crate::agent_design::route`] names for the piece (a set block for a sprite's frames, a tile sheet, many pictures or an over-long sound or clip; the data or text block, whose answer lands, for a map, data, text or code), else the block that makes the piece's media for what it is for |
//! | no piece it `produces` | an agent for the whole project: the text block's when it only reads, the code block's when it changes files |
//! | each kind it `consumes` | that kind's file pieces, one link away, joined in the block's list of `references` in the order the kinds are consumed (a frame's cast and its setting); or, of the items that link back, in their order, as the block's first list of files (a clip's `frames`) |
//! | its `description` and `focus` | `with.instructions` |
//!
//! The hookup is then wired by names and types and held to the check every
//! hookup gets before a run ([`crate::hookup::check()`]).
//!
//! Three outcomes:
//!
//! - **Convert**: the hookup holds. Converting keeps the old file in
//!   `.polywright/old-agents/` (never as a second agent), then writes the
//!   hookup in its place; undoing puts the old file back.
//! - **Recreate**: what it makes has a block, but no hookup can be worked
//!   out of it by code: it makes several pieces, names a piece the
//!   project's kinds lack, or its hookup doesn't hold. The Project Agent
//!   can set it up again from what it is for.
//! - **Stays**: no block makes what it makes (a 3D model, say): it is
//!   offered Recreate too, saying so.
//!
//! An old agent no longer runs: a dispatch of it, a `run`, a panel's
//! button and an edit on its page are refused before anything is asked or
//! spent, in one message ([`old_agent_refusal`]) that offers what its page
//! offers.
//!
//! The stage prompts of the old graph are not carried over: they speak of
//! regions and tools a block doesn't have.

use std::collections::BTreeMap;

use leviath_core::mime::MimeRegistry;
use polywright_agents::blocks::{self, Block};
use polywright_backend::tools::CreateSpecialistArgs;
use polywright_core::capability::Direction;
use polywright_core::capability::limits::{Ceiling, slot_purpose};
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door, Impact};
use polywright_core::hookup::{ANSWER, Hookup, InputPieces, InputValue, PieceRef};
use polywright_core::kind::{KindCatalog, KindDef, KindRef};
use polywright_core::specialist::{AgentSummary, AgentUpdate, ProjectSpecialist};
use polywright_core::worker::{Event, NoticeLevel, Subject};

use crate::agent_design::project as whole_project;
use crate::agent_design::route::{self, Aim, Routed, Whole};
use crate::hookup::preset::INSTRUCTIONS;
use crate::hookup::{BlueprintShape, InputDecl, InputKind, check, complete, find, takes};
use crate::service::Service;
use crate::specialists::user_decision;

/// What an agent for the whole project is said to make, where an agent's
/// update says the piece it makes.
pub(crate) const WHOLE_PROJECT: &str = "no piece (it works on the project as a whole)";

/// What an old agent can become.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Verdict {
    /// This hookup, which holds.
    Convert(Box<Hookup>),
    /// No hookup by code, for this reason, though a block makes what it
    /// makes.
    Recreate(String),
    /// No block makes what it makes, for this reason: it is offered
    /// Recreate too.
    Stays(String),
}

impl Verdict {
    /// What the user is offered for it: to update it, or, when PolyWright
    /// can't, to recreate it. Every old agent is offered one, since none
    /// runs.
    pub(crate) fn update(&self) -> AgentUpdate {
        match self {
            Self::Convert(hookup) => AgentUpdate::Convert {
                block: hookup.blueprint.clone(),
                makes: hookup
                    .outputs
                    .values()
                    .next()
                    .map_or_else(|| WHOLE_PROJECT.to_owned(), ToString::to_string),
            },
            Self::Recreate(why) | Self::Stays(why) => AgentUpdate::Recreate { why: why.clone() },
        }
    }
}

/// Why an old agent's offer can't be worked out: the project's kinds
/// can't be read, so neither can what it makes.
pub(crate) const NO_KINDS: &str = "the project's kinds can't be read";

/// What the user is told when the old agent `name`, offered `update`, is
/// dispatched, run, pressed on a panel or edited: it was saved in the old
/// format, it no longer runs, and what to do on its page.
pub(crate) fn old_agent_refusal(name: &str, update: &AgentUpdate) -> String {
    let lead = format!("The {name} agent was saved in the old format, so it no longer runs.");
    match update {
        AgentUpdate::Recreate { why } => format!(
            "{lead} PolyWright can't update it by itself ({why}), so recreate it on its page \
             (Agents, then {name}): the Project Agent sets it up again as the new kind of agent \
             from what it is for."
        ),
        AgentUpdate::Convert { .. } | AgentUpdate::Undo => format!(
            "{lead} Update it on its page (Agents, then {name}): PolyWright turns it into the new \
             kind of agent and keeps its old file, so you can go back."
        ),
    }
}

/// The project an old agent is converted in: its kinds, the mime types it
/// knows, and the most one request of each connected model makes.
pub(crate) struct Project<'a> {
    /// Its kinds.
    pub(crate) catalog: &'a KindCatalog,
    /// The mime types it knows.
    pub(crate) registry: &'a MimeRegistry,
    /// The most one request makes, by model.
    pub(crate) ceilings: &'a [Ceiling],
}

/// The request the router reads `old` as: what it makes and reads.
fn asked(old: &ProjectSpecialist, produces: Vec<KindRef>) -> CreateSpecialistArgs {
    CreateSpecialistArgs {
        purpose: old.description.clone(),
        needs: Vec::new(),
        // An old agent marked as only reading may still hand back media:
        // what it makes decides, and only one that makes nothing reads.
        read_only: old.read_only && produces.is_empty(),
        consumes: old.consumes.clone(),
        produces,
        focus: old.focus.clone(),
    }
}

/// What the user is offered for the old agent `old` in a project whose
/// kinds are `kinds` (none when they can't be read) and whose models make
/// at most `ceilings`.
fn offer(
    old: &ProjectSpecialist,
    kinds: Option<&(KindCatalog, MimeRegistry)>,
    ceilings: &[Ceiling],
) -> AgentUpdate {
    let Some((catalog, registry)) = kinds else {
        return AgentUpdate::Recreate {
            why: NO_KINDS.to_owned(),
        };
    };
    let project = Project {
        catalog,
        registry,
        ceilings,
    };
    convert(old, &project).update()
}

/// What the old agent `old` can become in `project`.
pub(crate) fn convert(old: &ProjectSpecialist, project: &Project<'_>) -> Verdict {
    let routed = |produces: Vec<KindRef>| {
        let args = asked(old, produces);
        route::route(&args, project.catalog, project.ceilings)
    };
    match routed(old.produces.clone()) {
        Ok(Routed::Piece(aim)) => aimed(old, &aim, project),
        Ok(Routed::Project(work)) => {
            let made = whole_project::made(
                &asked(old, Vec::new()),
                work,
                (&old.id, &old.name),
                (project.catalog, project.registry),
            );
            let mut hookup = made.hookup;
            // Its own words, as an agent made from a piece is given.
            old.description.trim().clone_into(&mut hookup.description);
            let instructions = InputValue::Text(instructions(old));
            hookup.with.insert(INSTRUCTIONS.to_owned(), instructions);
            Verdict::Convert(Box::new(hookup))
        }
        Err(Whole::Several(named)) => {
            // Each piece alone, as an agent of the new kind makes one.
            let made = old.produces.iter().flat_map(|named| {
                let slots = named.slots(project.catalog).into_iter();
                slots.map(|slot| KindRef {
                    kind: named.kind.clone(),
                    slot: Some(slot.name.clone()),
                })
            });
            let pieces: Vec<KindRef> = made.collect();
            let why = format!("it makes more than one piece ({})", named.join(", "));
            match pieces.into_iter().any(|piece| routed(vec![piece]).is_ok()) {
                true => Verdict::Recreate(format!(
                    "{why}, and an agent of the new kind makes one piece, so it is set up again \
                     as one for each"
                )),
                false => Verdict::Stays(format!("{why}, and no block makes any of them")),
            }
        }
        Err(unknown @ Whole::Unknown(_)) => Verdict::Recreate(unknown.why()),
        Err(other) => Verdict::Stays(other.why()),
    }
}

/// The input of every block that makes media that takes files to keep its
/// look consistent with.
const REFERENCES: &str = "references";

/// The media families a block makes a file of.
const MADE: [&str; 3] = ["image", "audio", "video"];

/// The block that makes `aim` for `old`: its set block, else the block
/// that makes the piece's media for what the piece, or else the old
/// agent's own need, says it is for. The message says why there is none.
fn block_for(
    old: &ProjectSpecialist,
    aim: &Aim,
    catalog: &KindCatalog,
) -> Result<&'static Block, String> {
    if let Some(only) = aim.block() {
        return Ok(blocks::block(only).expect("the router names a block PolyWright ships"));
    }
    let slot = catalog
        .slot(aim.kind.as_str(), &aim.piece)
        .expect("a routed piece is the kind's");
    let mut families = slot.accepts.iter().filter_map(|at| at.split('/').next());
    let family = families.find(|family| MADE.contains(family));
    let mut needed = old
        .needs
        .iter()
        .filter(|need| need.direction == Direction::Write && need.mime.split('/').next() == family);
    // What the piece is for, as the router and the models section read
    // it: its own purpose, else what its kind's words say.
    let def = catalog
        .get(aim.kind.as_str())
        .expect("a routed kind is the project's");
    let pattern = format!("{}/*", family.unwrap_or_default());
    let said = slot_purpose(def, slot, &pattern);
    let wanted = said.or_else(|| needed.find_map(|need| need.purpose.clone()));
    // A picture or a clip for no purpose a block is made for is the
    // picture or video block's; a sound has a block per purpose.
    let fallback = match family {
        Some("image") => Some("illustration"),
        Some("video") => Some("video"),
        _ => None,
    };
    let singles = blocks::file_makers().into_iter();
    let singles: Vec<&'static Block> = singles.filter(|block| block.workers().is_none()).collect();
    let made_for = |purpose: &str| {
        let mut made = singles.iter().copied();
        made.find(|block| block.purpose().as_deref() == Some(purpose))
    };
    let chosen = wanted.as_deref().and_then(made_for);
    chosen
        .or_else(|| fallback.and_then(made_for))
        .ok_or_else(|| {
            format!(
                "no block makes `{}`'s sound for {}: there are blocks for music, speech and sound \
             effects",
                aim.said(),
                wanted.as_deref().unwrap_or("a purpose it doesn't say")
            )
        })
}

/// What `old`'s standing instructions become: what it is for, and what its
/// work centres on.
fn instructions(old: &ProjectSpecialist) -> String {
    let mut said = match old.description.trim() {
        "" => format!("Work as this project's {}.", old.name.trim()),
        description => description.to_owned(),
    };
    let focus = old
        .focus
        .as_deref()
        .map(str::trim)
        .filter(|focus| !focus.is_empty());
    if let Some(focus) = focus {
        said.push_str(&format!("\n\nWhat its work centres on: {focus}"));
    }
    said
}

/// Where an agent for items of `kind` reads the piece `piece` of the
/// `other` items: the item's own piece when `other` is its own kind, that
/// piece of the items each link of it to `other` leads to, and that piece
/// of the `other` items that link back to it.
fn reached(kind: &KindDef, other: &KindDef, piece: &str) -> Vec<PieceRef> {
    // A file piece a field of its kind shares its name with is the file's.
    let file = crate::hookup::shadowed(other, piece);
    let mut at = Vec::new();
    if kind.id == other.id {
        at.push(PieceRef::own(&kind.id, piece).as_file(file));
    }
    let links = kind.refs.iter();
    let links = links.filter(|link| link.kind.as_ref() == Some(&other.id));
    at.extend(links.map(|link| PieceRef::linked(&kind.id, &link.name, piece).as_file(file)));
    let back: Vec<&str> = other
        .refs
        .iter()
        .filter(|link| link.kind.as_ref() == Some(&kind.id))
        .map(|link| link.name.as_str())
        .collect();
    // With one link back the short form says it all.
    let several = back.len() > 1;
    at.extend(back.iter().map(|link| {
        let named = several.then_some(*link);
        PieceRef::linking(&kind.id, &other.id, named, piece).as_file(file)
    }));
    at
}

/// Whether `input` takes files: a file, or a list of them.
fn takes_files(input: &InputKind) -> bool {
    match input {
        InputKind::File { .. } => true,
        InputKind::List(item) => matches!(**item, InputKind::File { .. }),
        _ => false,
    }
}

/// The file inputs of `shape` `old`'s consumed kinds fill, for items of
/// `kind`: each kind's file pieces in order. Files of the items that link
/// back fill the first file input not yet filled that takes them; every
/// other file is a reference to keep to, and joins the block's list of
/// references, in the order the old agent consumed the kinds, so a
/// storyboard frame keeps both its cast's and its setting's pictures.
fn reads(
    old: &ProjectSpecialist,
    kind: &KindDef,
    shape: &BlueprintShape,
    project: &Project<'_>,
) -> BTreeMap<String, InputPieces> {
    let mut wired: BTreeMap<String, Vec<PieceRef>> = BTreeMap::new();
    for consumed in &old.consumes {
        let Some(other) = project.catalog.get(consumed.kind.as_str()) else {
            continue;
        };
        let pieces = consumed.slots(project.catalog).into_iter();
        let places = pieces.flat_map(|slot| reached(kind, other, &slot.name));
        let found = places.filter_map(|at| {
            let found = find(project.catalog, &kind.id, &at).ok();
            found.map(|found| (at, found))
        });
        for (at, found) in found {
            // Files of the items that link back come in those items'
            // order, so they fill a list of files of their own (a clip's
            // frames), never one the references share.
            let ordered = at.back.is_some();
            let open = |input: &&InputDecl| match (wired.get(&input.name), ordered) {
                (None, _) => ordered || input.name == REFERENCES,
                (Some(held), false) => {
                    let list = matches!(input.kind, InputKind::List(_));
                    list && input.name == REFERENCES && held.iter().all(|at| at.back.is_none())
                }
                (Some(_), true) => false,
            };
            let files = shape.inputs.iter().filter(|input| takes_files(&input.kind));
            let mut fits = files
                .filter(open)
                .filter(|input| takes(&input.kind, &found, project.registry));
            if let Some(input) = fits.next() {
                wired.entry(input.name.clone()).or_default().push(at);
            }
        }
    }
    let wired = wired.into_iter();
    let read = |(name, pieces)| (name, InputPieces::new(pieces).expect("one piece at least"));
    wired.map(read).collect()
}

/// What `old`, aimed at the piece `aim` it makes, can become: the hookup
/// that holds, or why there is none.
fn aimed(old: &ProjectSpecialist, aim: &Aim, project: &Project<'_>) -> Verdict {
    match hookup(old, aim, project) {
        Ok(hookup) => Verdict::Convert(Box::new(hookup)),
        Err(problems) => Verdict::Recreate(format!(
            "its hookup of a block wouldn't hold: {}",
            problems.join("; ")
        )),
    }
}

/// The hookup that takes `old`'s place, making `aim`; every problem with
/// it otherwise.
fn hookup(
    old: &ProjectSpecialist,
    aim: &Aim,
    project: &Project<'_>,
) -> Result<Hookup, Vec<String>> {
    let block = block_for(old, aim, project.catalog).map_err(|why| vec![why])?;
    let blueprint = block.blueprint_name();
    let shape = BlueprintShape::of_graph(&blueprint, &block.declared());
    let mut hookup = Hookup::new(&old.id, &old.name, &blueprint, aim.kind.clone());
    old.description.trim().clone_into(&mut hookup.description);
    let lands = aim.piece_ref();
    for artifact in &shape.artifacts {
        hookup.outputs.insert(artifact.name.clone(), lands.clone());
    }
    // A block whose answer is the piece lands its answer.
    if block.writes_answer() {
        hookup.outputs.insert(ANSWER.to_owned(), lands);
    }
    let instructions = InputValue::Text(instructions(old));
    hookup.with.insert(INSTRUCTIONS.to_owned(), instructions);
    let kind = project
        .catalog
        .get(aim.kind.as_str())
        .expect("a routed kind is the project's");
    hookup.inputs = reads(old, kind, &shape, project);
    let hookup = complete(&hookup, &shape, project.catalog, project.registry);
    let problems = check(&hookup, &shape, project.catalog, project.registry);
    match problems.is_empty() {
        true => Ok(hookup),
        false => Err(problems),
    }
}

impl Service {
    /// What each of the project's agents saved with a whole graph can
    /// become ([`convert`]), and that each hooked-up agent whose old file
    /// is kept can go back, set on `list` (the Agents page's). Nothing is
    /// written: this is what the page offers, not a change.
    pub(crate) fn offer_updates(
        &self,
        list: &mut [AgentSummary],
        kinds: Option<&(KindCatalog, MimeRegistry)>,
    ) {
        let kept = self.old_agents();
        let olds = self.project_specialists();
        let ceilings = kinds.map(|_| self.ceilings()).unwrap_or_default();
        for summary in list.iter_mut().filter(|summary| !summary.built_in) {
            let old = olds.iter().find(|old| old.id == summary.id);
            summary.update = match old {
                Some(old) => Some(offer(old, kinds, &ceilings)),
                None => kept
                    .iter()
                    .any(|kept| kept.id == summary.id && summary.installed.is_none())
                    .then_some(AgentUpdate::Undo),
            };
        }
    }

    /// Why the agent `id` can't run, when it was saved in the old format
    /// ([`old_agent_refusal`]); `None` for any other agent. Checked before
    /// anything is asked or spent, and reads nothing but the project.
    pub(crate) fn old_agent_problem(&self, id: &str) -> Option<String> {
        let old = self.project_specialist(id)?;
        let kinds = self.kinds().ok();
        let ceilings = kinds.as_ref().map(|_| self.ceilings()).unwrap_or_default();
        let update = offer(&old, kinds.as_ref(), &ceilings);
        Some(old_agent_refusal(&old.name, &update))
    }

    /// The whole-graph agents kept from before each was converted; none
    /// without project state, and none (with a warning) when they can't be
    /// read.
    pub(crate) fn old_agents(&self) -> Vec<ProjectSpecialist> {
        if !self.store.exists() {
            return Vec::new();
        }
        self.store.load_old_agents().unwrap_or_else(|error| {
            self.warn(format!(
                "Could not read the agents kept from before they were updated: {error}"
            ));
            Vec::new()
        })
    }

    /// UpdateAgents, the user's own click: convert each of `ids` that can
    /// be ([`convert`]), keeping its old file first, and list the agents
    /// again. One that can't is refused, saying why and what is valid.
    pub(crate) fn update_agents(&self, ids: &[String]) {
        let kinds = self.kinds();
        let ceilings = self.ceilings();
        let (mut refused, mut updated) = (Vec::new(), Vec::new());
        for id in ids {
            match self.update_agent(id, kinds.as_ref(), &ceilings) {
                Ok(()) => updated.push(id),
                Err(why) => refused.push(why),
            }
        }
        self.emit(Event::Agents(self.agent_summaries()));
        // An updated agent's page, when it is open, shows it as it is now.
        for id in updated {
            self.emit_page(id);
        }
        if !refused.is_empty() {
            self.refuse_with(NoticeLevel::Warning, Subject::Settings, refused.join(" "));
        }
    }

    /// Convert the old agent `id` in a project whose kinds are `kinds`.
    fn update_agent(
        &self,
        id: &str,
        kinds: Result<&(KindCatalog, MimeRegistry), &String>,
        ceilings: &[Ceiling],
    ) -> Result<(), String> {
        let Some(old) = self.project_specialist(id) else {
            return Err(format!(
                "There's no agent \"{id}\" saved with a graph of its own in this project, so \
                 there is nothing to update."
            ));
        };
        let name = &old.name;
        let (catalog, registry) = kinds.map_err(|why| {
            format!("The {name} agent wasn't updated: the project's kinds can't be read ({why}).")
        })?;
        let project = Project {
            catalog,
            registry,
            ceilings,
        };
        let hookup = match convert(&old, &project) {
            Verdict::Convert(hookup) => hookup,
            Verdict::Recreate(why) | Verdict::Stays(why) => {
                return Err(format!(
                    "The {name} agent can't be updated by itself: {why}. Agents that make one \
                     piece a block makes (a picture, sound or clip, a sprite's frames, a tile \
                     set, a long sound or clip, a map or other data, a text) or none can."
                ));
            }
        };
        let saved = self
            .store
            .keep_old_agent(&old)
            .and_then(|()| self.store.save_hookup(&hookup));
        saved.map_err(|error| format!("The {name} agent wasn't updated: {error}"))?;
        let record = user_decision(
            None,
            format!(
                "Updated the agent \"{name}\" to a hookup of {}",
                hookup.blueprint
            ),
            "Update it to the new kind of agent".to_owned(),
            (Door::TwoWay, DecisionCategory::Code, Impact::Low),
            DecisionStatus::Accepted,
            Some("Undo it on the agent's page: its old file is kept.".to_owned()),
        );
        self.record_decision(&mut self.state(), record);
        Ok(())
    }

    /// UndoAgentUpdate, the user's own click: put the kept old file of the
    /// agent `id` back in place of its hookup, and list the agents again.
    pub(crate) fn undo_agent_update(&self, id: &str) {
        let kept = self.old_agents().into_iter().find(|old| old.id == id);
        let Some(old) = kept else {
            let message = format!(
                "No earlier version of \"{id}\" is kept, so there is nothing to go back to."
            );
            return self.refuse_with(NoticeLevel::Warning, Subject::Settings, message);
        };
        let put = self
            .store
            .save_specialist(&old)
            .and_then(|()| self.store.remove_old_agent(id));
        if let Err(error) = put {
            let message = format!("The {} agent couldn't go back: {error}", old.name);
            return self.refuse_with(NoticeLevel::Error, Subject::Settings, message);
        }
        let record = user_decision(
            None,
            format!("Put the agent \"{}\" back as it was", old.name),
            "Go back to its own graph".to_owned(),
            (Door::TwoWay, DecisionCategory::Code, Impact::Low),
            DecisionStatus::Accepted,
            Some("Update it again on its page.".to_owned()),
        );
        self.record_decision(&mut self.state(), record);
        self.emit(Event::Agents(self.agent_summaries()));
        self.emit_page(id);
    }
}

#[cfg(test)]
mod tests;

//! A run's files, landed as the project's items.
//!
//! When a task whose agent produces kinds succeeds ([`ItemPlan`]), each file
//! its run handed back whose type a produced kind's slot takes becomes a
//! part of an item of that kind: the item the dispatch named as its target,
//! or one new item of the kind, named after the task. A task with a target
//! of a kind its agent makes fills only that kind ([`aimed`]): matching a
//! file's type across kinds is for a task with none. The file's bytes are
//! fetched from the backend and written into the task's workspace as a
//! normal project file, where the kind keeps its files
//! ([`Layout::path_for`]; a kind with no layout keeps them in a folder named
//! after it). They replace the item's earlier file in a slot that keeps
//! one; in a slot that holds many, each takes the first name free of the
//! item's files, the project's and those given to other tasks' files not
//! landed yet, so two tasks filling one slot side by side both land. A
//! file the run added somewhere else in the workspace moves there. The files
//! land with the task's other changes, through the same workspace, so
//! History can undo them. The item's record, saying which agent made it, in
//! which task, from which items and on what request, is staged with the
//! run's other outputs ([`polywright_context::stage`]) over the item as the
//! task's copy had it, and placed through the store once the files landed
//! ([`crate::place`]): held, for the conflict resolver, when the item
//! changed meanwhile in a way it can't merge.
//!
//! A slot's contract says what its pictures must look like
//! ([`ImageSpec`](polywright_core::kind::ImageSpec), the contract's own): a
//! sprite's slot says a size and a transparent background. A model draws
//! large, on a background
//! of its own, so such a picture is kept as PNG, cut out of its background,
//! trimmed and scaled to the size ([`cutout`]).
//!
//! An animated part's frames ([`crate::animate`]) and a part's still
//! pieces ([`crate::pieces`]) are handed back in staging folders of their
//! own, and land as their jobs planned them: the frames as the part's
//! sheet and index, each piece at its file, in the pieces' order. A part
//! its run made in segments and joined lands on the item and part it was
//! joined for ([`joined`]).
//!
//! A new item is named after what its output is of: the name the run gave
//! the file, else the subject of the request, else the kind, and never the
//! dispatch's title, which names a button rather than a thing
//! ([`item_name`]).
//!
//! A file that is a part the task was fed (its target's or one it works
//! from), handed back, is never landed over what the run made: what the
//! run wrote in its place lands, or nothing does ([`handed_back`]).
//!
//! A model picks its own format (Meta's image model answers WebP), so a
//! picture whose slot keeps none of its format is redrawn as PNG or JPEG
//! when the slot takes one of those ([`STILL_FORMATS`]).
//!
//! A part records what its file really is (the type its bytes show, their
//! size and hash), not what the slot expected, and its file is named for
//! that type: an mp3 the run called WAV lands as `.mp3` ([`kept_as`]).
//! Only a file whose bytes are a type its slot takes none of is held back,
//! and the task's notes say so; a picture that can't be redrawn or cut to
//! fit stays as the agent made it. An item that is malformed
//! ([`ItemRecord::problems`]: a part in no slot, fields its schema can't
//! read) is not recorded: its files still land, and the task's result says
//! why its record did not.

use std::collections::{BTreeMap, BTreeSet};

use leviath_core::mime::{MimeRegistry, MimeType};
use panel_spec::path::ProjectPath;
use polywright_backend::RunFile;
use polywright_context::stage::StagedRun;
use polywright_context::{Actor, Origin};
use polywright_core::ItemId;
use polywright_core::clock::Timestamp;
use polywright_core::item::{ItemKey, ItemRecord, PartRef, Provenance};
use polywright_core::kind::PartSpec;
use polywright_core::kind::animation::job::STAGING;
use polywright_core::kind::pieces::STAGING as PIECES_STAGING;
use polywright_core::kind::{DEFAULT_LAYOUT_FILE, KindCatalog, KindId, KindRef, Layout, PartSlot};
use polywright_core::landing::Workspace;
use polywright_core::store::{FsStateStore, ItemStore};
use polywright_core::task::{ItemPlan, RunOutput, TaskRecord, TaskResult, TaskStatus};

use crate::mend::{Checked, Finding};
use crate::service::Service;
use naming::{fill_title, without_strays};

pub(crate) mod alike;
mod animation;
pub(crate) mod answered;
mod contract;
mod cutout;
mod file_edit;
mod handed_back;
mod hooked;
mod joined;
mod made;
mod naming;
mod pictures;
mod pieces;
pub(crate) mod pixels;
mod similar;
mod tiles;

pub(crate) use contract::packed;
use file_edit::Held;
pub(crate) use file_edit::enlarged;
pub(crate) use hooked::clear_copies;
pub(crate) use pictures::redraw;
use pictures::{draw, made_to_fit, piece_fitted, piece_to_fit, still};

/// `bytes`, a still picture of the type `mime`, as landing keeps it under
/// its part's `rules`: cut out and scaled to them, with the type it is
/// kept as. A run's own check holds what it made the same way
/// ([`crate::context_mcp`]).
pub(crate) fn as_landed(
    bytes: &[u8],
    rules: &polywright_core::kind::ImageSpec,
    mime: &MimeType,
) -> Result<(Vec<u8>, MimeType), String> {
    let kept = still(mime);
    made_to_fit(bytes, rules, &kept).map(|fitted| (fitted, kept))
}

/// The extension of a file whose type names none.
pub(crate) const NO_EXTENSION: &str = "bin";

/// The most numbered ids tried for a new item before giving up.
pub(crate) const MAX_TRIES: usize = 100;

/// What landing one task's outputs works with.
struct Landing<'a> {
    /// The task.
    record: &'a TaskRecord,
    /// Its run.
    run: &'a str,
    /// Its plan.
    plan: &'a ItemPlan,
    /// Its workspace.
    workspace: &'a Workspace,
    /// The records in its workspace: the items as the task was fed them.
    store: FsStateStore,
    /// Where its records are staged, for placement once it lands.
    staged: StagedRun,
    /// The project's model, which its records are made over.
    project: &'a dyn ItemStore,
    /// What it was fed, and what landing has done with it.
    fed: handed_back::Fed,
    /// The project's kinds.
    catalog: KindCatalog,
    /// The project's mime registry.
    registry: MimeRegistry,
    /// The media editor's change of an item's part: its path, and the
    /// bytes that land there ([`file_edit`]).
    edited: file_edit::Edited,
    /// Whether that change was kept: held to its part's contract, landed
    /// there, and its item recorded.
    edit_kept: std::cell::Cell<bool>,
    /// What is said of the parts kept, for the task's notes ([`made`]).
    said: std::cell::RefCell<Vec<String>>,
}

impl Landing<'_> {
    /// The item `key` as the run has made it so far: staged, else what it
    /// is made over ([`Landing::base`]).
    fn load(&self, key: &ItemKey) -> Result<Option<ItemRecord>, String> {
        let staged = self.staged.records().map_err(|error| error.to_string())?;
        if let Some(record) = staged.into_iter().rev().find(|record| record.key() == *key) {
            return Ok(Some(record));
        }
        self.base(key)
    }

    /// The item `key` a record of the run's is made over: as the project's
    /// model has it now, else as the task's copy had it.
    fn base(&self, key: &ItemKey) -> Result<Option<ItemRecord>, String> {
        match self
            .project
            .load_item(key)
            .map_err(|error| error.to_string())?
        {
            Some(record) => Ok(Some(record)),
            None => self.store.load_item(key).map_err(|error| error.to_string()),
        }
    }
}

impl Service {
    /// Remove the scratch folder of `record`'s workspace
    /// ([`polywright_core::landing::SCRATCH`]): what its agents made only
    /// to check their work, which never lands (gone already is as good as
    /// removed).
    pub(crate) fn clear_scratch(&self, record: &TaskRecord) {
        if let Some(workspace) = self.lander.find(&record.id) {
            let _ = std::fs::remove_dir_all(workspace.dir.join(polywright_core::landing::SCRATCH));
        }
    }

    /// Land the files `record`'s run handed back as the items its plan
    /// says, in its workspace, before the workspace's changes are read.
    /// Nothing happens unless the task succeeded with a plan, a run and a
    /// workspace. Anything that goes wrong is a note on `result`.
    ///
    /// What is missing, when the plan's graph makes media and no file of
    /// it landed: such a task did not do its job, whatever its run said,
    /// and fails with this. A line for each item its files were kept as,
    /// which the task's summary says only once the task has succeeded
    /// ([`Kept::say`]). And which parts broke their contract, and which
    /// hold: a part that breaks it is repaired by its agent
    /// ([`crate::mend`]).
    pub(crate) fn keep_outputs(
        &self,
        record: &TaskRecord,
        status: &TaskStatus,
        result: &mut TaskResult,
    ) -> Kept {
        // A piece a run wrote as its answer never lands as a file of its
        // own, however this ends: its folder goes when this returns.
        let copy = self.lander.find(&record.id);
        let _answered = copy
            .as_ref()
            .map(|copy| answered::Cleared(copy.dir.as_path()));
        // A hooked-up agent's run hands back what its hookup lands.
        self.hooked_outputs(record, status, result);
        // The media editor's change goes where its file is first.
        let edited = match self.land_edit(record, status, result) {
            Ok(edited) => edited,
            Err(missing) => return Kept::missing(missing),
        };
        let plan = record
            .landing
            .as_ref()
            .and_then(|landing| landing.items.as_ref());
        let workspace = self.lander.find(&record.id);
        // A joined part never lands as a file of its own, however this
        // ends: its folder goes when this returns.
        let _joined = workspace
            .as_ref()
            .map(|workspace| joined::Cleared(&workspace.dir));
        let (Some(plan), Some(run), Some(workspace), TaskStatus::Succeeded) =
            (plan, &record.run_id, &workspace, status)
        else {
            // An animation's staged frames never land as files of their
            // own, whatever became of the task.
            let animated = plan.is_some_and(|plan| plan.animation.is_some());
            if let Some(workspace) = workspace.as_ref().filter(|_| animated) {
                animation::clear(&workspace.dir);
            }
            // Nor do a part's staged pieces.
            let pieced = plan.is_some_and(|plan| plan.pieces.is_some());
            if let Some(workspace) = workspace.as_ref().filter(|_| pieced) {
                pieces::clear(&workspace.dir);
            }
            return Kept::default();
        };
        let (catalog, registry) = match self.kinds() {
            Ok(kinds) => kinds,
            Err(problem) => {
                result.notes.push(problem);
                return Kept::default();
            }
        };
        let changes = match self.lander.changes(workspace) {
            Ok(changes) => changes,
            Err(error) => {
                let problem = format!("PolyWright couldn't read what the task added: {error}");
                result.notes.push(problem);
                return Kept::default();
            }
        };
        let store = FsStateStore::new(&workspace.dir);
        let fed = match handed_back::Fed::read(&store, plan, &changes) {
            Ok(fed) => fed,
            Err(error) => {
                let problem = format!("PolyWright couldn't read what the task was given: {error}");
                result.notes.push(problem);
                return Kept::default();
            }
        };
        let landing = Landing {
            edited,
            edit_kept: std::cell::Cell::new(false),
            said: Default::default(),
            record,
            run,
            plan,
            workspace,
            fed,
            store,
            project: self.store.as_ref(),
            staged: StagedRun::new(&self.project.root, &record.id.0),
            catalog,
            registry,
        };
        let outputs = result.outputs.clone();
        let mut misnamed = Vec::new();
        let mut checked = Checked::default();
        let mut unchanged = Vec::new();
        let (mut kept, mut landed, aimed) = self.land_outputs(
            &landing,
            &outputs,
            (&mut result.notes, &mut misnamed, &mut checked),
            &mut unchanged,
        );
        if let Some((_, _, said)) = &landing.edited {
            said.say(landing.edit_kept.get(), (&mut kept, &mut result.notes));
        }
        let (lines, joins) = self.land_joined(&landing, (&mut result.notes, &mut checked));
        kept.extend(lines);
        landed += joins;
        result.notes.append(&mut landing.said.borrow_mut());
        result.summary = restated(&result.summary, &misnamed);
        retyped(&mut result.outputs, &misnamed);
        // Fewer files than were asked for is said, never taken as done.
        if let Some(short) = short(plan, aimed) {
            result.notes.push(short.clone());
            kept.push(short);
        }
        if let Some(job) = &plan.animation {
            let drawn = self.land_animation(&landing, job, &mut result.notes, &mut checked);
            landed += usize::from(drawn.is_some());
            kept.extend(drawn.map(|drawn| drawn.line));
        }
        let pieces = plan.pieces.as_ref().zip(plan.target.as_ref());
        if let Some(drawn) =
            pieces.and_then(|job| self.land_pieces(&landing, job, &mut result.notes, &mut checked))
        {
            landed += drawn.placed;
            kept.push(drawn.line);
        }
        let missing = (landed == 0 && !plan.makes.is_empty())
            .then(|| nothing_landed(plan, &outputs, &unchanged));
        Kept {
            missing,
            lines: kept,
            checked,
        }
    }

    /// Land each of `outputs` a produced kind takes, then record the items
    /// they made; a line for each item recorded, saying its files, how
    /// many files landed, and how many of them landed in the slot of the
    /// target the plan aims at. A file kept as another type than the run
    /// said it was (not a picture, which is redrawn to it) is listed in
    /// `misnamed`, as the type said and the type it is. Each part a file
    /// was held to is in `checked`: breaking its contract, or holding.
    /// Each part the run handed back as it was fed, unchanged, is said in
    /// `unchanged` ([`handed_back`]).
    fn land_outputs(
        &self,
        landing: &Landing<'_>,
        outputs: &[RunOutput],
        (notes, misnamed, checked): (&mut Vec<String>, &mut Vec<Misnamed>, &mut Checked),
        unchanged: &mut Vec<String>,
    ) -> (Vec<String>, usize, u32) {
        let mut landed = 0;
        let mut aimed = 0;
        let mut keys: BTreeMap<KindId, Vec<ItemKey>> = BTreeMap::new();
        let mut made: BTreeMap<ItemKey, ItemRecord> = BTreeMap::new();
        let mut filled: BTreeSet<(ItemKey, String)> = BTreeSet::new();
        // The item the media editor's change landed on, said kept once its
        // record is.
        let mut edit_on: Option<ItemKey> = None;
        // An animation's staged frames and key pose are its own to assemble
        // ([`Service::land_animation`]), never parts of their own.
        // So are a part's staged pieces ([`Service::land_pieces`]).
        let staged = |output: &RunOutput| {
            let plan = landing.plan;
            (output.path.starts_with(&format!("{STAGING}/")) && plan.animation.is_some())
                || (output.path.starts_with(&format!("{PIECES_STAGING}/")) && plan.pieces.is_some())
        };
        let outputs: Vec<&RunOutput> = outputs.iter().filter(|output| !staged(output)).collect();
        let lone = lone(landing, &outputs);
        // Why each file that fits nowhere was left out: said when none of
        // the media the plan makes landed, which is when the task fails
        // saying its notes say why ([`nothing_landed`]).
        let mut unkept = Vec::new();
        for output in outputs {
            let Some((kind, slot, mime)) = place(landing, output, lone) else {
                unkept.push(unplaced(landing, output));
                continue;
            };
            let taken = keys.entry(kind.kind.clone()).or_default();
            let key = match taken.iter().find(|key| {
                slot.many
                    || !filled.contains(&((*key).clone(), slot.name.clone()))
                    || landing.plan.target.as_ref() == Some(*key)
            }) {
                Some(key) => key.clone(),
                None => {
                    let key = item_key(landing, &kind.kind, output, taken);
                    taken.push(key.clone());
                    key
                }
            };
            let one = !slot.many;
            let slot = slot.name.clone();
            let full = one && filled.contains(&(key.clone(), slot.clone()));
            if !made.contains_key(&key) {
                match landing.load(&key) {
                    Ok(found) => {
                        let item = found
                            .unwrap_or_else(|| ItemRecord::new(key.kind.clone(), key.id.clone()));
                        made.insert(key.clone(), item);
                    }
                    Err(error) => {
                        notes.push(format!("PolyWright couldn't read {key}: {error}"));
                        continue;
                    }
                }
            }
            let item = made.get_mut(&key).expect("just made");
            // A slot that keeps one file has it replaced; one that holds
            // many keeps what it had, and each new file takes a name of
            // its own ([`Service::free_path`]).
            let held = match one {
                true => None,
                false => Some(item.parts.as_slice()),
            };
            let landed_as =
                self.land_output(landing, output, (&key, &slot, held, full), mime, checked);
            landing.fed.record(&key, &landed_as);
            match landed_as {
                Ok(file) => {
                    let part = file.into_part();
                    let real = part.blob.mime_type.to_string();
                    if real != output.mime && !real.starts_with("image/") {
                        misnamed.push(Misnamed {
                            path: output.path.clone(),
                            said: output.mime.clone(),
                            real,
                        });
                    }
                    // A part rewritten, in a slot that holds many,
                    // replaces the part it was ([`handed_back`]).
                    let replaced = |path: &ProjectPath| landing.fed.replaced(&key, path);
                    // The media editor's change takes the place of the one
                    // file it changed ([`file_edit::place_of`]).
                    let edit = landing.edited.as_ref().map(|(at, ..)| at.as_str());
                    let edit = edit.filter(|at| *at == output.path);
                    if edit.is_some() {
                        edit_on = Some(key.clone());
                    }
                    let place = file_edit::place_of(&item.parts, edit, &slot, &part.path);
                    if edit.is_none() {
                        item.parts
                            .retain(|kept| kept.slot != slot || (!one && !replaced(&kept.path)));
                    }
                    filled.insert((key.clone(), slot.clone()));
                    let plan = landing.plan;
                    let at = plan.target.as_ref() == Some(&key);
                    aimed += u32::from(at && plan.slot.as_deref() == Some(slot.as_str()));
                    let spec = landing
                        .catalog
                        .part_spec(key.kind.as_str(), &slot, &item.fields);
                    let spec = spec.and_then(Result::ok);
                    notes.extend(spec.and_then(|spec| contract::unmeasured(&spec, &slot)));
                    match place {
                        Some(at) => item.parts[at] = part,
                        None => item.parts.push(part),
                    }
                    landed += 1;
                }
                Err(unkept) => unkept.say(&output.name, notes, unchanged),
            }
        }
        // An animation says its own ([`Service::land_animation`]).
        let animated = landing.plan.animation.is_some();
        if landed == 0 && !landing.plan.makes.is_empty() && !animated {
            notes.extend(unkept);
        }
        let mut kept = Vec::new();
        // An item whose every file was handed back unchanged was not made
        // anew.
        for (key, item) in made.into_iter().filter(|(key, _)| !landing.fed.idle(key)) {
            let files = kept_files(&item);
            if record(landing, key.clone(), item, notes) {
                kept.push(format!("Kept as {key}: {files}."));
                let edited = edit_on.as_ref() == Some(&key);
                landing.edit_kept.set(landing.edit_kept.get() || edited);
            }
        }
        (kept, landed, aimed)
    }

    /// Fetch `output`'s bytes and write them where `key`'s kind keeps
    /// `slot`'s file: for a slot that holds many, whose parts so far are
    /// `held`, at the first of its paths free ([`Service::free_path`]).
    /// A file the run added elsewhere moves there. The part it makes. A
    /// part with a contract is in `checked` either way: holding, or
    /// breaking it, with what the check found. A part the task was fed,
    /// handed back, is what the run wrote in its place, if anything; a part
    /// it rewrote is replaced where it was ([`handed_back`]).
    fn land_output(
        &self,
        landing: &Landing<'_>,
        output: &RunOutput,
        (key, slot, held, full): (&ItemKey, &str, Option<&[PartRef]>, bool),
        mime: MimeType,
        checked: &mut Checked,
    ) -> Result<handed_back::Landed, handed_back::Unkept> {
        // A part the run holds is fetched by its hash; a file it handed
        // back, by its name.
        let file = match (&output.sha256, output.part) {
            (Some(sha256), true) => RunFile::Blob(sha256.clone()),
            _ => RunFile::Artifact(output.name.clone()),
        };
        let fetch = || {
            let fetched = self.backend.run_file(landing.run.to_string(), file);
            let fetched = self.runtime.block_on(fetched);
            fetched.map_err(|error| format!("PolyWright couldn't fetch it: {error}"))
        };
        // A joined part, and an answer written as a piece, are in the copy
        // already.
        let dir = &landing.workspace.dir;
        let joined = joined::staged(dir, output).or_else(|| answered::staged(dir, output));
        let fetched = joined.is_none();
        let edited = landing
            .edited
            .as_ref()
            .filter(|(at, ..)| *at == output.path);
        let bytes = joined
            .unwrap_or_else(|| edited.map_or_else(fetch, |(_, bytes, _)| Ok(bytes.clone())))?;
        // A part the task was fed, handed back, is what the run wrote in
        // its place, if anything; a joined part is PolyWright's own.
        let judge = || landing.fed.judge(landing, output, (key, slot), &bytes);
        let mut judged = fetched.then(judge).transpose()?.unwrap_or_default();
        // A slot that keeps one file keeps the first the run made for it:
        // a second would leave the item's record malformed, and unrecorded.
        if full {
            let full =
                format!("{key}'s {slot} keeps one file, and an earlier one of this run fills it.");
            return Err(full.into());
        }
        let mut bytes = judged.bytes(bytes);
        // What the bytes are, whatever the run called them.
        let sniffed = landing.registry.sniff(&bytes);
        let mut mime = match sniffed.as_ref() {
            Some(real) => kept_as(landing, key, slot, mime, real)?,
            None => mime,
        };
        let made = sniffed.or_else(|| MimeType::parse(&output.mime).ok());
        let kind = key.kind.as_str();
        let found = landing.catalog.slot(kind, slot);
        found.map(contract::sheet_refused).unwrap_or(Ok(()))?;
        // The part is made to its spec: the item's own values over its
        // kind's.
        let record = landing
            .load(key)
            .ok()
            .flatten()
            .unwrap_or_else(|| ItemRecord::new(key.kind.clone(), key.id.clone()));
        let part = landing.catalog.part_spec(kind, slot, &record.fields);
        let part = part.and_then(Result::ok);
        // The media editor's change of an animated part's picture is held
        // as that picture is: its sheet, or one frame ([`file_edit::held`]).
        let at = (landing.workspace.dir.as_path(), output.path.as_str());
        let piece = (&record, slot, part.as_ref());
        let as_edit = edited.and_then(|_| file_edit::held(at, piece, &bytes));
        let rules = part.as_ref().and_then(PartSpec::picture_rules);
        let rules = rules.or_else(|| found.and_then(PartSlot::image));
        let rules = rules.filter(|_| as_edit != Some(Held::Sheet));
        // A picture its slot makes demands of is cut out and scaled to
        // them, whatever format it came in, and kept as PNG unless its
        // slot keeps JPEG; one whose slot keeps none of its format is
        // redrawn in one it does. A picture that can't be made to fit, or
        // bytes that aren't the picture the run said, are not kept. Any
        // other bytes stay as they are, and the part says what they are.
        let picture = made.as_ref().is_some_and(|real| real.kind() == "image");
        let converted = match &rules {
            Some(rules) if picture => {
                mime = still(&mime);
                Some(made_to_fit(&bytes, rules, &mime))
            }
            _ if made.as_ref().map(MimeType::as_str) != Some(mime.as_str()) => {
                Some(redraw(&bytes, &mime))
            }
            _ => None,
        };
        if let Some(drawn) = converted {
            bytes = drawn?;
        }
        // Then held to its contract: what a part is, measured, against
        // its spec, the one check every path shares. A sound or clip
        // refused short or long teaches what its model makes, and one its
        // model made that lands corrects a record it shows wrong
        // ([`crate::limits`]).
        let load = |key: &ItemKey| landing.load(key).ok().flatten();
        let holding = match as_edit {
            Some(Held::Frame(errors)) if errors.is_empty() => Ok(None),
            Some(Held::Frame(errors)) => Err(errors),
            _ => contract::holds(
                &landing.catalog,
                &record,
                slot,
                (&bytes, mime.as_str()),
                &load,
            ),
        };
        // Only a file its model made teaches what the model makes: not a
        // joined part, nor an edit's.
        let part = (&landing.catalog, &record, slot);
        let own = fetched && edited.is_none();
        match holding {
            Ok(Some(facts)) => {
                self.note_landed(landing.record, part, (&bytes, mime.as_str()), own);
                match made::review(landing, &record, (key, slot), (&facts, &bytes)) {
                    Some(lacking) => checked.findings.push(lacking),
                    None => checked.sound.push((key.clone(), slot.to_owned())),
                }
            }
            Ok(None) => {}
            Err(errors) => {
                self.note_take(landing.record, part, (&bytes, mime.as_str()), own);
                let problem = contract::broken(&landing.catalog, &record, slot, &errors);
                checked.findings.push(Finding {
                    item: key.clone(),
                    slot: slot.to_owned(),
                    errors,
                    file: Some(output.name.clone()),
                    sha256: None,
                });
                return Err(problem.into());
            }
        }
        let info = landing.registry.info(&mime);
        let ext = info.extensions.first().map_or(NO_EXTENSION, String::as_str);
        let layout = landing
            .catalog
            .get(kind)
            .and_then(|kind| kind.layout.clone())
            .unwrap_or_else(|| Layout::new(kind, DEFAULT_LAYOUT_FILE));
        // The media editor's change lands where the file it changed is.
        let edited_at = edited.and_then(|(at, ..)| ProjectPath::new(at).ok());
        let path = match (edited_at.or_else(|| judged.at(&info.extensions)), held) {
            (Some(path), _) => path,
            (None, None) => layout.path_for(&key.id.0, slot, 1, ext)?,
            (None, Some(held)) => {
                self.free_path(landing, output, (key, slot, held), (&layout, ext))?
            }
        };
        judged.land(landing, (output, slot), (path, bytes))
    }

    /// The first path `layout` gives a file of `key`'s `slot` (one that
    /// holds many) with the extension `ext` that nothing holds yet: no
    /// part of the item as it is in the task (`held`) or in the project,
    /// no file in the task's workspace other than the one `output` is, no
    /// file in the project, and no path given to a file of another task
    /// not landed yet. Two tasks filling one slot at once, as two layers
    /// of a level's background drawn side by side, each land a file of
    /// their own, and the item's record merges both.
    fn free_path(
        &self,
        landing: &Landing<'_>,
        output: &RunOutput,
        (key, slot, held): (&ItemKey, &str, &[PartRef]),
        (layout, ext): (&Layout, &str),
    ) -> Result<ProjectPath, String> {
        let project = self.store.load_item(key).ok().flatten();
        let parts = held
            .iter()
            .chain(project.iter().flat_map(|item| &item.parts));
        let parts: BTreeSet<&str> = parts.map(|part| part.path.as_str()).collect();
        let mut given = self
            .given_paths
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // A part's pieces are numbered from 1, unless the item holds its
        // first under the bare name, from before ([`Layout::piece_path_for`]).
        let bare = layout.path_for(&key.id.0, slot, 1, ext).ok();
        let numbered = !bare.is_some_and(|bare| parts.contains(bare.as_str()));
        for n in 1..=MAX_TRIES {
            let path = match numbered {
                true => layout.piece_path_for(&key.id.0, slot, n, ext),
                false => layout.path_for(&key.id.0, slot, n, ext),
            }?;
            let at = path.as_str();
            let taken = parts.contains(at)
                || given.contains(at)
                || (at != output.path && landing.workspace.dir.join(at).exists())
                || self.project.root.join(at).exists();
            if !taken {
                given.insert(at.to_owned());
                return Ok(path);
            }
        }
        Err(format!(
            "{key}'s {slot} holds {MAX_TRIES} files already, and a new one has no name left"
        ))
    }
}

/// What landing a task's outputs kept, and what it owed and didn't make.
#[derive(Debug, Default)]
pub(crate) struct Kept {
    /// Why the task did not do its job: the media it makes didn't land.
    pub(crate) missing: Option<String>,
    /// A line for each item its files were kept as.
    pub(crate) lines: Vec<String>,
    /// The parts it held to their contracts: those that break them, which
    /// their agents repair ([`crate::mend`]), and those that hold.
    pub(crate) checked: Checked,
}

impl Kept {
    /// What a task that made none of what it owes kept: nothing, and why.
    fn missing(why: String) -> Self {
        Self {
            missing: Some(why),
            ..Self::default()
        }
    }

    /// Say on `result`'s summary what the task's files were kept as, once
    /// it has succeeded (`status`): a task that failed lands nothing, so
    /// it says nothing was kept. What the run said of its files is what
    /// the model made; what the project keeps (redrawn, cut to size) is
    /// said after it.
    pub(crate) fn say(self, status: &TaskStatus, result: &mut TaskResult) {
        if self.lines.is_empty() || *status != TaskStatus::Succeeded {
            return;
        }
        let said = result.summary.trim();
        let kept = self.lines.join("\n");
        result.summary = match said.is_empty() {
            true => kept,
            false => format!("{said}\n\n{kept}"),
        };
    }
}

/// A file the run handed back that was kept as another type than the run
/// said it was.
#[derive(Debug)]
struct Misnamed {
    /// The file, as the run handed it back.
    path: String,
    /// The type the run said it was.
    said: String,
    /// The type its bytes are.
    real: String,
}

/// `summary`, what the run said, with each type in `misnamed` that a file
/// was said to be, where it names a file (`(audio/wav, 724 KB)`), said as
/// the type the file really is: live run 7's composer said "audio/wav"
/// of the MP3 it made.
fn restated(summary: &str, misnamed: &[Misnamed]) -> String {
    let mut summary = summary.to_owned();
    for Misnamed { said, real, .. } in misnamed {
        for close in [",", ")"] {
            summary = summary.replace(&format!("({said}{close}"), &format!("({real}{close}"));
        }
    }
    summary
}

/// `outputs`, the files the run handed back as the task records them,
/// each one in `misnamed` typed as what its bytes are: live run 11's music
/// task kept `audio/wav` there for the MP3 it landed as `audio/mpeg`.
fn retyped(outputs: &mut [RunOutput], misnamed: &[Misnamed]) {
    for output in outputs {
        if let Some(found) = misnamed.iter().find(|m| m.path == output.path) {
            output.mime.clone_from(&found.real);
        }
    }
}

/// The type a file whose bytes are `real` is kept as in `key`'s `slot`,
/// which [`place`] chose `mime` for from what the run said the file was. A
/// picture stays `mime`: it is redrawn to it. Anything else is kept as what
/// it really is, and named for it, when the slot takes that; when the slot
/// does not, it is not kept, and why is said. A file never lands under a
/// type it isn't, and nothing but a picture is converted.
fn kept_as(
    landing: &Landing<'_>,
    key: &ItemKey,
    slot: &str,
    mime: MimeType,
    real: &MimeType,
) -> Result<MimeType, String> {
    let picture = real.kind() == "image" && mime.kind() == "image";
    if picture || *real == mime {
        return Ok(mime);
    }
    match landing.catalog.accepts(key.kind.as_str(), slot, real) {
        true => Ok(real.clone()),
        false => Err(format!(
            "its bytes are {real}, not the {mime} the run said, and {key}'s {slot} takes \
             no {real}"
        )),
    }
}

/// What a task whose `plan` asked for a count of files in its target's
/// slot says when only `aimed` of them landed there; `None` when all did,
/// or none were counted (none landing is [`nothing_landed`]'s).
fn short(plan: &ItemPlan, aimed: u32) -> Option<String> {
    let (count, target, slot) = (plan.count?, plan.target.as_ref()?, plan.slot.as_ref()?);
    (aimed > 0 && aimed < count).then(|| {
        format!(
            "Short: {aimed} of the {count} files asked for {target}'s {slot} were made. Ask for \
             the rest again, one piece a file."
        )
    })
}

/// Why a task whose `plan` makes media failed when none of it landed, from
/// the files its run handed back (`outputs`): when every one was a part it
/// was fed, handed back unchanged, the words `unchanged` say so.
fn nothing_landed(plan: &ItemPlan, outputs: &[RunOutput], unchanged: &[String]) -> String {
    let made = plan.makes.join(" or ");
    let into = match &plan.target {
        Some(key) => key.to_string(),
        None => {
            let kinds = plan.produces.iter().map(|kind| match &kind.slot {
                Some(slot) => format!("a {}'s {slot}", kind.kind),
                None => format!("a {}", kind.kind),
            });
            kinds.collect::<Vec<_>>().join(", ")
        }
    };
    if !unchanged.is_empty() && unchanged.len() == outputs.len() {
        let said = unchanged.join("; ");
        return format!("Nothing landed: {said}, so {into} got no new {made}.");
    }
    match outputs.len() {
        0 => format!(
            "Nothing landed: the run handed back no file, so {into} got no {made}. Its workflow \
             made none, or the run kept what it made."
        ),
        n => format!(
            "Nothing landed: none of the {n} files the run handed back was kept for {into}, \
             which takes {made}. The task's notes say why."
        ),
    }
}

/// The picture formats a picture is redrawn in when the slot its kind keeps
/// it in takes none of its own, best first.
pub(crate) const STILL_FORMATS: [&str; 2] = ["image/png", "image/jpeg"];

/// The produced kind, its slot and the type `output` is kept as, when one
/// of the kinds `landing`'s plan fills ([`aimed`]) takes it: as it is, or for a
/// picture, redrawn in one of [`STILL_FORMATS`]. A model picks its own
/// format (Meta's image model answers WebP), and a kind may keep only PNG.
fn place<'a>(
    landing: &'a Landing<'_>,
    output: &RunOutput,
    lone: bool,
) -> Option<(&'a KindRef, &'a PartSlot, MimeType)> {
    let mime = MimeType::parse(&output.mime).ok()?;
    let named = || filled(landing.plan, &landing.catalog, &output.name, lone);
    let slots = hooked::slots(landing, output).unwrap_or_else(named);
    let fits = |mime: &MimeType| {
        slots
            .iter()
            .find(|(_, slot)| mime.matches_any(&slot.accepts))
            .map(|(kind, slot)| (*kind, *slot, mime.clone()))
    };
    let redrawn = || redrawn_for(&fits);
    let found = fits(&mime).or_else(|| (mime.kind() == "image").then(redrawn).flatten());
    // A picture its slot makes demands of is kept as PNG, which has alpha.
    match found {
        Some((_, slot, ref made)) if slot.image().is_some() && made.kind() == "image" => {
            redrawn().or(found)
        }
        other => other,
    }
}

/// The first of [`STILL_FORMATS`] `fits` keeps a picture as, redrawn.
fn redrawn_for<T>(fits: &impl Fn(&MimeType) -> Option<T>) -> Option<T> {
    STILL_FORMATS
        .iter()
        .filter_map(|still| MimeType::parse(still).ok())
        .find_map(|still| fits(&still))
}

/// Whether `slot` keeps a file of the type `mime`: as it is, or for a
/// picture, redrawn.
fn takes(slot: &PartSlot, mime: &str) -> bool {
    let Ok(mime) = MimeType::parse(mime) else {
        return false;
    };
    let fits = |mime: &MimeType| mime.matches_any(&slot.accepts).then_some(());
    fits(&mime).is_some() || (mime.kind() == "image" && redrawn_for(&fits).is_some())
}

/// Whether `outputs` hold exactly one file of a type the slot the dispatch
/// named takes: that file is the slot's, whatever the run called it (a
/// spell's icon the run named `sprite`).
fn lone(landing: &Landing<'_>, outputs: &[&RunOutput]) -> bool {
    let plan = landing.plan;
    let (Some(named), Some(target)) = (&plan.slot, &plan.target) else {
        return false;
    };
    let Some(slot) = landing.catalog.slot(target.kind.as_str(), named) else {
        return false;
    };
    let fit = outputs.iter().filter(|output| takes(slot, &output.mime));
    fit.count() == 1
}

/// Why `output` landed nowhere, as the task's note says it.
fn unplaced(landing: &Landing<'_>, output: &RunOutput) -> String {
    let plan = landing.plan;
    let into = match (&plan.target, &plan.slot) {
        (Some(key), Some(slot)) => format!("{key}'s {slot}"),
        (Some(key), None) => key.to_string(),
        (None, _) => "the kinds this agent makes".to_string(),
    };
    let stem = output
        .name
        .rsplit_once('.')
        .map_or(&*output.name, |(stem, _)| stem);
    let stem = stem.trim().to_lowercase();
    let named = plan
        .slot
        .as_ref()
        .filter(|slot| **slot != stem)
        .filter(|_| {
            let made = plan
                .produces
                .iter()
                .flat_map(|kind| kind.slots(&landing.catalog));
            made.into_iter().any(|slot| slot.name == stem)
        });
    match named {
        Some(_) => format!(
            "\"{}\" wasn't kept: it is named for the {stem} slot, and this task fills {into}.",
            output.name
        ),
        None => format!(
            "\"{}\" wasn't kept: it is {}, and nothing this task fills ({into}) takes that.",
            output.name, output.mime
        ),
    }
}

/// The slots a file the run called `name` may fill, of the kinds `plan`
/// fills ([`aimed`]), in order: only the plan's own slot when the dispatch
/// named one; else, when `name` (less its extension) names a slot of a kind
/// the agent makes, only that slot, so a run that made a level's
/// background and a chapter's illustration fills each with its own, and a
/// task aimed at the level keeps no illustration; else every one. A file
/// named for a slot other than the plan's fills nothing, unless it is
/// `lone`: the one file the run made that the plan's slot takes.
fn filled<'a>(
    plan: &'a ItemPlan,
    catalog: &'a KindCatalog,
    name: &str,
    lone: bool,
) -> Vec<(&'a KindRef, &'a PartSlot)> {
    let all = |kinds: Vec<&'a KindRef>| -> Vec<(&'a KindRef, &'a PartSlot)> {
        let pairs = kinds.into_iter().flat_map(|kind| {
            let slots = kind.slots(catalog).into_iter();
            slots.map(move |slot| (kind, slot))
        });
        pairs.collect()
    };
    let target = plan.target.as_ref().map(|key| &key.kind);
    let slots = all(aimed(&plan.produces, target));
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let stem = stem.trim().to_lowercase();
    let made = all(plan.produces.iter().collect());
    let by_name = made
        .iter()
        .any(|(_, slot)| slot.name == stem)
        .then_some(stem);
    let named = match (&plan.slot, by_name) {
        // A file named for another slot is not what this task fills.
        (Some(slot), Some(other)) if *slot != other && !lone => return Vec::new(),
        (Some(slot), _) => slot.clone(),
        (None, Some(other)) => other,
        (None, None) => return slots,
    };
    slots
        .into_iter()
        .filter(|(_, slot)| slot.name == named)
        .collect()
}

/// The media families `plan` itself says the task makes, whatever its
/// graph does: what the slot it fills takes, or with no slot named, what
/// the slots its agent names of the target's kind take. A task with no
/// target, or whose agent names its target's kind without a slot, expects
/// nothing here: it may well write only text.
pub(crate) fn expected(
    plan: &ItemPlan,
    catalog: &KindCatalog,
    registry: &MimeRegistry,
) -> Vec<String> {
    let Some(target) = &plan.target else {
        return Vec::new();
    };
    let own = plan.produces.iter().filter(|kind| kind.kind == target.kind);
    let slots: Vec<KindRef> = match &plan.slot {
        Some(slot) => vec![KindRef {
            kind: target.kind.clone(),
            slot: Some(slot.clone()),
        }],
        None => own.filter(|kind| kind.slot.is_some()).cloned().collect(),
    };
    crate::made::wanted(&slots, catalog, registry)
}

/// The kinds of `produces` a task whose dispatch named an item of `target`
/// fills: only the target's, when the agent makes that kind, so the item
/// the task is for decides where its output lands, never a type another
/// kind also takes (an illustrator of levels and spells drawing a level's
/// background makes no spell); every one, matched by type, when the task
/// has no target the agent makes.
pub(crate) fn aimed<'a>(produces: &'a [KindRef], target: Option<&KindId>) -> Vec<&'a KindRef> {
    let own: Vec<&KindRef> = produces
        .iter()
        .filter(|kind| Some(&kind.kind) == target)
        .collect();
    match own.is_empty() {
        true => produces.iter().collect(),
        false => own,
    }
}

/// The item `landing`'s `output` of `kind` fills: the plan's target when it
/// is of that kind, otherwise a new one named after what the output is of
/// ([`item_name`]), numbered when the name is taken or in `taken`.
fn item_key(
    landing: &Landing<'_>,
    kind: &KindId,
    output: &RunOutput,
    taken: &[ItemKey],
) -> ItemKey {
    if let Some(target) = landing
        .plan
        .target
        .as_ref()
        .filter(|target| target.kind == *kind)
    {
        return target.clone();
    }
    let base = item_name(landing, kind, output);
    let named = |n: usize| ItemKey {
        kind: kind.clone(),
        id: ItemId(match n {
            1 => base.clone(),
            n => format!("{base}-{n}"),
        }),
    };
    let free = |key: &ItemKey| !taken.contains(key) && matches!(landing.load(key), Ok(None));
    (1..=MAX_TRIES)
        .map(named)
        .find(free)
        .unwrap_or_else(|| ItemKey {
            kind: kind.clone(),
            id: ItemId::generate(),
        })
}

/// Words that name nothing: what a model calls a file with no name of its
/// own.
const GENERIC: [&str; 7] = [
    "image",
    "output",
    "result",
    "file",
    "generated",
    "untitled",
    "picture",
];

/// What a new item of `kind` made from `output` is called, when the
/// dispatch declared none (its `target` names the item, new or not, and
/// [`item_key`] takes that first): the name the run gave the file, else
/// the kind's own id. Never words read out of the request or the task's
/// title: a request's words name an item `could-you` from "Please could you
/// draw…",
/// and the title names the dispatch (a button's "generate sprites"), not
/// the thing.
fn item_name(landing: &Landing<'_>, kind: &KindId, output: &RunOutput) -> String {
    let title = words(&landing.record.title);
    let usable = |id: &String| {
        !id.is_empty()
            && *id != title
            && !id
                .split('-')
                .all(|word| GENERIC.contains(&word) || word.chars().all(|c| c.is_ascii_digit()))
    };
    output
        .name
        .rsplit('/')
        .next()
        .and_then(|name| name.split('.').next())
        .map(words)
        .map(|id| id.strip_suffix("-image").unwrap_or(&id).to_string())
        .filter(|id| usable(id))
        .unwrap_or_else(|| slug(kind.as_str()))
}

/// `item`'s files, each with its type and size: "art/a.png (image/png,
/// 32x32)".
fn kept_files(item: &ItemRecord) -> String {
    let files: Vec<String> = item
        .parts
        .iter()
        .map(|part| {
            let blob = &part.blob;
            match blob.dims() {
                Some((width, height)) => {
                    format!("{} ({}, {width}x{height})", part.path, blob.mime_type)
                }
                None => format!("{} ({})", part.path, blob.mime_type),
            }
        })
        .collect();
    files.join(", ")
}

/// Stage `item` for placement, with its provenance, over the item as
/// `landing`'s workspace has it, unless it breaks its kind; what went wrong
/// is a note. Whether it was staged.
fn record(
    landing: &Landing<'_>,
    key: ItemKey,
    mut item: ItemRecord,
    notes: &mut Vec<String>,
) -> bool {
    let plan = landing.plan;
    item.provenance = Some(Provenance {
        agent: Some(plan.agent.clone()),
        task: Some(landing.record.id.clone()),
        from: plan.from.clone(),
        prompt: Some(plan.prompt.clone()),
        ..Provenance::default()
    });
    if item.created.is_none() {
        fill_title(&mut item, &landing.catalog);
    }
    let now = Timestamp::now();
    item.created.get_or_insert(now);
    item.updated = Some(now);
    let base = landing.base(&key);
    let fed = base.as_ref().ok().cloned().flatten();
    let left_off = without_strays(&mut item, &base, &landing.catalog, &key);
    let problems = item.problems(&landing.catalog);
    if !problems.is_empty() {
        let problems = problems.join("; ");
        notes.push(format!(
            "{key} wasn't recorded as an item, though its files landed: {problems}."
        ));
        return false;
    }
    notes.extend(left_off);
    // Placed through the store once the task's files landed.
    let actor = Actor::Agent {
        id: plan.agent.clone(),
        run: Some(landing.record.id.0.clone()),
    };
    let origin = Origin::Placement {
        run: landing.record.id.0.clone(),
    };
    match landing.staged.stage_record(item, fed, actor, origin) {
        Ok(()) => true,
        Err(error) => {
            notes.push(format!("PolyWright couldn't record {key}: {error}"));
            false
        }
    }
}

/// `title` as an item id: lowercase ASCII letters and digits, with `-`
/// between words, at most 48 characters; `item` when nothing is left.
pub(crate) fn slug(title: &str) -> String {
    match words(title).as_str() {
        "" => "item".to_string(),
        id => id.to_string(),
    }
}

/// [`slug`]'s words, or nothing when none is left.
fn words(title: &str) -> String {
    let words: Vec<String> = title
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let mut id = String::new();
    for word in words {
        if id.len() + word.len() + 1 > 48 {
            break;
        }
        if !id.is_empty() {
            id.push('-');
        }
        id.push_str(&word);
    }
    id
}

#[cfg(test)]
mod tests;

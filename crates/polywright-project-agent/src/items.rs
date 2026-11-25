//! The project's items in a task: what a dispatch hands its specialist.
//!
//! A dispatch may name items as `kind/id` (`shot/opening`). Each one's files
//! go to the task as attachments: a project file by its path, which the
//! task's workspace has too, and bytes kept on this machine alone (the blob
//! cache, which no workspace copies) as the bytes. A file lands in the
//! graph's region named after its item's kind, when the graph has one that
//! takes its type, and in the task's own region otherwise. What each item
//! says (its fields and links) goes in the task's `items` context, with the
//! items it links to, one hop out, whose files are attached too: the
//! references that keep the work consistent, such as the pictures a
//! character must look like.
//!
//! An agent that produces kinds also gets an [`ItemPlan`] on its task, which
//! [`crate::outputs`] lands its run's files by.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::PoisonError;

use leviath_core::mime::{MimeRegistry, MimeType};
use panel_spec::contract::image;
use polywright_backend::tools::DispatchArgs;
use polywright_backend::{AttachmentContent, TaskAttachment};
use polywright_core::MARKER_DIR;
use polywright_core::item::{ItemKey, ItemRecord, PartRef};
use polywright_core::kind::contracts::feeds;
use polywright_core::kind::pieces::PiecesJob;
use polywright_core::kind::{KindCatalog, KindDef, KindRef, leviath_registry, project_registry};
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::task::{FileEdit, ItemPlan, TaskLanding};
use serde_json::Value;

use crate::service::Service;
use crate::spec_first::Unmade;

pub(crate) mod roles;

/// The context block a task's items are described in.
pub(crate) const ITEMS: &str = "items";

/// The region a graph keeps the files of a task's items in, when it has no
/// region named after an item's kind that takes them.
pub(crate) const ATTACHMENTS: &str = "attachments";

/// The context block an agent that makes pictures is told how to draw them
/// in.
pub(crate) const DRAWING: &str = "drawing";

/// What the drawing guide adds when a slot keeps several still pieces (a
/// tile set's tiles): a surface its set repeats is drawn edge to edge, not
/// as a subject on a background. Live run 9's plan read the guide's
/// "one subject, centered ... on a plain flat background" as the look of
/// every tile, and its sky, dirt and stone tiles came back as framed
/// blocks on a margin that showed as a grid in the map.
const PIECES_GUIDE: &str = " A part of several pieces is the exception: a piece its words call \
     a fill, a surface the set repeats side by side (ground, dirt, stone, water, sky), covers \
     its whole picture edge to edge and tiles seamlessly, with no frame, border, outline or \
     margin; a piece they call a subject is drawn as above.";

/// How a picture with no transparent background is drawn: the whole scene
/// its words describe. Live, a storyboard frame held to the cut-out guide
/// came back as a child alone on flat magenta, with no sea, fog or
/// lighthouse.
const SCENE_GUIDE: &str = "A picture whose line names no transparent background is a whole \
     scene: draw everything its words describe (the place, the light, who and what is in it), \
     filling the picture edge to edge in the proportions of the size its line gives, with no \
     border, margin, caption or text unless its words ask for one.";

/// How a cut-out is drawn: one subject on a flat background PolyWright
/// removes.
const CUTOUT_GUIDE: &str = "A picture with a transparent background is one subject, centered and \
     filling most of the frame, in the proportions of the size its line gives, on a plain flat \
     single-color background that the subject does not use: no checkerboard or transparency \
     pattern, gradient, shadow, ground, border or text, since PolyWright removes the background.";

/// What holds for every picture.
const ONE_PICTURE: &str = "Never a sheet, grid or set of several in one picture, even when asked \
     for several things: draw the one that matters most, and say which others are left to draw. \
     PolyWright scales each picture to its size, so don't draw it small or ask for the size.";

/// The most files a dispatch attaches, its items' and the items they link
/// to, so one dispatch can't flood its model with pictures.
pub(crate) const MAX_ATTACHED: usize = 16;

/// The most bytes a dispatch attaches in all. Small named items go whole;
/// what doesn't fit is listed by path for the agent to browse with its
/// tools, as it browses the rest of the project.
pub(crate) const MAX_ATTACHED_BYTES: u64 = 8 * 1024 * 1024;

/// The most paths a dispatch's items context lists in one line; the rest
/// are counted.
pub(crate) const MAX_LISTED: usize = 50;

/// What a dispatch's files came to: those attached, those in the task's
/// copy left for the agent to browse, and those that didn't fit and aren't
/// in its copy (kept on this machine alone, or left out by the project's
/// ignore files), which it can't read.
#[derive(Debug, Default)]
pub(crate) struct Attached {
    pub(crate) files: Vec<TaskAttachment>,
    pub(crate) browse: Vec<String>,
    pub(crate) unreadable: Vec<String>,
}

impl Attached {
    /// A line for the files left to browse and one for those out of reach,
    /// each when there are any, added to `text`.
    pub(crate) fn say_rest(&self, text: &mut String) {
        if !self.browse.is_empty() {
            let _ = writeln!(
                text,
                "Not attached, to read with your tools when the task needs them (at most \
                 {MAX_ATTACHED} files and {} MB go with one task): {}",
                MAX_ATTACHED_BYTES / (1024 * 1024),
                listed(&self.browse)
            );
        }
        if !self.unreadable.is_empty() {
            let _ = writeln!(
                text,
                "Not attached, and not in this task's copy of the project (kept on this machine \
                 alone, or left out by the project's ignore files), so they can't be read: {}",
                listed(&self.unreadable)
            );
        }
    }
}

/// `paths`, comma-separated, at most [`MAX_LISTED`] of them, then how many
/// more.
fn listed(paths: &[String]) -> String {
    let shown = paths.iter().take(MAX_LISTED).cloned().collect::<Vec<_>>();
    match paths.len().saturating_sub(MAX_LISTED) {
        0 => shown.join(", "),
        more => format!("{}, and {more} more", shown.join(", ")),
    }
}

/// What a dispatch's items give its task.
#[derive(Debug, Default)]
pub(crate) struct Handed {
    /// The files to attach.
    pub(crate) attachments: Vec<TaskAttachment>,
    /// The `items` context, when it named any.
    pub(crate) context: Option<(String, String)>,
    /// How its run's files become items, for an agent that produces kinds.
    pub(crate) plan: Option<ItemPlan>,
    /// How to draw the pictures its kinds' slots set rules for.
    pub(crate) guide: Option<(String, String)>,
    /// What an agent that makes an animated part draws
    /// ([`crate::animate`]).
    pub(crate) animation: Option<(String, String)>,
    /// What an agent that fills a part of several still pictures draws
    /// ([`crate::pieces::inputs`]).
    pub(crate) pieces: Vec<(String, String)>,
    /// For the media editor, the file it changes in place
    /// ([`crate::media_edit`]).
    pub(crate) edit: Option<FileEdit>,
    /// What this run's request adds to its constraints, never kept on the
    /// task's record: for the media editor, what the picture it is handed
    /// is, when that is an enlarged copy ([`crate::media_edit`]).
    pub(crate) constraints: Vec<String>,
    /// Whether the task films: its video stages are handed their frames
    /// in a region of their own ([`crate::video_frames`]).
    pub(crate) filming: bool,
    /// For a hooked-up agent, the typed inputs its hookup filled from the
    /// item's pieces ([`crate::run`]).
    pub(crate) inputs: Vec<polywright_backend::TaskInput>,
    /// For a hooked-up agent, what its record keeps of the hookup.
    pub(crate) hooked: Option<polywright_core::hookup::HookedRun>,
}

impl Handed {
    /// The task's landing, holding its plan, the file it changes in place
    /// and how a hooked-up agent's run was started; `None` with none.
    pub(crate) fn landing(&self) -> Option<TaskLanding> {
        let held = self.plan.is_some() || self.edit.is_some() || self.hooked.is_some();
        held.then(|| TaskLanding {
            items: self.plan.clone(),
            edit: self.edit.clone(),
            hookup: self.hooked.clone(),
            ..TaskLanding::default()
        })
    }
}

impl Service {
    /// The project's kinds with the core ones, and its mime registry:
    /// Leviath's rows ([`Service::base_registry`]) with the project's own on
    /// top. Kinds or rows that can't be read are left out, and the problem
    /// is the error.
    pub(crate) fn kinds(&self) -> Result<(KindCatalog, MimeRegistry), String> {
        let kinds = self
            .store
            .load_kinds()
            .map_err(|error| format!("PolyWright couldn't read this project's kinds: {error}"))?;
        let rows = self.store.load_mime_rows().map_err(|error| {
            format!("PolyWright couldn't read this project's mime types: {error}")
        })?;
        let registry = project_registry(&self.base_registry(), &rows)
            .map_err(|error| format!("This project's mime types don't load: {error}"))?;
        Ok((KindCatalog::with_project(kinds).0, registry))
    }

    /// The mime registry the project's own rows layer over: Leviath's as
    /// last read, which [`Service::snapshot`] refreshes, or read now when it
    /// hasn't been.
    pub(crate) fn base_registry(&self) -> MimeRegistry {
        let kept = self
            .leviath_mime
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        kept.unwrap_or_else(|| self.refresh_mime_rows())
    }

    /// Leviath's mime registry as last read, else the built-in one, without
    /// asking Leviath: for work that may run where waiting on it can't.
    pub(crate) fn kept_registry(&self) -> MimeRegistry {
        let kept = self
            .leviath_mime
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        kept.unwrap_or_else(MimeRegistry::builtin)
    }

    /// Read Leviath's mime rows again and keep the registry they make, with
    /// the built-in rows under them. When they can't be read, or don't
    /// load, the registry kept before stays, or the built-in one when there
    /// was none, so a Leviath that can't be reached isn't asked again until
    /// the next snapshot.
    pub(crate) fn refresh_mime_rows(&self) -> MimeRegistry {
        let read = self.runtime.block_on(self.backend.mime_rows());
        let built = read
            .map_err(|error| error.to_string())
            .and_then(|rows| leviath_registry(&rows).map_err(|error| error.to_string()));
        let mut kept = self
            .leviath_mime
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let registry = match (built, kept.take()) {
            (Ok(registry), _) => registry,
            (Err(error), before) => {
                tracing::warn!(%error, "could not read Leviath's mime types");
                before.unwrap_or_else(MimeRegistry::builtin)
            }
        };
        *kept = Some(registry.clone());
        registry
    }

    /// Why the items `args` names can't be handed to its specialist, in
    /// words that say what to do; `None` when they can.
    pub(crate) fn items_problem(&self, args: &DispatchArgs) -> Option<String> {
        self.check_items(args).err()
    }

    fn check_items(&self, args: &DispatchArgs) -> Result<(), String> {
        for text in &args.items {
            let key = ItemKey::parse(text)?;
            self.item(&key)?
                .ok_or_else(|| format!("There is no item {key} in this project."))?;
        }
        self.check_copied(args)?;
        // A change of an animated part that can't run is refused here,
        // before it is asked about or paid for.
        if let Some(why) = self.change_refusal(args) {
            return Err(why);
        }
        let produces = self
            .maker(&args.specialist)
            .map(|specialist| specialist.produces)
            .unwrap_or_default();
        let Some(target) = &args.target else {
            // Several items of a kind it makes and none named to fill: a
            // run fills one item, so it would make one file and land it on
            // a new item beside the ones meant.
            let own: Vec<&str> = args
                .items
                .iter()
                .filter(|text| {
                    ItemKey::parse(text)
                        .is_ok_and(|key| produces.iter().any(|kind| kind.kind == key.kind))
                })
                .map(String::as_str)
                .collect();
            if own.len() > 1 {
                return Err(format!(
                    "A task of the {} specialist fills one item, and this one hands it {} \
                     it makes ({}) with no target. Name the ones to fill in targets, and \
                     one task starts for each; the others can stay in items for it to look at.",
                    args.specialist,
                    own.len(),
                    own.join(", ")
                ));
            }
            return Ok(());
        };
        let key = ItemKey::parse(target)?;
        // A hooked-up agent is aimed at an item of the kind it is for,
        // whatever of it it fills ([`crate::run`]).
        let hooked = self.hooked(&args.specialist);
        let picked = hooked.is_some_and(|hookup| hookup.for_kind.as_ref() == Some(&key.kind));
        if !picked && !produces.iter().any(|kind| kind.kind == key.kind) {
            return Err(format!(
                "The {} specialist doesn't make {} items, so its output can't fill {key}. \
                 Leave target out, or dispatch a specialist that produces them.",
                args.specialist, key.kind
            ));
        }
        // A sound or clip no model connected makes as long as its spec
        // asks is refused here, before the run is paid for, saying who sets
        // its length for the item and how it is changed.
        match self.length_refusal(target, (args.slot.as_deref(), &args.specialist)) {
            Some(refusal) => Err(refusal.whole()),
            None => Ok(()),
        }
    }

    /// The item `key`, or `None` when it has no record.
    pub(crate) fn item(&self, key: &ItemKey) -> Result<Option<ItemRecord>, String> {
        self.store
            .load_item(key)
            .map_err(|error| format!("PolyWright couldn't read the item {key}: {error}"))
    }

    /// What the items `args` names give its task, whose graph is `graph` and
    /// whose copy of the project is the folder `copy`; for an agent that
    /// produces kinds, how its run's files become items. A part it fills
    /// whose spec the item can complete is planned first ([`Unmade::Plan`]).
    pub(crate) fn hand_items(
        &self,
        args: &DispatchArgs,
        graph: &Value,
        copy: &Path,
    ) -> Result<Handed, Unmade> {
        // The media editor is handed its one file ([`crate::media_edit`]).
        if args.specialist == polywright_agents::MEDIA_EDITOR_ID {
            return self.hand_edit(args, graph, copy).map_err(Unmade::from);
        }
        // A hooked-up agent is handed what its hookup reads ([`crate::run`]).
        if let Some(hookup) = self.hooked(&args.specialist) {
            let handed = self.hand_hooked(&hookup, args, (graph, copy));
            return handed.map_err(Unmade::from);
        }
        let agent = self.project_specialist(&args.specialist);
        let plan = agent
            .as_ref()
            .filter(|specialist| !specialist.produces.is_empty())
            .map(|specialist| self.item_plan(specialist, args, (graph, copy)))
            .transpose()?;
        let guide = plan
            .as_ref()
            .and_then(|plan| {
                let target = plan.target.as_ref().map(|key| &key.kind);
                let aimed = crate::outputs::aimed(&plan.produces, target);
                let sheet = plan.pieces.as_ref().filter(|job| job.sheet.is_some());
                // The sizes are the target item's own, as its spec resolves.
                let fields = plan
                    .target
                    .as_ref()
                    .and_then(|key| self.item(key).ok().flatten())
                    .map(|item| item.fields)
                    .unwrap_or_default();
                self.drawing_guide(aimed, (plan.slot.as_deref(), sheet), &fields)
            })
            .map(|text| (DRAWING.to_string(), text));
        let job = plan.as_ref().and_then(|plan| plan.animation.as_ref());
        let animation = job.map(|job| (crate::animate::ANIMATION.to_string(), job.brief()));
        let pieces = plan
            .as_ref()
            .and_then(|plan| plan.pieces.as_ref())
            .map(crate::pieces::inputs)
            .unwrap_or_default();
        // An animation's own frames are drawn again from the key pose and
        // the frame before, which its seeds give; its other files would
        // only crowd the attachments.
        let redrawn = job.map(|job| {
            let target = plan.as_ref().and_then(|plan| plan.target.clone());
            (target, job.slot.clone())
        });
        let named = args
            .items
            .iter()
            .map(|text| ItemKey::parse(text))
            .collect::<Result<Vec<_>, _>>()?;
        // A task that films is handed the item its clip is for and the
        // items that link to it, whoever names them
        // ([`crate::video_frames`]).
        let filming = self.filming(agent.as_ref(), plan.as_ref(), graph);
        let mut keys = named.clone();
        for key in filming.iter().flat_map(|filming| filming.items()) {
            if !keys.contains(key) {
                keys.push(key.clone());
            }
        }
        if keys.is_empty() {
            return Ok(Handed {
                plan,
                guide,
                animation,
                pieces,
                filming: filming.is_some(),
                ..Handed::default()
            });
        }
        let mut seen: BTreeSet<ItemKey> = keys.iter().cloned().collect();
        let mut text = String::new();
        // The items it names go first, then the ones they link to: what was
        // asked for is attached before its references.
        let (mut files, mut linked) = (Vec::new(), Vec::new());
        // What the items handed link to: references, never frames.
        let mut shown: Vec<ItemKey> = Vec::new();
        // A link its kind has and it leaves empty is said too: an empty
        // link is known, not an input that went missing.
        let catalog = self.kinds().ok().map(|(catalog, _)| catalog);
        for key in &keys {
            let Some(item) = self.gather(key, "- ", &mut text, &mut files) else {
                continue;
            };
            for link in &item.refs {
                let to = link.key();
                shown.push(to.clone());
                if seen.insert(to.clone()) {
                    let lead = format!("  - through {}: ", link.name);
                    self.gather(&to, &lead, &mut text, &mut linked);
                }
            }
            for name in empty_links(catalog.as_ref(), &item) {
                let _ = writeln!(text, "  - through {name}: {NONE_LINKED}");
            }
        }
        files.extend(linked);
        if let Some((target, slot)) = redrawn {
            files.retain(|(key, part)| Some(key) != target.as_ref() || part.slot != slot);
        }
        // A filming task's frames lead, and go in their own region.
        let (files, frames) = match &filming {
            Some(filming) => filming.arrange(files, &named, &shown),
            None => (files, Vec::new()),
        };
        let mut attached = self.attach(&files, graph, copy);
        crate::video_frames::place(&mut attached.files, &frames);
        attached.say_rest(&mut text);
        // Each picture says what its item is to the one being made: a
        // reference to keep to, or a piece like it already made. A task
        // that films has its frames arranged for it instead.
        let drawing = plan.as_ref().filter(|_| filming.is_none());
        let roles = self.roles(drawing, &named, &shown);
        roles.caption(&mut attached.files);
        roles.say(&mut text);
        let attachments = attached.files;
        Ok(Handed {
            attachments,
            context: Some((ITEMS.to_string(), text.trim_end().to_string())),
            plan,
            guide,
            animation,
            pieces,
            filming: filming.is_some(),
            ..Handed::default()
        })
    }

    /// The plan for `specialist`'s task on `args`, with the media `graph`
    /// (what it runs) makes and what it draws when it makes an animated
    /// part, whose seeds go in the task's copy at `copy`.
    fn item_plan(
        &self,
        specialist: &ProjectSpecialist,
        args: &DispatchArgs,
        (graph, copy): (&Value, &Path),
    ) -> Result<ItemPlan, Unmade> {
        let mut plan = plan(specialist, args)?;
        let (catalog, registry) = self.kinds()?;
        // What the graph it runs makes, which a run that lands nothing owes.
        plan.makes = crate::made::makes(graph, &registry);
        // And what its own target's slot takes, whatever the graph claims:
        // an agent designed with no media stage still owes it.
        for family in crate::outputs::expected(&plan, &catalog, &registry) {
            crate::repair::push_new(&mut plan.makes, family);
        }
        let target = match &plan.target {
            Some(key) => self.item(key)?,
            None => None,
        };
        let at = (self.project.root.as_path(), copy);
        let aimed = (&catalog, plan.target.as_ref(), target.as_ref());
        // A part whose spec the item hasn't completed is planned first, or
        // refused in words ([`crate::spec_first`]).
        let unmade = |unplanned| self.planned(&catalog, target.as_ref(), unplanned);
        plan.animation = crate::animate::prepare(specialist, args, aimed, at).map_err(unmade)?;
        // A part of several still pictures is drawn a piece at a time; an
        // animated one is drawn as its frames.
        if plan.animation.is_none() {
            let agent = (specialist, graph);
            let pieces = crate::pieces::prepare(agent, args, aimed, at.0);
            plan.pieces = pieces.map_err(unmade)?;
        }
        Ok(plan)
    }

    /// How to draw what `produces` (the kinds the task fills) keeps in
    /// slots that set rules for their pictures (a sprite's size, a
    /// transparent background), only in `only` when the task fills that one
    /// alone; `None` when no slot does. An image model can't make a transparent picture or a size
    /// of its own, so it draws on a plain background and PolyWright cuts the
    /// subject out and scales it when it lands.
    fn drawing_guide(
        &self,
        produces: Vec<&KindRef>,
        (only, sheet): (Option<&str>, Option<&PiecesJob>),
        fields: &serde_json::Map<String, Value>,
    ) -> Option<String> {
        let (catalog, _) = self.kinds().ok()?;
        let mut text = String::new();
        let mut pieces = false;
        // Whether any picture is a cut-out (a transparent background),
        // and whether any is a whole scene.
        let (mut cutouts, mut scenes) = (false, false);
        for named in produces {
            let slots = named.slots(&catalog).into_iter();
            for slot in slots.filter(|slot| only.is_none_or(|only| only == slot.name)) {
                // The size is the target item's, as its spec resolves over
                // the kind's (`fields` are the item's); the kind's alone
                // when the item's isn't complete yet (a sheet whose tiles
                // aren't named). An animation's frames have a guide of their
                // own ([`crate::animate`]).
                let spec = catalog
                    .part_spec(named.kind.as_str(), &slot.name, fields)
                    .and_then(Result::ok);
                if slot.animation().is_some() {
                    continue;
                }
                let still = spec
                    .as_ref()
                    .and_then(|spec| spec.picture_rules())
                    .or_else(|| slot.image());
                let Some(image) = still else { continue };
                // A set of pieces has a guide of its own (a fill, a subject).
                let set = crate::pieces::many_stills(slot);
                pieces |= set;
                cutouts |= !set && image.alpha;
                scenes |= !set && !image.alpha;
                // A sheet packed from its tiles is drawn a tile at a time:
                // live run 12's brief asked for the 128x128 sheet itself.
                let packed = sheet.filter(|job| job.kind == named.kind && job.slot == slot.name);
                let _ = match packed.and_then(|job| job.sheet.map(|grid| (job, grid))) {
                    Some((job, grid)) => {
                        pieces = true;
                        let (width, height) = grid.size;
                        writeln!(
                            text,
                            "- {}'s {} is kept as one sheet of exactly {width}x{height} pixels, \
                             its spec's grid, which PolyWright packs from its tiles, each drawn \
                             as a picture of {}.",
                            named.kind, slot.name, job.rules
                        )
                    }
                    None => writeln!(
                        text,
                        "- {}'s {} is kept as a picture of {}.",
                        named.kind,
                        slot.name,
                        image.describe()
                    ),
                };
                // A set of pictures: each is a picture of its own, as the
                // spec names it.
                let set = spec.as_ref().filter(|_| slot.many);
                let set = set.map(|spec| image::pieces_of(&spec.spec));
                let set: Vec<String> = set
                    .into_iter()
                    .flatten()
                    .map(|piece| match piece.look.is_empty() {
                        true => piece.name,
                        false => format!("{} ({})", piece.name, piece.look),
                    })
                    .collect();
                if !set.is_empty() {
                    let _ = writeln!(
                        text,
                        "  It is a set of {} separate pictures, one a file, each drawn alone: {}.",
                        set.len(),
                        set.join("; ")
                    );
                }
            }
        }
        (!text.is_empty()).then(|| {
            // The background a cut-out is drawn on is not the model's to
            // pick: the key the item's own words rule out least.
            let words = Value::Object(fields.clone()).to_string();
            let key = crate::key_color::choose(&[], &words).said();
            let cutout = format!(
                "{CUTOUT_GUIDE} Draw that background in {key}, with nothing around the subject: \
                 no outline, glow or halo."
            );
            let said = [
                (scenes, SCENE_GUIDE),
                (cutouts || pieces, cutout.as_str()),
                (true, ONE_PICTURE),
            ];
            let said: Vec<&str> = said
                .into_iter()
                .filter_map(|(holds, guide)| holds.then_some(guide))
                .collect();
            let pieces = match pieces {
                true => PIECES_GUIDE,
                false => "",
            };
            format!("{text}{}{pieces}", said.join(" "))
        })
    }

    /// Describe the item `key` into `text` after `lead`, and add its files
    /// to `files`; the item, or `None` when it has no record or it can't be
    /// read, which `text` says.
    pub(crate) fn gather(
        &self,
        key: &ItemKey,
        lead: &str,
        text: &mut String,
        files: &mut Vec<(ItemKey, PartRef)>,
    ) -> Option<ItemRecord> {
        match self.item(key) {
            Ok(Some(item)) => {
                describe(text, &item, lead);
                files.extend(item.parts.iter().map(|part| (key.clone(), part.clone())));
                Some(item)
            }
            Ok(None) => {
                let _ = writeln!(text, "{lead}{key}, which has no record");
                None
            }
            Err(problem) => {
                let _ = writeln!(text, "{lead}{key}: {problem}");
                None
            }
        }
    }

    /// The attachments for `files`, in order while at most [`MAX_ATTACHED`]
    /// of them and [`MAX_ATTACHED_BYTES`] in all fit; the files in the
    /// task's copy `copy` that don't, by path, to browse; and those not in
    /// it that don't, which can't be read. A file missing from the project
    /// is left out; one kept in `.polywright/local/`, which no workspace
    /// copies, goes as its bytes.
    pub(crate) fn attach(
        &self,
        files: &[(ItemKey, PartRef)],
        graph: &Value,
        copy: &Path,
    ) -> Attached {
        let local = format!("{MARKER_DIR}/local/");
        let root = &self.project.root;
        let mut out = Attached::default();
        let mut bytes = 0;
        for (key, part) in files.iter().filter(|(_, part)| !part.is_orphaned(root)) {
            let path = part.path.as_str();
            let kept_here = path.starts_with(&local);
            let fits =
                out.files.len() < MAX_ATTACHED && bytes + part.blob.size <= MAX_ATTACHED_BYTES;
            if !fits {
                let reachable = !kept_here && copy.join(path).is_file();
                match reachable {
                    true => out.browse.push(path.to_string()),
                    false => out.unreadable.push(path.to_string()),
                }
                continue;
            }
            let content = match kept_here {
                true => match std::fs::read(root.join(path)) {
                    Ok(read) => AttachmentContent::Bytes(read),
                    Err(_) => continue,
                },
                false => AttachmentContent::Path(path.to_string()),
            };
            bytes += part.blob.size;
            let mime = part.blob.mime_type.as_str();
            out.files.push(TaskAttachment {
                name: file_name(path),
                content,
                mime: mime.to_string(),
                sha256: Some(part.blob.sha256.clone()),
                region: region_for(graph, key.kind.as_str(), &part.blob.mime_type),
                caption: Some(format!("{key}: its {}", part.slot)),
            });
        }
        out
    }

    /// The project's kinds in words, for the agent creator: each one's
    /// slots and their types, its links and where its files go. The
    /// project's own kinds come first.
    pub(crate) fn kinds_text(&self) -> String {
        let catalog = match self.kinds() {
            Ok((catalog, _)) => catalog,
            Err(problem) => return problem,
        };
        let (core, own): (Vec<&KindDef>, Vec<&KindDef>) = catalog
            .kinds()
            .into_iter()
            .partition(|kind| KindCatalog::is_core(kind.id.as_str()));
        let mut text = String::new();
        if own.is_empty() {
            text.push_str("This project has no kinds of its own yet.\n");
        }
        for kind in own.into_iter().chain(core) {
            kind_line(&mut text, kind, &catalog);
        }
        text.trim_end().to_string()
    }
}

/// The plan for `specialist`'s task on `args`: the kinds it produces, the
/// items it was handed, and the item its output fills.
pub(crate) fn plan(
    specialist: &ProjectSpecialist,
    args: &DispatchArgs,
) -> Result<ItemPlan, String> {
    let from = args
        .items
        .iter()
        .map(|text| ItemKey::parse(text))
        .collect::<Result<Vec<_>, _>>()?;
    let target = args.target.as_deref().map(ItemKey::parse).transpose()?;
    // With no target, a single handed item of a kind the agent produces is
    // the one its output fills; with none or several, the output is a new
    // item, the safer choice than guessing which to overwrite.
    let target = target.or_else(|| {
        let mut own = from
            .iter()
            .filter(|key| specialist.produces.iter().any(|kind| kind.kind == key.kind));
        match (own.next(), own.next()) {
            (Some(only), None) => Some(only.clone()),
            _ => None,
        }
    });
    // A slot names a part of the target: with no target, it names nothing.
    let slot = args.slot.clone().filter(|_| target.is_some());
    // A count is of the files of that slot: with none, it counts nothing.
    let count = args.count.filter(|_| slot.is_some());
    Ok(ItemPlan {
        repairing: args.repairing.clone(),
        agent: specialist.id.clone(),
        produces: specialist.produces.clone(),
        from,
        target,
        slot,
        count,
        prompt: args.task.clone(),
        animation: None,
        pieces: None,
        makes: Vec::new(),
        passed_over: None,
    })
}

/// What a dispatch says of a link an item's kind has and the item leaves
/// empty.
pub(crate) const NONE_LINKED: &str = "none linked";

/// The links `item`'s kind declares in `catalog` that `item` leaves empty,
/// by name, in the kind's order; none when there is no catalog or no such
/// kind.
pub(crate) fn empty_links<'a>(catalog: Option<&'a KindCatalog>, item: &ItemRecord) -> Vec<&'a str> {
    let declared = catalog.and_then(|catalog| catalog.get(item.kind.as_str()));
    let refs = declared.into_iter().flat_map(|kind| &kind.refs);
    refs.map(|declared| declared.name.as_str())
        .filter(|name| !item.refs.iter().any(|link| link.name == *name))
        .collect()
}

/// One line about `item` into `text`, after `lead`: its key, its fields,
/// its files and its links.
pub(crate) fn describe(text: &mut String, item: &ItemRecord, lead: &str) {
    let _ = write!(text, "{lead}{}", item.key());
    if !item.fields.is_empty() {
        let fields = Value::Object(item.fields.clone());
        let _ = write!(text, "; fields {fields}");
    }
    for part in &item.parts {
        let _ = write!(
            text,
            "; its {} is {} ({})",
            part.slot, part.path, part.blob.mime_type
        );
    }
    for link in &item.refs {
        let _ = write!(text, "; {} -> {}", link.name, link.key());
    }
    text.push('\n');
}

/// One line about `kind` into `text`, its links' `where`s worded as
/// `catalog`'s kinds call their fields: each part's contract and spec,
/// with the field of an item that sets each of its values
/// ([`feeds::feeds_words`]), and any field it keeps that looks like it
/// sets one and sets nothing ([`feeds::unfed_words`]).
fn kind_line(text: &mut String, kind: &KindDef, catalog: &KindCatalog) {
    let _ = write!(text, "- {} ({})", kind.id, kind.name);
    if !kind.description.is_empty() {
        let _ = write!(text, ": {}", kind.description);
    }
    for slot in &kind.parts {
        let many = if slot.many { ", many" } else { "" };
        let _ = write!(
            text,
            "; slot {} takes {}{many}",
            slot.name,
            slot.accepts.join(", ")
        );
        if let Some(contract) = slot.contract {
            let _ = write!(text, " ({contract}");
            if !slot.spec.is_empty() {
                let spec = serde_json::Value::Object(slot.spec.clone());
                let _ = write!(text, ": {}", panel_spec::contract::describe(&spec));
            }
            // Which field of an item sets each value, so one item's value
            // is changed on that item, never in the kind.
            if let Some(feeds) = feeds::feeds_words(kind, slot) {
                let _ = write!(text, "; {feeds}");
            }
            text.push(')');
        }
    }
    // A field kept that looks like it sets a value and sets nothing.
    for unfed in feeds::unfed(kind) {
        let _ = write!(text, "; {}", feeds::unfed_words(&unfed));
    }
    for link in &kind.refs {
        let target = link.kind.as_ref().map_or("any kind", |kind| kind.as_str());
        let many = if link.many { ", many" } else { "" };
        let _ = write!(text, "; links {} to {target}{many}", link.name);
        // Which of them it takes, so an agent links only those.
        if !link.filter.is_empty() {
            let picked = catalog.describe_filter(target, &link.filter);
            let _ = write!(text, " whose {picked}");
        }
    }
    if let Some(layout) = &kind.layout {
        let _ = write!(text, "; files go in {}/{}", layout.folder, layout.file);
    }
    text.push('\n');
}

/// The last part of `path`.
fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

/// The region of `graph` a file of type `mime` from an item of `kind` goes
/// in: the one named after the kind, when it takes the type, else the
/// graph's [`ATTACHMENTS`] region, when it takes it. `None` when neither
/// does, and the file lands where Leviath puts a file with no region.
pub(crate) fn region_for(graph: &Value, kind: &str, mime: &MimeType) -> Option<String> {
    let regions = graph["layout"]["regions"].as_array()?;
    let takes = |name: &str| {
        let region = regions.iter().find(|region| region["name"] == name)?;
        let accepts: Vec<&str> = region["accepts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        (accepts.is_empty() || mime.matches_any(&accepts)).then(|| name.to_string())
    };
    takes(kind).or_else(|| takes(ATTACHMENTS))
}

#[cfg(test)]
mod tests;

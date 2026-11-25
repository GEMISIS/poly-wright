//! The media editor at work: which file it changes, on which models, and
//! what the Project Agent is told about a picture, sound or video the user
//! asks about ([`polywright_agents::media_editor`]).
//!
//! - **What can be edited** is decided from data, never a list of types: a
//!   file whose type the mime registry says is not text, which one model
//!   set up takes in and gives out (for a picture, any picture, since
//!   PolyWright redraws it in the file's format; for a sound or video, the
//!   file's own type), and which PolyWright's purpose table lets that model
//!   edit (`<medium>_edit`, [`purposes::edit_of`]). A model the table knows
//!   nothing of is used only when no model known to edit is set up, and the
//!   Project Agent is told so ([`editors`]). A file the project's ignore
//!   files leave out is never one: landing leaves it out too, so a change to
//!   it could not land or be undone.
//! - **A change that keeps the rest is the editor's**, for any such file,
//!   an item's part included, whether or not an agent makes that part:
//!   a part's maker makes it from the item's fields, and has no way to
//!   change what is there. Making a part again stays its maker's. The
//!   Project Agent tells the two apart by what the user asks, as the line
//!   about the file says ([`Service::file_line`]). The sheet of an animated
//!   part is the one exception: its maker changes it, redrawing each frame
//!   from the one it has, and the editor is never dispatched for it ([`sheet`]).
//! - **It runs only from the user's ask**, through `dispatch_specialist`
//!   and the project's autonomy like any agent that makes media
//!   ([`Service::spends`]). The file is resolved once per dispatch, from the
//!   head of its bytes and its name, by the path the project holds it at
//!   ([`Service::edit_file`]); a dispatch without one, or with one outside
//!   the project's rules, is refused in words; one no model set up can run
//!   starts nothing and raises the request to connect one
//!   ([`Service::dispatch_edit`], [`Service::begin_edit`]).
//! - **Its task is handed the file alone** ([`Service::hand_edit`]), by its
//!   path, its type and size in words, and, for an item's part, a plan that
//!   lands what the run makes on that part ([`ItemPlan`]). A small picture
//!   goes as a copy enlarged by a whole factor to about a model's size,
//!   each pixel a square, and the model is told so in its constraints
//!   ([`crate::outputs::enlarged`]); the file itself is never changed, and
//!   what comes back is scaled back to its size where it lands. Landing is
//!   [`crate::outputs`]'s. It runs inline, its graph made for its file, and
//!   its task says so.
//!
//! ```mermaid
//! flowchart TD
//!     ask[The user asks to change a file] --> media{"Not text, by the registry?"}
//!     media -- no --> as_any[The Project Agent works as anywhere]
//!     media -- yes --> kept{"Left out by the ignore files?"}
//!     kept -- yes --> said[Nothing can change it in place: said]
//!     kept -- no --> sheet{"An animated part's sheet?"}
//!     sheet -- yes --> maker[Dispatch the agent that makes the part, to change what it has]
//!     sheet -- no --> again{"Asked to make an item's part again?"}
//!     again -- yes --> agent[Dispatch the agent that makes the part]
//!     again -- no --> able{"One model set up takes and gives the type, fit to edit it?"}
//!     able -- yes --> editor[Dispatch media-editor with the file]
//!     able -- no --> card[Nothing runs: the user is told, and offered a provider]
//! ```

use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Component, Path};
use std::sync::Arc;

use leviath_core::mime::{MimeRegistry, MimeType, sha256_hex};
use polywright_agents::MEDIA_EDITOR_ID;
use polywright_agents::media_editor::{edited_type, media_editor};
use polywright_backend::tools::DispatchArgs;
use polywright_backend::{AttachmentContent, SpecialistDefinition, TaskAttachment};
use polywright_core::ConversationId;
use polywright_core::TaskId;
use polywright_core::capability::purposes::{self, Fitness};
use polywright_core::capability::resolve::{bare_id, place};
use polywright_core::capability::routing::UnfitMarks;
use polywright_core::capability::{
    self, CapabilityStatus, ContentNeed, Direction, ModelInfo, handles, medium, suits_all,
};
use polywright_core::conversation::{FileContext, FilePart};
use polywright_core::item::ItemKey;
use polywright_core::kind::KindRef;
use polywright_core::specialist::needs_a_model;
use polywright_core::task::{FileEdit, ItemPlan};

use crate::capabilities::{DECLINED_BEFORE, Snapshot, status_words};
use crate::conversation::Purpose;
use crate::items::{ATTACHMENTS, Handed, ITEMS};
use crate::service::Service;
use crate::task_tools::Began;
use crate::tasks::{After, dispatch_question};

pub(crate) mod frames;
mod sheet;
mod words;

pub(crate) use sheet::broken_part;
pub(crate) use words::{NO_FILE, NOT_ITS_GRAPH, editor_answers, repair_brief};

/// What the media editor is called where a request names what it is for.
pub(crate) const EDITOR_NAME: &str = "Media editor";

/// How far into a file its type is read from: the head its magic is in.
const HEAD: u64 = 8 * 1024;

/// The two needs of changing a file of the type `mime`: reading it, and
/// writing a file PolyWright can keep as it, for its edit's purpose
/// ([`purposes::edit_of`]), met by one model. Any picture will do, since
/// PolyWright redraws it in the file's format; a sound or a video must be
/// the file's own type, since PolyWright converts neither.
pub(crate) fn needs(mime: &str) -> Vec<ContentNeed> {
    let medium = medium(mime);
    let written = match medium.as_str() {
        "image" => format!("{medium}/*"),
        _ => mime.to_owned(),
    };
    vec![
        ContentNeed {
            mime: mime.to_owned(),
            direction: Direction::Read,
            why: "it takes the file in".to_owned(),
            purpose: None,
        },
        ContentNeed {
            mime: written,
            direction: Direction::Write,
            why: "it gives the changed file back".to_owned(),
            purpose: Some(purposes::edit_of(mime)),
        },
    ]
}

/// What the media editor can run on for a file of one type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Editors {
    /// Models set up that change it, best first, by bare name; and, when
    /// none is known to be made for it, the words that say so.
    Found {
        /// The models, best first.
        models: Vec<String>,
        /// Why PolyWright can't vouch for them, when it can't.
        unverified: Option<String>,
    },
    /// None set up does: where its needs stand, for the request to connect
    /// one.
    Missing(CapabilityStatus),
}

/// The models of `snapshot` that change a file of the type `mime` in place,
/// passing over those `unfit` marks unable to: each set up, taking the type
/// in and giving it out ([`needs`]), and of a family not known not to edit
/// it. Those known to edit it come first, by the user's provider order; one
/// the purpose table knows nothing of is used only when none known to is
/// set up, and then with words that say so. With none set up, where the
/// needs stand ([`capability::check`]): a provider to connect, or nothing
/// known.
pub(crate) fn editors(mime: &str, snapshot: &Snapshot, unfit: &UnfitMarks) -> Editors {
    let (models, providers, order) = snapshot;
    let needs = needs(mime);
    let purpose = purposes::edit_of(mime);
    let kept: Vec<ModelInfo> = models
        .iter()
        .filter(|model| !unfit.is_unfit(&model.model, &purpose))
        .cloned()
        .collect();
    let mut able: Vec<&ModelInfo> = kept
        .iter()
        .filter(|model| model.configured && handles(model, &needs))
        .collect();
    able.sort_by_key(|model| (suits_all(model, &needs), place(order, &model.provider)));
    let Some(best) = able.first() else {
        return Editors::Missing(capability::check(&needs, &kept, providers, order, false));
    };
    let fit = suits_all(best, &needs);
    let mut names: Vec<String> = Vec::new();
    for model in able.iter().filter(|model| suits_all(model, &needs) == fit) {
        let name = bare_id(&model.model).to_owned();
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let unverified = (fit == Fitness::Unverified).then(|| words::unverified(&names[0], mime));
    Editors::Found {
        models: names,
        unverified,
    }
}

/// The file a dispatch of the media editor changes, as the project holds
/// it now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EditFile {
    /// Its path from the project root, as the project holds it: links
    /// followed, its letters as the disk has them, with `/` separators.
    pub(crate) path: String,
    /// Its type, from the head of its bytes, then its name.
    pub(crate) mime: MimeType,
    /// The item part it is, when it is one.
    pub(crate) part: Option<FilePart>,
}

/// A dispatch of the media editor, resolved once: its file, and the models
/// that change it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Prepared {
    /// The file.
    pub(crate) file: EditFile,
    /// The models, best first.
    pub(crate) models: Vec<String>,
    /// Why PolyWright can't vouch for them, when it can't.
    pub(crate) unverified: Option<String>,
}

/// Whether `head`, the start of a file, reads as text: UTF-8, but for a
/// character cut off at its end.
fn texty(head: &[u8]) -> bool {
    match std::str::from_utf8(head) {
        Ok(_) => true,
        Err(error) => error.error_len().is_none(),
    }
}

/// `path`, made of plain names, joined with `/`.
fn slashed(path: &Path) -> String {
    let names = path.components().filter_map(|part| match part {
        Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
        _ => None,
    });
    names.collect::<Vec<_>>().join("/")
}

/// The first [`HEAD`] bytes of the file at `full`.
fn head(full: &Path) -> std::io::Result<Vec<u8>> {
    let mut head = Vec::new();
    let file = std::fs::File::open(full);
    file.and_then(|file| file.take(HEAD).read_to_end(&mut head))?;
    Ok(head)
}

impl Service {
    /// The mime registry the media editor reads types by: the project's,
    /// else Leviath's as last read.
    pub(crate) fn edit_registry(&self) -> MimeRegistry {
        self.kinds()
            .map(|(_, registry)| registry)
            .unwrap_or_else(|_| self.kept_registry())
    }

    /// The file `named`, a media editor's dispatch's, or why it can't be
    /// changed, in words that say what to do: none named, one the Project
    /// Agent's path rules refuse (absolute, outside the project, missing,
    /// or in a folder it never reads, PolyWright's own state and git's
    /// among them), one the project's ignore files leave out, one that
    /// can't be read as a file (a folder), one whose type the registry says
    /// is text, a picture that moves ([`frames`]), or a part never changed
    /// in place ([`Service::part_refusal`]). Only its head is
    /// read, and a picture as far as its format says whether it moves.
    pub(crate) fn edit_file(&self, named: Option<&str>) -> Result<EditFile, String> {
        let named = named.map(str::trim);
        let path = named.filter(|path| !path.is_empty());
        let path = path.ok_or_else(|| NO_FILE.to_owned())?;
        let (full, shown) = crate::tools::confine(&self.project.root, path)?;
        // The path as the project holds it, whatever letters or links it
        // was named by.
        let root = dunce::canonicalize(&self.project.root).ok();
        let inside = root
            .as_deref()
            .and_then(|root| full.strip_prefix(root).ok());
        let path = inside.map(slashed).unwrap_or(shown);
        if polywright_landing::skips(&self.project.root, &path) {
            return Err(words::ignored(&path));
        }
        let head = head(&full).map_err(|error| words::unreadable(&path, &error))?;
        let registry = self.edit_registry();
        let mime = registry.resolve_with(None, Some(&path), &head, || texty(&head));
        if !needs_a_model(mime.as_str(), &registry) {
            return Err(words::text(&path, &mime));
        }
        if frames::file_moves(&full) {
            return Err(words::animated(&path));
        }
        let part = self.file_owner(&path);
        if let Some(why) = self.part_refusal(&path, part.as_ref()) {
            return Err(format!("{why} Nothing ran."));
        }
        Ok(EditFile { path, mime, part })
    }

    /// The media editor's dispatch `args`, resolved once: its file, and the
    /// models that change it; or, when none set up can, the words that say
    /// so, the request to connect one raised in `conversation`. Err says
    /// why the file can't be changed, or why the models can't be read.
    pub(crate) fn prepare_edit(
        &self,
        conversation: &ConversationId,
        args: &DispatchArgs,
    ) -> Result<Result<Prepared, String>, String> {
        let file = self.edit_file(args.file.as_deref())?;
        let snapshot = self.snapshot()?;
        Ok(
            match editors(file.mime.as_str(), &snapshot, &self.unfit_marks()) {
                Editors::Found { models, unverified } => Ok(Prepared {
                    file,
                    models,
                    unverified,
                }),
                Editors::Missing(status) => Err(self.unmet(conversation, &file, status)),
            },
        )
    }

    /// dispatch_specialist for the media editor: resolve its file and
    /// models once; then, as for any agent that makes media, ask first
    /// when the user's autonomy says to, or start it and say it started.
    /// One no model can run is never asked about: the call hears why.
    pub(crate) fn dispatch_edit(
        self: &Arc<Self>,
        (conversation, call): (&ConversationId, &str),
        mut args: DispatchArgs,
    ) -> Result<Option<String>, String> {
        let prepared = match self.prepare_edit(conversation, &args)? {
            Ok(prepared) => prepared,
            Err(unmet) => return Ok(Some(unmet)),
        };
        args.file = Some(prepared.file.path.clone());
        if crate::policy::ask_before_dispatch(&self.preferences(), true) {
            let question = dispatch_question(&args);
            self.pose(
                conversation,
                call,
                question,
                Purpose::Dispatch(Box::new(args)),
            );
            return Ok(None);
        }
        let title = args.title.clone();
        let began = self.begin_prepared((conversation, call), args, After::Report, prepared)?;
        Ok(Some(began.words(&title)))
    }

    /// Start the media editor's dispatch `args` for `call`, the user having
    /// said to: resolved now ([`Service::prepare_edit`]), its result doing
    /// what `after` says. When no model set up can run it, nothing starts:
    /// the request to connect one is raised, and the call is told so.
    pub(crate) fn begin_edit(
        self: &Arc<Self>,
        (conversation, call): (&ConversationId, &str),
        args: DispatchArgs,
        after: After,
    ) -> Result<Began, String> {
        match self.prepare_edit(conversation, &args)? {
            Ok(prepared) => self.begin_prepared((conversation, call), args, after, prepared),
            Err(unmet) => Ok(Began::Unmet(unmet)),
        }
    }

    /// Start `args`, the media editor's, on what `prepared` resolved: its
    /// graph made for the file's type on its models, the file named by the
    /// path the project holds it at, and for a part, the item and slot.
    fn begin_prepared(
        self: &Arc<Self>,
        (conversation, call): (&ConversationId, &str),
        mut args: DispatchArgs,
        after: After,
        prepared: Prepared,
    ) -> Result<Began, String> {
        let Prepared {
            file,
            models,
            unverified,
        } = prepared;
        let definition = media_editor(&models, file.mime.as_str());
        args.constraints.extend(self.frame_rule(&file));
        args.file = Some(file.path);
        args.target = file.part.as_ref().map(|part| part.item.clone());
        args.slot = file.part.map(|part| part.slot);
        let task = self.begin_call(conversation, call, args, after, definition)?;
        self.runs_per_file(&task);
        Ok(match unverified {
            Some(note) => Began::Noted(task, note),
            None => Began::Started(task),
        })
    }

    /// Record on `task`, the media editor's, how it runs: inline, its
    /// graph made for its file, never by an installed copy's name.
    pub(crate) fn runs_per_file(&self, task: &TaskId) {
        let words = polywright_core::blueprints::inline_words(words::PER_FILE);
        self.update_task(task, &mut |live| {
            live.record.runs_as = Some(words.clone());
            None
        });
    }

    /// The media editor for the file at `path`, on the models that change
    /// its type now, and the item and slot it is, for a repair of what it
    /// made ([`crate::mend`]); why not, when the file can't be changed or
    /// no model set up can.
    pub(crate) fn edit_definition(&self, path: &str) -> Result<SpecialistDefinition, String> {
        let file = self.edit_file(Some(path))?;
        let snapshot = self.snapshot()?;
        let mime = file.mime.as_str();
        match editors(mime, &snapshot, &self.unfit_marks()) {
            Editors::Found { models, .. } => Ok(media_editor(&models, mime)),
            Editors::Missing(_) => Err(words::no_model_now(mime)),
        }
    }

    /// What the agent that makes `repair`'s part can do, when the media
    /// editor's change of it (`record`'s task, on the file its landing
    /// names) is what stopped short: its capped report offers it
    /// ([`editor_answers`], [`words::remake`]). `None` for any other
    /// agent's repair, or a part no agent of the project makes.
    pub(crate) fn editor_maker(
        &self,
        record: &polywright_core::task::TaskRecord,
        repair: &crate::mend::Repair,
    ) -> Option<String> {
        let part = FilePart {
            item: repair.item.to_string(),
            slot: repair.slot.clone(),
        };
        let editor = repair.agent == MEDIA_EDITOR_ID;
        let maker = editor.then(|| self.part_makers(&part).into_iter().next())??;
        let landing = record.landing.as_ref();
        let path = landing
            .and_then(|landing| landing.edit.as_ref())
            .map(|edit| edit.path.as_str());
        Some(words::remake(&maker, &part, &self.redo(&part, path)))
    }

    /// No model set up changes `file`'s type: raise the request to connect
    /// one in `conversation` (`status` says where it stands), and say so.
    fn unmet(
        &self,
        conversation: &ConversationId,
        file: &EditFile,
        status: CapabilityStatus,
    ) -> String {
        let needs = needs(file.mime.as_str());
        let words = words::unmet(file, &status_words(&needs, &status));
        match self.raise(conversation, EDITOR_NAME.to_owned(), needs, status, None) {
            true => words,
            false => format!("{words} {DECLINED_BEFORE}"),
        }
    }

    /// What the media editor's task on `args`, whose graph is `graph`, is
    /// handed from its copy of the project at `copy`: the file alone,
    /// attached by its path, or a small picture as its copy enlarged
    /// ([`crate::outputs::enlarged`]), which its caption, its `items` line
    /// and a constraint for this run say, all from the copy attached (the
    /// constraint is the run's alone, never kept on the task's record, so
    /// a repair is told of the copy it is handed); its path, type and size in the `items`
    /// context; for an item's part (`args`' target and slot), the plan that
    /// lands what the run makes on that part; and the file its landing
    /// writes. Its graph must be the one made for its file
    /// ([`edited_type`]): the editor as it ships is never handed one.
    pub(crate) fn hand_edit(
        &self,
        args: &DispatchArgs,
        graph: &serde_json::Value,
        copy: &Path,
    ) -> Result<Handed, String> {
        let mime = edited_type(graph).ok_or_else(|| NOT_ITS_GRAPH.to_owned())?;
        let path = args.file.clone().ok_or_else(|| NO_FILE.to_owned())?;
        let bytes =
            std::fs::read(copy.join(&path)).map_err(|error| words::unreadable(&path, &error))?;
        let name = path.rsplit('/').next().unwrap_or(&path);
        // A small picture goes as its copy enlarged to about a model's
        // size, in its own format; the file in the copy is never changed.
        let parsed = MimeType::parse(&mime).ok();
        let larger = parsed.and_then(|to| crate::outputs::enlarged(&bytes, &to));
        // What is attached, its hash, its line's words, and for an enlarged
        // copy what the model is told of it and the hash its landing knows.
        let (content, sha256, said, enlarged, handed) = match larger {
            Some((by, larger)) => {
                let sha256 = sha256_hex(&larger);
                (
                    AttachmentContent::Bytes(larger),
                    sha256.clone(),
                    format!(", enlarged {by} times"),
                    Some(words::enlarged(&path, by)),
                    Some(sha256),
                )
            }
            None => (
                AttachmentContent::Path(path.clone()),
                sha256_hex(&bytes),
                String::new(),
                None,
                None,
            ),
        };
        let caption = enlarged
            .clone()
            .unwrap_or_else(|| format!("{path}: the file to change"));
        let attachment = TaskAttachment {
            name: name.to_owned(),
            content,
            mime: mime.clone(),
            sha256: Some(sha256),
            region: Some(ATTACHMENTS.to_owned()),
            caption: Some(caption),
        };
        let mut text = format!("- {path} ({mime}, {} bytes), attached{said}", bytes.len());
        let part = args.target.clone().zip(args.slot.clone());
        let part = part.map(|(item, slot)| FilePart { item, slot });
        if let Some(part) = &part {
            let _ = write!(text, "; it is {}'s {}", part.item, part.slot);
        }
        let plan = part.as_ref().and_then(|part| edit_plan(args, part, &mime));
        let edit = FileEdit {
            path,
            mime: mime.clone(),
            handed,
        };
        Ok(Handed {
            filming: false,
            attachments: vec![attachment],
            context: Some((ITEMS.to_owned(), text)),
            plan,
            edit: Some(edit),
            constraints: enlarged.into_iter().collect(),
            ..Handed::default()
        })
    }

    /// The `origin` region's line for a message asked from the editor about
    /// `file`. For a picture, sound or video it says who changes it: none,
    /// when the project's ignore files leave it out, it is a picture that
    /// moves, or a part never changed in place by the editor
    /// ([`Service::part_refusal`]: an animated part's sheet names its maker,
    /// the change dispatch and how many pictures it draws);
    /// else the media editor, named with the file, for a change that
    /// keeps the rest, and for a part, the agent that makes it for making
    /// it again ([`words::routed`]); and when no model set up changes its
    /// type, that dispatching the editor anyway offers the user a provider.
    pub(crate) fn file_line(&self, file: &FileContext) -> String {
        let Some(mime) = file.media.as_deref() else {
            return crate::context::file_line(file);
        };
        if !needs_a_model(mime, &self.edit_registry()) {
            return crate::context::file_line(file);
        }
        let asked = crate::context::asked_line(file);
        if polywright_landing::skips(&self.project.root, &file.path) {
            return format!("{asked} {}", words::ignored_line());
        }
        if frames::file_moves(&self.project.root.join(&file.path)) {
            return format!("{asked} {}", words::animated_line());
        }
        if let Some(why) = self.part_refusal(&file.path, file.part.as_ref()) {
            return format!("{asked} {why} Never dispatch the media editor for it.");
        }
        let found = self.models_known().map(|snapshot| {
            let editors = editors(mime, &snapshot, &self.unfit_marks());
            matches!(editors, Editors::Found { .. })
        });
        format!("{asked}{}", words::routed(file, mime, found))
    }
}

/// The plan of the media editor's task on `args`, whose file is `part`, of
/// the type `mime`: what its run makes fills that part of that item, and
/// it owes one file of the file's medium. `None` for a part whose item
/// isn't a key.
fn edit_plan(args: &DispatchArgs, part: &FilePart, mime: &str) -> Option<ItemPlan> {
    ItemKey::parse(&part.item).ok().map(|key| ItemPlan {
        repairing: args.repairing.clone(),
        agent: MEDIA_EDITOR_ID.to_owned(),
        produces: vec![KindRef {
            kind: key.kind.clone(),
            slot: Some(part.slot.clone()),
        }],
        from: Vec::new(),
        target: Some(key),
        slot: Some(part.slot.clone()),
        count: None,
        prompt: args.task.clone(),
        animation: None,
        pieces: None,
        makes: vec![format!("{}/*", medium(mime))],
        passed_over: None,
    })
}

#[cfg(test)]
mod tests;

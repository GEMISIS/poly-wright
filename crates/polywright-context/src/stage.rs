//! Staged outputs: what an agent's run proposes, kept until the run is
//! over and placement applies it through [`crate::Store::apply`].
//!
//! Each run has a folder, `.polywright/local/staged/<run>/`, on this
//! machine only:
//!
//! ```text
//! run.json          the run's desk: its scope, what it was fed at which
//!                   versions, where its proposals go, its panels, its slice
//! proposals.jsonl   one staged change per line, in the order made
//! ```
//!
//! A proposal is a [`Mutation`](crate::Mutation) in its [`Envelope`], the
//! version guard pinned to the version the run was fed, checked against
//! the run's scope and the kinds' schemas when it is made (the context MCP
//! server does that) and again when it is placed. PolyWright's own writers
//! that hold a whole record (a run's files kept as an item's parts) stage
//! the record instead, guarded the same way.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use panel_spec::slice::{Actor, Origin, Region};
use serde::{Deserialize, Serialize};

use crate::backend::is_record_id;
use crate::files::{append_line, read_if_exists, write_atomic};
use crate::item::ItemRecord;
use crate::kind::KindDef;
use crate::kind::contracts::Ceiling;
use crate::store::{Envelope, RunScope};

/// The staged runs' folder, in `.polywright/`.
pub const STAGED_DIR: &str = "local/staged";

/// A run's desk file, in its folder.
pub const DESK_FILE: &str = "run.json";

/// A run's staged changes, in its folder.
pub const PROPOSALS_FILE: &str = "proposals.jsonl";

/// What a writer holds while it changes a run's staged changes, in its
/// folder.
pub const LOCK_FILE: &str = "proposals.lock";

/// Where a proposal goes when its run is placed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Placement {
    /// Where it says: applied directly, logged with the run.
    #[default]
    Direct,
    /// Its place is a judgment: the outputs inbox, for the user.
    Review,
}

/// The part of one item a slice-operate-replace run works on: the
/// selection is its whole write scope; the halo around it is read-only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SliceScope {
    /// The item, `kind/id`.
    pub item: String,
    /// The asset slot the region is in, for a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    /// The field (a JSON Pointer) the region is in, for a field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// The selection.
    pub region: Region,
    /// The read-only margin around it, as a share of its size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub halo: Option<f64>,
}

/// What a run was given: who it is, what it may change, what it was fed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RunDesk {
    /// The run, which names its folder.
    pub run: String,
    /// The agent running it.
    pub agent: String,
    /// What it may change.
    #[serde(default)]
    pub scope: RunScope,
    /// The items it was fed, by `kind/id`, at the versions it was fed.
    #[serde(default)]
    pub fed: BTreeMap<String, u64>,
    /// Where its proposals go unless one says otherwise.
    #[serde(default)]
    pub placement: Placement,
    /// The panels it may write, by id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub panels: Vec<String>,
    /// How many new panels it may write beside `panels`: ids no panel of
    /// the project has yet.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub new_panels: usize,
    /// Whether it changes `panels` in place: a write that reworks one
    /// (other parts, another component, another kind) is refused.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub panels_in_place: bool,
    /// Whether the panels it writes are kept on this machine only, rather
    /// than committed with the project.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub local_panels: bool,
    /// Its copy of the project, where the files it names are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<PathBuf>,
    /// For a slice-operate-replace run, the part it replaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slice: Option<SliceScope>,
    /// For the model designer, the most the models connected were seen to
    /// make of each media type and purpose ([`Ceiling`]), so its design
    /// check refuses a length none makes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ceilings: Vec<Ceiling>,
    /// For the model designer adding kinds to a project that has some, the
    /// project's kinds: its model holds only the new ones, which may link
    /// to these and never redefine one, and its design check reads them
    /// so.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<KindDef>,
}

/// Whether `count` is none, so a desk that writes no new panels says
/// nothing of them.
fn is_zero(count: &usize) -> bool {
    *count == 0
}

impl RunDesk {
    /// Who the run's changes are by.
    pub fn actor(&self) -> Actor {
        Actor::Agent {
            id: self.agent.clone(),
            run: Some(self.run.clone()),
        }
    }

    /// Where the run's changes come from.
    pub fn origin(&self) -> Origin {
        Origin::Run {
            id: self.run.clone(),
        }
    }
}

/// One staged change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "staged", rename_all = "snake_case")]
pub enum Staged {
    /// A mutation an agent proposed.
    Proposal {
        /// The change, guarded and scoped.
        envelope: Box<Envelope>,
        /// Where it goes.
        #[serde(default)]
        placement: Placement,
        /// What it is, in the agent's words.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        note: String,
        /// The selection it replaces, for a slice run.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selection: Option<Region>,
    },
    /// A whole record PolyWright made of the run's output.
    Record {
        /// The record.
        record: Box<ItemRecord>,
        /// The item as the run was fed it, which the record was made over
        /// (`None`: a new item). Placement is held unless the item is
        /// still at its version.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fed: Option<Box<ItemRecord>>,
        /// Who it is by.
        actor: Actor,
        /// From where.
        origin: Origin,
    },
}

impl Staged {
    /// The item it is about: the record's key, or the mutation's subject.
    pub fn key(&self) -> String {
        match self {
            Staged::Proposal { envelope, .. } => envelope.mutation.subject().to_owned(),
            Staged::Record { record, .. } => record.key().to_string(),
        }
    }
}

/// The versions a run's own changes left its items at, as they are
/// applied in order: a later change of the run's to an item it changed
/// already is guarded by the version its own change left, not the one it
/// was fed, so a run may change one item more than once and still be held
/// when anyone else changed it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunVersions(BTreeMap<String, u64>);

impl RunVersions {
    /// Guard `envelope` by the version the run's own changes left its item
    /// at, when they changed it and it is guarded at all.
    pub fn guard(&self, envelope: &mut Envelope) {
        let left = self.0.get(envelope.mutation.subject().trim());
        if let (Some(version), Some(_)) = (left, envelope.base_version) {
            envelope.base_version = Some(*version);
        }
    }

    /// Note the versions `applied`, one of the run's changes, left.
    pub fn applied(&mut self, applied: &crate::store::Applied) {
        self.0.extend(
            applied
                .versions
                .iter()
                .map(|(key, version)| (key.clone(), *version)),
        );
    }
}

/// One run's staged folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedRun {
    /// The folder.
    dir: PathBuf,
}

impl StagedRun {
    /// The staged folder of `run` in the project at `root`, named after
    /// it: a run id is safe as a file name. Any other id has each other
    /// character (a separator, a dot) made `_` and a `.` and its hash
    /// added, so the folder is always in [`STAGED_DIR`] and two ids never
    /// share one (a safe id has no `.`).
    pub fn new(root: &Path, run: &str) -> Self {
        let name = match is_record_id(run) {
            true => run.to_owned(),
            false => {
                let safe: String = run
                    .chars()
                    .map(
                        |c| match c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                            true => c,
                            false => '_',
                        },
                    )
                    .collect();
                let hash = leviath_core::mime::sha256_hex(run.as_bytes());
                format!("{safe}.{}", hash.get(..16).unwrap_or(&hash))
            }
        };
        Self {
            dir: staged_dir(root).join(name),
        }
    }

    /// Its folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Write the run's desk.
    ///
    /// # Errors
    ///
    /// When it can't be written.
    pub fn write_desk(&self, desk: &RunDesk) -> io::Result<()> {
        self.ignored()?;
        let text = serde_json::to_string_pretty(desk).expect("a desk serializes");
        write_atomic(&self.dir.join(DESK_FILE), text.as_bytes())
    }

    /// The run's desk; `None` when it has none.
    ///
    /// # Errors
    ///
    /// When it can't be read or doesn't parse.
    pub fn desk(&self) -> io::Result<Option<RunDesk>> {
        let Some(text) = read_if_exists(&self.dir.join(DESK_FILE))? else {
            return Ok(None);
        };
        serde_json::from_str(&text)
            .map(Some)
            .map_err(io::Error::other)
    }

    /// Add `staged` after the run's other changes.
    ///
    /// # Errors
    ///
    /// When it can't be written.
    pub fn stage(&self, staged: &Staged) -> io::Result<()> {
        self.ignored()?;
        let line = serde_json::to_string(staged).expect("a staged change serializes");
        let _held = self.hold()?;
        append_line(&self.dir.join(PROPOSALS_FILE), &line)
    }

    /// Stage `record`, made over `fed`, replacing a record staged for the
    /// same item before (whose `fed` it keeps: what the run was fed). The
    /// run's changes are held meanwhile, so a proposal another process
    /// stages at the same time is not lost.
    ///
    /// # Errors
    ///
    /// When the run's changes can't be read or written.
    pub fn stage_record(
        &self,
        record: ItemRecord,
        fed: Option<ItemRecord>,
        actor: Actor,
        origin: Origin,
    ) -> io::Result<()> {
        self.ignored()?;
        let _held = self.hold()?;
        let key = record.key().to_string();
        let mut entries = self.entries()?;
        let earlier = entries
            .iter()
            .position(|staged| matches!(staged, Staged::Record { .. }) && staged.key() == key);
        let fed = match earlier.map(|at| entries.remove(at)) {
            Some(Staged::Record { fed, .. }) => fed,
            _ => fed.map(Box::new),
        };
        entries.push(Staged::Record {
            record: Box::new(record),
            fed,
            actor,
            origin,
        });
        self.write(&entries)
    }

    /// The whole records staged so far, in order.
    ///
    /// # Errors
    ///
    /// When the run's changes can't be read.
    pub fn records(&self) -> io::Result<Vec<ItemRecord>> {
        Ok(self
            .entries()?
            .into_iter()
            .filter_map(|staged| match staged {
                Staged::Record { record, .. } => Some(*record),
                Staged::Proposal { .. } => None,
            })
            .collect())
    }

    /// Every staged change, in order; a line that doesn't parse is passed
    /// over.
    ///
    /// # Errors
    ///
    /// When the file can't be read.
    pub fn entries(&self) -> io::Result<Vec<Staged>> {
        let text = read_if_exists(&self.dir.join(PROPOSALS_FILE))?.unwrap_or_default();
        Ok(text
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect())
    }

    /// Replace the staged changes with `entries`.
    ///
    /// # Errors
    ///
    /// When the file can't be written.
    pub fn replace(&self, entries: &[Staged]) -> io::Result<()> {
        self.ignored()?;
        let _held = self.hold()?;
        self.write(entries)
    }

    /// Write `entries` as the staged changes; the caller holds them.
    fn write(&self, entries: &[Staged]) -> io::Result<()> {
        let mut text = String::new();
        for staged in entries {
            text.push_str(&serde_json::to_string(staged).expect("a staged change serializes"));
            text.push('\n');
        }
        write_atomic(&self.dir.join(PROPOSALS_FILE), text.as_bytes())
    }

    /// Hold the run's changes for this writer alone, against writers in
    /// this process and others, until the returned file is dropped.
    fn hold(&self) -> io::Result<std::fs::File> {
        std::fs::create_dir_all(&self.dir)
            .and_then(|()| {
                std::fs::OpenOptions::new()
                    .create(true)
                    .truncate(false)
                    .write(true)
                    .open(self.dir.join(LOCK_FILE))
            })
            .and_then(|file| file.lock().map(|()| file))
    }

    /// Remove the run's folder, desk and changes. A folder that is gone
    /// already is not an error.
    ///
    /// # Errors
    ///
    /// When it can't be removed.
    pub fn clear(&self) -> io::Result<()> {
        match std::fs::remove_dir_all(&self.dir) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Keep `local/` out of git before the first write into it.
    fn ignored(&self) -> io::Result<()> {
        let marker = self.dir.ancestors().nth(3).unwrap_or(&self.dir);
        crate::backend::ignore_local(marker).map_err(io::Error::other)
    }
}

/// The staged runs' folder in the project at `root`.
pub fn staged_dir(root: &Path) -> PathBuf {
    root.join(crate::MARKER_DIR).join(STAGED_DIR)
}

#[cfg(test)]
mod tests {
    use panel_spec::slice::Mutation;
    use serde_json::json;

    use super::*;
    use crate::ids::ItemId;
    use crate::kind::KindId;

    fn record(id: &str, title: &str) -> ItemRecord {
        let mut record = ItemRecord::new(KindId::new("shot").unwrap(), ItemId(id.to_owned()));
        record.fields.insert("title".to_owned(), json!(title));
        record
    }

    fn proposal() -> Staged {
        let mutation = Mutation::SetField {
            item: "shot/a".to_owned(),
            path: "/title".to_owned(),
            value: json!("A"),
        };
        let desk = RunDesk {
            run: "r1".to_owned(),
            agent: "writer".to_owned(),
            ..RunDesk::default()
        };
        Staged::Proposal {
            envelope: Box::new(Envelope::new(mutation, desk.actor(), desk.origin()).base(2)),
            placement: Placement::Review,
            note: "a title".to_owned(),
            selection: None,
        }
    }

    #[test]
    fn a_runs_desk_and_changes_are_kept_until_cleared() {
        let temp = tempfile::tempdir().unwrap();
        // A name that isn't a run id stays inside the staged folder.
        let odd = StagedRun::new(temp.path(), "../x");
        assert_eq!(odd.dir().parent(), Some(staged_dir(temp.path()).as_path()));
        let name = odd
            .dir()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(name.starts_with("___x."), "{name}");
        let empty = StagedRun::new(temp.path(), "");
        assert_eq!(
            empty.dir().parent(),
            Some(staged_dir(temp.path()).as_path())
        );
        // Two ids that read alike never share a folder.
        let dotted = StagedRun::new(temp.path(), "r.1");
        assert_ne!(dotted.dir(), StagedRun::new(temp.path(), "r_1").dir());
        assert_ne!(dotted.dir(), StagedRun::new(temp.path(), "r/1").dir());
        assert_eq!(dotted, StagedRun::new(temp.path(), "r.1"));
        let run = StagedRun::new(temp.path(), "r1");
        assert_eq!(run.dir(), temp.path().join(".polywright/local/staged/r1"));
        assert_eq!(run.desk().unwrap(), None);
        assert_eq!(run.entries().unwrap(), []);
        let desk = RunDesk {
            run: "r1".to_owned(),
            agent: "writer".to_owned(),
            fed: [("shot/a".to_owned(), 2)].into(),
            ..RunDesk::default()
        };
        run.write_desk(&desk).unwrap();
        assert_eq!(run.desk().unwrap(), Some(desk.clone()));
        // A designer's desk says which panels, and how many new ones.
        let designer = RunDesk {
            panels: vec!["board".to_owned()],
            new_panels: 2,
            local_panels: true,
            ..desk.clone()
        };
        run.write_desk(&designer).unwrap();
        assert_eq!(run.desk().unwrap(), Some(designer));
        run.write_desk(&desk).unwrap();
        assert_eq!(
            desk.actor(),
            Actor::Agent {
                id: "writer".to_owned(),
                run: Some("r1".to_owned())
            }
        );
        run.stage(&proposal()).unwrap();
        append_line(&run.dir().join(PROPOSALS_FILE), "{").unwrap();
        let (actor, origin) = (desk.actor(), desk.origin());
        run.stage_record(
            record("b", "one"),
            Some(record("b", "fed")),
            actor.clone(),
            origin.clone(),
        )
        .unwrap();
        // Staged again, a record replaces the first and keeps its base.
        run.stage_record(
            record("b", "two"),
            Some(record("b", "later")),
            actor.clone(),
            origin.clone(),
        )
        .unwrap();
        run.stage_record(record("c", "new"), None, actor, origin)
            .unwrap();
        let entries = run.entries().unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0], proposal());
        assert_eq!(entries[0].key(), "shot/a");
        let second = serde_json::to_value(&entries[1]).unwrap();
        assert_eq!(second["record"]["fields"]["title"], "two");
        assert_eq!(second["fed"]["fields"]["title"], "fed");
        let keys: Vec<String> = run
            .records()
            .unwrap()
            .iter()
            .map(|r| r.key().to_string())
            .collect();
        assert_eq!(keys, ["shot/b", "shot/c"]);
        let ignore = temp.path().join(".polywright/.gitignore");
        assert!(std::fs::read_to_string(ignore).unwrap().contains("local/"));
        run.clear().unwrap();
        run.clear().unwrap();
        assert!(!run.dir().exists());
    }

    #[test]
    fn a_desk_or_changes_that_cant_be_read_say_so() {
        let temp = tempfile::tempdir().unwrap();
        let run = StagedRun::new(temp.path(), "r1");
        std::fs::create_dir_all(run.dir().join(PROPOSALS_FILE)).unwrap();
        std::fs::write(run.dir().join(DESK_FILE), "{").unwrap();
        assert!(run.desk().is_err());
        assert!(run.entries().is_err());
        assert!(run.records().is_err());
        assert!(run.stage(&proposal()).is_err());
        let actor = Actor::System;
        assert!(
            run.stage_record(record("b", "x"), None, actor, Origin::System)
                .is_err()
        );
        assert!(run.replace(&[]).is_err());
        // A file where the folder should be can't be removed as one.
        let other = StagedRun::new(temp.path(), "r2");
        std::fs::write(other.dir(), "x").unwrap();
        assert!(other.clear().is_err());
        // Nor can a run whose folder is a file, or whose lock is a
        // folder, be held to change.
        assert!(other.stage(&proposal()).is_err());
        let actor = Actor::System;
        let restaged = other.stage_record(record("b", "x"), None, actor, Origin::System);
        assert!(restaged.is_err());
        assert!(other.replace(&[]).is_err());
        let locked = StagedRun::new(temp.path(), "r3");
        std::fs::create_dir_all(locked.dir().join(LOCK_FILE)).unwrap();
        assert!(locked.stage(&proposal()).is_err());
        // Nor can a marker that is a file be kept out of git.
        let blocked = tempfile::tempdir().unwrap();
        std::fs::write(blocked.path().join(crate::MARKER_DIR), "x").unwrap();
        let run = StagedRun::new(blocked.path(), "r1");
        assert!(run.write_desk(&RunDesk::default()).is_err());
        assert!(run.stage(&proposal()).is_err());
        assert!(run.replace(&[]).is_err());
        let actor = Actor::System;
        let restaged = run.stage_record(record("b", "x"), None, actor, Origin::System);
        assert!(restaged.is_err());
        // A desk that is a folder can't be read.
        let folder = tempfile::tempdir().unwrap();
        let run = StagedRun::new(folder.path(), "r1");
        std::fs::create_dir_all(run.dir().join(DESK_FILE)).unwrap();
        assert!(run.desk().is_err());
    }

    #[test]
    fn a_run_s_own_change_guards_its_next_however_the_key_is_padded() {
        let mut versions = RunVersions::default();
        versions.applied(&crate::store::Applied {
            versions: [("shot/a".to_owned(), 3)].into(),
            ..Default::default()
        });
        let mutation = Mutation::SetField {
            item: " shot/a ".to_owned(),
            path: "/title".to_owned(),
            value: json!("A"),
        };
        let mut padded = Envelope::new(mutation, Actor::User, Origin::System).base(1);
        versions.guard(&mut padded);
        assert_eq!(padded.base_version, Some(3));
    }

    #[test]
    fn a_proposal_staged_while_a_record_is_restaged_waits_and_is_kept() {
        let temp = tempfile::tempdir().unwrap();
        let run = StagedRun::new(temp.path(), "r1");
        let (actor, origin) = (Actor::System, Origin::System);
        run.stage_record(record("b", "one"), None, actor.clone(), origin.clone())
            .unwrap();
        // Another writer (the context MCP server) holds the changes.
        let held = run.hold().unwrap();
        std::thread::scope(|scope| {
            let restage = scope.spawn(|| {
                run.stage_record(record("b", "two"), None, actor.clone(), origin.clone())
            });
            std::thread::sleep(std::time::Duration::from_millis(100));
            assert!(!restage.is_finished(), "the restage waits for the holder");
            // The holder appends a proposal, then lets go.
            append_line(
                &run.dir().join(PROPOSALS_FILE),
                &serde_json::to_string(&proposal()).unwrap(),
            )
            .unwrap();
            drop(held);
            restage.join().unwrap().unwrap();
        });
        let entries = run.entries().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0], proposal());
    }
}

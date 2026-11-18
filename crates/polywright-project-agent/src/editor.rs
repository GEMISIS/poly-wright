//! Files open in PolyWright's editor (contract §17.5): read, saved and
//! compared on the worker, and watched while they are open.
//!
//! The watcher is one loop on the async runtime, as the panels' is, each
//! look on a blocking thread. It compares each open file's modification
//! time and size with the last look's, so a look that finds nothing new
//! reads no file, and it sends [`Event::FileChanged`] only when what the
//! file holds differs from what the editor was last told: a save of the
//! editor's own is never news. A change a task's landing made is credited
//! to the task, by title, for [`CREDIT_SECS`] after the task's record says
//! its changes landed in that file.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use panel_spec::model::ModelInfo;
use polywright_core::conversation::{FileContext, FilePart};
use polywright_core::panel_versions::ChangedBy;
use polywright_core::project_file::{self, FileContent, Stamp};
use polywright_core::task::{TaskDisposition, TaskRecord};
use polywright_core::worker::{Event, Subject};

use crate::service::Service;

/// How often the watcher looks, in milliseconds.
pub(crate) const POLL_EVERY_MS: u64 = 1_000;

/// How long after a task's changes land a change to one of its files is
/// credited to it, in seconds.
pub(crate) const CREDIT_SECS: u64 = 120;

/// A file open in the editor, as the worker last saw it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Open {
    /// Its stamp at the last look.
    stamp: Stamp,
    /// What the editor was last told it holds.
    content: FileContent,
    /// Whether its lines end in `\r\n`.
    crlf: bool,
}

/// What the editor's side of the service keeps.
#[derive(Debug)]
pub(crate) struct Editor {
    /// Whether the watcher has started.
    started: AtomicBool,
    /// The watcher, once it has started: it ends once the service closes.
    watcher: Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// How often the watcher looks, in milliseconds.
    pub(crate) poll_ms: AtomicU64,
    /// The open files, by path.
    open: Mutex<BTreeMap<String, Open>>,
    /// The files tasks' landings changed lately, by path: the task's title,
    /// and when its record said so.
    landed: Mutex<BTreeMap<String, (String, Instant)>>,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            started: AtomicBool::new(false),
            watcher: Mutex::default(),
            poll_ms: AtomicU64::new(POLL_EVERY_MS),
            open: Mutex::default(),
            landed: Mutex::default(),
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether `record`'s changes reached the project: it landed, all of it
/// or all but the files still being settled, or (round 4) was applied. A
/// failed task the user landed anyway counts; a stopped, undone or failed
/// one that did not land does not.
pub(crate) fn landed(record: &TaskRecord) -> bool {
    matches!(
        record.disposition,
        TaskDisposition::Landed
            | TaskDisposition::Resolving
            | TaskDisposition::NeedsYou
            | TaskDisposition::Applied
    )
}

impl Editor {
    /// Note what the UI is told that the editor must know: which files a
    /// task's landing changed, and when.
    pub(crate) fn observe(&self, event: &Event) {
        let Event::TaskUpdated(record) = event else {
            return;
        };
        if !landed(record) {
            return;
        }
        // What landed, as the lander says, or what the task said it changed.
        let files: Vec<&str> = match &record.landing {
            Some(landing) => landing.files.iter().map(String::as_str).collect(),
            None => record
                .result
                .iter()
                .flat_map(|result| &result.changed_files)
                .map(|file| file.path.as_str())
                .collect(),
        };
        let mut landed = lock(&self.landed);
        for path in files {
            landed.insert(path.to_string(), (record.title.clone(), Instant::now()));
        }
    }

    /// The title of the task whose landing changed `path` lately, if one
    /// did.
    fn credit(&self, path: &str) -> Option<String> {
        let landed = lock(&self.landed);
        let (title, when) = landed.get(path)?;
        (when.elapsed() < Duration::from_secs(CREDIT_SECS)).then(|| title.clone())
    }
}

/// What the Project Agent reads for the user's `text`: the text alone, or,
/// for a message about part of a file, which file and lines it is about
/// and where the selection is (the `file_refs` region), then the text. The
/// conversation shows the user's own words, with the file beside them.
pub(crate) fn with_file(text: &str, file: Option<&FileContext>) -> String {
    let Some(file) = file else {
        return text.to_owned();
    };
    let path = &file.path;
    let key = crate::context_regions::file_ref_key(file);
    let refs = crate::context_regions::FILE_REFS;
    match file.lines {
        None => format!("About `{path}` (open in the editor; [{refs}] → ### [{key}]):\n\n{text}"),
        Some((first, last)) => {
            let lines = match first == last {
                true => format!("line {first}"),
                false => format!("lines {first}-{last}"),
            };
            format!(
                "About `{path}`, {lines} (selected in the editor; the selection is in \
                 [{refs}] → ### [{key}]):\n\n{text}"
            )
        }
    }
}

/// Why a file that isn't there doesn't open.
pub(crate) fn not_there(path: &str) -> String {
    format!("{path} isn't in the project. It may have been moved or removed.")
}

/// Why a save waits for the user.
pub(crate) fn changed_since(path: &str) -> String {
    format!(
        "{path} changed on disk since you opened it, so it wasn't saved. Choose which version to keep."
    )
}

impl Service {
    /// OpenFile: read `path`, tell the editor, and watch it.
    pub(crate) fn open_file(self: &Arc<Self>, path: String) {
        let root = &self.project.root;
        let opened = match project_file::read(root, &path) {
            Ok(opened) if opened.content == FileContent::Missing => Err(not_there(&path)),
            Ok(opened) => Ok(opened),
            Err(why) => Err(why),
        };
        let opened = match opened {
            Ok(opened) => opened,
            Err(why) => return self.refuse(Subject::File(path), why),
        };
        let open = Open {
            stamp: project_file::stamp(root, &path),
            content: opened.content.clone(),
            crlf: opened.crlf,
        };
        lock(&self.editor.open).insert(path.clone(), open);
        let media = matches!(opened.content, FileContent::Media { .. });
        self.emit(Event::FileOpened {
            path: path.clone(),
            content: opened.content,
        });
        if media {
            self.spawn(Box::new(move |service| service.tell_owner(path)));
        }
        self.watch_files();
    }

    /// Tell the editor which item's part the picture, sound or video
    /// `path` is, if one is, as the model's records say now.
    fn tell_owner(&self, path: String) {
        let part = self.file_owner(&path);
        self.emit(Event::FileOwner { path, part });
    }

    /// The item part the file `path` is, as the model's records say now.
    pub(crate) fn file_owner(&self, path: &str) -> Option<FilePart> {
        self.model()
            .file_part(path)
            .map(|(item, slot)| FilePart { item, slot })
    }

    /// The model changed: tell the editor again which item's part each
    /// open picture, sound or video is, so its owner line stays true.
    pub(crate) fn tell_owners(&self) {
        let media: Vec<String> = lock(&self.editor.open)
            .iter()
            .filter(|(_, open)| matches!(open.content, FileContent::Media { .. }))
            .map(|(path, _)| path.clone())
            .collect();
        for path in media {
            self.tell_owner(path);
        }
    }

    /// `file`, asked about from the editor, with the item part it is as
    /// the model says now, for a picture, sound or video: what the window
    /// last heard may be late or out of date.
    pub(crate) fn owned_now(&self, mut file: FileContext) -> FileContext {
        if file.media.is_some() {
            file.part = self.file_owner(&file.path);
        }
        file
    }

    /// CloseFile: stop watching `path`.
    pub(crate) fn close_file(&self, path: &str) {
        lock(&self.editor.open).remove(path);
    }

    /// SaveFile: write `text` to `path`, unless the file on disk is no
    /// longer `base`, the version the editor started from.
    pub(crate) fn save_file(&self, path: String, text: String, base: &str) {
        let root = &self.project.root;
        let subject = Subject::File(path.clone());
        let now = match project_file::read(root, &path) {
            Ok(now) => now,
            Err(why) => return self.refuse(subject, why),
        };
        let moved_on = match &now.content {
            FileContent::Text(disk) => disk != base,
            FileContent::Missing => false,
            FileContent::TooLarge { .. }
            | FileContent::Binary { .. }
            | FileContent::Media { .. } => true,
        };
        if moved_on {
            self.changed(&path, now.content.clone(), now.crlf);
            return self.refuse(subject, changed_since(&path));
        }
        let crlf = lock(&self.editor.open)
            .get(&path)
            .map_or(now.crlf, |open| open.crlf);
        // A panel's file or asset changes the panel: it keeps a version.
        let ids = crate::versions::touched_panels([path.as_str()]);
        let changing = self.panel_change();
        self.before_panel_change(&ids);
        if let Err(why) = project_file::write(root, &path, &text, crlf) {
            return self.refuse(subject, why);
        }
        self.after_panel_change(&ids, ChangedBy::You, "Edited in the editor");
        drop(changing);
        let open = Open {
            stamp: project_file::stamp(root, &path),
            content: FileContent::Text(text.clone()),
            crlf,
        };
        lock(&self.editor.open).insert(path.clone(), open);
        self.emit(Event::FileSaved { path, text });
    }

    /// CompareFile: the unified diff from `mine` to `theirs`, headed as
    /// `path`'s.
    pub(crate) fn compare_file(&self, path: String, mine: &str, theirs: &str) {
        let patch = diffy::create_patch(mine, theirs);
        let diff = format!("diff --git a/{path} b/{path}\n{patch}");
        self.emit(Event::FileCompared { path, diff });
    }

    /// Tell the editor `path` now holds `content`, crediting the task that
    /// changed it, if one did.
    fn changed(&self, path: &str, content: FileContent, crlf: bool) {
        lock(&self.editor.open)
            .entry(path.to_owned())
            .and_modify(|open| {
                open.content = content.clone();
                open.crlf = crlf;
            });
        self.emit(Event::FileChanged {
            path: path.to_owned(),
            content,
            by: self.editor.credit(path),
        });
    }

    /// Start watching the open files, once: a look every
    /// [`POLL_EVERY_MS`] until PolyWright closes.
    fn watch_files(self: &Arc<Self>) {
        if self.editor.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let service = Arc::clone(self);
        let watcher = self.runtime.spawn(async move {
            loop {
                let every = service.editor.poll_ms.load(Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(every)).await;
                // Never a look once the service is closing.
                if service.closing.load(Ordering::SeqCst) {
                    break;
                }
                let looker = Arc::clone(&service);
                let _ = tokio::task::spawn_blocking(move || looker.look_at_files()).await;
            }
        });
        *lock(&self.editor.watcher) = Some(watcher);
    }

    /// One look at every open file, telling the editor what changed.
    pub(crate) fn look_at_files(&self) {
        let root = &self.project.root;
        let open: Vec<(String, Open)> = lock(&self.editor.open)
            .iter()
            .map(|(path, open)| (path.clone(), open.clone()))
            .collect();
        for (path, seen) in open {
            let stamp = project_file::stamp(root, &path);
            if stamp == seen.stamp {
                continue;
            }
            lock(&self.editor.open)
                .entry(path.clone())
                .and_modify(|open| open.stamp = stamp);
            let Ok(now) = project_file::read(root, &path) else {
                continue;
            };
            // A picture, sound or video is known by its size alone, so one
            // redrawn at the same size changed all the same.
            let media = matches!(now.content, FileContent::Media { .. });
            if media || now.content != seen.content {
                self.changed(&path, now.content, now.crlf);
            }
        }
    }
}

#[cfg(test)]
mod tests;

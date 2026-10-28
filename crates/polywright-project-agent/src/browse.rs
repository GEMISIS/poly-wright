//! The file browser's side of the service: folders listed, watched while
//! they are open, and files and folders made, renamed and deleted, all
//! fenced to the project ([`polywright_core::project_dir`]).
//!
//! Each open folder is watched on its own, never recursively, through
//! `notify`, so a huge folder nobody opened (`node_modules`, `.git`) costs
//! nothing. What the OS reports settles for [`SETTLE`], then the folders
//! it touched are listed again. (Not through a debouncer that pairs
//! events up: macOS reports a file removed soon after it was made as made
//! and removed, which such a debouncer drops as nothing.) Where the OS
//! gives no notifications, the open folders are listed again every
//! [`POLL_EVERY`]. A folder whose entries changed is sent again; one that
//! didn't change is not, so a burst of writes to a file is no news to the
//! browser.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use notify::{RecommendedWatcher, RecursiveMode, Watcher as _};
use polywright_core::project_dir::{self, Listing, parent, within};
use polywright_core::worker::{BrowseCommand, BrowseEvent, Event, EventSender};

use crate::service::Service;

/// How long what the OS reports settles before the folders are listed
/// again.
pub(crate) const SETTLE: Duration = Duration::from_millis(100);

/// How often the open folders are listed again where the OS gives no
/// notifications.
pub(crate) const POLL_EVERY: Duration = Duration::from_millis(1_000);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the browser's threads share.
pub(crate) struct Shared {
    /// The project root, as the service has it.
    root: PathBuf,
    /// The project root, as the OS names it in notifications.
    real: PathBuf,
    /// The open folders, each with the listing last sent.
    open: Mutex<BTreeMap<String, Listing>>,
    /// Where the news goes.
    events: EventSender,
    /// Cleared when the service closes.
    live: AtomicBool,
}

impl Shared {
    /// List again each open folder of `dirs`, sending those whose entries
    /// changed. A folder that can no longer be listed is sent with why,
    /// and no longer watched.
    fn refresh(&self, dirs: Vec<String>) {
        for dir in dirs
            .into_iter()
            .filter(|_| self.live.load(Ordering::SeqCst))
        {
            let Some(before) = lock(&self.open).get(&dir).cloned() else {
                continue;
            };
            let listing = project_dir::list(&self.root, &dir);
            match &listing {
                Ok(now) if *now == before => continue,
                Ok(now) => lock(&self.open).insert(dir.clone(), now.clone()),
                Err(_) => lock(&self.open).remove(&dir),
            };
            self.events
                .emit(Event::Browse(BrowseEvent::Listed { dir, listing }));
        }
    }

    /// Every open folder.
    fn all(&self) -> Vec<String> {
        lock(&self.open).keys().cloned().collect()
    }
}

/// How the open folders are watched.
enum Watching {
    /// Not yet: nothing has been listed.
    Idle,
    /// Through the OS's notifications.
    Notify(Notifications),
    /// By listing them again every so often.
    Polling,
}

/// What the file browser's side of the service keeps.
pub(crate) struct Browser {
    /// What its threads share.
    shared: Arc<Shared>,
    /// How the open folders are watched.
    watching: Mutex<Watching>,
    /// Poll this often rather than ask the OS, when set before the first
    /// listing (tests do).
    pub(crate) poll: Mutex<Option<Duration>>,
    /// What starts the OS's notifications: [`os_notifications`], but in
    /// tests.
    pub(crate) starter: Mutex<Starter>,
}

/// The OS's notifications.
type Notifications = RecommendedWatcher;

/// What starts the OS's notifications for the browser.
pub(crate) type Starter = fn(Arc<Shared>) -> notify::Result<Notifications>;

/// Where a watcher reports what the OS said: an event's paths, or an
/// error.
pub(crate) type Report = Box<dyn FnMut(notify::Result<notify::Event>) + Send>;

/// Start the OS's notifications, each batch of paths settled for
/// [`SETTLE`] on a thread of its own, which ends with the watcher.
pub(crate) fn os_notifications(shared: Arc<Shared>) -> notify::Result<Notifications> {
    settled(shared, notify::recommended_watcher)
}

/// Start the watcher `make` makes from a [`Report`] whose batches of
/// paths are settled for [`SETTLE`] and then listed again, on a thread of
/// its own that ends when the report goes (with the watcher). Tests make
/// a watcher that is only the report, and report to it themselves.
pub(crate) fn settled<W>(
    shared: Arc<Shared>,
    make: impl FnOnce(Report) -> notify::Result<W>,
) -> notify::Result<W> {
    let (paths, settled) = mpsc::channel();
    // An error the OS reports names no paths: nothing to list again.
    let report: Report = Box::new(move |result: notify::Result<notify::Event>| {
        let _ = paths.send(result.map(|event| event.paths).unwrap_or_default());
    });
    make(report).inspect(|_| {
        std::thread::Builder::new()
            .name("browser-settle".to_owned())
            .spawn(move || settle(&shared, &settled))
            .expect("the OS refused to start the browser's watching thread");
    })
}

/// Each time the OS reports paths, wait for [`SETTLE`], then list again
/// the folders that hold everything reported by then; until the watcher
/// goes.
fn settle(shared: &Shared, reported: &Receiver<Vec<PathBuf>>) {
    while let Ok(mut paths) = reported.recv() {
        std::thread::sleep(SETTLE);
        paths.extend(reported.try_iter().flatten());
        notified(shared, &paths);
    }
}

impl Browser {
    /// The browser of the project at `root`, sending its news to `events`.
    pub(crate) fn new(root: &Path, events: EventSender) -> Self {
        let real = dunce::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        Self {
            shared: Arc::new(Shared {
                root: root.to_path_buf(),
                real,
                open: Mutex::default(),
                events,
                live: AtomicBool::new(true),
            }),
            watching: Mutex::new(Watching::Idle),
            poll: Mutex::new(None),
            starter: Mutex::new(os_notifications),
        }
    }

    /// Watch the open folder `dir`, starting the watch on the first.
    fn watch(&self, dir: &str) {
        let mut watching = lock(&self.watching);
        if matches!(*watching, Watching::Idle) {
            *watching = self.start();
        }
        if let Watching::Notify(watcher) = &mut *watching
            && let Err(error) =
                watcher.watch(&self.shared.real.join(dir), RecursiveMode::NonRecursive)
        {
            tracing::debug!(%error, dir, "a folder can't be watched");
        }
    }

    /// Start watching: by polling when asked to, by the OS's notifications
    /// otherwise, or by polling where they can't start.
    fn start(&self) -> Watching {
        let starter = *lock(&self.starter);
        let every = match *lock(&self.poll) {
            Some(every) => every,
            None => match starter(Arc::clone(&self.shared)) {
                Ok(watcher) => return Watching::Notify(watcher),
                Err(error) => {
                    tracing::info!(%error, "no file notifications here; the browser polls");
                    POLL_EVERY
                }
            },
        };
        let shared = Arc::clone(&self.shared);
        let poll = move || {
            while shared.live.load(Ordering::SeqCst) {
                std::thread::sleep(every);
                shared.refresh(shared.all());
            }
        };
        std::thread::Builder::new()
            .name("browser-poll".to_owned())
            .spawn(poll)
            .expect("the OS refused to start the browser's polling thread");
        Watching::Polling
    }

    /// Stop watching `dirs`.
    fn unwatch(&self, dirs: &[String]) {
        let mut open = lock(&self.shared.open);
        let mut watching = lock(&self.watching);
        for dir in dirs {
            open.remove(dir);
            if let Watching::Notify(watcher) = &mut *watching {
                let _ = watcher.unwatch(&self.shared.real.join(dir));
            }
        }
    }

    /// The open folders at `path` or inside it.
    fn open_within(&self, path: &str) -> Vec<String> {
        let open = lock(&self.shared.open);
        open.keys()
            .filter(|dir| within(dir, path))
            .cloned()
            .collect()
    }

    /// Stop watching for good: the service is closing.
    pub(crate) fn stop(&self) {
        self.shared.live.store(false, Ordering::SeqCst);
        *lock(&self.watching) = Watching::Idle;
    }
}

/// What the OS reported: list again the folders that hold the paths, and
/// the paths that are folders themselves.
fn notified(shared: &Shared, paths: &[PathBuf]) {
    let mut dirs = BTreeSet::new();
    for path in paths {
        let Some(at) = relative(&shared.real, path) else {
            continue;
        };
        dirs.insert(parent(&at).to_owned());
        dirs.insert(at);
    }
    shared.refresh(dirs.into_iter().collect());
}

/// `path` relative to `root`, `/`-separated (`""` for the root); `None`
/// outside it.
fn relative(root: &Path, path: &Path) -> Option<String> {
    let rest = path.strip_prefix(root).ok()?;
    Some(rest.to_string_lossy().replace('\\', "/"))
}

impl Service {
    /// A request from the file browser.
    pub(crate) fn browse(&self, command: BrowseCommand) {
        let browser = &self.browser;
        let root = &self.project.root;
        let path = command.path().to_owned();
        let done = match command {
            BrowseCommand::List(dir) => {
                let listing = project_dir::list(root, &dir);
                if let Ok(listing) = &listing {
                    lock(&browser.shared.open).insert(dir.clone(), listing.clone());
                    browser.watch(&dir);
                }
                self.emit(Event::Browse(BrowseEvent::Listed { dir, listing }));
                return;
            }
            BrowseCommand::Forget(dir) => return browser.unwatch(&[dir]),
            BrowseCommand::Create { path, folder } => {
                project_dir::create(root, &path, folder).map(|()| {
                    (
                        vec![parent(&path).to_owned()],
                        BrowseEvent::Created { path, folder },
                    )
                })
            }
            BrowseCommand::Rename { from, to } => project_dir::rename(root, &from, &to).map(|()| {
                browser.unwatch(&browser.open_within(&from));
                let dirs = vec![parent(&from).to_owned(), parent(&to).to_owned()];
                (dirs, BrowseEvent::Renamed { from, to })
            }),
            BrowseCommand::Delete(path) => project_dir::delete(root, &path).map(|()| {
                browser.unwatch(&browser.open_within(&path));
                (vec![parent(&path).to_owned()], BrowseEvent::Deleted(path))
            }),
        };
        match done {
            Ok((dirs, event)) => {
                self.emit(Event::Browse(event));
                browser.shared.refresh(dirs);
            }
            Err(message) => self.emit(Event::Browse(BrowseEvent::Refused { path, message })),
        }
    }
}

#[cfg(test)]
mod tests;

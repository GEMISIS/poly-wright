//! The hub: runs each view's [`Session`] on its own threads, so the
//! embedder (a UI thread) only ever posts and polls.
//!
//! Each [`View`] has three kinds of thread, all from the injected
//! [`Spawner`]:
//!
//! - an **accept** thread, which takes one connection at a time and refuses
//!   others with `busy` while one is live;
//! - a **driver** thread, which owns the session, applies the embedder's
//!   posts, the app's bytes and the timers, writes to the app and sends
//!   [`Event`]s;
//! - a **reader** thread per connection, which reads the socket and hands
//!   the bytes over, one chunk at a time.
//!
//! Dropping the view (or [`View::close`]) says `bye`, stops the threads and
//! removes the view's private folder.

mod driver;

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, unbounded};

use crate::event::Event;
use crate::frames::{Backend, FileStore, FrameBoard, FramesDir};
use crate::model::{Hidden, PortData, Ports, Size, Timing};
use crate::seams::{Clock, OsRng, Rng, Spawner, SystemClock, ThreadSpawner, mint_id, mint_token};
use crate::session::{Input, Session, SessionConfig};
use crate::transport::{PlatformTransport, Transport};
use crate::{ENV_SIZE, ENV_TOKEN, ENV_VIEW};
use driver::{Driver, Msg};

/// The hub's settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubConfig {
    /// Where views' private folders go: the per-user temp folder.
    pub base_dir: PathBuf,
    /// The host's profile preference, best first.
    pub profiles: Vec<String>,
}

impl Default for HubConfig {
    fn default() -> Self {
        Self {
            base_dir: std::env::temp_dir(),
            profiles: vec!["file".to_owned()],
        }
    }
}

/// One view's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewConfig {
    /// The initial size.
    pub size: Size,
    /// Slots per generation: 2 or 3.
    pub slots: u32,
    /// What happens while hidden.
    pub hidden: Hidden,
    /// The declared data ports.
    pub ports: Ports,
    /// The timers.
    pub timing: Timing,
    /// The most frames a second the app is paced to; `None` for as many
    /// as the UI draws.
    pub max_fps: Option<u32>,
}

impl ViewConfig {
    /// A view of `size`, triple-buffered, throttled while hidden, with no
    /// ports, the protocol's timers and no frame rate cap.
    pub fn new(size: Size) -> Self {
        Self {
            size,
            slots: 3,
            hidden: Hidden::Throttle,
            ports: Ports::default(),
            timing: Timing::default(),
            max_fps: None,
        }
    }
}

/// The hub's seams.
#[derive(Clone)]
pub struct Seams {
    /// Starts the threads.
    pub spawner: Arc<dyn Spawner>,
    /// The time.
    pub clock: Arc<dyn Clock>,
    /// Tokens and ids.
    pub rng: Arc<dyn Rng>,
    /// Listeners.
    pub transport: Arc<dyn Transport>,
}

impl Default for Seams {
    fn default() -> Self {
        Self {
            spawner: Arc::new(ThreadSpawner),
            clock: Arc::new(SystemClock),
            rng: Arc::new(OsRng),
            transport: Arc::new(PlatformTransport),
        }
    }
}

/// Opens views.
#[derive(Clone)]
pub struct Hub {
    /// The settings.
    config: HubConfig,
    /// The seams.
    seams: Seams,
}

impl Hub {
    /// A hub on `seams`.
    pub fn new(config: HubConfig, seams: Seams) -> Self {
        Self { config, seams }
    }

    /// Open a view: its folder, its listener, its token and its threads.
    /// Does file I/O, so call it off the UI thread; everything on the
    /// [`View`] it returns is non-blocking.
    pub fn open(&self, view: ViewConfig, backends: Vec<Box<dyn Backend>>) -> io::Result<View> {
        let rng = self.seams.rng.as_ref();
        let dir = FramesDir::create(&self.config.base_dir, rng)?;
        let listener: Arc<dyn crate::transport::Listener> =
            self.seams.transport.listen(dir.path())?.into();
        let token = mint_token(rng)?;
        let surface = format!("s_{}", mint_id(rng)?);
        let board = Arc::new(FrameBoard::new());
        let config = SessionConfig {
            token: token.clone(),
            size: view.size,
            slots: view.slots,
            hidden: view.hidden,
            profiles: self.config.profiles.clone(),
            ports: view.ports,
            timing: view.timing,
            max_fps: view.max_fps,
        };
        let size = view.size.clamped();
        let store = Box::new(FileStore::new(dir, Arc::clone(&board)));
        let session = Session::new(config, surface.clone(), store, backends);
        let (tx, rx) = unbounded();
        let (events_tx, events) = unbounded();
        let active = Arc::new(AtomicBool::new(false));
        let closed = Arc::new(AtomicBool::new(false));
        let env = vec![
            (ENV_VIEW.to_owned(), listener.address()),
            (ENV_TOKEN.to_owned(), token),
            (ENV_SIZE.to_owned(), size.to_string()),
        ];
        let driver = Driver {
            session,
            rx,
            tx: tx.clone(),
            events: events_tx,
            clock: Arc::clone(&self.seams.clock),
            spawner: Arc::clone(&self.seams.spawner),
            writer: None,
            credits: None,
            conn: 0,
            active: Arc::clone(&active),
            closed: Arc::clone(&closed),
            listener: Arc::clone(&listener),
        };
        self.seams
            .spawner
            .spawn("pipeui-view", Box::new(move || driver.run()))?;
        let accept_tx = tx.clone();
        let accepted = self.seams.spawner.spawn(
            "pipeui-view-accept",
            Box::new(move || driver::accept_loop(listener.as_ref(), &accept_tx, &active, &closed)),
        );
        let view = View {
            surface,
            env,
            tx,
            events,
            board,
        };
        accepted.map(|()| view)
    }
}

/// A live view. Nothing here blocks except [`View::wait_event`].
pub struct View {
    /// The view's id.
    surface: String,
    /// The app's launch environment.
    env: Vec<(String, String)>,
    /// To the driver.
    tx: Sender<Msg>,
    /// From the driver.
    events: Receiver<Event>,
    /// The latest frame.
    board: Arc<FrameBoard>,
}

impl View {
    /// The view's 128-bit id, as its descriptors carry it.
    pub fn surface(&self) -> &str {
        &self.surface
    }

    /// The variables to launch the app with: `PIPEUI_VIEW`,
    /// `PIPEUI_VIEW_TOKEN` and `PIPEUI_VIEW_SIZE`.
    pub fn env(&self) -> &[(String, String)] {
        &self.env
    }

    /// One host frame's input. Pass a frame's input in one call: pointer
    /// moves are coalesced within it.
    pub fn post_input(&self, batch: Vec<Input>) {
        self.post(Msg::Input(batch));
    }

    /// A value for in port `name`.
    pub fn post_port(&self, name: &str, data: PortData) {
        self.post(Msg::Port(name.to_owned(), data));
    }

    /// The size the view offers.
    pub fn post_resize(&self, size: Size) {
        self.post(Msg::Resize(size));
    }

    /// The view was shown or hidden.
    pub fn post_visible(&self, visible: bool) {
        self.post(Msg::Visible(visible));
    }

    /// Frame `seq` is on screen.
    pub fn post_presented(&self, seq: u64) {
        self.post(Msg::Presented(seq));
    }

    /// Every event waiting, without blocking.
    pub fn poll_events(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }

    /// The next event, waiting up to `timeout`. Blocks: not for a UI
    /// thread.
    pub fn wait_event(&self, timeout: Duration) -> Option<Event> {
        self.events.recv_timeout(timeout).ok()
    }

    /// The latest frame's pixels, for the `file` profile.
    pub fn board(&self) -> &FrameBoard {
        &self.board
    }

    /// Say `bye` and stop. Dropping the view does the same.
    pub fn close(&self) {
        self.post(Msg::Shutdown);
    }

    /// Send `msg` to the driver. If the driver has stopped there is no one
    /// to tell, so the message is dropped.
    fn post(&self, msg: Msg) {
        let _ = self.tx.send(msg);
    }
}

impl Drop for View {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests;

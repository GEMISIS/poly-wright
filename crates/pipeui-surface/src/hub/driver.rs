//! A view's threads: the driver loop around its [`Session`], the accept
//! loop, and a reader loop per connection.

use std::io::{self, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, bounded};

use crate::codec::encode;
use crate::event::{ErrorCode, Event, Problem};
use crate::frames::Handle;
use crate::model::{PortData, Size};
use crate::proto::{HostMsg, RefuseCode};
use crate::seams::{Clock, Spawner};
use crate::session::{Input, Session};
use crate::transport::{Conn, Listener, Writer};

/// The longest the driver sleeps without checking the clock, so a fake
/// clock's jumps are noticed too.
const MAX_IDLE: Duration = Duration::from_millis(100);

/// How much a reader reads at a time.
const CHUNK: usize = 64 * 1024;

/// What the driver is told.
pub(crate) enum Msg {
    /// The accept thread took a connection.
    Connected(Box<dyn Conn>),
    /// Bytes from connection `id`.
    Bytes(u64, Vec<u8>),
    /// Connection `id` closed.
    Eof(u64),
    /// The accept thread refused a second connection.
    Busy,
    /// One host frame's input.
    Input(Vec<Input>),
    /// A value for an in port.
    Port(String, PortData),
    /// A new size.
    Resize(Size),
    /// Shown or hidden.
    Visible(bool),
    /// A frame is on screen.
    Presented(u64),
    /// Close the view.
    Shutdown,
}

/// The driver thread's state.
pub(crate) struct Driver {
    /// The session.
    pub(crate) session: Session,
    /// Messages in.
    pub(crate) rx: Receiver<Msg>,
    /// For reader threads.
    pub(crate) tx: Sender<Msg>,
    /// Events out.
    pub(crate) events: Sender<Event>,
    /// The time.
    pub(crate) clock: Arc<dyn Clock>,
    /// For reader threads.
    pub(crate) spawner: Arc<dyn Spawner>,
    /// The connection's writing half.
    pub(crate) writer: Option<Box<dyn Writer>>,
    /// Lets the connection's reader read its next chunk.
    pub(crate) credits: Option<Sender<()>>,
    /// The connection's number.
    pub(crate) conn: u64,
    /// Whether a connection is live, shared with the accept thread.
    pub(crate) active: Arc<AtomicBool>,
    /// Whether the view closed, shared with the accept thread.
    pub(crate) closed: Arc<AtomicBool>,
    /// The listener, to wake its accept thread when the view closes.
    pub(crate) listener: Arc<dyn Listener>,
}

impl Driver {
    /// Run until the view closes, then stop the accept thread. The
    /// session, and with it the view's folder, is dropped on return.
    pub(crate) fn run(mut self) {
        self.flush();
        loop {
            let now = self.clock.now();
            let wait = self
                .session
                .deadline()
                .map_or(MAX_IDLE, |due| due.saturating_duration_since(now))
                .min(MAX_IDLE);
            let msg = match self.rx.recv_timeout(wait) {
                Ok(msg) => Some(msg),
                Err(error) => error.is_disconnected().then_some(Msg::Shutdown),
            };
            let stop = msg.is_some_and(|msg| self.handle(msg));
            self.session.tick(self.clock.now());
            self.flush();
            if stop {
                break;
            }
        }
        self.closed.store(true, Ordering::SeqCst);
        self.listener.wake();
    }

    /// Apply one message; `true` when the view closed.
    fn handle(&mut self, msg: Msg) -> bool {
        let now = self.clock.now();
        match msg {
            Msg::Connected(conn) => self.connected(conn),
            Msg::Bytes(id, bytes) if id == self.conn => {
                self.session.receive(&bytes, now);
                // A reader whose connection just ended gets no more
                // credit, so it stops.
                let connected = self.session.connected();
                let _ = self
                    .credits
                    .as_ref()
                    .filter(|_| connected)
                    .map(|credits| credits.try_send(()));
            }
            Msg::Eof(id) if id == self.conn => self.session.disconnected(now),
            Msg::Bytes(..) | Msg::Eof(_) => {}
            Msg::Busy => {
                let _ = self.events.send(Event::Error(Problem::new(
                    ErrorCode::Busy,
                    "a second connection was refused while one is live",
                    "connect once per launch; reconnect only after the first connection closed",
                )));
            }
            Msg::Input(batch) => self.session.input(batch),
            Msg::Port(name, data) => self.session.port(&name, data),
            Msg::Resize(size) => self.session.resize(size, now),
            Msg::Visible(visible) => self.session.set_visible(visible, now),
            Msg::Presented(seq) => self.session.presented(seq, now),
            Msg::Shutdown => {
                self.session.end();
                return true;
            }
        }
        false
    }

    /// Start a new connection's session and reader.
    fn connected(&mut self, conn: Box<dyn Conn>) {
        self.drop_conn();
        self.session.connect(self.clock.now());
        self.conn += 1;
        let (reader, writer) = match conn.split() {
            Ok(halves) => halves,
            Err(error) => return self.session.write_failed(&error.to_string()),
        };
        let (credits, wait) = bounded(1);
        let (id, tx) = (self.conn, self.tx.clone());
        let started = self.spawner.spawn(
            "pipeui-view-reader",
            Box::new(move || read_loop(reader, id, &tx, &wait)),
        );
        match started {
            Ok(()) => {
                self.writer = Some(writer);
                self.credits = Some(credits);
            }
            Err(error) => self.session.write_failed(&error.to_string()),
        }
    }

    /// Close the connection's halves.
    fn drop_conn(&mut self) {
        if let Some(mut writer) = self.writer.take() {
            writer.shutdown();
        }
        self.credits = None;
    }

    /// Write the session's output, close the connection if it asks, and
    /// pass its events on.
    fn flush(&mut self) {
        let (bytes, handles) = self.session.take_output_with_handles();
        if let Some(writer) = self.writer.as_mut().filter(|_| !bytes.is_empty())
            && let Err(error) = write_out(writer.as_mut(), &bytes, handles)
        {
            self.session.write_failed(&error.to_string());
        }
        if self.session.take_close() {
            self.drop_conn();
            self.active.store(false, Ordering::SeqCst);
        }
        for event in self.session.take_events() {
            let _ = self.events.send(event);
        }
    }
}

/// Write `bytes`, sending each set of `handles` with the first byte of the
/// line at its offset, then flush.
pub(crate) fn write_out(
    writer: &mut dyn Writer,
    bytes: &[u8],
    handles: Vec<(usize, Vec<Handle>)>,
) -> io::Result<()> {
    let mut at = 0;
    for (offset, handles) in handles {
        writer.write_all(bytes.get(at..offset).unwrap_or_default())?;
        writer.write_with_handles(bytes.get(offset..=offset).unwrap_or_default(), handles)?;
        at = offset + 1;
    }
    writer.write_all(bytes.get(at..).unwrap_or_default())?;
    writer.flush()
}

/// Read connection `id` until it closes, one chunk per credit.
pub(crate) fn read_loop(
    mut reader: Box<dyn Read + Send>,
    id: u64,
    tx: &Sender<Msg>,
    credits: &Receiver<()>,
) {
    let mut buf = vec![0; CHUNK];
    loop {
        let read = reader.read(&mut buf).unwrap_or(0);
        if read == 0 {
            let _ = tx.send(Msg::Eof(id));
            return;
        }
        let chunk = buf.get(..read).unwrap_or_default().to_vec();
        if tx.send(Msg::Bytes(id, chunk)).is_err() || credits.recv().is_err() {
            return;
        }
    }
}

/// Accept connections until the view closes: one live at a time, the
/// rest refused with `busy`.
pub(crate) fn accept_loop(
    listener: &dyn Listener,
    tx: &Sender<Msg>,
    active: &AtomicBool,
    closed: &AtomicBool,
) {
    loop {
        let accepted = listener.accept();
        if closed.load(Ordering::SeqCst) {
            return;
        }
        let Ok(conn) = accepted else {
            return;
        };
        if active.swap(true, Ordering::SeqCst) {
            refuse_busy(conn);
            let _ = tx.send(Msg::Busy);
        } else {
            let _ = tx.send(Msg::Connected(conn));
        }
    }
}

/// Tell a second connection `busy` and close it.
fn refuse_busy(conn: Box<dyn Conn>) {
    let _ = conn.split().map(|(_, mut writer)| {
        let _ = writer.write_all(&encode(&HostMsg::Refuse {
            code: RefuseCode::Busy,
            message: "another connection is already live for this view".to_owned(),
        }));
        writer.shutdown();
    });
}

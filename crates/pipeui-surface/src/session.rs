//! The host's session state machine, sans-IO and deterministic: bytes and
//! the embedder's calls go in with the time, and bytes for the app and
//! [`Event`]s for the embedder come out. A session spans one view's run;
//! the app may connect, drop and connect again, one connection at a time.
//!
//! The driver (the [`crate::Hub`], or a test) calls [`Session::connect`]
//! for each accepted connection, feeds it [`Session::receive`] and
//! [`Session::disconnected`], calls [`Session::tick`] by
//! [`Session::deadline`], writes [`Session::take_output`] to the app,
//! closes the connection when [`Session::take_close`] says so, and hands
//! [`Session::take_events`] to the embedder.

mod input;
mod live;
mod ports;
mod timers;

use std::time::{Duration, Instant};

pub use input::{Arrived, Input};
pub use live::MAX_DAMAGE;

use crate::codec::{LineDecoder, MAX_LINE, MAX_LONG_LINE, TooLong, decode};
use crate::event::{Descriptor, EndReason, ErrorCode, Event, Status};
use crate::frames::{Backend, FrameStore, Handle};
use crate::model::{Hidden, PortData, PortKind, Ports, Size, Timing};
use crate::proto::{AppMsg, ByeReason, Format, Hello, HostMsg, RefuseCode, VERSION};
use crate::seams::constant_time_eq;
use live::{Ctx, Fatal, Live, Outbox};
use timers::{Debounce, Rate, Throttle};

/// The most messages an app may send in a second.
pub const MAX_MESSAGES_PER_SECOND: u32 = 2000;

/// The longest title kept, in characters.
const MAX_TITLE: usize = 200;

/// The longest log line kept, in characters.
const MAX_LOG: usize = 4096;

/// A session's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionConfig {
    /// The token the app must send in `hello`.
    pub token: String,
    /// The initial size.
    pub size: Size,
    /// Slots per generation: 2 or 3.
    pub slots: u32,
    /// What happens while the view is hidden.
    pub hidden: Hidden,
    /// The host's profile preference, best first. `file` is always
    /// possible; any other entry needs a matching [`Backend`] and the app's
    /// offer.
    pub profiles: Vec<String>,
    /// The declared data ports.
    pub ports: Ports,
    /// The timers.
    pub timing: Timing,
    /// The most frames a second: each `shown` is withheld until a
    /// `1 / max_fps` gap has passed since the last, so an app that renders
    /// on `shown` is paced to it. `None` (or 0) for no cap.
    pub max_fps: Option<u32>,
}

impl SessionConfig {
    /// Settings with `token` and `size`, triple-buffered, throttled while
    /// hidden, `file` only, no ports, the protocol's timers and no frame
    /// rate cap.
    pub fn new(token: impl Into<String>, size: Size) -> Self {
        Self {
            token: token.into(),
            size,
            slots: 3,
            hidden: Hidden::Throttle,
            profiles: vec!["file".to_owned()],
            ports: Ports::default(),
            timing: Timing::default(),
            max_fps: None,
        }
    }

    /// The least time between two `shown`s, when the rate is capped.
    fn pace(&self) -> Option<Duration> {
        let fps = self.max_fps.filter(|fps| *fps > 0)?;
        Some(Duration::from_secs(1) / fps)
    }
}

/// Where a connection is.
#[derive(Debug)]
enum Phase {
    /// Waiting for `hello` until the deadline.
    Hello(Instant),
    /// After `welcome`.
    Live(Box<Live>),
}

/// One connection.
#[derive(Debug)]
struct Link {
    /// Splits the app's bytes into lines.
    decoder: LineDecoder,
    /// Counts the app's messages.
    rate: Rate,
    /// Where it is.
    phase: Phase,
}

/// One view's session. See the [module docs](self).
pub struct Session {
    /// The settings.
    config: SessionConfig,
    /// The view's id.
    surface: String,
    /// The `file` profile's store.
    store: Box<dyn FrameStore>,
    /// The embedder's GPU backends.
    backends: Vec<Box<dyn Backend>>,
    /// The size the next generation gets.
    size: Size,
    /// Whether the view is visible.
    visible: bool,
    /// Whether the view has keyboard focus.
    focused: bool,
    /// The latest value of each value port, replayed after `welcome`.
    values: Vec<(String, PortData)>,
    /// The last generation used.
    generation: u64,
    /// The current connection.
    link: Option<Link>,
    /// The resize debounce.
    resize: Debounce,
    /// What goes out.
    out: Outbox,
    /// Whether the driver should close the connection.
    close: bool,
    /// Whether the view itself closed.
    ended: bool,
    /// The last descriptor reported.
    descriptor: Descriptor,
    /// The last title reported.
    title: String,
}

impl Session {
    /// A session for the view `surface`, waiting for a connection.
    pub fn new(
        config: SessionConfig,
        surface: impl Into<String>,
        store: Box<dyn FrameStore>,
        backends: Vec<Box<dyn Backend>>,
    ) -> Self {
        let mut config = config;
        config.slots = config.slots.clamp(2, 3);
        let size = config.size.clamped();
        let descriptor = Descriptor {
            surface: surface.into(),
            status: Status::Waiting,
            profile: String::new(),
            format: None,
            width: size.width,
            height: size.height,
            scale: size.scale,
            generation: 0,
        };
        let mut session = Self {
            resize: Debounce::new(config.timing.resize),
            surface: descriptor.surface.clone(),
            config,
            store,
            backends,
            size,
            visible: true,
            focused: false,
            values: Vec::new(),
            generation: 0,
            link: None,
            out: Outbox::default(),
            close: false,
            ended: false,
            descriptor: descriptor.clone(),
            title: String::new(),
        };
        session.out.events.push(Event::Descriptor(descriptor));
        session
    }

    /// The view's id.
    pub fn surface(&self) -> &str {
        &self.surface
    }

    /// The current descriptor.
    pub fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }

    /// Whether a connection is open.
    pub fn connected(&self) -> bool {
        self.link.is_some()
    }

    /// A connection was accepted. Any earlier one ends first.
    pub fn connect(&mut self, now: Instant) {
        self.end_link(EndReason::Disconnected);
        self.close = false;
        self.link = Some(Link {
            decoder: LineDecoder::new(MAX_LONG_LINE),
            rate: Rate::new(now),
            phase: Phase::Hello(now + self.config.timing.hello),
        });
    }

    /// Bytes arrived from the app.
    pub fn receive(&mut self, bytes: &[u8], now: Instant) {
        if let Some(link) = &mut self.link {
            link.decoder.push(bytes);
        }
        while let Some(line) = self.next_line(now) {
            self.line(&line, now);
            self.sync();
        }
        self.sync();
    }

    /// The next line to handle, after the rate and length checks.
    fn next_line(&mut self, now: Instant) -> Option<Vec<u8>> {
        let link = self.link.as_mut()?;
        let line = match link.decoder.next_line() {
            Ok(line) => line?,
            Err(TooLong { len }) => {
                self.breach(format!(
                    "a line reached {len} bytes without its newline; the limit is {MAX_LONG_LINE}"
                ));
                return None;
            }
        };
        if link.rate.hit(now, MAX_MESSAGES_PER_SECOND) {
            self.breach(format!(
                "the app sent more than {MAX_MESSAGES_PER_SECOND} messages in a second"
            ));
            return None;
        }
        Some(line)
    }

    /// The app's connection closed.
    pub fn disconnected(&mut self, _now: Instant) {
        let partial = self
            .link
            .as_ref()
            .is_some_and(|link| link.decoder.has_partial());
        if partial {
            self.out.problem(
                ErrorCode::BadMessage,
                "the connection closed in the middle of a message".to_owned(),
                "end every message with \\n, and flush before closing",
            );
        }
        self.end_link(EndReason::Disconnected);
        self.sync();
    }

    /// Writing to the app failed: the connection is unusable.
    pub fn write_failed(&mut self, error: &str) {
        if self.link.is_some() {
            self.out.problem(
                ErrorCode::Io,
                format!("the host could not write to the app: {error}"),
                "keep reading the socket: the host's messages must not pile up",
            );
        }
        self.end_link(EndReason::Io);
        self.sync();
    }

    /// Time passed: fire whatever is due.
    pub fn tick(&mut self, now: Instant) {
        let late = matches!(self.link, Some(Link { phase: Phase::Hello(deadline), .. }) if deadline <= now);
        if late {
            let timeout = self.config.timing.hello.as_millis();
            self.refuse(
                RefuseCode::BadHello,
                ErrorCode::HelloTimeout,
                format!("no hello arrived within {timeout} ms of connecting"),
                "send hello as the first line, right after connecting",
            );
        }
        if let Some(size) = self.resize.poll(now) {
            self.apply_size(size);
        }
        let (visible, stall) = (self.visible, self.config.timing.stall);
        if let Some(live) = self.live() {
            live.check_stall(now, visible, stall);
            let due = live.emits.poll(now);
            let shown = live.paced(now, visible);
            self.out.events.extend(due.into_iter().map(emit_event));
            if let Some(seq) = shown {
                self.out.send(&HostMsg::Shown { seq });
            }
        }
        self.sync();
    }

    /// When [`Session::tick`] next has something to do.
    pub fn deadline(&self) -> Option<Instant> {
        let (visible, stall) = (self.visible, self.config.timing.stall);
        let link = match self.link.as_ref().map(|link| &link.phase) {
            Some(Phase::Hello(deadline)) => Some(*deadline),
            Some(Phase::Live(live)) => [
                live.stall_deadline(visible, stall),
                live.emits.deadline(),
                live.pace_deadline(visible),
            ]
            .into_iter()
            .flatten()
            .min(),
            None => None,
        };
        [link, self.resize.deadline()].into_iter().flatten().min()
    }

    /// The embedder's input for one host frame.
    pub fn input(&mut self, batch: Vec<Input>) {
        let live = self.live().is_some();
        for input in input::coalesce(batch) {
            let message = input::wire(input, &mut self.focused);
            self.out.bytes.extend(
                message
                    .filter(|_| live)
                    .map(|message| crate::codec::encode(&message))
                    .unwrap_or_default(),
            );
        }
    }

    /// A value for in port `name`.
    pub fn port(&mut self, name: &str, data: PortData) {
        let kind = match ports::check_post(&self.config.ports, name, &data) {
            Ok(kind) => kind,
            Err(problem) => return self.out.events.push(Event::Error(problem)),
        };
        let mime = self
            .config
            .ports
            .inputs
            .iter()
            .find(|port| port.name == name)
            .map(|port| port.mime.clone())
            .unwrap_or_default();
        if self.live().is_some() {
            self.out
                .send(&HostMsg::Port(ports::wire(name, &mime, &data)));
        }
        if kind == PortKind::Value {
            self.values.retain(|(port, _)| port != name);
            self.values.push((name.to_owned(), data));
        }
    }

    /// The view's new size, debounced.
    pub fn resize(&mut self, size: Size, now: Instant) {
        if let Some(size) = self.resize.request(size.clamped(), now) {
            self.apply_size(size);
        }
        self.sync();
    }

    /// Apply a size now: a new generation when it changed and the app is
    /// live.
    fn apply_size(&mut self, size: Size) {
        if size == self.size {
            return;
        }
        self.size = size;
        let result = self
            .parts()
            .map_or(Ok(()), |(live, mut ctx)| live.resize(size, &mut ctx));
        self.fatal(result);
    }

    /// The view was shown or hidden.
    pub fn set_visible(&mut self, visible: bool, now: Instant) {
        if visible == self.visible {
            return;
        }
        self.visible = visible;
        if self.live().is_some() && self.config.hidden == Hidden::Pause {
            self.out.send(&HostMsg::Visible { visible });
        }
        if visible {
            let result = self
                .parts()
                .map_or(Ok(()), |(live, mut ctx)| live.shown_again(now, &mut ctx));
            self.fatal(result);
        }
        self.sync();
    }

    /// The embedder drew frame `seq` on screen at `now`.
    pub fn presented(&mut self, seq: u64, now: Instant) {
        let visible = self.visible;
        let Self { link, out, .. } = self;
        if let Some(Link {
            phase: Phase::Live(live),
            ..
        }) = link
        {
            live.presented(seq, visible, now, out);
        }
    }

    /// The host closes the connection with `bye`.
    pub fn close(&mut self, reason: ByeReason) {
        if self.live().is_some() {
            self.out.send(&HostMsg::Bye { reason });
        }
        self.end_link(EndReason::Closed);
        self.sync();
    }

    /// The view closed for good: `bye`, then the descriptor's `ended`.
    pub fn end(&mut self) {
        self.close(ByeReason::Closed);
        self.ended = true;
        self.sync();
    }

    /// Bytes to write to the app. Handles waiting to go with them are
    /// dropped: a driver that sends handles takes
    /// [`Session::take_output_with_handles`] instead.
    pub fn take_output(&mut self) -> Vec<u8> {
        self.take_output_with_handles().0
    }

    /// Bytes to write to the app, and the handles to send with them: each
    /// goes with the line that starts at its offset into the bytes.
    pub fn take_output_with_handles(&mut self) -> (Vec<u8>, Vec<(usize, Vec<Handle>)>) {
        (
            std::mem::take(&mut self.out.bytes),
            std::mem::take(&mut self.out.handles),
        )
    }

    /// Events for the embedder.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.out.events)
    }

    /// Whether the driver should close the connection, after writing the
    /// output. Reading it clears it.
    pub fn take_close(&mut self) -> bool {
        std::mem::take(&mut self.close)
    }

    /// The live connection's state.
    fn live(&mut self) -> Option<&mut Live> {
        match &mut self.link {
            Some(Link {
                phase: Phase::Live(live),
                ..
            }) => Some(live),
            _ => None,
        }
    }

    /// The live connection's state and its context, if there is one.
    fn parts(&mut self) -> Option<(&mut Live, Ctx<'_>)> {
        let Self {
            link,
            out,
            store,
            backends,
            generation,
            ..
        } = self;
        let Some(Link {
            phase: Phase::Live(live),
            ..
        }) = link
        else {
            return None;
        };
        let ctx = Ctx {
            out,
            store: store.as_mut(),
            backends: backends.as_mut_slice(),
            generation,
        };
        Some((live, ctx))
    }

    /// End the connection if `result` says so.
    fn fatal(&mut self, result: Result<(), Fatal>) {
        if let Err(fatal) = result {
            self.out.send(&HostMsg::Bye { reason: fatal.bye });
            self.end_link(fatal.reason);
        }
    }

    /// Handle one line from the app.
    fn line(&mut self, bytes: &[u8], now: Instant) {
        let hello = matches!(
            self.link,
            Some(Link {
                phase: Phase::Hello(_),
                ..
            })
        );
        let message: AppMsg = match decode(bytes) {
            Ok(message) => message,
            Err(error) if hello => {
                return self.refuse(
                    RefuseCode::BadHello,
                    ErrorCode::BadHello,
                    format!("the first line is not a hello: {error}"),
                    "send {\"t\":\"hello\",\"v\":1,\"token\":\"…\",\"formats\":[\"bgra8\"]} as the first line",
                );
            }
            Err(error) => {
                return self.out.problem(
                    ErrorCode::BadMessage,
                    format!("{error}; it was dropped"),
                    "send one JSON object per line, with a \"t\" field, as the protocol text shows",
                );
            }
        };
        if bytes.len() > MAX_LINE && !matches!(message, AppMsg::Emit(_)) {
            let kind = message.kind();
            return self.breach(format!(
                "a {kind} line of {} bytes; only emit lines may pass {MAX_LINE}",
                bytes.len()
            ));
        }
        match message {
            AppMsg::Hello(hello_msg) if hello => self.hello(hello_msg, now),
            other if hello => self.refuse(
                RefuseCode::BadHello,
                ErrorCode::BadHello,
                format!("the first message must be hello, not {}", other.kind()),
                "send hello as the first line, right after connecting",
            ),
            message => self.message(message, now),
        }
    }

    /// Handle a message after `welcome`.
    fn message(&mut self, message: AppMsg, now: Instant) {
        match message {
            AppMsg::Frame(frame) => {
                let visible = self.visible;
                let result = self.parts().map_or(Ok(()), |(live, mut ctx)| {
                    live.frame(frame, now, visible, &mut ctx)
                });
                self.fatal(result);
            }
            AppMsg::Emit(msg) => match ports::check_emit(&self.config.ports, msg) {
                Ok(emit) => {
                    let ready = self.live().and_then(|live| live.emits.offer(emit, now));
                    self.out.events.extend(ready.map(emit_event));
                }
                Err(problem) => self.out.events.push(Event::Error(problem)),
            },
            AppMsg::Title { text } => {
                let text = sanitize(&text, MAX_TITLE);
                if text != self.title {
                    self.title.clone_from(&text);
                    self.out.events.push(Event::Title(text));
                }
            }
            AppMsg::Cursor { shape } => self.out.events.push(Event::Cursor(shape)),
            AppMsg::Log { level, text } => self.out.events.push(Event::Log {
                level,
                text: sanitize(&text, MAX_LOG),
            }),
            AppMsg::Bye {} => self.end_link(EndReason::AppBye),
            AppMsg::Hello(_) => self.out.problem(
                ErrorCode::BadMessage,
                "a second hello on a live connection; it was dropped".to_owned(),
                "send hello once per connection",
            ),
            AppMsg::Unknown => {}
        }
    }

    /// Check a `hello` and answer `welcome` or `refuse`.
    fn hello(&mut self, hello: Hello, now: Instant) {
        if !constant_time_eq(&hello.token, &self.config.token) {
            return self.refuse(
                RefuseCode::BadToken,
                ErrorCode::BadToken,
                "the hello's token doesn't match PIPEUI_VIEW_TOKEN".to_owned(),
                "send the PIPEUI_VIEW_TOKEN environment variable's value, unchanged, as token",
            );
        }
        if hello.v != VERSION {
            return self.refuse(
                RefuseCode::Version,
                ErrorCode::Version,
                format!(
                    "the app speaks protocol v{}, this host speaks v{VERSION}",
                    hello.v
                ),
                "send \"v\":1 and follow the v1 protocol text",
            );
        }
        let Some(format) = hello.formats.iter().find_map(|name| Format::parse(name)) else {
            return self.refuse(
                RefuseCode::BadHello,
                ErrorCode::BadHello,
                format!(
                    "none of the hello's formats {:?} is supported",
                    hello.formats
                ),
                "offer bgra8 or rgba8 in formats",
            );
        };
        if let Some(size) = self.resize.take() {
            self.size = size;
        }
        let backend = self.negotiate(&hello.profiles);
        let (size, slots) = (self.size, self.config.slots);
        let mut ctx = Ctx {
            out: &mut self.out,
            store: self.store.as_mut(),
            backends: self.backends.as_mut_slice(),
            generation: &mut self.generation,
        };
        let Some(mut setup) = live::setup(&mut ctx, backend, format, size, slots) else {
            return self.refuse(
                RefuseCode::Host,
                ErrorCode::Io,
                "the host could not set the view up".to_owned(),
                "this is not the app's fault; try again, or report it",
            );
        };
        let mut live = Live::new(
            &setup,
            self.generation,
            Throttle::new(self.config.timing.emit),
            now,
        );
        live.pace = self.config.pace();
        let handles = std::mem::take(&mut setup.handles);
        self.out.send_with(&live.welcome(setup), handles);
        for (name, data) in &self.values {
            let mime = self
                .config
                .ports
                .inputs
                .iter()
                .find(|port| &port.name == name)
                .map(|port| port.mime.as_str())
                .unwrap_or_default();
            self.out.send(&HostMsg::Port(ports::wire(name, mime, data)));
        }
        if self.focused {
            self.out.send(&HostMsg::Focus { focused: true });
        }
        if !self.visible && self.config.hidden == Hidden::Pause {
            self.out.send(&HostMsg::Visible { visible: false });
        }
        let phase = Phase::Live(Box::new(live));
        let _ = self
            .link
            .as_mut()
            .map(|link| std::mem::replace(&mut link.phase, phase));
    }

    /// The backend for the first host-preferred profile the app offered;
    /// `None` for `file`.
    fn negotiate(&self, offered: &[String]) -> Option<usize> {
        for profile in &self.config.profiles {
            if profile == "file" {
                return None;
            }
            let usable = offered.contains(profile);
            let found = self
                .backends
                .iter()
                .position(|backend| backend.profile() == profile)
                .filter(|_| usable);
            if found.is_some() {
                return found;
            }
        }
        None
    }

    /// Refuse the handshake and end the connection.
    fn refuse(&mut self, code: RefuseCode, error: ErrorCode, message: String, hint: &str) {
        self.out.send(&HostMsg::Refuse {
            code,
            message: message.clone(),
        });
        self.out.problem(error, message, hint);
        self.end_link(EndReason::Refused);
    }

    /// A limit was broken: `bye`, an error, and the end of the connection.
    fn breach(&mut self, message: String) {
        self.out.send(&HostMsg::Bye {
            reason: ByeReason::Limits,
        });
        self.out.problem(
            ErrorCode::Limits,
            message,
            "stay under 2,000 messages a second and 64 KiB a line (1 MiB of data for emit)",
        );
        self.end_link(EndReason::Limits);
    }

    /// End the connection, if there is one.
    fn end_link(&mut self, reason: EndReason) {
        if self.link.take().is_some() {
            self.close = true;
            self.out.events.push(Event::Ended(reason));
        }
    }

    /// Report the descriptor if it changed.
    fn sync(&mut self) {
        let mut next = self.descriptor.clone();
        let live = match self.link.as_ref().map(|link| &link.phase) {
            Some(Phase::Live(live)) => Some(live),
            _ => None,
        };
        next.status = match live {
            _ if self.ended => Status::Ended,
            Some(live) if live.stalled => Status::Stalled,
            Some(_) => Status::Live,
            None => Status::Waiting,
        };
        if let Some(live) = live {
            next.profile.clone_from(&live.layout.profile);
            next.format = Some(live.layout.format);
            next.generation = live.generation;
        }
        next.width = self.size.width;
        next.height = self.size.height;
        next.scale = self.size.scale;
        if next != self.descriptor {
            self.descriptor = next.clone();
            self.out.events.push(Event::Descriptor(next));
        }
    }
}

/// An emit as an event.
fn emit_event(emit: timers::Emit) -> Event {
    Event::Emit {
        port: emit.port,
        mime: emit.mime,
        data: emit.data,
    }
}

/// `text` without control characters, at most `max` characters.
fn sanitize(text: &str, max: usize) -> String {
    text.chars().filter(|c| !c.is_control()).take(max).collect()
}

#[cfg(all(test, feature = "test-support"))]
mod tests;

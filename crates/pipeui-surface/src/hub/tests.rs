use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

use crossbeam_channel::{Receiver as Rx, Sender as Tx};

use super::*;
use crate::codec::{decode, encode};
use crate::event::{EndReason, ErrorCode, Status};
use crate::fake::{FakeApp, FakeClock, FakeRng, Script, decode_seq, expected_pixel};
use crate::frames::Handle;
use crate::model::PortKind;
use crate::proto::{AppMsg, Hello, HostMsg, RefuseCode, VERSION};
use crate::seams::Job;
use crate::transport::{Conn, Listener, Reader, Writer, connect};

const WAIT: Duration = Duration::from_secs(5);

fn hub(base: &Path) -> Hub {
    Hub::new(
        HubConfig {
            base_dir: base.to_owned(),
            profiles: vec!["file".to_owned()],
        },
        Seams::default(),
    )
}

fn wait_for(view: &View, what: &str, want: &dyn Fn(&Event) -> bool) -> Event {
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        if let Some(event) = view.wait_event(Duration::from_millis(50))
            && want(&event)
        {
            return event;
        }
    }
    panic!("timed out waiting for {what}");
}

fn wait_gone(path: &Path) {
    let deadline = Instant::now() + WAIT;
    while path.exists() {
        assert!(
            Instant::now() < deadline,
            "{} was not removed",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn env<'a>(view: &'a View, key: &str) -> &'a str {
    &view.env().iter().find(|(k, _)| k == key).unwrap().1
}

fn hello(token: &str) -> Vec<u8> {
    encode(&AppMsg::Hello(Hello {
        v: VERSION,
        token: token.to_owned(),
        name: "raw".to_owned(),
        formats: vec!["rgba8".to_owned()],
        profiles: Vec::new(),
    }))
}

/// Read one line from a raw connection.
fn read_line(reader: &mut Reader) -> HostMsg {
    let mut line = Vec::new();
    let mut byte = [0u8];
    while reader.read(&mut byte).unwrap() == 1 && byte[0] != b'\n' {
        line.push(byte[0]);
    }
    decode(&line).unwrap()
}

#[test]
fn an_app_connects_draws_and_is_paced_by_shown() {
    let base = tempfile::tempdir().unwrap();
    let view = hub(base.path())
        .open(ViewConfig::new(Size::new(24, 16, 2.0)), Vec::new())
        .unwrap();
    assert!(view.surface().starts_with("s_"));
    assert!(env(&view, ENV_VIEW).starts_with("unix:") || env(&view, ENV_VIEW).starts_with("pipe:"));
    assert_eq!(env(&view, ENV_TOKEN).len(), 64);
    assert_eq!(env(&view, ENV_SIZE), "24x16@2");
    let app = FakeApp::launch(view.env(), Script::default());
    wait_for(
        &view,
        "live",
        &|e| matches!(e, Event::Descriptor(d) if d.status == Status::Live),
    );
    let Event::FrameReady(first) =
        wait_for(&view, "a frame", &|e| matches!(e, Event::FrameReady(_)))
    else {
        unreachable!()
    };
    assert_eq!(first.seq, 1);
    {
        let canvas = view.board().try_lock().unwrap();
        assert_eq!(decode_seq(&canvas), Some(1));
        assert_eq!(canvas.pixel(9, 9), Some(expected_pixel(9, 9, 1)));
        assert_eq!(canvas.pixel(3, 12), Some(expected_pixel(3, 12, 1)));
    }
    view.post_presented(1);
    wait_for(
        &view,
        "frame 2",
        &|e| matches!(e, Event::FrameReady(r) if r.seq == 2),
    );
    assert_eq!(decode_seq(&view.board().lock()), Some(2));
    assert!(
        view.poll_events()
            .iter()
            .all(|e| !matches!(e, Event::Error(_)))
    );
    drop(view);
    let report = app.wait(WAIT).unwrap();
    assert!(
        report
            .received
            .iter()
            .any(|m| matches!(m, HostMsg::Bye { .. }))
    );
    assert_eq!(report.frames, 2);
}

#[test]
fn input_ports_resize_and_visibility_reach_the_app() {
    let base = tempfile::tempdir().unwrap();
    let mut config = ViewConfig::new(Size::new(16, 16, 1.0));
    config.hidden = Hidden::Pause;
    config.ports = Ports::default()
        .input("level", "text/plain", PortKind::Value)
        .output("echo", "application/json");
    let view = hub(base.path()).open(config, Vec::new()).unwrap();
    view.post_port("level", PortData::Text("one".to_owned()));
    let app = FakeApp::launch(
        view.env(),
        Script {
            echo: true,
            ..Script::default()
        },
    );
    wait_for(&view, "a frame", &|e| matches!(e, Event::FrameReady(_)));
    view.post_input(vec![Input::Focus(true)]);
    wait_for(
        &view,
        "the echo",
        &|e| matches!(e, Event::Emit { port, .. } if port == "echo"),
    );
    view.post_resize(Size::new(8, 4, 1.0));
    wait_for(
        &view,
        "a resized frame",
        &|e| matches!(e, Event::FrameReady(r) if r.layout.width == 8),
    );
    view.post_visible(false);
    view.post_visible(true);
    view.close();
    wait_for(
        &view,
        "the end",
        &|e| matches!(e, Event::Descriptor(d) if d.status == Status::Ended),
    );
    let report = app.wait(WAIT).unwrap();
    let got = |kind: &str| report.received.iter().any(|m| m.kind() == kind);
    assert!(got("port") && got("focus") && got("resize") && got("visible"));
}

#[test]
fn a_second_connection_is_busy_and_a_reconnect_is_welcomed() {
    let base = tempfile::tempdir().unwrap();
    let view = hub(base.path())
        .open(ViewConfig::new(Size::new(4, 4, 1.0)), Vec::new())
        .unwrap();
    let address = env(&view, ENV_VIEW).to_owned();
    let token = env(&view, ENV_TOKEN).to_owned();
    let (mut first_reader, mut first) = connect(&address).unwrap().split().unwrap();
    first.write_all(&hello(&token)).unwrap();
    assert!(matches!(read_line(&mut first_reader), HostMsg::Welcome(w) if w.generation == 1));
    let (mut second_reader, _second) = connect(&address).unwrap().split().unwrap();
    assert!(matches!(
        read_line(&mut second_reader),
        HostMsg::Refuse {
            code: RefuseCode::Busy,
            ..
        }
    ));
    wait_for(
        &view,
        "busy",
        &|e| matches!(e, Event::Error(p) if p.code == ErrorCode::Busy),
    );
    first.shutdown();
    drop(first);
    wait_for(&view, "the drop", &|e| {
        *e == Event::Ended(EndReason::Disconnected)
    });
    let (mut third_reader, mut third) = connect(&address).unwrap().split().unwrap();
    third.write_all(&hello(&token)).unwrap();
    assert!(matches!(read_line(&mut third_reader), HostMsg::Welcome(w) if w.generation == 2));
}

#[test]
fn dropping_the_view_says_bye_and_removes_its_folder() {
    let base = tempfile::tempdir().unwrap();
    let view = hub(base.path())
        .open(ViewConfig::new(Size::new(4, 4, 1.0)), Vec::new())
        .unwrap();
    let address = env(&view, ENV_VIEW).to_owned();
    let token = env(&view, ENV_TOKEN).to_owned();
    let (mut reader, mut writer) = connect(&address).unwrap().split().unwrap();
    writer.write_all(&hello(&token)).unwrap();
    let HostMsg::Welcome(welcome) = read_line(&mut reader) else {
        unreachable!()
    };
    let folder = Path::new(welcome.file.as_deref().unwrap())
        .parent()
        .unwrap()
        .to_owned();
    drop(view);
    assert_eq!(
        read_line(&mut reader),
        HostMsg::Bye {
            reason: crate::proto::ByeReason::Closed
        }
    );
    wait_gone(&folder);
}

#[test]
fn a_fake_clock_drives_the_hello_timeout() {
    let base = tempfile::tempdir().unwrap();
    let clock = Arc::new(FakeClock::new());
    let seams = Seams {
        clock: Arc::clone(&clock) as Arc<dyn Clock>,
        ..Seams::default()
    };
    let view = Hub::new(
        HubConfig {
            base_dir: base.path().to_owned(),
            ..HubConfig::default()
        },
        seams,
    )
    .open(ViewConfig::new(Size::new(4, 4, 1.0)), Vec::new())
    .unwrap();
    let (mut reader, _writer) = connect(env(&view, ENV_VIEW)).unwrap().split().unwrap();
    // However late the session sets its hello deadline, time keeps passing
    // until it has refused.
    let refused = Arc::new(AtomicBool::new(false));
    let ticker = {
        let (clock, refused) = (Arc::clone(&clock), Arc::clone(&refused));
        std::thread::spawn(move || {
            while !refused.load(Ordering::SeqCst) {
                clock.advance(Duration::from_secs(2));
                std::thread::sleep(Duration::from_millis(5));
            }
        })
    };
    let refusal = read_line(&mut reader);
    refused.store(true, Ordering::SeqCst);
    ticker.join().unwrap();
    assert!(matches!(
        refusal,
        HostMsg::Refuse {
            code: RefuseCode::BadHello,
            ..
        }
    ));
    wait_for(
        &view,
        "the timeout",
        &|e| matches!(e, Event::Error(p) if p.code == ErrorCode::HelloTimeout),
    );
}

#[test]
fn the_default_config_uses_the_temp_folder_and_the_file_profile() {
    let config = HubConfig::default();
    assert_eq!(config.base_dir, std::env::temp_dir());
    assert_eq!(config.profiles, vec!["file".to_owned()]);
}

// ── Fake seams, for the paths real sockets can't reach ──────────────────

/// Spawns real threads for the first `ok` calls, then fails.
struct Countdown(AtomicUsize);

impl Spawner for Countdown {
    fn spawn(&self, name: &str, job: Job) -> io::Result<()> {
        if self.0.fetch_sub(1, Ordering::SeqCst) == 0 {
            return Err(io::Error::other(format!("no thread for {name}")));
        }
        crate::seams::ThreadSpawner.spawn(name, job)
    }
}

/// A listener fed by the test.
struct FakeListener {
    conns: Rx<io::Result<Box<dyn Conn>>>,
    push: Tx<io::Result<Box<dyn Conn>>>,
}

impl Listener for FakeListener {
    fn accept(&self) -> io::Result<Box<dyn Conn>> {
        self.conns
            .recv()
            .unwrap_or_else(|_| Err(io::Error::other("gone")))
    }

    fn wake(&self) {
        let _ = self.push.send(Err(io::Error::other("wake")));
    }

    fn address(&self) -> String {
        "fake:".to_owned()
    }
}

struct FakeTransport(Mutex<Option<FakeListener>>);

impl Transport for FakeTransport {
    fn listen(&self, _: &Path) -> io::Result<Box<dyn Listener>> {
        self.0
            .lock()
            .unwrap()
            .take()
            .map(|l| Box::new(l) as Box<dyn Listener>)
            .ok_or_else(|| io::Error::other("already listening"))
    }
}

/// A connection fed and read by the test.
struct FakeConn {
    from_app: Rx<Vec<u8>>,
    to_app: Tx<Vec<u8>>,
    split_fails: bool,
    write_fails: bool,
}

struct ChanReader(Rx<Vec<u8>>, Vec<u8>);

impl Read for ChanReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.1.is_empty() {
            self.1 = self.0.recv().unwrap_or_default();
        }
        let n = self.1.len().min(buf.len());
        buf[..n].copy_from_slice(&self.1[..n]);
        self.1.drain(..n);
        Ok(n)
    }
}

struct ChanWriter(Tx<Vec<u8>>, bool);

impl Write for ChanWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.1 {
            return Err(io::Error::other("the fake write failed"));
        }
        let _ = self.0.send(buf.to_vec());
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Writer for ChanWriter {
    fn shutdown(&mut self) {}
}

impl Conn for FakeConn {
    fn split(self: Box<Self>) -> io::Result<(Reader, Box<dyn Writer>)> {
        if self.split_fails {
            return Err(io::Error::other("the fake split failed"));
        }
        Ok((
            Box::new(ChanReader(self.from_app, Vec::new())),
            Box::new(ChanWriter(self.to_app, self.write_fails)),
        ))
    }
}

/// The app's ends of a fake connection: send bytes in, read bytes out.
struct AppEnds {
    send: Tx<Vec<u8>>,
    recv: Rx<Vec<u8>>,
}

fn fake_conn(split_fails: bool, write_fails: bool) -> (Box<dyn Conn>, AppEnds) {
    let (send, from_app) = crossbeam_channel::unbounded();
    let (to_app, recv) = crossbeam_channel::unbounded();
    let conn = FakeConn {
        from_app,
        to_app,
        split_fails,
        write_fails,
    };
    (Box::new(conn), AppEnds { send, recv })
}

fn fake_hub(
    spawns: usize,
    rng: Arc<dyn Rng>,
) -> (Hub, Tx<io::Result<Box<dyn Conn>>>, tempfile::TempDir) {
    let base = tempfile::tempdir().unwrap();
    let (push, conns) = crossbeam_channel::unbounded();
    let listener = FakeListener {
        conns,
        push: push.clone(),
    };
    let seams = Seams {
        spawner: Arc::new(Countdown(AtomicUsize::new(spawns))),
        rng,
        transport: Arc::new(FakeTransport(Mutex::new(Some(listener)))),
        ..Seams::default()
    };
    let config = HubConfig {
        base_dir: base.path().to_owned(),
        ..HubConfig::default()
    };
    (Hub::new(config, seams), push, base)
}

fn open(hub: &Hub) -> io::Result<View> {
    hub.open(ViewConfig::new(Size::new(4, 4, 1.0)), Vec::new())
}

#[test]
fn open_fails_cleanly_at_every_step() {
    for (spawns, fail_from) in [(9, 0), (9, 1), (9, 2), (0, 9), (1, 9)] {
        let (hub, _push, _base) = fake_hub(spawns, Arc::new(FakeRng::failing_from(fail_from)));
        assert!(open(&hub).is_err(), "spawns {spawns}, rng {fail_from}");
    }
    // The listener can't be made: a second view on a one-shot transport.
    let (hub, _push, _base) = fake_hub(9, Arc::new(FakeRng::default()));
    let _first = open(&hub).unwrap();
    assert!(open(&hub).is_err());
}

#[test]
fn a_failing_accept_stops_the_accept_thread() {
    let (hub, push, _base) = fake_hub(9, Arc::new(FakeRng::default()));
    let view = open(&hub).unwrap();
    push.send(Err(io::Error::other("accept failed"))).unwrap();
    let (conn, _ends) = fake_conn(false, false);
    // Nobody accepts this one any more.
    push.send(Ok(conn)).unwrap();
    assert!(
        view.wait_event(Duration::from_millis(200))
            .is_some_and(|e| matches!(e, Event::Descriptor(_)))
    );
    assert_eq!(view.wait_event(Duration::from_millis(100)), None);
}

#[test]
fn a_connection_that_cant_split_or_get_a_reader_ends_at_once() {
    let (hub, push, _base) = fake_hub(9, Arc::new(FakeRng::default()));
    let view = open(&hub).unwrap();
    let (conn, _ends) = fake_conn(true, false);
    push.send(Ok(conn)).unwrap();
    wait_for(
        &view,
        "the split failure",
        &|e| matches!(e, Event::Error(p) if p.message.contains("split failed")),
    );
    // Two threads for the view, then none for the reader.
    let (hub, push, _base) = fake_hub(2, Arc::new(FakeRng::default()));
    let view = open(&hub).unwrap();
    let (conn, _ends) = fake_conn(false, false);
    push.send(Ok(conn)).unwrap();
    wait_for(
        &view,
        "the reader failure",
        &|e| matches!(e, Event::Error(p) if p.message.contains("no thread")),
    );
}

#[test]
fn a_failed_write_ends_the_connection() {
    let (hub, push, _base) = fake_hub(9, Arc::new(FakeRng::default()));
    let view = open(&hub).unwrap();
    let (conn, ends) = fake_conn(false, true);
    push.send(Ok(conn)).unwrap();
    ends.send.send(hello(env(&view, ENV_TOKEN))).unwrap();
    wait_for(&view, "the write failure", &|e| {
        *e == Event::Ended(EndReason::Io)
    });
}

#[test]
fn bytes_from_an_old_connection_are_ignored() {
    let (hub, push, _base) = fake_hub(9, Arc::new(FakeRng::default()));
    let view = open(&hub).unwrap();
    let token = env(&view, ENV_TOKEN).to_owned();
    let (first, first_ends) = fake_conn(false, false);
    push.send(Ok(first)).unwrap();
    first_ends.send.send(hello(&token)).unwrap();
    first_ends.recv.recv_timeout(WAIT).unwrap();
    first_ends.send.send(encode(&AppMsg::Bye {})).unwrap();
    wait_for(&view, "the bye", &|e| *e == Event::Ended(EndReason::AppBye));
    let (second, second_ends) = fake_conn(false, false);
    push.send(Ok(second)).unwrap();
    second_ends.send.send(hello(&token)).unwrap();
    second_ends.recv.recv_timeout(WAIT).unwrap();
    // The first connection's reader ends now, long after its session.
    drop(first_ends);
    view.post_presented(99);
    second_ends
        .send
        .send(encode(&AppMsg::Title {
            text: "still here".to_owned(),
        }))
        .unwrap();
    wait_for(&view, "the title", &|e| {
        *e == Event::Title("still here".to_owned())
    });
    // A view dropped by its embedder ends its threads; a later post is
    // dropped quietly.
    let tx = view.tx.clone();
    drop(view);
    let deadline = Instant::now() + WAIT;
    while tx.send(Msg::Presented(1)).is_ok() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn an_old_connections_late_end_is_ignored() {
    let (hub, push, _base) = fake_hub(9, Arc::new(FakeRng::default()));
    let mut config = ViewConfig::new(Size::new(4, 4, 1.0));
    config.timing.hello = Duration::from_millis(20);
    let view = hub.open(config, Vec::new()).unwrap();
    let token = env(&view, ENV_TOKEN).to_owned();
    // The first connection says nothing, so the host gives up on it while
    // its reader still waits for bytes.
    let (first, first_ends) = fake_conn(false, false);
    push.send(Ok(first)).unwrap();
    wait_for(&view, "the timeout", &|e| {
        *e == Event::Ended(EndReason::Refused)
    });
    let (second, second_ends) = fake_conn(false, false);
    push.send(Ok(second)).unwrap();
    second_ends.send.send(hello(&token)).unwrap();
    second_ends.recv.recv_timeout(WAIT).unwrap();
    drop(first_ends);
    second_ends
        .send
        .send(encode(&AppMsg::Title {
            text: "on".to_owned(),
        }))
        .unwrap();
    wait_for(&view, "the title", &|e| *e == Event::Title("on".to_owned()));
    assert!(
        view.poll_events()
            .iter()
            .all(|e| !matches!(e, Event::Ended(_)))
    );
}

/// Records writes as text, failing the `fail_at`th call (from 1).
struct Recorder {
    out: Vec<String>,
    fail_at: usize,
}

impl Recorder {
    fn call(&mut self, entry: String) -> io::Result<()> {
        self.out.push(entry);
        if self.out.len() == self.fail_at {
            return Err(io::Error::other("the recorder was told to fail"));
        }
        Ok(())
    }
}

impl Write for Recorder {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.call(String::from_utf8_lossy(buf).into_owned())
            .map(|()| buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Writer for Recorder {
    fn shutdown(&mut self) {}

    fn write_with_handles(&mut self, bytes: &[u8], handles: Vec<Handle>) -> io::Result<()> {
        let text = String::from_utf8_lossy(bytes);
        self.call(format!("{}+{text}", handles.len()))
    }
}

fn handle() -> Handle {
    Handle::from(std::fs::File::open(std::env::current_exe().unwrap()).unwrap())
}

#[test]
fn handles_go_with_the_first_byte_of_their_line() {
    let mut recorder = Recorder {
        out: Vec::new(),
        fail_at: 0,
    };
    driver::write_out(&mut recorder, b"ab\ncd\n", vec![(3, vec![handle()])]).unwrap();
    assert_eq!(recorder.out, vec!["ab\n", "1+c", "d\n"]);
    for fail_at in 1..=3 {
        let mut recorder = Recorder {
            out: Vec::new(),
            fail_at,
        };
        let result = driver::write_out(&mut recorder, b"ab\ncd\n", vec![(3, vec![handle()])]);
        assert!(result.is_err(), "call {fail_at}");
    }
    // A writer that can't carry handles says so.
    let (tx, _rx) = crossbeam_channel::unbounded();
    let error = ChanWriter(tx, false)
        .write_with_handles(b"x", vec![handle()])
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Unsupported);
}

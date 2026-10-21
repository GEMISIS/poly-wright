use std::io;
use std::path::Path;
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;

use pipeui_core::host::LogLevel;
use pipeui_core::wellknown::{SurfaceDescriptor, SurfaceStatus};
use pipeui_surface::fake::{FakeApp, FakeClock, Script};
use pipeui_surface::proto::{self, HostMsg};
use pipeui_surface::seams::Job;
use pipeui_surface::{EndReason, ErrorCode, HubConfig, Input, Problem, Seams, SystemClock};
use polywright_testkit::tracing_guard;
use serde_json::json;

use super::*;

const WAIT: Duration = Duration::from_secs(10);

/// Threads the test can wait for, or a spawner that fails.
#[derive(Default)]
struct Threads {
    started: Mutex<Vec<JoinHandle<()>>>,
    fail: bool,
}

impl Spawner for Threads {
    fn spawn(&self, _name: &str, job: Job) -> io::Result<()> {
        if self.fail {
            return Err(io::Error::other("no more threads"));
        }
        self.started.lock().unwrap().push(std::thread::spawn(job));
        Ok(())
    }
}

impl Threads {
    fn join(&self) {
        for thread in self.started.lock().unwrap().drain(..) {
            thread.join().unwrap();
        }
    }
}

struct Rig {
    host: PolySurfaceHost,
    registry: Arc<SurfaceRegistry>,
    wakes: Arc<AtomicUsize>,
    stops: Arc<Mutex<Vec<(String, RunId)>>>,
    threads: Arc<Threads>,
    clock: Arc<FakeClock>,
}

fn rig_with(base: &Path, threads: Threads) -> Rig {
    let wakes = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&wakes);
    let registry = Arc::new(SurfaceRegistry::new(Arc::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    })));
    let stops = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&stops);
    let threads = Arc::new(threads);
    let clock = Arc::new(FakeClock::new());
    let config = HubConfig {
        base_dir: base.to_owned(),
        profiles: FileOnly.profiles(),
    };
    let host = PolySurfaceHost::new(SurfaceParts {
        hub: Hub::new(config, Seams::default()),
        registry: Arc::clone(&registry),
        backends: Arc::new(FileOnly),
        stop: Arc::new(move |panel: &str, run| {
            seen.lock().unwrap().push((panel.to_owned(), run));
        }),
        clock: clock.clone(),
        spawner: threads.clone(),
        poll: Duration::from_millis(10),
    });
    Rig {
        host,
        registry,
        wakes,
        stops,
        threads,
        clock,
    }
}

fn rig(base: &Path) -> Rig {
    rig_with(base, Threads::default())
}

fn request(run: u64, options: serde_json::Value, ports: serde_json::Value) -> SurfaceRequest {
    SurfaceRequest {
        panel: "game-preview".to_owned(),
        node: "game".to_owned(),
        run: RunId(run),
        options: serde_json::from_value(options).unwrap(),
        ports: serde_json::from_value(ports).unwrap(),
    }
}

fn sink() -> (SurfaceSink, Receiver<SurfaceEvent>) {
    let (tx, rx) = mpsc::channel();
    let sink: SurfaceSink = Arc::new(move |event| {
        let _ = tx.send(event);
    });
    (sink, rx)
}

/// The next event `want` takes, skipping others.
fn next(
    rx: &Receiver<SurfaceEvent>,
    what: &str,
    want: &dyn Fn(&SurfaceEvent) -> bool,
) -> SurfaceEvent {
    let deadline = Instant::now() + WAIT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let event = rx
            .recv_timeout(left)
            .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
        if want(&event) {
            return event;
        }
    }
}

fn status(event: &SurfaceEvent) -> Option<SurfaceStatus> {
    match event {
        SurfaceEvent::Descriptor(descriptor) => Some(descriptor.status),
        _ => None,
    }
}

fn shown(event: SurfaceEvent) -> SurfaceDescriptor {
    match event {
        SurfaceEvent::Descriptor(descriptor) => descriptor,
        other => unreachable!("{other:?}"),
    }
}

fn wait(what: &str, ready: &dyn Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !ready() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_run_s_app_connects_draws_takes_input_and_values_and_is_closed() {
    let _trace = tracing_guard();
    let base = tempfile::tempdir().unwrap();
    let rig = rig(base.path());
    let (sink, rx) = sink();
    let ports = json!({"in": {"level": "text/plain"}, "out": {"echo": "application/json"}});
    let env = rig.host.open(&request(7, json!({}), ports), sink).unwrap();
    assert!(env.contains_key(pipeui_surface::ENV_VIEW));
    assert_eq!(env[pipeui_surface::ENV_SIZE], "1280x720@1");
    let waiting = shown(next(&rx, "waiting", &|e| status(e).is_some()));
    assert_eq!(
        (
            waiting.status,
            waiting.panel.as_str(),
            waiting.producer.as_str()
        ),
        (SurfaceStatus::Waiting, "game-preview", "game")
    );
    let surface = waiting.surface.clone();
    let live = rig.registry.get(&surface).unwrap();
    let pairs: Vec<(String, String)> = env.into_iter().collect();
    let app = FakeApp::launch(
        &pairs,
        Script {
            echo: true,
            ..Script::default()
        },
    );
    next(&rx, "live", &|e| status(e) == Some(SurfaceStatus::Live));
    wait("a frame on the board", &|| {
        live.take_frame()
            .is_some_and(|frame| frame.layout.width == 1280)
    });
    assert!(rig.wakes.load(Ordering::SeqCst) >= 2);
    assert_eq!(live.board().lock().width, 1280);
    // The UI's fast path and the engine's ports both reach the app.
    live.post_input(vec![Input::Focus(true)]);
    let key = json!({"t": "key", "kind": "down", "code": "KeyW", "repeat": false, "mods": []});
    rig.host.send(RunId(7), "input", &Payload::json(&key));
    let echoed = next(
        &rx,
        "the key echoed",
        &|e| matches!(e, SurfaceEvent::Emit { port, payload } if port == "echo" && payload.as_json().ok() == Some(key.clone())),
    );
    assert!(matches!(echoed, SurfaceEvent::Emit { .. }));
    rig.host.send(RunId(7), "level", &Payload::text("level-2"));
    let size = json!({"width": 640, "height": 360, "scale": 2.0});
    rig.host.send(RunId(7), "size", &Payload::json(&size));
    let resized = next(
        &rx,
        "the resize",
        &|e| matches!(e, SurfaceEvent::Descriptor(d) if d.width == 640 && d.generation == 2),
    );
    assert_eq!(shown(resized).scale, 2.0);
    // What no port takes is dropped, as is anything for a run with no view.
    rig.host.send(RunId(7), "nope", &Payload::text("x"));
    rig.host.send(RunId(7), "size", &Payload::text("big"));
    rig.host.send(RunId(8), "size", &Payload::json(&size));
    rig.host.close(RunId(7));
    rig.host.close(RunId(7));
    assert!(rig.registry.get(&surface).is_none());
    let report = app.wait(WAIT).unwrap();
    let level = report.received.iter().any(|message| {
        matches!(message, HostMsg::Port(port) if port.name == "level" && port.data == Some(json!("level-2")))
    });
    assert!(level, "{:?}", report.received);
    rig.threads.join();
}

#[test]
fn hidden_views_are_throttled_or_paused_or_their_run_is_stopped() {
    let base = tempfile::tempdir().unwrap();
    let rig = rig(base.path());
    let (sink, rx) = sink();
    rig.host
        .open(
            &request(1, json!({"hidden": "pause"}), json!({})),
            sink.clone(),
        )
        .unwrap();
    let paused = shown(next(&rx, "waiting", &|e| status(e).is_some())).surface;
    rig.registry.get(&paused).unwrap().set_visible(false);
    rig.host
        .open(&request(2, json!({"hidden": "stop"}), json!({})), sink)
        .unwrap();
    let stopped = shown(next(&rx, "waiting", &|e| status(e).is_some())).surface;
    rig.registry.get(&stopped).unwrap().set_visible(false);
    wait("the hidden run to stop", &|| {
        !rig.stops.lock().unwrap().is_empty()
    });
    assert_eq!(
        *rig.stops.lock().unwrap(),
        vec![("game-preview".to_owned(), RunId(2))]
    );
    // The panel's own visibility, piped to input, goes the same way.
    let shown_again = json!({"t": "visible", "visible": true});
    rig.host
        .send(RunId(2), "input", &Payload::json(&shown_again));
    assert!(rig.registry.get(&stopped).unwrap().visible());
    rig.host.close_all();
    assert!(rig.registry.surfaces().is_empty());
    rig.threads.join();
    assert_eq!(rig.stops.lock().unwrap().len(), 1);
}

#[test]
fn an_app_that_never_connects_is_told_once_what_to_check() {
    let base = tempfile::tempdir().unwrap();
    let rig = rig(base.path());
    let (sink, rx) = sink();
    rig.host
        .open(
            &request(3, json!({"connect_timeout_s": 5}), json!({})),
            sink,
        )
        .unwrap();
    next(&rx, "waiting", &|e| status(e).is_some());
    rig.clock.advance(Duration::from_secs(6));
    let failed = shown(next(&rx, "the timeout", &|e| status(e).is_some()));
    let problem = failed.error.unwrap();
    assert_eq!(problem.code, "timeout");
    assert!(
        problem.message.contains("within 5 s"),
        "{}",
        problem.message
    );
    assert!(problem.message.contains("polywright surface-test"));
    let error = next(&rx, "the error strip", &|e| {
        matches!(e, SurfaceEvent::Error(_))
    });
    assert_eq!(
        error,
        SurfaceEvent::Error(PortError::new(PortErrorKind::NotFound, problem.message))
    );
    rig.clock.advance(Duration::from_secs(60));
    std::thread::sleep(Duration::from_millis(50));
    rig.host.close(RunId(3));
    rig.threads.join();
    let again = rx
        .try_iter()
        .filter(|e| matches!(e, SurfaceEvent::Error(_)));
    assert_eq!(again.count(), 0, "told once");
}

#[test]
fn a_view_that_cant_be_set_up_or_started_fails_its_open() {
    let base = tempfile::tempdir().unwrap();
    let missing = base.path().join("missing/deeper");
    let rig = rig(&missing);
    let (sink, _rx) = sink();
    let error = rig
        .host
        .open(&request(1, json!({}), json!({})), sink.clone())
        .unwrap_err();
    assert_eq!(error.kind, PortErrorKind::Io);
    assert!(
        error
            .message
            .starts_with("the live view couldn't be set up")
    );
    let broken = rig_with(
        base.path(),
        Threads {
            fail: true,
            ..Threads::default()
        },
    );
    let error = broken
        .host
        .open(&request(1, json!({}), json!({})), sink)
        .unwrap_err();
    assert_eq!(
        error,
        PortError::new(
            PortErrorKind::Io,
            "the live view couldn't start: no more threads"
        )
    );
    assert!(broken.registry.surfaces().is_empty());
    assert!(broken.host.views().is_empty());
}

#[test]
fn a_forwarder_stops_when_its_view_does() {
    let base = tempfile::tempdir().unwrap();
    let rig = rig(base.path());
    let (sink, rx) = sink();
    rig.host
        .open(&request(4, json!({}), json!({})), sink)
        .unwrap();
    next(&rx, "waiting", &|e| status(e).is_some());
    rig.host.views()[&RunId(4)].view.close();
    rig.threads.join();
    rig.host.close(RunId(4));
}

/// A forwarder over a real view, for events no fake app sends.
fn forwarder(base: &Path, sink: SurfaceSink) -> Forward {
    let hub = Hub::new(
        HubConfig {
            base_dir: base.to_owned(),
            profiles: vec!["file".to_owned()],
        },
        Seams::default(),
    );
    let view = Arc::new(hub.open(ViewConfig::new(FIRST_SIZE), Vec::new()).unwrap());
    Forward {
        live: Arc::new(LiveView::new(Arc::clone(&view), Box::new(|_| {}))),
        view,
        registry: Arc::new(SurfaceRegistry::new(Arc::new(|| {}))),
        sink,
        panel: "p".to_owned(),
        node: "n".to_owned(),
        run: RunId(1),
        closed: Arc::default(),
        stopping: Arc::default(),
        stop: Arc::new(|_: &str, _| {}),
        clock: Arc::new(SystemClock),
        deadline: None,
        timeout: 20,
        poll: Duration::from_millis(10),
        last: None,
        title: None,
    }
}

#[test]
fn the_app_s_title_cursor_log_problems_and_ends_reach_the_engine() {
    let base = tempfile::tempdir().unwrap();
    let (sink, rx) = sink();
    let mut forward = forwarder(base.path(), sink);
    forward.forward(Event::Title("Level 3".to_owned()));
    forward.forward(Event::Cursor(proto::Cursor::Crosshair));
    forward.forward(Event::Log {
        level: proto::LogLevel::Warn,
        text: "slow".to_owned(),
    });
    forward.forward(Event::Error(Problem::new(
        ErrorCode::BadFrame,
        "bad",
        "fix",
    )));
    forward.forward(Event::Ended(EndReason::Closed));
    forward.forward(Event::Ended(EndReason::AppBye));
    // Before any descriptor, a timeout says so in the strip alone.
    forward.never_connected();
    let events: Vec<SurfaceEvent> = rx.try_iter().collect();
    assert_eq!(events.len(), 6, "{events:?}");
    assert_eq!(events[0], SurfaceEvent::Title("Level 3".to_owned()));
    assert_eq!(
        events[1],
        SurfaceEvent::Cursor(pipeui_core::wellknown::Cursor::Crosshair)
    );
    assert_eq!(
        events[2],
        SurfaceEvent::Log {
            level: LogLevel::Warn,
            text: "slow".to_owned()
        }
    );
    assert_eq!(
        events[3],
        SurfaceEvent::Error(PortError::new(PortErrorKind::Invalid, "bad; fix"))
    );
    assert!(matches!(
        &events[4],
        SurfaceEvent::Log {
            level: LogLevel::Info,
            ..
        }
    ));
    assert!(
        matches!(&events[5], SurfaceEvent::Error(error) if error.kind == PortErrorKind::NotFound)
    );
    assert!(
        FileOnly
            .backends(&[ProfileChoice::Gpu], &ViewLink::default())
            .is_empty()
    );
}

#[test]
fn the_app_s_title_labels_its_descriptor() {
    let base = tempfile::tempdir().unwrap();
    let (sink, rx) = sink();
    let mut forward = forwarder(base.path(), sink);
    let first = forward.view.wait_event(WAIT).unwrap();
    forward.forward(first);
    assert_eq!(shown(rx.try_recv().unwrap()).title, None);
    forward.forward(Event::Title("Level 3".to_owned()));
    let events: Vec<SurfaceEvent> = rx.try_iter().collect();
    assert_eq!(events[0], SurfaceEvent::Title("Level 3".to_owned()));
    let titled = shown(events[1].clone());
    assert_eq!(
        (titled.title.as_deref(), titled.status),
        (Some("Level 3"), SurfaceStatus::Waiting)
    );
    // Later descriptors keep it, and an empty title clears it.
    forward.never_connected();
    let events: Vec<SurfaceEvent> = rx.try_iter().collect();
    assert_eq!(shown(events[0].clone()).title.as_deref(), Some("Level 3"));
    forward.forward(Event::Title(String::new()));
    let events: Vec<SurfaceEvent> = rx.try_iter().collect();
    assert_eq!(shown(events[1].clone()).title, None);
}

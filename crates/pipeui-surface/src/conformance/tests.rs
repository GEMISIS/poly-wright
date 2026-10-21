use std::io::Write as _;

use super::*;
use crate::codec::encode;
use crate::fake::{FakeApp, Misbehaviour, Script, decode_seq};
use crate::frames::Canvas;
use crate::hub::HubConfig;
use crate::proto::{AppMsg, Hello, VERSION};
use crate::transport::connect;
use crate::{ENV_TOKEN, ENV_VIEW};

fn options() -> Options {
    let timing = Timing {
        hello: Duration::from_millis(50),
        ..Timing::default()
    };
    Options {
        size: Size::new(32, 24, 1.0),
        frames: 3,
        echo: false,
        limits: false,
        limits_size: Size::new(48, 40, 1.0),
        connect_timeout: Duration::from_secs(3),
        step_timeout: Duration::from_secs(3),
        present_interval: Duration::from_millis(2),
        timing,
    }
}

fn check(script: Script, options: &Options) -> Report {
    let base = tempfile::tempdir().unwrap();
    let hub = Hub::new(
        HubConfig {
            base_dir: base.path().to_owned(),
            ..HubConfig::default()
        },
        crate::hub::Seams::default(),
    );
    let spawn = move |env: &[(String, String)]| {
        Ok(Box::new(FakeApp::launch(env, script.clone())) as Box<dyn AppProcess>)
    };
    run(&hub, &spawn, options)
}

fn problem(report: &Report) -> (&'static str, String, String) {
    match report.first_problem() {
        Some(Check {
            name,
            outcome: Outcome::Fail { message, hint },
        }) => (name, message.clone(), hint.clone()),
        other => panic!("expected a failure, got {other:?}\n{}", report.text()),
    }
}

#[test]
fn a_good_client_passes_every_check() {
    let mut options = options();
    options.echo = true;
    options.limits = true;
    let report = check(
        Script {
            echo: true,
            ..Script::default()
        },
        &options,
    );
    assert!(report.passed(), "{}", report.text());
    let names: Vec<&str> = report.checks.iter().map(|c| c.name).collect();
    assert_eq!(
        names,
        vec![
            "launch",
            "handshake",
            "frames",
            "resize",
            "hide_show",
            "input",
            "limits"
        ]
    );
    assert!(report.text().ends_with("all checks passed\n"));
    let frame = report.last_frame.clone().unwrap();
    assert_eq!((frame.width, frame.height), (48, 40));
    assert!(decode_seq(&frame).is_some_and(|seq| seq > 3));
    let png = report.png().unwrap();
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
}

#[test]
fn limits_are_skipped_unless_asked() {
    let report = check(Script::default(), &options());
    assert!(report.passed(), "{}", report.text());
    assert_eq!(report.checks.last().unwrap().outcome, Outcome::Skipped);
    assert!(report.text().contains("skip  limits"));
}

#[test]
fn a_client_that_doesnt_echo_fails_input() {
    let mut options = options();
    options.echo = true;
    options.step_timeout = Duration::from_millis(200);
    let report = check(Script::default(), &options);
    let (name, message, hint) = problem(&report);
    assert_eq!(name, "input");
    assert!(message.contains("the focus input"), "{message}");
    assert!(hint.contains("echo"));
    assert!(report.text().contains("FAIL  input"));
    assert!(report.text().ends_with("does not conform yet\n"));
    assert_eq!(report.checks.last().unwrap().outcome, Outcome::Skipped);
}

#[test]
fn every_misbehaviour_fails_with_a_reason() {
    let cases = [
        (Misbehaviour::BadToken, "handshake", "token"),
        (Misbehaviour::WrongVersion, "handshake", "v2"),
        (Misbehaviour::NoHello, "handshake", "no hello"),
        (Misbehaviour::Garbage, "handshake", "UTF-8"),
        (Misbehaviour::UnownedSlot, "frames", "slot 3"),
        (Misbehaviour::StaleGeneration, "resize", "generation 1"),
        (Misbehaviour::Oversize, "", "title line"),
        (Misbehaviour::OutOfBoundsDamage, "frames", "outside"),
        (Misbehaviour::Flood, "", "messages in a second"),
        (Misbehaviour::HalfLine, "", "middle of a message"),
        (Misbehaviour::TruncateFrames, "frames", "truncated"),
    ];
    for (misbehaviour, step, needle) in cases {
        let report = check(Script::misbehaving(misbehaviour), &options());
        assert!(!report.passed(), "{misbehaviour:?}");
        let (name, message, _) = problem(&report);
        assert!(
            step.is_empty() || name == step,
            "{misbehaviour:?} failed {name}: {message}"
        );
        assert!(message.contains(needle), "{misbehaviour:?}: {message}");
    }
}

#[test]
fn a_client_that_stops_drawing_fails_the_step_it_stops_at() {
    let mut options = options();
    options.step_timeout = Duration::from_millis(150);
    let stops = |max| Script {
        max_frames: Some(max),
        ..Script::default()
    };
    assert_eq!(problem(&check(stops(1), &options)).0, "frames");
    assert_eq!(problem(&check(stops(3), &options)).0, "resize");
    assert_eq!(problem(&check(stops(4), &options)).0, "hide_show");
}

#[test]
fn a_client_that_never_connects_fails_the_handshake() {
    let mut options = options();
    options.connect_timeout = Duration::from_millis(100);
    let base = tempfile::tempdir().unwrap();
    let hub = Hub::new(
        HubConfig {
            base_dir: base.path().to_owned(),
            ..HubConfig::default()
        },
        crate::hub::Seams::default(),
    );
    let spawn = |_: &[(String, String)]| Ok(Box::new(Idle) as Box<dyn AppProcess>);
    let (name, message, _) = problem(&run(&hub, &spawn, &options));
    assert_eq!(name, "handshake");
    assert!(message.contains("didn't connect"));
}

/// An app that does nothing.
struct Idle;

impl AppProcess for Idle {
    fn kill(&mut self) {}
}

/// An app that holds its connection open and does nothing more.
struct Holding(Box<dyn crate::transport::Writer>);

impl AppProcess for Holding {
    fn kill(&mut self) {
        self.0.shutdown();
    }
}

#[test]
fn a_client_that_leaves_early_fails() {
    let base = tempfile::tempdir().unwrap();
    let hub = Hub::new(
        HubConfig {
            base_dir: base.path().to_owned(),
            ..HubConfig::default()
        },
        crate::hub::Seams::default(),
    );
    let spawn = |env: &[(String, String)]| {
        let find = |key: &str| env.iter().find(|(k, _)| k == key).unwrap().1.clone();
        let (_, mut writer) = connect(&find(ENV_VIEW)).unwrap().split().unwrap();
        let mut lines = encode(&AppMsg::Hello(Hello {
            v: VERSION,
            token: find(ENV_TOKEN),
            name: "quitter".to_owned(),
            formats: vec!["bgra8".to_owned()],
            profiles: Vec::new(),
        }));
        lines.extend(encode(&AppMsg::Bye {}));
        writer.write_all(&lines).unwrap();
        // Keep the connection open: a Unix socket closed before the host
        // accepts it may never be accepted at all.
        Ok(Box::new(Holding(writer)) as Box<dyn AppProcess>)
    };
    let (name, message, hint) = problem(&run(&hub, &spawn, &options()));
    assert_eq!(name, "frames");
    assert!(message.contains("AppBye"));
    assert!(hint.contains("until the host sends bye"));
}

#[test]
fn launch_failures_are_reported() {
    let base = tempfile::tempdir().unwrap();
    let missing = Hub::new(
        HubConfig {
            base_dir: base.path().join("missing"),
            ..HubConfig::default()
        },
        crate::hub::Seams::default(),
    );
    let spawn = |_: &[(String, String)]| Ok(Box::new(Idle) as Box<dyn AppProcess>);
    let report = run(&missing, &spawn, &options());
    assert!(problem(&report).1.contains("could not open a view"));
    assert_eq!(report.checks.len(), 1);
    let hub = Hub::new(
        HubConfig {
            base_dir: base.path().to_owned(),
            ..HubConfig::default()
        },
        crate::hub::Seams::default(),
    );
    let fails = |_: &[(String, String)]| -> io::Result<Box<dyn AppProcess>> {
        Err(io::Error::other("no such program"))
    };
    let report = run(&hub, &fails, &options());
    assert!(problem(&report).1.contains("no such program"));
    assert_eq!(report.png(), None);
}

#[test]
fn reports_and_pngs_handle_the_edges() {
    assert!(!Report::default().passed());
    assert!(encode_png(&Canvas::new(0, 0)).is_err());
    let png = encode_png(&Canvas::new(2, 2)).unwrap();
    assert!(png.len() > 8);
    let defaults = Options::default();
    assert_eq!((defaults.frames, defaults.limits_size.width), (120, 8192));
}

/// A hub preferring the fake GPU profile, and the checks run on it.
fn check_gpu(script: Script, last: Option<Canvas>) -> (Report, crate::fake::Calls) {
    let base = tempfile::tempdir().unwrap();
    let hub = Hub::new(
        HubConfig {
            base_dir: base.path().to_owned(),
            profiles: vec!["fakegpu".to_owned(), "file".to_owned()],
        },
        crate::hub::Seams::default(),
    );
    let backend = crate::fake::FakeBackend::new("fakegpu");
    let calls = backend.calls.clone();
    let spawn = move |env: &[(String, String)]| {
        Ok(Box::new(FakeApp::launch(env, script.clone())) as Box<dyn AppProcess>)
    };
    let gpu = GpuProfile {
        backend: Box::new(backend),
        last_frame: Box::new(move || last.clone()),
    };
    (run_gpu(&hub, &spawn, &options(), Some(gpu)), calls)
}

#[test]
fn a_gpu_profile_is_checked_on_its_backend_and_read_back() {
    let offers = Script {
        profiles: vec!["fakegpu".to_owned()],
        ..Script::default()
    };
    let (report, calls) = check_gpu(offers, Some(Canvas::new(3, 2)));
    assert!(report.passed(), "{}", report.text());
    let calls = crate::fake::calls(&calls);
    assert!(calls.contains(&"create 1 fakegpu".to_owned()), "{calls:?}");
    assert!(calls.iter().any(|call| call.starts_with("frame ")));
    assert_eq!(report.last_frame.unwrap().width, 3);
    assert_eq!(Idle.pid(), None);
}

#[test]
fn an_app_welcomed_on_file_fails_a_gpu_check() {
    let (report, _) = check_gpu(Script::default(), None);
    let (name, message, hint) = problem(&report);
    assert_eq!(name, "handshake");
    assert_eq!(
        message,
        "the app was welcomed on the file profile, not fakegpu"
    );
    assert!(hint.contains("offer \"fakegpu\""), "{hint}");
    assert_eq!(report.last_frame, None);
}

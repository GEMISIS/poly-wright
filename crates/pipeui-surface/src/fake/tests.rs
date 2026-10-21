use std::time::{Duration, Instant};

use super::*;
use crate::codec::encode;
use crate::frames::Canvas;
use crate::proto::{Format, HostMsg, Welcome};
use crate::transport::listen;

fn welcome(format: Format, file: Option<String>) -> HostMsg {
    HostMsg::Welcome(Welcome {
        v: 1,
        profile: "file".to_owned(),
        format,
        width: 9,
        height: 2,
        scale: 1.0,
        stride: 36,
        slots: 2,
        file,
        slot_bytes: 72,
        generation: 1,
        extra: serde_json::Map::new(),
    })
}

#[test]
fn the_fake_clock_moves_only_when_told() {
    let clock = FakeClock::default();
    let start = clock.now();
    assert_eq!(clock.now(), start);
    clock.advance(Duration::from_secs(3));
    assert_eq!(clock.now(), start + Duration::from_secs(3));
}

#[test]
fn the_fake_rng_counts_and_fails_on_request() {
    let rng = FakeRng::default();
    let mut a = [0u8; 3];
    rng.fill(&mut a).unwrap();
    assert_eq!(a, [0, 1, 2]);
    rng.fill(&mut a).unwrap();
    assert_eq!(a, [31, 32, 33]);
    let failing = FakeRng::failing_from(1);
    assert!(failing.fill(&mut a).is_ok());
    assert!(failing.fill(&mut a).is_err());
}

#[test]
fn file_pixels_need_an_open_file() {
    let mut pixels = FilePixels::default();
    assert!(pixels.write_at(0, b"x").is_err());
    assert!(pixels.truncate().is_err());
    assert!(pixels.open("/no/such/frames/file").is_err());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("f");
    std::fs::write(&path, [0u8; 8]).unwrap();
    pixels.open(&path.to_string_lossy()).unwrap();
    pixels.write_at(4, b"abcd").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"\0\0\0\0abcd");
    pixels.truncate().unwrap();
    assert!(std::fs::read(&path).unwrap().is_empty());
}

#[test]
fn the_client_draws_rgba_and_notes_what_goes_wrong() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("f");
    std::fs::write(&path, [0u8; 144]).unwrap();
    let mut client = FakeClient::new(
        "t",
        Script {
            formats: vec!["rgba8".to_owned()],
            ..Script::default()
        },
        Box::new(FilePixels::default()),
    );
    client.take_output();
    client.receive(b"not json\n");
    client.receive(&encode(&welcome(
        Format::Rgba8,
        Some(path.to_string_lossy().into_owned()),
    )));
    assert_eq!(client.errors().len(), 1);
    assert_eq!(client.frames_sent(), 1);
    let bytes = std::fs::read(&path).unwrap();
    // Pixel (8, 1) is a checkerboard cell, in RGBA order.
    let at = 36 + 8 * 4;
    assert_eq!(bytes[at..at + 4], expected_pixel(8, 1, 1));
    // A welcome with no file: the open fails and is noted, and the
    // frame's write fails too.
    let mut client = FakeClient::new("t", Script::default(), Box::new(FilePixels::default()));
    client.receive(&encode(&welcome(Format::Bgra8, None)));
    assert_eq!(client.errors().len(), 2);
    assert!(!client.is_done());
    assert!(client.received().len() == 1);
}

#[test]
fn a_narrow_canvas_carries_no_seq() {
    assert_eq!(decode_seq(&Canvas::new(4, 4)), None);
    let mut canvas = Canvas::new(8, 1);
    canvas.rgba[0] = 5;
    assert_eq!(decode_seq(&canvas), Some(5));
}

#[test]
fn a_fake_app_reports_a_failed_connect() {
    let app = FakeApp::launch(&[], Script::default());
    let report = app.wait(Duration::from_secs(5)).unwrap();
    assert!(report.errors[0].starts_with("could not connect to ``"));
    assert_eq!(report.frames, 0);
}

#[test]
fn a_fake_app_stops_when_the_host_hangs_up() {
    let dir = tempfile::tempdir().unwrap();
    let listener = listen(dir.path()).unwrap();
    let env = vec![
        (crate::ENV_VIEW.to_owned(), listener.address()),
        (crate::ENV_TOKEN.to_owned(), "t".to_owned()),
    ];
    let app = FakeApp::launch(&env, Script::default());
    let conn = listener.accept().unwrap();
    let (_, mut writer) = conn.split().unwrap();
    writer.shutdown();
    drop(writer);
    let deadline = Instant::now() + Duration::from_secs(5);
    let report = app.wait(deadline - Instant::now()).unwrap();
    assert!(report.received.is_empty());
}

#[test]
fn fake_calls_are_recorded() {
    let store = FakeStore::default();
    record(&store.calls, "x".to_owned());
    assert_eq!(calls(&store.calls), vec!["x".to_owned()]);
}

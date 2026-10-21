use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use serde_json::json;

use super::*;
use crate::codec::encode;
use crate::event::{FrameReady, Problem};
use crate::fake::{FakeBackend, FakeStore, calls};
use crate::model::{Layout, MimeClass};
use crate::proto::{
    Button, Cursor, Frame, Key, KeyKind, LogLevel, Pointer, PointerKind, PortMsg, Rect, Wheel,
    WheelUnit,
};

mod arrived;
mod frames;
mod ports;

const TOKEN: &str = "secret-token";

/// A session plus its fake store and the time.
struct T {
    s: Session,
    store: FakeStore,
    now: Instant,
}

fn config() -> SessionConfig {
    SessionConfig::new(TOKEN, Size::new(64, 32, 2.0))
}

fn t_with(config: SessionConfig, backends: Vec<Box<dyn Backend>>) -> T {
    let store = FakeStore::default();
    let s = Session::new(config, "s_test", Box::new(store.clone()), backends);
    T {
        s,
        store,
        now: Instant::now(),
    }
}

fn t() -> T {
    t_with(config(), Vec::new())
}

fn hello() -> AppMsg {
    hello_with(&["bgra8"], &[])
}

fn hello_with(formats: &[&str], profiles: &[&str]) -> AppMsg {
    AppMsg::Hello(Hello {
        v: VERSION,
        token: TOKEN.to_owned(),
        name: "app".to_owned(),
        formats: formats.iter().map(|f| (*f).to_owned()).collect(),
        profiles: profiles.iter().map(|p| (*p).to_owned()).collect(),
    })
}

fn frame(slot: u32, seq: u64, generation: u64) -> AppMsg {
    AppMsg::Frame(Frame {
        slot,
        seq,
        generation,
        damage: None,
    })
}

fn damaged(slot: u32, seq: u64, damage: Vec<Rect>) -> AppMsg {
    AppMsg::Frame(Frame {
        slot,
        seq,
        generation: 1,
        damage: Some(damage),
    })
}

impl T {
    fn send(&mut self, message: &AppMsg) {
        self.s.receive(&encode(message), self.now);
    }

    fn raw(&mut self, bytes: &[u8]) {
        self.s.receive(bytes, self.now);
    }

    fn sent(&mut self) -> Vec<HostMsg> {
        let bytes = self.s.take_output();
        bytes
            .split(|&b| b == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| crate::codec::decode(line).unwrap())
            .collect()
    }

    fn events(&mut self) -> Vec<Event> {
        self.s.take_events()
    }

    fn errors(&mut self) -> Vec<ErrorCode> {
        self.events()
            .into_iter()
            .filter_map(|e| match e {
                Event::Error(p) => Some(p.code),
                _ => None,
            })
            .collect()
    }

    fn advance(&mut self, by: Duration) {
        self.now += by;
        self.s.tick(self.now);
    }

    /// Connected and welcomed, with output and events cleared.
    fn live(mut self) -> Self {
        self.s.connect(self.now);
        self.send(&hello());
        self.sent();
        self.events();
        self
    }
}

fn welcome(sent: &[HostMsg]) -> crate::proto::Welcome {
    sent.iter()
        .find_map(|m| match m {
            HostMsg::Welcome(w) => Some(w.clone()),
            _ => None,
        })
        .unwrap()
}

#[test]
fn a_new_session_waits_and_reports_its_descriptor() {
    let mut t = t();
    assert_eq!(t.s.surface(), "s_test");
    assert!(!t.s.connected());
    let descriptor = t.s.descriptor().clone();
    assert_eq!(descriptor.status, Status::Waiting);
    assert_eq!(
        (descriptor.width, descriptor.height, descriptor.generation),
        (64, 32, 0)
    );
    assert_eq!(t.events(), vec![Event::Descriptor(descriptor)]);
    assert_eq!(t.s.deadline(), None);
}

#[test]
fn a_good_hello_is_welcomed_with_the_first_supported_format() {
    let mut t = t();
    t.events();
    t.s.connect(t.now);
    assert!(t.s.connected());
    t.send(&hello_with(&["yuv", "rgba8", "bgra8"], &["iosurface"]));
    let sent = t.sent();
    let w = welcome(&sent);
    assert_eq!(w.profile, "file");
    assert_eq!(w.format, Format::Rgba8);
    assert_eq!((w.width, w.height, w.scale, w.stride), (64, 32, 2.0, 256));
    assert_eq!((w.slots, w.slot_bytes, w.generation), (3, 256 * 32, 1));
    assert_eq!(w.file.as_deref(), Some("fake/f1"));
    assert!(w.extra.is_empty());
    assert_eq!(calls(&t.store.calls), vec!["create 1 64x32"]);
    let events = t.events();
    assert!(
        matches!(&events[..], [Event::Descriptor(d)] if d.status == Status::Live
        && d.profile == "file" && d.format == Some(Format::Rgba8) && d.generation == 1)
    );
}

#[test]
fn a_wrong_token_is_refused() {
    let mut t = t();
    t.s.connect(t.now);
    let mut bad = hello();
    if let AppMsg::Hello(h) = &mut bad {
        h.token = "secret-tokeX".to_owned();
    }
    t.send(&bad);
    assert!(matches!(
        &t.sent()[..],
        [HostMsg::Refuse {
            code: RefuseCode::BadToken,
            ..
        }]
    ));
    let events = t.events();
    assert!(events.contains(&Event::Ended(EndReason::Refused)));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Error(p) if p.code == ErrorCode::BadToken))
    );
    assert!(t.s.take_close());
    assert!(!t.s.take_close());
    assert!(!t.s.connected());
}

#[test]
fn a_token_with_the_right_prefix_but_wrong_length_is_refused() {
    let mut t = t();
    t.s.connect(t.now);
    let mut bad = hello();
    if let AppMsg::Hello(h) = &mut bad {
        h.token = format!("{TOKEN}x");
    }
    t.send(&bad);
    assert_eq!(t.errors(), vec![ErrorCode::BadToken]);
}

#[test]
fn another_major_version_is_refused() {
    let mut t = t();
    t.s.connect(t.now);
    let mut bad = hello();
    if let AppMsg::Hello(h) = &mut bad {
        h.v = 2;
    }
    t.send(&bad);
    assert!(
        matches!(&t.sent()[..], [HostMsg::Refuse { code: RefuseCode::Version, message }] if message.contains("v2"))
    );
    assert_eq!(t.errors(), vec![ErrorCode::Version]);
}

#[test]
fn a_hello_without_a_supported_format_is_refused() {
    let mut t = t();
    t.s.connect(t.now);
    t.send(&hello_with(&["yuv420"], &[]));
    assert!(matches!(
        &t.sent()[..],
        [HostMsg::Refuse {
            code: RefuseCode::BadHello,
            ..
        }]
    ));
    assert_eq!(t.errors(), vec![ErrorCode::BadHello]);
}

#[test]
fn the_first_message_must_be_hello() {
    let mut t = t();
    t.s.connect(t.now);
    t.send(&AppMsg::Title {
        text: "early".to_owned(),
    });
    assert!(
        matches!(&t.sent()[..], [HostMsg::Refuse { code: RefuseCode::BadHello, message }] if message.contains("title"))
    );
}

#[test]
fn garbage_instead_of_hello_is_refused() {
    let mut t = t();
    t.s.connect(t.now);
    t.raw(b"\xff\xfe nope\n");
    assert!(
        matches!(&t.sent()[..], [HostMsg::Refuse { code: RefuseCode::BadHello, message }] if message.contains("UTF-8"))
    );
}

#[test]
fn no_hello_in_time_is_refused_and_closed() {
    let mut t = t();
    t.s.connect(t.now);
    assert_eq!(t.s.deadline(), Some(t.now + Duration::from_secs(2)));
    t.events();
    t.advance(Duration::from_millis(1999));
    assert!(t.sent().is_empty());
    t.advance(Duration::from_millis(1));
    assert!(
        matches!(&t.sent()[..], [HostMsg::Refuse { code: RefuseCode::BadHello, message }] if message.contains("2000 ms"))
    );
    let events = t.events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Error(p) if p.code == ErrorCode::HelloTimeout))
    );
    assert!(events.contains(&Event::Ended(EndReason::Refused)));
}

#[test]
fn a_frames_file_that_cant_be_created_refuses_with_host() {
    let mut t = t();
    t.store.fail_create.store(true, Ordering::SeqCst);
    t.s.connect(t.now);
    t.send(&hello());
    assert!(matches!(
        &t.sent()[..],
        [HostMsg::Refuse {
            code: RefuseCode::Host,
            ..
        }]
    ));
    assert_eq!(t.errors(), vec![ErrorCode::Io, ErrorCode::Io]);
}

#[test]
fn malformed_and_repeated_messages_after_welcome_are_reported_and_dropped() {
    let mut t = t().live();
    t.raw(b"{\"t\":\"frame\",\"slot\":\"zero\"}\n");
    t.raw(b"\xff\n");
    t.send(&hello());
    t.raw(b"{\"t\":\"from_the_future\",\"x\":1}\n");
    assert_eq!(
        t.errors(),
        vec![
            ErrorCode::BadMessage,
            ErrorCode::BadMessage,
            ErrorCode::BadMessage
        ]
    );
    assert!(t.s.connected());
}

#[test]
fn title_cursor_and_log_reach_the_embedder_sanitised() {
    let mut t = t().live();
    t.send(&AppMsg::Title {
        text: "Level\u{7} 3".to_owned(),
    });
    t.send(&AppMsg::Title {
        text: "Level 3".to_owned(),
    });
    t.send(&AppMsg::Cursor {
        shape: Cursor::Hidden,
    });
    t.send(&AppMsg::Log {
        level: LogLevel::Warn,
        text: format!("a\nb{}", "x".repeat(5000)),
    });
    let events = t.events();
    assert_eq!(events[0], Event::Title("Level 3".to_owned()));
    assert_eq!(events[1], Event::Cursor(Cursor::Hidden));
    let Event::Log { level, text } = &events[2] else {
        unreachable!()
    };
    assert_eq!(*level, LogLevel::Warn);
    assert_eq!(text.chars().count(), 4096);
    assert!(text.starts_with("abx"));
    assert_eq!(events.len(), 3);
}

#[test]
fn bye_from_the_app_ends_the_connection() {
    let mut t = t().live();
    t.send(&AppMsg::Bye {});
    let events = t.events();
    assert!(events.contains(&Event::Ended(EndReason::AppBye)));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Descriptor(d) if d.status == Status::Waiting))
    );
    assert!(t.s.take_close());
    // Bytes after the end go nowhere.
    t.send(&frame(0, 1, 1));
    assert!(t.events().is_empty());
}

#[test]
fn a_second_connection_ends_the_first() {
    let mut t = t().live();
    t.s.connect(t.now);
    assert!(t.events().contains(&Event::Ended(EndReason::Disconnected)));
    t.send(&hello());
    // Each connection is a new generation and file.
    assert_eq!(welcome(&t.sent()).generation, 2);
}

#[test]
fn a_disconnect_mid_line_is_reported() {
    let mut t = t().live();
    t.raw(b"{\"t\":\"fra");
    t.s.disconnected(t.now);
    let events = t.events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Error(p) if p.code == ErrorCode::BadMessage))
    );
    assert!(events.contains(&Event::Ended(EndReason::Disconnected)));
    // Disconnecting again changes nothing.
    t.s.disconnected(t.now);
    assert!(t.events().is_empty());
}

#[test]
fn a_clean_disconnect_just_ends() {
    let mut t = t().live();
    t.s.disconnected(t.now);
    let events = t.events();
    assert!(!events.iter().any(|e| matches!(e, Event::Error(_))));
    assert!(events.contains(&Event::Ended(EndReason::Disconnected)));
}

#[test]
fn a_failed_write_ends_the_connection() {
    let mut t = t().live();
    t.s.write_failed("broken pipe");
    let events = t.events();
    assert!(events.iter().any(|e| matches!(e, Event::Error(p) if p.code == ErrorCode::Io && p.message.contains("broken pipe"))));
    assert!(events.contains(&Event::Ended(EndReason::Io)));
    t.s.write_failed("again");
    assert!(t.events().is_empty());
}

#[test]
fn close_says_bye_and_end_marks_the_view_ended() {
    let mut t = t().live();
    t.s.close(ByeReason::Restart);
    assert_eq!(
        t.sent(),
        vec![HostMsg::Bye {
            reason: ByeReason::Restart
        }]
    );
    assert!(t.events().contains(&Event::Ended(EndReason::Closed)));
    // Closing during the handshake sends no bye.
    t.s.connect(t.now);
    t.s.end();
    assert!(t.sent().is_empty());
    let events = t.events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Descriptor(d) if d.status == Status::Ended))
    );
}

#[test]
fn more_than_2000_messages_a_second_breaks_the_limit() {
    let mut t = t().live();
    let line = encode(&AppMsg::Unknown);
    let many: Vec<u8> = line
        .iter()
        .copied()
        .cycle()
        .take(line.len() * 1999)
        .collect();
    t.raw(&many);
    assert!(t.events().is_empty());
    t.advance(Duration::from_secs(1));
    // A new second: the window starts again.
    t.raw(&many);
    t.raw(&line);
    t.raw(&line);
    assert_eq!(
        t.sent(),
        vec![HostMsg::Bye {
            reason: ByeReason::Limits
        }]
    );
    let events = t.events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Error(p) if p.code == ErrorCode::Limits))
    );
    assert!(events.contains(&Event::Ended(EndReason::Limits)));
}

#[test]
fn a_line_past_the_hard_cap_breaks_the_limit() {
    let mut t = t().live();
    t.raw(&vec![b'x'; crate::codec::MAX_LONG_LINE + 1]);
    assert_eq!(
        t.sent(),
        vec![HostMsg::Bye {
            reason: ByeReason::Limits
        }]
    );
}

#[test]
fn only_emit_lines_may_pass_64_kib() {
    let mut t = t_with(
        {
            let mut c = config();
            c.ports = Ports::default().output("blob", "text/plain");
            c
        },
        Vec::new(),
    )
    .live();
    t.send(&AppMsg::Emit(PortMsg {
        name: "blob".to_owned(),
        mime: "text/plain".to_owned(),
        data: Some(json!("y".repeat(100 * 1024))),
        base64: None,
    }));
    assert!(matches!(&t.events()[..], [Event::Emit { port, .. }] if port == "blob"));
    t.send(&AppMsg::Title {
        text: "x".repeat(70 * 1024),
    });
    assert_eq!(
        t.sent(),
        vec![HostMsg::Bye {
            reason: ByeReason::Limits
        }]
    );
    assert!(
        t.events()
            .iter()
            .any(|e| matches!(e, Event::Error(p) if p.message.contains("a title line")))
    );
}

#[test]
fn input_is_coalesced_and_keys_need_focus() {
    let mut t = t();
    // Before a connection only focus is remembered.
    t.s.input(vec![Input::Focus(true)]);
    assert!(t.s.take_output().is_empty());
    let mut t = t.live();
    let _ = &mut t;
    let pointer = |kind, x: f64| {
        Input::Pointer(Pointer {
            kind,
            x,
            y: 1.0,
            button: None,
            buttons: vec![Button::Left],
            mods: Vec::new(),
        })
    };
    let key = Input::Key(Key {
        kind: KeyKind::Down,
        code: "KeyW".to_owned(),
        repeat: false,
        mods: Vec::new(),
    });
    let wheel = |dy: f64| {
        Input::Wheel(Wheel {
            dx: 0.0,
            dy,
            unit: WheelUnit::Pixels,
            x: 1.0,
            y: 1.0,
            mods: Vec::new(),
        })
    };
    t.s.input(vec![
        pointer(PointerKind::Move, 1.0),
        pointer(PointerKind::Move, 2.0),
        pointer(PointerKind::Down, 2.0),
        pointer(PointerKind::Move, f64::NAN),
        pointer(PointerKind::Move, 3.0),
        wheel(f64::INFINITY),
        wheel(-3.0),
        key.clone(),
        Input::Text("é".to_owned()),
        Input::Focus(false),
        key.clone(),
        Input::Text("lost".to_owned()),
    ]);
    let kinds: Vec<String> = t
        .sent()
        .iter()
        .map(|m| match m {
            HostMsg::Pointer(p) => format!("pointer {:?} {}", p.kind, p.x),
            other => other.kind().to_owned(),
        })
        .collect();
    assert_eq!(
        kinds,
        vec![
            "pointer Down 2",
            "pointer Move 3",
            "wheel",
            "key",
            "text",
            "focus"
        ]
    );
}

#[test]
fn welcome_restates_focus() {
    let mut t = t();
    t.s.input(vec![Input::Focus(true)]);
    t.s.connect(t.now);
    t.send(&hello());
    let sent = t.sent();
    assert_eq!(sent.last(), Some(&HostMsg::Focus { focused: true }));
}

#[test]
fn the_slot_count_is_clamped() {
    let mut c = config();
    c.slots = 9;
    let mut t = t_with(c, Vec::new());
    t.s.connect(t.now);
    t.send(&hello());
    assert_eq!(welcome(&t.sent()).slots, 3);
}

#[test]
fn deadline_is_the_earliest_timer() {
    let mut t = t().live();
    let stall = t.now + Duration::from_secs(5);
    assert_eq!(t.s.deadline(), Some(stall));
    t.s.resize(Size::new(10, 10, 1.0), t.now);
    t.s.resize(Size::new(11, 11, 1.0), t.now);
    assert_eq!(t.s.deadline(), Some(t.now + Duration::from_millis(50)));
}

#[test]
fn problems_carry_their_hint() {
    let problem = Problem::new(ErrorCode::BadFrame, "m", "h".to_owned());
    assert_eq!(
        (problem.message.as_str(), problem.hint.as_str()),
        ("m", "h")
    );
    assert_eq!(MimeClass::of("text/plain"), MimeClass::Text);
    let _ = FrameReady {
        slot: 0,
        generation: 1,
        seq: 1,
        damage: None,
        layout: Layout::new("file", Format::Bgra8, Size::new(1, 1, 1.0), 2),
        dropped: 0,
    };
}

#[test]
fn backends_are_negotiated_by_the_hosts_preference() {
    let gpu = FakeBackend::new("iosurface");
    let mut c = config();
    c.profiles = vec!["dxgi".to_owned(), "iosurface".to_owned(), "file".to_owned()];
    let mut t = t_with(c.clone(), vec![Box::new(gpu.clone())]);
    t.s.connect(t.now);
    t.send(&hello_with(&["bgra8"], &["dxgi", "iosurface"]));
    let w = welcome(&t.sent());
    assert_eq!(w.profile, "iosurface");
    assert_eq!(w.file, None);
    assert_eq!(w.extra.get("mach"), Some(&json!("fake.1")));
    assert_eq!(calls(&gpu.calls), vec!["create 1 iosurface"]);
    assert!(calls(&t.store.calls).is_empty());

    // The app didn't offer it: file.
    let mut t = t_with(c.clone(), vec![Box::new(FakeBackend::new("iosurface"))]);
    t.s.connect(t.now);
    t.send(&hello());
    assert_eq!(welcome(&t.sent()).profile, "file");

    // The host's list without file and no match still falls back to file.
    c.profiles = vec!["dxgi".to_owned()];
    let mut t = t_with(c, vec![Box::new(FakeBackend::new("iosurface"))]);
    t.s.connect(t.now);
    t.send(&hello_with(&["bgra8"], &["iosurface"]));
    assert_eq!(welcome(&t.sent()).profile, "file");
}

#[test]
fn a_backend_that_fails_to_set_up_falls_back_to_file() {
    let gpu = FakeBackend::new("iosurface");
    gpu.fail_create.store(true, Ordering::SeqCst);
    let mut c = config();
    c.profiles = vec!["iosurface".to_owned()];
    let mut t = t_with(c, vec![Box::new(gpu)]);
    t.s.connect(t.now);
    t.send(&hello_with(&["bgra8"], &["iosurface"]));
    let w = welcome(&t.sent());
    assert_eq!(
        (w.profile.as_str(), w.file.as_deref()),
        ("file", Some("fake/f1"))
    );
    assert_eq!(t.errors(), vec![ErrorCode::Backend]);
}

#[test]
fn a_backend_carries_frames_and_falls_back_when_one_fails() {
    let gpu = FakeBackend::new("iosurface");
    let mut c = config();
    c.profiles = vec!["iosurface".to_owned()];
    let mut t = t_with(c, vec![Box::new(gpu.clone())]);
    t.s.connect(t.now);
    t.send(&hello_with(&["bgra8"], &["iosurface"]));
    t.sent();
    t.events();
    t.send(&frame(0, 1, 1));
    assert_eq!(t.sent(), vec![HostMsg::Release { slot: 0 }]);
    assert!(matches!(&t.events()[..], [Event::FrameReady(r)] if r.layout.profile == "iosurface"));
    gpu.fail_frame.store(true, Ordering::SeqCst);
    t.send(&frame(1, 2, 1));
    let sent = t.sent();
    assert!(matches!(&sent[..], [HostMsg::Resize(r)]
        if r.profile.as_deref() == Some("file") && r.file.as_deref() == Some("fake/f2") && r.generation == 2));
    assert!(t.errors().contains(&ErrorCode::Backend));
    assert_eq!(
        calls(&gpu.calls),
        vec!["create 1 iosurface", "frame 0 None", "frame 1 None"]
    );
    // A resize on the GPU profile keeps it, with the backend's fields.
    let gpu = FakeBackend::new("iosurface");
    let mut c = config();
    c.profiles = vec!["iosurface".to_owned()];
    let mut t = t_with(c, vec![Box::new(gpu.clone())]);
    t.s.connect(t.now);
    t.send(&hello_with(&["bgra8"], &["iosurface"]));
    t.sent();
    t.s.resize(Size::new(20, 20, 1.0), t.now);
    assert!(
        matches!(&t.sent()[..], [HostMsg::Resize(r)] if r.profile.is_none() && r.extra.get("mach") == Some(&json!("fake.2")))
    );
}

#[test]
fn a_backends_handles_go_with_the_line_announcing_its_generation() {
    let gpu = FakeBackend::new("dmabuf");
    gpu.send_handles.store(true, Ordering::SeqCst);
    let mut c = config();
    c.profiles = vec!["dmabuf".to_owned()];
    let mut t = t_with(c, vec![Box::new(gpu.clone())]);
    t.s.input(vec![Input::Focus(true)]);
    t.s.connect(t.now);
    t.send(&hello_with(&["bgra8"], &["dmabuf"]));
    let (bytes, handles) = t.s.take_output_with_handles();
    assert!(matches!(&handles[..], [(0, one)] if one.len() == 1));
    assert!(bytes.starts_with(b"{\"t\":\"welcome\""));
    // A resize's handles start at its own line; take_output drops them.
    t.s.receive(&encode(&frame(0, 1, 1)), t.now);
    t.s.resize(Size::new(20, 20, 1.0), t.now);
    let (bytes, handles) = t.s.take_output_with_handles();
    let at = handles[0].0;
    assert!(bytes[at..].starts_with(b"{\"t\":\"resize\"") && at > 0);
    t.now += Duration::from_secs(1);
    t.s.resize(Size::new(30, 20, 1.0), t.now);
    assert!(!t.s.take_output().is_empty());
    assert!(t.s.take_output_with_handles().1.is_empty());
    // A backend without handles adds none.
    gpu.send_handles.store(false, Ordering::SeqCst);
    t.now += Duration::from_secs(1);
    t.s.resize(Size::new(40, 20, 1.0), t.now);
    assert!(!t.s.take_output_with_handles().0.is_empty());
    t.now += Duration::from_secs(1);
    t.s.resize(Size::new(50, 20, 1.0), t.now);
    assert!(t.s.take_output_with_handles().1.is_empty());
}

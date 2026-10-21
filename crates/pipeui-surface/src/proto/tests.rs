use serde_json::json;

use super::*;
use crate::codec::{decode, encode};

fn app_samples() -> Vec<AppMsg> {
    vec![
        AppMsg::Hello(Hello {
            v: 1,
            token: "t".to_owned(),
            name: "n".to_owned(),
            formats: vec!["bgra8".to_owned()],
            profiles: Vec::new(),
        }),
        AppMsg::Frame(Frame {
            slot: 0,
            seq: 1,
            generation: 1,
            damage: Some(vec![Rect::new(1, 2, 3, 4)]),
        }),
        AppMsg::Emit(PortMsg {
            name: "selection".to_owned(),
            mime: "application/json".to_owned(),
            data: Some(json!({"id": 1})),
            base64: None,
        }),
        AppMsg::Title {
            text: "Level 3".to_owned(),
        },
        AppMsg::Cursor {
            shape: Cursor::Grab,
        },
        AppMsg::Log {
            level: LogLevel::Error,
            text: "x".to_owned(),
        },
        AppMsg::Bye {},
    ]
}

fn host_samples() -> Vec<HostMsg> {
    let mut extra = Map::new();
    extra.insert("mach".to_owned(), json!("svc"));
    vec![
        HostMsg::Welcome(Welcome {
            v: 1,
            profile: "file".to_owned(),
            format: Format::Bgra8,
            width: 2,
            height: 2,
            scale: 2.0,
            stride: 8,
            slots: 3,
            file: Some("/f".to_owned()),
            slot_bytes: 16,
            generation: 1,
            extra: extra.clone(),
        }),
        HostMsg::Refuse {
            code: RefuseCode::Host,
            message: "m".to_owned(),
        },
        HostMsg::Release { slot: 1 },
        HostMsg::Shown { seq: 4 },
        HostMsg::Resize(Resize {
            width: 3,
            height: 3,
            scale: 1.0,
            stride: 12,
            slot_bytes: 36,
            file: None,
            generation: 2,
            profile: Some("file".to_owned()),
            extra,
        }),
        HostMsg::Pointer(Pointer {
            kind: PointerKind::Down,
            x: 1.5,
            y: 2.0,
            button: Some(Button::Middle),
            buttons: vec![Button::Back, Button::Forward, Button::Right],
            mods: vec![Mod::Shift, Mod::Ctrl, Mod::Alt, Mod::Meta],
        }),
        HostMsg::Wheel(Wheel {
            dx: 0.0,
            dy: 1.0,
            unit: WheelUnit::Lines,
            x: 0.0,
            y: 0.0,
            mods: Vec::new(),
        }),
        HostMsg::Key(Key {
            kind: KeyKind::Up,
            code: "Escape".to_owned(),
            repeat: true,
            mods: Vec::new(),
        }),
        HostMsg::Text {
            text: "é".to_owned(),
        },
        HostMsg::Focus { focused: true },
        HostMsg::Visible { visible: false },
        HostMsg::Port(PortMsg {
            name: "blob".to_owned(),
            mime: "image/png".to_owned(),
            data: None,
            base64: Some("AQID".to_owned()),
        }),
        HostMsg::Bye {
            reason: ByeReason::Restart,
        },
    ]
}

#[test]
fn every_message_round_trips_and_names_its_type() {
    for message in app_samples() {
        let line = encode(&message);
        let text = std::str::from_utf8(&line).unwrap();
        assert!(
            text.contains(&format!("\"t\":\"{}\"", message.kind())),
            "{text}"
        );
        assert_eq!(
            decode::<AppMsg>(line.strip_suffix(b"\n").unwrap()),
            Ok(message)
        );
    }
    for message in host_samples() {
        let line = encode(&message);
        let text = std::str::from_utf8(&line).unwrap();
        assert!(
            text.contains(&format!("\"t\":\"{}\"", message.kind())),
            "{text}"
        );
        assert_eq!(
            decode::<HostMsg>(line.strip_suffix(b"\n").unwrap()),
            Ok(message)
        );
    }
}

#[test]
fn every_message_type_is_in_the_protocol_text() {
    let kinds = app_samples()
        .iter()
        .map(AppMsg::kind)
        .chain(host_samples().iter().map(HostMsg::kind))
        .collect::<Vec<_>>();
    assert_eq!(kinds.len(), 20);
    for kind in kinds {
        assert!(
            crate::PROTOCOL.contains(&format!("{{\"t\":\"{kind}\"")),
            "the protocol text has no {{\"t\":\"{kind}\"…}} example"
        );
    }
}

#[test]
fn unknown_types_and_fields_are_ignored() {
    assert_eq!(
        decode::<AppMsg>(br#"{"t":"later","x":1}"#),
        Ok(AppMsg::Unknown)
    );
    assert_eq!(decode::<HostMsg>(br#"{"t":"later"}"#), Ok(HostMsg::Unknown));
    assert_eq!(AppMsg::Unknown.kind(), "unknown");
    assert_eq!(HostMsg::Unknown.kind(), "unknown");
    assert_eq!(
        decode::<AppMsg>(br#"{"t":"bye","why":"done"}"#),
        Ok(AppMsg::Bye {})
    );
    let title: AppMsg = decode(br#"{"text":"a","t":"title","colour":"red"}"#).unwrap();
    assert_eq!(
        title,
        AppMsg::Title {
            text: "a".to_owned()
        }
    );
}

#[test]
fn malformed_messages_say_what_is_wrong() {
    assert!(
        decode::<AppMsg>(br#"{"text":"a"}"#)
            .unwrap_err()
            .contains("missing field `t`")
    );
    assert!(decode::<AppMsg>(br#"{"t":"cursor","shape":"wait"}"#).is_err());
    assert!(decode::<HostMsg>(b"\xff").unwrap_err().contains("UTF-8"));
    assert!(decode::<AppMsg>(b"\xff").unwrap_err().contains("UTF-8"));
}

#[test]
fn a_hello_needs_only_v_token_and_formats() {
    let hello: AppMsg = decode(br#"{"t":"hello","v":1,"token":"x","formats":["rgba8"]}"#).unwrap();
    let AppMsg::Hello(hello) = hello else {
        unreachable!()
    };
    assert_eq!((hello.name.as_str(), hello.profiles.len()), ("", 0));
    assert!(decode::<AppMsg>(br#"{"t":"hello","v":1,"token":"x"}"#).is_err());
}

#[test]
fn null_data_counts_as_present() {
    let emit: AppMsg =
        decode(br#"{"t":"emit","name":"a","mime":"application/json","data":null}"#).unwrap();
    assert!(matches!(
        emit,
        AppMsg::Emit(PortMsg {
            data: Some(serde_json::Value::Null),
            base64: None,
            ..
        })
    ));
    let emit: AppMsg =
        decode(br#"{"t":"emit","name":"a","mime":"image/png","base64":"AA=="}"#).unwrap();
    assert!(matches!(emit, AppMsg::Emit(PortMsg { data: None, .. })));
}

#[test]
fn the_extra_fields_of_a_gpu_profile_ride_along() {
    let line = br#"{"t":"welcome","v":1,"profile":"iosurface","format":"bgra8","width":1,"height":1,"scale":1,"stride":4,"slots":2,"slot_bytes":4,"generation":1,"mach":"svc"}"#;
    let HostMsg::Welcome(welcome) = decode::<HostMsg>(line).unwrap() else {
        unreachable!()
    };
    assert_eq!(welcome.file, None);
    assert_eq!(welcome.extra.len(), 1);
    assert_eq!(welcome.extra.get("mach"), Some(&json!("svc")));
}

#[test]
fn rects_fit_inside_the_frame() {
    assert!(Rect::new(0, 0, 4, 4).fits(4, 4));
    assert!(!Rect::new(1, 0, 4, 4).fits(4, 4));
    assert!(!Rect::new(0, 1, 4, 4).fits(4, 4));
    assert!(!Rect::new(0, 0, 0, 4).fits(4, 4));
    assert!(!Rect::new(0, 0, 4, 0).fits(4, 4));
    assert!(!Rect::new(u32::MAX, 0, u32::MAX, 1).fits(4, 4));
    assert_eq!(<[u32; 4]>::from(Rect::new(1, 2, 3, 4)), [1, 2, 3, 4]);
}

#[test]
fn formats_parse_by_name() {
    assert_eq!(Format::parse("bgra8"), Some(Format::Bgra8));
    assert_eq!(Format::parse("rgba8"), Some(Format::Rgba8));
    assert_eq!(Format::parse("rgb10a2"), None);
}

#[test]
fn every_cursor_shape_and_level_has_a_wire_name() {
    let shapes = [
        Cursor::Default,
        Cursor::Pointer,
        Cursor::Text,
        Cursor::Crosshair,
        Cursor::Grab,
        Cursor::Grabbing,
        Cursor::Move,
        Cursor::Hidden,
    ];
    let names: Vec<String> = shapes
        .iter()
        .map(|s| serde_json::to_string(s).unwrap())
        .collect();
    assert_eq!(names.last().unwrap(), "\"none\"");
    for name in names {
        assert!(crate::PROTOCOL.contains(name.trim_matches('"')));
    }
    for level in [LogLevel::Info, LogLevel::Warn] {
        assert!(serde_json::to_string(&level).is_ok());
    }
    for kind in [
        PointerKind::Move,
        PointerKind::Up,
        PointerKind::Enter,
        PointerKind::Leave,
        PointerKind::Cancel,
    ] {
        assert!(serde_json::to_string(&kind).is_ok());
    }
    for code in [
        RefuseCode::BadToken,
        RefuseCode::Version,
        RefuseCode::Busy,
        RefuseCode::Limits,
        RefuseCode::BadHello,
    ] {
        assert!(serde_json::to_string(&code).is_ok());
    }
    for reason in [ByeReason::Closed, ByeReason::Limits] {
        assert!(serde_json::to_string(&reason).is_ok());
    }
    assert!(serde_json::to_string(&WheelUnit::Pixels).is_ok());
    assert!(serde_json::to_string(&KeyKind::Down).is_ok());
    assert!(serde_json::to_string(&Button::Left).is_ok());
}

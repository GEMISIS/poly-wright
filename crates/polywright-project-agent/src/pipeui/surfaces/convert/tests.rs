use pipeui_core::wellknown::{Cursor, Profile};
use pipeui_surface::{InPort, OutPort};
use serde_json::json;

use super::*;

fn hub_descriptor(status: Status, profile: &str, format: Option<Format>) -> Descriptor {
    Descriptor {
        surface: "s_abc".to_owned(),
        status,
        profile: profile.to_owned(),
        format,
        width: 640,
        height: 480,
        scale: 2.0,
        generation: 3,
    }
}

#[test]
fn descriptors_carry_their_panel_command_and_problem() {
    let problem = SurfaceProblem {
        code: "timeout".to_owned(),
        message: "never connected".to_owned(),
    };
    let live = hub_descriptor(Status::Live, "iosurface", Some(Format::Rgba8));
    let shown = descriptor(&live, "game-preview", "game", Some(problem.clone()));
    assert_eq!(
        shown,
        SurfaceDescriptor {
            surface: "s_abc".to_owned(),
            panel: "game-preview".to_owned(),
            producer: "game".to_owned(),
            profile: Profile::Iosurface,
            width: 640,
            height: 480,
            scale: 2.0,
            format: PixelFormat::Rgba8,
            generation: 3,
            status: SurfaceStatus::Live,
            error: Some(problem),
            title: None,
        }
    );
    let cases = [
        (Status::Waiting, "", None, SurfaceStatus::Waiting),
        (
            Status::Stalled,
            "file",
            Some(Format::Bgra8),
            SurfaceStatus::Stalled,
        ),
        (Status::Ended, "warp-drive", None, SurfaceStatus::Ended),
    ];
    for (status, profile, format, want) in cases {
        let shown = descriptor(&hub_descriptor(status, profile, format), "p", "n", None);
        assert_eq!(
            (shown.status, shown.profile, shown.format),
            (want, Profile::File, PixelFormat::Bgra8)
        );
    }
}

#[test]
fn emits_keep_the_type_the_app_gave() {
    let json_mime = "application/json";
    let SurfaceEvent::Emit { port, payload } = emit(
        "selection".to_owned(),
        json_mime,
        PortData::Json(json!({"id": 4})),
    ) else {
        unreachable!("an emit")
    };
    assert_eq!(port, "selection");
    assert_eq!(payload, Payload::json(&json!({"id": 4})));
    let text = emit("name".to_owned(), "text/plain", PortData::Text("hi".into()));
    assert_eq!(
        text,
        SurfaceEvent::Emit {
            port: "name".to_owned(),
            payload: Payload::text("hi"),
        }
    );
    let bytes = emit("shot".to_owned(), "not a mime", PortData::Bytes(vec![1, 2]));
    assert_eq!(
        bytes,
        SurfaceEvent::Emit {
            port: "shot".to_owned(),
            payload: Payload::new(Mime::octet_stream(), vec![1u8, 2].into()),
        }
    );
}

#[test]
fn cursors_logs_and_problems_read_as_the_pipe_model_has_them() {
    assert_eq!(
        cursor(proto::Cursor::Hidden),
        SurfaceEvent::Cursor(Cursor::Hidden)
    );
    assert_eq!(
        cursor(proto::Cursor::Grab),
        SurfaceEvent::Cursor(Cursor::Grab)
    );
    let levels = [
        (proto::LogLevel::Info, LogLevel::Info),
        (proto::LogLevel::Warn, LogLevel::Warn),
        (proto::LogLevel::Error, LogLevel::Error),
    ];
    for (from, to) in levels {
        assert_eq!(
            log(from, "x".to_owned()),
            SurfaceEvent::Log {
                level: to,
                text: "x".to_owned()
            }
        );
    }
    let kinds = [
        (ErrorCode::Io, PortErrorKind::Io),
        (ErrorCode::FramesFile, PortErrorKind::Io),
        (ErrorCode::BadFrame, PortErrorKind::Invalid),
    ];
    for (code, kind) in kinds {
        let found = Problem::new(code, "it broke", "fix it");
        assert_eq!(
            problem(&found),
            SurfaceEvent::Error(PortError::new(kind, "it broke; fix it"))
        );
    }
}

#[test]
fn every_end_but_the_host_s_own_is_a_log_line() {
    assert_eq!(ended(EndReason::Closed), None);
    let reasons = [
        (EndReason::AppBye, LogLevel::Info),
        (EndReason::Disconnected, LogLevel::Warn),
        (EndReason::Refused, LogLevel::Warn),
        (EndReason::Limits, LogLevel::Warn),
        (EndReason::FramesFile, LogLevel::Warn),
        (EndReason::Io, LogLevel::Warn),
    ];
    for (reason, want) in reasons {
        let Some(SurfaceEvent::Log { level, text }) = ended(reason) else {
            unreachable!("a log line")
        };
        assert_eq!(level, want);
        assert!(text.contains("live view"), "{text}");
    }
}

#[test]
fn declared_ports_lose_their_parameters_and_streams_become_events() {
    let declared: DeclaredPorts = serde_json::from_value(json!({
        "in": {
            "level": "text/plain",
            "patch": {"mime": "application/json", "mode": "event"},
            "lines": {"mime": "text/plain", "mode": "stream"}
        },
        "out": {"selection": "application/json; schema=selection"}
    }))
    .unwrap();
    let ports = ports(&declared);
    let input = |name: &str, mime: &str, kind| InPort {
        name: name.to_owned(),
        mime: mime.to_owned(),
        kind,
    };
    assert_eq!(
        ports.inputs,
        vec![
            input("level", "text/plain", PortKind::Value),
            input("lines", "text/plain", PortKind::Event),
            input("patch", "application/json", PortKind::Event),
        ]
    );
    assert_eq!(
        ports.outputs,
        vec![OutPort {
            name: "selection".to_owned(),
            mime: "application/json".to_owned(),
        }]
    );
}

fn arrived(value: serde_json::Value) -> Result<Arrived, String> {
    input(&Payload::json(&value))
}

#[test]
fn input_arrives_as_the_protocol_spells_it() {
    let messages = [
        json!({"t": "pointer", "kind": "down", "button": "left", "x": 1.5, "y": 2.0, "buttons": [], "mods": ["shift"]}),
        json!({"t": "wheel", "dx": 0.0, "dy": -3.0, "unit": "lines", "x": 1.0, "y": 1.0, "mods": []}),
        json!({"t": "key", "kind": "up", "code": "KeyW", "repeat": false, "mods": []}),
        json!({"t": "text", "text": "hé"}),
        json!({"t": "focus", "focused": true}),
    ];
    for message in messages {
        let Ok(Arrived::Input(input)) = arrived(message.clone()) else {
            unreachable!("{message} is input")
        };
        assert_eq!(serde_json::to_value(input.message()).unwrap(), message);
    }
    assert_eq!(
        arrived(json!({"t": "visible", "visible": false})),
        Ok(Arrived::Visible(false))
    );
}

#[test]
fn what_isnt_input_is_refused_with_why() {
    let refused = [
        json!({"t": "visible"}),
        json!({"t": "warp"}),
        json!({"kind": "move"}),
        json!({"t": "pointer", "kind": "sideways", "x": 0.0, "y": 0.0}),
    ];
    for value in refused {
        assert!(arrived(value.clone()).is_err(), "{value}");
    }
    let bytes = Payload::new(Mime::json(), vec![0xff].into());
    assert!(input(&bytes).is_err());
}

#[test]
fn sizes_values_and_variables_reach_the_app() {
    let size_value = json!({"width": 800, "height": 600, "scale": 2.0});
    assert_eq!(
        size(&Payload::json(&size_value)),
        Ok(Size::new(800, 600, 2.0))
    );
    assert!(size(&Payload::text("big")).is_err());
    let ports = Ports::default()
        .input("level", "text/plain", PortKind::Value)
        .input("patch", "application/json", PortKind::Event)
        .input("shot", "image/png", PortKind::Value);
    let value = json!({"a": 1});
    assert_eq!(
        port_data(&ports, "patch", &Payload::json(&value)),
        Some(PortData::Json(value))
    );
    assert_eq!(
        port_data(&ports, "level", &Payload::text("one")),
        Some(PortData::Text("one".to_owned()))
    );
    let bad = Payload::new(Mime::text_plain(), vec![0xff].into());
    assert_eq!(port_data(&ports, "level", &bad), None);
    assert_eq!(port_data(&ports, "patch", &bad), None);
    assert_eq!(
        port_data(&ports, "shot", &bad),
        Some(PortData::Bytes(vec![0xff]))
    );
    assert_eq!(port_data(&ports, "nope", &bad), None);
    let vars = env(&[("A".to_owned(), "1".to_owned())]);
    assert_eq!(vars.get("A").map(String::as_str), Some("1"));
}

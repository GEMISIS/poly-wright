//! Data ports: checking the embedder's posts against the declared in
//! ports, checking the app's emits against the declared out ports, and the
//! wire form of a value.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value;

use crate::codec::MAX_PORT_DATA;
use crate::event::{ErrorCode, Problem};
use crate::model::{MimeClass, PortData, PortKind, Ports};
use crate::proto::PortMsg;
use crate::session::timers::Emit;

/// The declared names, for a hint.
fn names(list: &[&str]) -> String {
    if list.is_empty() {
        "none are declared".to_owned()
    } else {
        format!("the declared ones are {}", list.join(", "))
    }
}

/// The kind of in port `name` is, when `data` fits it.
pub(crate) fn check_post(ports: &Ports, name: &str, data: &PortData) -> Result<PortKind, Problem> {
    let Some(port) = ports.inputs.iter().find(|port| port.name == name) else {
        return Err(Problem::new(
            ErrorCode::BadPort,
            format!("`{name}` is not a declared in port"),
            names(
                &ports
                    .inputs
                    .iter()
                    .map(|port| port.name.as_str())
                    .collect::<Vec<_>>(),
            ),
        ));
    };
    let class = MimeClass::of(&port.mime);
    if data.class() != class {
        return Err(Problem::new(
            ErrorCode::BadPort,
            format!("in port `{name}` is {}", port.mime),
            format!("post {}", class.wire_form()),
        ));
    }
    too_large(ErrorCode::BadPort, "a value for in port", name, data.len())?;
    Ok(port.kind)
}

/// An error when `len` is over the port data limit.
fn too_large(code: ErrorCode, what: &str, name: &str, len: usize) -> Result<(), Problem> {
    if len > MAX_PORT_DATA {
        Err(Problem::new(
            code,
            format!("{what} `{name}` is {len} bytes; the limit is {MAX_PORT_DATA}"),
            "send less, or a path to a file instead of its contents",
        ))
    } else {
        Ok(())
    }
}

/// The app's emit, once it fits a declared out port.
pub(crate) fn check_emit(ports: &Ports, msg: PortMsg) -> Result<Emit, Problem> {
    let name = msg.name;
    let Some(port) = ports.outputs.iter().find(|port| port.name == name) else {
        return Err(Problem::new(
            ErrorCode::BadEmit,
            format!("emit on `{name}`, which is not a declared out port"),
            format!(
                "emit only on ports the panel declares in ports.out; {}",
                names(
                    &ports
                        .outputs
                        .iter()
                        .map(|port| port.name.as_str())
                        .collect::<Vec<_>>()
                )
            ),
        ));
    };
    if port.mime != msg.mime {
        return Err(Problem::new(
            ErrorCode::BadEmit,
            format!(
                "emit on `{name}` has mime {}, but the port is {}",
                msg.mime, port.mime
            ),
            format!("send \"mime\":\"{}\"", port.mime),
        ));
    }
    let class = MimeClass::of(&port.mime);
    let data = match (class, msg.data, msg.base64) {
        (MimeClass::Json, Some(value), None) => PortData::Json(value),
        (MimeClass::Text, Some(Value::String(text)), None) => PortData::Text(text),
        (MimeClass::Binary, None, Some(text)) => {
            PortData::Bytes(STANDARD.decode(text).map_err(|error| {
                Problem::new(
                    ErrorCode::BadEmit,
                    format!("emit on `{name}` has invalid base64: {error}"),
                    "encode the bytes as standard base64, with padding",
                )
            })?)
        }
        _ => {
            return Err(Problem::new(
                ErrorCode::BadEmit,
                format!("emit on `{name}` ({}) has the wrong fields", port.mime),
                format!("send {}, and not the other field", class.wire_form()),
            ));
        }
    };
    too_large(ErrorCode::BadEmit, "an emit on", &name, data.len())?;
    Ok(Emit {
        port: name,
        mime: port.mime.clone(),
        data,
    })
}

/// `data` on the wire, for in port `name`.
pub(crate) fn wire(name: &str, mime: &str, data: &PortData) -> PortMsg {
    let (data, base64) = match data {
        PortData::Json(value) => (Some(value.clone()), None),
        PortData::Text(text) => (Some(Value::String(text.clone())), None),
        PortData::Bytes(bytes) => (None, Some(STANDARD.encode(bytes))),
    };
    PortMsg {
        name: name.to_owned(),
        mime: mime.to_owned(),
        data,
        base64,
    }
}

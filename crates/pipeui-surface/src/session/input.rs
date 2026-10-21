//! Input from the embedder: one host frame's batch, with pointer moves
//! coalesced, non-finite coordinates dropped, and keys and text kept only
//! while the view has focus.

use serde_json::Value;

use crate::proto::{HostMsg, Key, Pointer, PointerKind, Wheel};

/// One input event, in frame pixels.
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    /// A pointer event.
    Pointer(Pointer),
    /// Scrolling.
    Wheel(Wheel),
    /// A key.
    Key(Key),
    /// Committed text.
    Text(String),
    /// Focus gained or lost.
    Focus(bool),
}

impl Input {
    /// The message the host sends for it.
    pub fn message(self) -> HostMsg {
        match self {
            Self::Pointer(pointer) => HostMsg::Pointer(pointer),
            Self::Wheel(wheel) => HostMsg::Wheel(wheel),
            Self::Key(key) => HostMsg::Key(key),
            Self::Text(text) => HostMsg::Text { text },
            Self::Focus(focused) => HostMsg::Focus { focused },
        }
    }
}

/// An input message in the protocol's JSON (as a host's UI spells it, an
/// `live_view`'s `input`), read: input for the app, or the view shown or
/// hidden, which is the host's business.
#[derive(Debug, Clone, PartialEq)]
pub enum Arrived {
    /// Input for the app.
    Input(Input),
    /// The view was shown (`true`) or hidden.
    Visible(bool),
}

impl Arrived {
    /// Read `value`; why not, when it isn't an input message.
    pub fn parse(value: &Value) -> Result<Self, String> {
        let field = |name: &str| value.get(name).cloned().unwrap_or(Value::Null);
        let whole = || value.clone();
        let parsed = match value.get("t").and_then(Value::as_str) {
            Some("pointer") => serde_json::from_value(whole()).map(Input::Pointer),
            Some("wheel") => serde_json::from_value(whole()).map(Input::Wheel),
            Some("key") => serde_json::from_value(whole()).map(Input::Key),
            Some("text") => serde_json::from_value(field("text")).map(Input::Text),
            Some("focus") => serde_json::from_value(field("focused")).map(Input::Focus),
            Some("visible") => {
                let visible = field("visible").as_bool();
                return visible
                    .map(Self::Visible)
                    .ok_or_else(|| "visible needs a boolean `visible`".to_owned());
            }
            other => return Err(format!("{other:?} is not an input message")),
        };
        parsed.map(Self::Input).map_err(|e| e.to_string())
    }
}

/// Whether `input` is a pointer move.
fn is_move(input: &Input) -> bool {
    matches!(input, Input::Pointer(pointer) if pointer.kind == PointerKind::Move)
}

/// Whether every coordinate in `input` is a finite number.
fn finite(input: &Input) -> bool {
    match input {
        Input::Pointer(pointer) => pointer.x.is_finite() && pointer.y.is_finite(),
        Input::Wheel(wheel) => [wheel.dx, wheel.dy, wheel.x, wheel.y]
            .iter()
            .all(|value| value.is_finite()),
        Input::Key(_) | Input::Text(_) | Input::Focus(_) => true,
    }
}

/// `batch` with every pointer move but the last dropped, and every event
/// with a non-finite coordinate dropped.
pub(crate) fn coalesce(batch: Vec<Input>) -> Vec<Input> {
    let last = batch.iter().rposition(is_move);
    batch
        .into_iter()
        .enumerate()
        .filter(|(index, input)| finite(input) && (!is_move(input) || Some(*index) == last))
        .map(|(_, input)| input)
        .collect()
}

/// The message for `input`; `None` for keys and text without focus.
/// `focused` follows focus events.
pub(crate) fn wire(input: Input, focused: &mut bool) -> Option<HostMsg> {
    if let Input::Focus(now) = input {
        *focused = now;
    }
    let keyboard = matches!(input, Input::Key(_) | Input::Text(_));
    (*focused || !keyboard).then(|| input.message())
}

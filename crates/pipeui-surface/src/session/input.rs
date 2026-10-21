//! Input from the embedder: one host frame's batch, with pointer moves
//! coalesced, non-finite coordinates dropped, and keys and text kept only
//! while the view has focus.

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

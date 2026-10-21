//! Input messages, host to app (protocol §2.3). Coordinates are in frame
//! pixels, with (0,0) at the frame's top left.

use serde::{Deserialize, Serialize};

/// A pointer event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pointer {
    /// What happened.
    pub kind: PointerKind,
    /// Horizontal position.
    pub x: f64,
    /// Vertical position.
    pub y: f64,
    /// The button that went down or up, for `down` and `up`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button: Option<Button>,
    /// The buttons held.
    #[serde(default)]
    pub buttons: Vec<Button>,
    /// The modifiers held.
    #[serde(default)]
    pub mods: Vec<Mod>,
}

/// What a pointer did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointerKind {
    /// It moved.
    Move,
    /// A button went down.
    Down,
    /// A button went up.
    Up,
    /// It entered the view.
    Enter,
    /// It left the view.
    Leave,
    /// The platform cancelled the gesture.
    Cancel,
}

/// A pointer button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    /// The primary button.
    Left,
    /// The secondary button.
    Right,
    /// The wheel button.
    Middle,
    /// The back side button.
    Back,
    /// The forward side button.
    Forward,
}

/// A modifier key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mod {
    /// Shift.
    Shift,
    /// Control.
    Ctrl,
    /// Alt or Option.
    Alt,
    /// Command or the Windows key.
    Meta,
}

/// Scrolling.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Wheel {
    /// Horizontal amount.
    pub dx: f64,
    /// Vertical amount.
    pub dy: f64,
    /// What the amounts count.
    pub unit: WheelUnit,
    /// Horizontal pointer position.
    pub x: f64,
    /// Vertical pointer position.
    pub y: f64,
    /// The modifiers held.
    #[serde(default)]
    pub mods: Vec<Mod>,
}

/// What a wheel amount counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WheelUnit {
    /// Lines, from a notched wheel.
    Lines,
    /// Pixels, from a trackpad.
    Pixels,
}

/// A key event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    /// Down or up.
    pub kind: KeyKind,
    /// A W3C UI Events `code`, such as `KeyW` or `ArrowLeft`.
    pub code: String,
    /// Whether this is an auto-repeat.
    #[serde(default)]
    pub repeat: bool,
    /// The modifiers held.
    #[serde(default)]
    pub mods: Vec<Mod>,
}

/// Whether a key went down or up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyKind {
    /// It went down.
    Down,
    /// It went up.
    Up,
}

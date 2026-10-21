//! The live view types: a command's surface descriptor, the input an
//! `live_view` sends back, the size it offers, and the state it reports.
//! The input shapes are the live view protocol's input messages, exactly.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::titled;

/// A command's live view, from its `surface` port, for `live_view`'s `src`.
pub const SURFACE: &str = "application/vnd.pipeui.surface+json";
/// One input event a `live_view` sends its command's `input`.
pub const SURFACE_INPUT: &str = "application/vnd.pipeui.surface-input+json";
/// The size a `live_view` offers its command's `size`.
pub const SURFACE_SIZE: &str = "application/vnd.pipeui.surface-size+json";
/// What a `live_view` reports on its `state` port.
pub const SURFACE_STATE: &str = "application/vnd.pipeui.surface-state+json";

/// The frame paths a view may use.
const PROFILES: [&str; 4] = ["file", "iosurface", "dxgi", "dmabuf"];
/// Where a view is.
const STATUSES: [&str; 4] = ["waiting", "live", "stalled", "ended"];
/// The modifier keys.
const MODS: [&str; 4] = ["shift", "ctrl", "alt", "meta"];

/// The schema of [`SURFACE`].
pub(super) fn surface_schema() -> Value {
    let count = json!({"type": "integer", "minimum": 0});
    titled(
        SURFACE,
        json!({
            "type": "object",
            "required": ["surface", "panel", "producer", "profile", "width", "height", "scale",
                         "format", "generation", "status"],
            "properties": {
                "surface": {"type": "string"},
                "panel": {"type": "string"},
                "producer": {"type": "string"},
                "profile": {"enum": PROFILES},
                "width": count, "height": count,
                "scale": {"type": "number", "minimum": 0},
                "format": {"enum": ["bgra8", "rgba8"]},
                "generation": count,
                "status": {"enum": STATUSES},
                "error": {"type": "object", "required": ["code", "message"], "properties": {
                    "code": {"type": "string"}, "message": {"type": "string"}
                }},
                "title": {"type": "string"}
            }
        }),
    )
}

/// The schema of [`SURFACE_INPUT`]: one of the protocol's input messages.
pub(super) fn input_schema() -> Value {
    let number = json!({"type": "number"});
    let mods = json!({"type": "array", "items": {"enum": MODS}});
    let button = json!({"enum": ["left", "right", "middle", "back", "forward"]});
    let event = |t: &str, required: &[&str], properties: Value| {
        let mut properties = properties;
        properties["t"] = json!({"const": t});
        let mut needs = vec!["t"];
        needs.extend(required);
        json!({"type": "object", "required": needs, "properties": properties})
    };
    titled(
        SURFACE_INPUT,
        json!({
            "type": "object",
            "required": ["t"],
            "oneOf": [
                event("pointer", &["kind", "x", "y"], json!({
                    "kind": {"enum": ["move", "down", "up", "enter", "leave", "cancel"]},
                    "x": number, "y": number, "button": button,
                    "buttons": {"type": "array", "items": button}, "mods": mods
                })),
                event("wheel", &["dx", "dy", "unit", "x", "y"], json!({
                    "dx": number, "dy": number, "unit": {"enum": ["lines", "pixels"]},
                    "x": number, "y": number, "mods": mods
                })),
                event("key", &["kind", "code"], json!({
                    "kind": {"enum": ["down", "up"]}, "code": {"type": "string"},
                    "repeat": {"type": "boolean"}, "mods": mods
                })),
                event("text", &["text"], json!({"text": {"type": "string"}})),
                event("focus", &["focused"], json!({"focused": {"type": "boolean"}})),
                event("visible", &["visible"], json!({"visible": {"type": "boolean"}}))
            ]
        }),
    )
}

/// The schema of [`SURFACE_SIZE`].
pub(super) fn size_schema() -> Value {
    titled(
        SURFACE_SIZE,
        json!({
            "type": "object",
            "required": ["width", "height", "scale"],
            "properties": {
                "width": {"type": "integer", "minimum": 1},
                "height": {"type": "integer", "minimum": 1},
                "scale": {"type": "number", "minimum": 0}
            }
        }),
    )
}

/// The schema of [`SURFACE_STATE`].
pub(super) fn state_schema() -> Value {
    let count = json!({"type": "integer", "minimum": 0});
    titled(
        SURFACE_STATE,
        json!({
            "type": "object",
            "required": ["status"],
            "properties": {
                "status": {"enum": STATUSES},
                "fps": {"type": "number", "minimum": 0},
                "dropped": count,
                "profile": {"enum": PROFILES},
                "width": count, "height": count
            }
        }),
    )
}

/// How a view's frames reach the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    /// The core: a shared file of slots.
    #[default]
    File,
    /// macOS IOSurfaces.
    Iosurface,
    /// Windows DXGI shared textures.
    Dxgi,
    /// Linux DMA-BUFs.
    Dmabuf,
}

/// Where a view is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SurfaceStatus {
    /// The run started; the app hasn't connected (or reconnected) yet.
    #[default]
    Waiting,
    /// Frames are arriving.
    Live,
    /// Connected, but no frame for a while.
    Stalled,
    /// The run is over; the last frame is kept.
    Ended,
}

/// A frame's pixel layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PixelFormat {
    /// B, G, R, A.
    #[default]
    Bgra8,
    /// R, G, B, A.
    Rgba8,
}

/// Why a view failed, on its descriptor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfaceProblem {
    /// A short stable code: `bad_token`, `version`, `limits`, `timeout`.
    pub code: String,
    /// What happened, for the element's error strip.
    pub message: String,
}

/// [`SURFACE`]: a capability for one run's live view, never a handle.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SurfaceDescriptor {
    /// The view's id, minted by the host for this panel only.
    pub surface: String,
    /// The panel that minted it.
    pub panel: String,
    /// The command node whose run renders it.
    pub producer: String,
    /// How frames arrive.
    pub profile: Profile,
    /// The frame's width, in pixels.
    pub width: u32,
    /// The frame's height, in pixels.
    pub height: u32,
    /// Pixels per point.
    pub scale: f64,
    /// The frame's pixel layout.
    pub format: PixelFormat,
    /// Bumped on every resize or profile change.
    pub generation: u64,
    /// Where it is.
    pub status: SurfaceStatus,
    /// Why it failed, when it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<SurfaceProblem>,
    /// The title the app gave itself (sanitised by the host), which an
    /// `live_view` labels the view with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// A modifier key held during an input event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyMod {
    /// Shift.
    Shift,
    /// Control.
    Ctrl,
    /// Alt / Option.
    Alt,
    /// Command (macOS) / Windows key.
    Meta,
}

/// What a pointer did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PointerKind {
    /// It moved.
    Move,
    /// A button went down.
    Down,
    /// A button came up.
    Up,
    /// It entered the view.
    Enter,
    /// It left the view.
    Leave,
    /// The gesture was cancelled.
    Cancel,
}

/// A pointer button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PointerButton {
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

/// What a wheel delta counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WheelUnit {
    /// Lines of text.
    Lines,
    /// Frame pixels.
    Pixels,
}

/// Whether a key went down or up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyKind {
    /// Pressed (or repeating).
    Down,
    /// Released.
    Up,
}

/// [`SURFACE_INPUT`]: one input message of the live view protocol, with
/// coordinates in frame pixels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum SurfaceInput {
    /// The pointer moved, pressed, released, entered, left or was cancelled.
    Pointer {
        /// What it did.
        kind: PointerKind,
        /// The button that changed, for `down` and `up`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        button: Option<PointerButton>,
        /// Across, in frame pixels.
        x: f64,
        /// Down, in frame pixels.
        y: f64,
        /// The buttons held, for `move`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        buttons: Vec<PointerButton>,
        /// The modifiers held.
        #[serde(default)]
        mods: Vec<KeyMod>,
    },
    /// The wheel or trackpad scrolled.
    Wheel {
        /// Across.
        dx: f64,
        /// Down.
        dy: f64,
        /// What the deltas count.
        unit: WheelUnit,
        /// Where, across.
        x: f64,
        /// Where, down.
        y: f64,
        /// The modifiers held.
        #[serde(default)]
        mods: Vec<KeyMod>,
    },
    /// A key went down or up, while the view had focus.
    Key {
        /// Which way.
        kind: KeyKind,
        /// Its W3C UI Events `code`: `KeyW`, `ArrowLeft`, `Space`.
        code: String,
        /// Whether it is a held key repeating.
        #[serde(default)]
        repeat: bool,
        /// The modifiers held.
        #[serde(default)]
        mods: Vec<KeyMod>,
    },
    /// Committed text, while the view had focus.
    Text {
        /// The text.
        text: String,
    },
    /// The view gained or lost keyboard focus.
    Focus {
        /// Whether it has it.
        focused: bool,
    },
    /// The view went on or off screen.
    Visible {
        /// Whether it shows.
        visible: bool,
    },
}

/// [`SURFACE_SIZE`]: the frame size a view offers, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct SurfaceSize {
    /// Across.
    pub width: u32,
    /// Down.
    pub height: u32,
    /// Pixels per point.
    pub scale: f64,
}

/// [`SURFACE_STATE`]: how a view is doing.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SurfaceState {
    /// Where it is.
    pub status: SurfaceStatus,
    /// Frames shown a second, lately.
    #[serde(default)]
    pub fps: f64,
    /// Frames released unshown, since the run started.
    #[serde(default)]
    pub dropped: u64,
    /// How frames arrive.
    #[serde(default)]
    pub profile: Profile,
    /// The frame's width.
    #[serde(default)]
    pub width: u32,
    /// The frame's height.
    #[serde(default)]
    pub height: u32,
}

/// The pointer shapes an app may ask for: a closed list, so an app can't
/// draw a cursor of its own over PolyWright.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cursor {
    /// The arrow.
    #[default]
    Default,
    /// A hand, for something clickable.
    Pointer,
    /// An I-beam.
    Text,
    /// Crosshairs.
    Crosshair,
    /// An open hand.
    Grab,
    /// A closed hand.
    Grabbing,
    /// Four arrows.
    Move,
    /// No pointer at all.
    #[serde(rename = "none")]
    Hidden,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema;

    #[test]
    fn input_events_read_and_write_the_protocol_shapes() {
        let lines = [
            json!({"t": "pointer", "kind": "move", "x": 412.5, "y": 88.0, "buttons": ["left"], "mods": []}),
            json!({"t": "pointer", "kind": "down", "button": "left", "x": 412.5, "y": 88.0, "mods": ["shift"]}),
            json!({"t": "wheel", "dx": 0.0, "dy": -3.0, "unit": "lines", "x": 412.5, "y": 88.0, "mods": []}),
            json!({"t": "key", "kind": "down", "code": "KeyW", "repeat": false, "mods": []}),
            json!({"t": "text", "text": "\u{e9}"}),
            json!({"t": "focus", "focused": true}),
            json!({"t": "visible", "visible": false}),
        ];
        let fits = input_schema();
        assert_eq!(schema::check(&fits), Ok(()));
        for line in lines {
            let event: SurfaceInput = serde_json::from_value(line.clone()).unwrap();
            assert_eq!(serde_json::to_value(&event).unwrap(), line);
            assert_eq!(schema::validate(&fits, &line), vec![]);
        }
        let bad = json!({"t": "pointer", "kind": "hover", "x": 1, "y": 2});
        assert!(!schema::validate(&fits, &bad).is_empty());
        let bare: SurfaceInput =
            serde_json::from_value(json!({"t": "key", "kind": "up", "code": "Space"})).unwrap();
        assert_eq!(
            bare,
            SurfaceInput::Key {
                kind: KeyKind::Up,
                code: "Space".to_owned(),
                repeat: false,
                mods: vec![]
            }
        );
        let wheel = json!({"t": "wheel", "dx": 1, "dy": 2, "unit": "pixels", "x": 0, "y": 0});
        let wheel: SurfaceInput = serde_json::from_value(wheel).unwrap();
        assert_eq!(
            wheel,
            SurfaceInput::Wheel {
                dx: 1.0,
                dy: 2.0,
                unit: WheelUnit::Pixels,
                x: 0.0,
                y: 0.0,
                mods: vec![]
            }
        );
        let all = [
            PointerKind::Up,
            PointerKind::Enter,
            PointerKind::Leave,
            PointerKind::Cancel,
        ];
        for kind in all {
            let text = serde_json::to_value(kind).unwrap();
            assert_eq!(serde_json::from_value::<PointerKind>(text).unwrap(), kind);
        }
        let buttons = [
            PointerButton::Right,
            PointerButton::Middle,
            PointerButton::Back,
            PointerButton::Forward,
        ];
        for button in buttons {
            let text = serde_json::to_value(button).unwrap();
            assert_eq!(
                serde_json::from_value::<PointerButton>(text).unwrap(),
                button
            );
        }
        let mods = [KeyMod::Ctrl, KeyMod::Alt, KeyMod::Meta];
        assert_eq!(
            serde_json::to_value(mods).unwrap(),
            json!(["ctrl", "alt", "meta"])
        );
    }

    #[test]
    fn descriptors_sizes_states_and_cursors_round_trip() {
        let descriptor = json!({
            "surface": "s_5k2v", "panel": "editor", "producer": "game", "profile": "iosurface",
            "width": 2560, "height": 1440, "scale": 2.0, "format": "rgba8", "generation": 3,
            "status": "stalled", "error": {"code": "timeout", "message": "no frame"}
        });
        let read: SurfaceDescriptor = serde_json::from_value(descriptor.clone()).unwrap();
        assert_eq!(read.status, SurfaceStatus::Stalled);
        assert_eq!(read.format, PixelFormat::Rgba8);
        assert_eq!(serde_json::to_value(&read).unwrap(), descriptor);
        assert_eq!(schema::validate(&surface_schema(), &descriptor), vec![]);
        let plain = SurfaceDescriptor::default();
        assert_eq!(
            (plain.profile, plain.status, plain.format),
            (Profile::File, SurfaceStatus::Waiting, PixelFormat::Bgra8)
        );
        assert_eq!(
            schema::validate(&surface_schema(), &serde_json::to_value(&plain).unwrap()),
            vec![]
        );
        for (profile, name) in [(Profile::Dxgi, "dxgi"), (Profile::Dmabuf, "dmabuf")] {
            assert_eq!(serde_json::to_value(profile).unwrap(), name);
        }
        let statuses = [SurfaceStatus::Live, SurfaceStatus::Ended];
        assert_eq!(
            serde_json::to_value(statuses).unwrap(),
            json!(["live", "ended"])
        );
        let size = SurfaceSize {
            width: 1280,
            height: 720,
            scale: 2.0,
        };
        let value = serde_json::to_value(size).unwrap();
        assert_eq!(schema::validate(&size_schema(), &value), vec![]);
        assert_eq!(serde_json::from_value::<SurfaceSize>(value).unwrap(), size);
        let state: SurfaceState = serde_json::from_value(json!({"status": "live"})).unwrap();
        assert_eq!((state.fps, state.dropped), (0.0, 0));
        let value = serde_json::to_value(&state).unwrap();
        assert_eq!(schema::validate(&state_schema(), &value), vec![]);
        let cursors = [
            Cursor::Default,
            Cursor::Pointer,
            Cursor::Text,
            Cursor::Crosshair,
            Cursor::Grab,
            Cursor::Grabbing,
            Cursor::Move,
            Cursor::Hidden,
        ];
        assert_eq!(
            serde_json::to_value(cursors).unwrap(),
            json!([
                "default",
                "pointer",
                "text",
                "crosshair",
                "grab",
                "grabbing",
                "move",
                "none"
            ])
        );
        assert_eq!(Cursor::default(), Cursor::Default);
    }
}

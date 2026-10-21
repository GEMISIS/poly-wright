//! The frame seam: how a `live_view` gets a live app's newest frame from
//! its host, and hands the host the user's input on the fast path.
//!
//! A host reaches it through [`crate::RenderHost::frames`]; one with no
//! live views returns `None` (the default) or [`NoFrames`]. Every method
//! is called on the UI thread every frame a `live_view` draws, so none may
//! block: hand over what is already there and nothing more.
//!
//! - **CPU path:** [`FrameImage::Cpu`] lends the host's canvas; the
//!   renderer uploads what changed into a texture of its own.
//! - **GPU path:** [`FrameImage::Texture`] names a texture the host already
//!   registered with egui; the renderer only draws it.

use egui::{ColorImage, Key, KeyboardShortcut, Modifiers, TextureId};
use pipeui_core::wellknown::SurfaceInput;

/// A changed region of a frame, in frame pixels: `[x, y, width, height]`.
pub type Damage = [usize; 4];

/// A frame's pixels in host memory, for the renderer to upload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuImage<'a> {
    /// Rows top to bottom, `stride` bytes apart, 4 bytes a pixel: R, G, B,
    /// A, sRGB with straight alpha.
    pub rgba: &'a [u8],
    /// The bytes from one row's start to the next's, at least `width × 4`.
    pub stride: usize,
    /// The version [`CpuImage::damage`] is counted from.
    pub base: u64,
    /// What changed since version `base`; empty means all of it. A
    /// renderer that last uploaded another version uploads everything.
    pub damage: &'a [Damage],
}

/// What a frame is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameImage<'a> {
    /// Pixels the renderer uploads into a texture it owns.
    Cpu(CpuImage<'a>),
    /// A texture the host registered with egui (the GPU path), `Rgba8`.
    Texture(TextureId),
}

/// A surface's newest frame, as the host has it now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame<'a> {
    /// Its size in pixels: width, height.
    pub size: [usize; 2],
    /// Bumped for every new frame, so the renderer uploads and counts it
    /// once.
    pub version: u64,
    /// Frames released unshown since the run started.
    pub dropped: u64,
    /// Its pixels.
    pub image: FrameImage<'a>,
}

/// Where live app views get their frames and send input first. Never
/// blocks. Request a repaint of the `Context` when a new frame is ready:
/// the renderer only looks when it draws.
pub trait FrameHost {
    /// The newest frame of `surface` (a descriptor's `surface` id), or
    /// `None` before the first or when the host has none.
    fn frame(&mut self, surface: &str) -> Option<Frame<'_>>;

    /// Deliver `event`, from the `live_view` `view` (its node id; empty for
    /// one without), to `surface`'s app on the fast path. `true` when
    /// delivered; on `false` the renderer emits it on the element's `input`
    /// port instead, so a host returns `true` only where the engine would
    /// have reached the same app and nothing else
    /// ([`pipeui_core::compile::Compiled::fast_input`]). `visible` is the
    /// host's own business and may always be taken.
    fn input(&mut self, _view: &str, _surface: &str, _event: &SurfaceInput) -> bool {
        false
    }

    /// The current frame of a GPU `surface` as pixels, for a snapshot:
    /// `None` until a readback is ready (the renderer asks again next
    /// frame) or when the host can't read back.
    fn readback(&mut self, _surface: &str) -> Option<ColorImage> {
        None
    }

    /// Shortcuts the host keeps while a view has keyboard focus, besides
    /// [`RESERVED`]: they never reach the app.
    fn reserved(&self) -> &[KeyboardShortcut] {
        &[]
    }
}

/// A host with no live views: no frames, and input goes to the port.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoFrames;

impl FrameHost for NoFrames {
    fn frame(&mut self, _surface: &str) -> Option<Frame<'_>> {
        None
    }
}

/// The shortcuts PolyWright always keeps from a focused view: close
/// (Cmd/Ctrl+W), quit (Cmd/Ctrl+Q), settings (Cmd/Ctrl+comma), and Tab
/// (with or without Shift) to move focus out.
pub const RESERVED: [KeyboardShortcut; 4] = [
    KeyboardShortcut::new(Modifiers::COMMAND, Key::W),
    KeyboardShortcut::new(Modifiers::COMMAND, Key::Q),
    KeyboardShortcut::new(Modifiers::COMMAND, Key::Comma),
    KeyboardShortcut::new(Modifiers::NONE, Key::Tab),
];

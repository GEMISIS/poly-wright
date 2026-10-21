//! The app view's GPU profiles, host side, and the workspace's one audited
//! crate allowed `unsafe` (root `Cargo.toml`). Every unsafe block says why
//! it is sound in a `// SAFETY:` comment, and the API is safe.
//!
//! PolyWright creates every GPU surface and hands it to the app; the app
//! never creates one. Each profile is a [`pipeui_surface::Backend`]:
//!
//! - `iosurface` (macOS): IOSurfaces, fetched by the app over a Mach service
//!   checked in under a random name, answered only for the launched process
//!   and its descendants.
//! - `dmabuf` (Linux): DMA-BUFs the host's Vulkan device exports, sent as
//!   fds with `SCM_RIGHTS` on the `welcome` or `resize` line.
//! - `dxgi` (Windows): named D3D11 textures with keyed mutexes. Untested on
//!   real Windows, so [`profiles`] leaves it out unless
//!   [`Settings::dxgi`] turns it on.
//!
//! On `frame`, a backend blits the slot (BGRA8) into a host-owned Rgba8Unorm
//! texture and hands it to a [`GpuSink`], so the compositor owns the egui
//! registration. [`read_rgba`] reads one back for snapshots.
//!
//! A host builds one backend per view with [`platform_backend`], and notes
//! the launched app's pid in its [`Launched`], which the `iosurface`
//! profile answers by.
//!
//! ```text
//! app ── frame ──▶ Session ──▶ Backend::frame ── blit slot ─▶ target ──▶ GpuSink (egui)
//!  ▲                              │                                        │
//!  └── surfaces / fds / names ◀───┘ Backend::create              read_rgba ┘ snapshot
//! ```

pub mod dxgi;
pub mod gpu;
pub mod platform;

#[cfg(target_os = "linux")]
pub mod dmabuf;
#[cfg(target_os = "macos")]
pub mod iosurface;
#[cfg(feature = "test-support")]
pub mod producer;

pub use gpu::{
    Blit, Gpu, GpuSink, SLOT_FORMAT, TARGET_FORMAT, read_rgba, slot_texture, target_texture,
    write_texture,
};
pub use platform::{LAUNCH_WAIT, Launched, platform_backend};
/// The wgpu this crate's textures are, for a host to name them by.
pub use wgpu;

/// The `dxgi` profile's name.
pub const DXGI: &str = "dxgi";

/// This platform's GPU profile.
#[cfg(target_os = "macos")]
const PLATFORM: Option<&str> = Some("iosurface");

/// This platform's GPU profile.
#[cfg(target_os = "linux")]
const PLATFORM: Option<&str> = Some("dmabuf");

/// This platform's GPU profile.
#[cfg(windows)]
const PLATFORM: Option<&str> = Some(DXGI);

/// This platform has no GPU profile.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
const PLATFORM: Option<&str> = None;

/// The host's GPU settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Settings {
    /// Offer `dxgi` on Windows. Off by default: it is compile-checked and
    /// tested through fakes, and stays opt-in until verified on real
    /// Windows.
    pub dxgi: bool,
}

/// The host's profile preference, for `HubConfig::profiles`: this
/// platform's GPU profile, then `file`. A session never negotiates a
/// profile left out of this list, so it is the `dxgi` gate.
pub fn profiles(settings: Settings) -> Vec<String> {
    let allowed = (PLATFORM != Some(DXGI)) | settings.dxgi;
    PLATFORM
        .filter(|_| allowed)
        .into_iter()
        .chain(["file"])
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
pub(crate) mod tests;

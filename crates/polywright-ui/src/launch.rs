//! How the window is configured before the first frame.

use std::sync::Arc;
use std::time::Instant;

use eframe::egui;
use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew, wgpu};
use polywright_core::Project;
use polywright_core::profile::Profile;

use crate::theme::{Tone, shell};

/// The application name: the name the binary passes to `eframe::run_native`,
/// and the start of the window title.
///
/// It is not where settings are stored. eframe names its storage directory
/// after the viewport's app id whenever one is set, falling back to this name
/// only when none is, and [`native_options`] always sets [`APP_ID`]. Renaming
/// the app keeps its settings.
pub const APP_NAME: &str = "PolyWright";

/// The application id: the Wayland app id, the keychain service for a
/// PolyWright-only key, and the name of the directory eframe stores settings
/// and window geometry in, since [`native_options`] sets it as the viewport's
/// app id. On macOS that is
/// `~/Library/Application Support/dev.polywright.app/app.ron`; on Linux,
/// `~/.local/share/dev.polywright.app/`; on Windows,
/// `%APPDATA%\dev.polywright.app\data\`. The sandbox stores them in
/// its own `storage/` folder instead ([`Profile::storage_file`]).
///
/// Changing it orphans every saved setting: the next launch looks in a new,
/// empty directory and starts from the defaults.
pub const APP_ID: &str = "dev.polywright.app";

/// The window's size on first launch, in points. Later launches restore the
/// size the user left it at.
const INNER_SIZE: [f32; 2] = shell::WINDOW_DEFAULT;

/// The smallest the window can be made while the shell still lays out well.
const MIN_INNER_SIZE: [f32; 2] = shell::WINDOW_MIN;

/// The window's icon: the app icon, which `cargo xtask icons` renders from
/// the logo mark, so the Dock and the taskbar show it even when PolyWright
/// runs outside its installed bundle. On macOS it is the tile on Apple's icon
/// grid, as in the app bundle; elsewhere, the full tile.
#[cfg(target_os = "macos")]
pub const ICON_PNG: &[u8] =
    include_bytes!("../../../packaging/icons/PolyWright.iconset/icon_256x256@2x.png");

/// The window's icon: the app icon, which `cargo xtask icons` renders from
/// the logo mark, so the Dock and the taskbar show it even when PolyWright
/// runs outside its installed bundle. On macOS it is the tile on Apple's icon
/// grid, as in the app bundle; elsewhere, the full tile.
#[cfg(not(target_os = "macos"))]
pub const ICON_PNG: &[u8] =
    include_bytes!("../../../packaging/icons/hicolor/512x512/apps/dev.polywright.app.png");

/// `png` decoded as a window icon, or `None` if it is not a PNG.
pub fn window_icon(png: &[u8]) -> Option<Arc<egui::IconData>> {
    eframe::icon_data::from_png_bytes(png).ok().map(Arc::new)
}

/// Everything the shell needs to know to open a window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchConfig {
    /// The project the window is opened on, or `None` for the start page.
    pub project: Option<Project>,
    /// Open the debug window from the first frame.
    pub debug_ui: bool,
    /// Close the window by itself after this many frames, so automation and
    /// the debugger can launch the real GUI unattended.
    pub exit_after_frames: Option<u64>,
    /// When the process started, for the time-to-first-frame log line.
    pub launched_at: Instant,
    /// Start with the Project Creator's interview instead of the Project
    /// Agent, for a new project (`polywright new`).
    pub creator: bool,
    /// Whether this is a development build. Only a development build offers
    /// the debug window: its shortcuts, View > Show Debug Window, and the
    /// debugging rows of Settings > Advanced. The binary sets it from
    /// `cfg!(debug_assertions)`.
    pub dev_build: bool,
    /// Where everything is kept: the real installation, or the sandbox,
    /// which the window marks as one.
    pub profile: Profile,
}

/// The window title for `project`, such as `todo-web — PolyWright`, or
/// `PolyWright` on the start page, marked in the sandbox:
/// `todo-web — PolyWright — Sandbox`.
pub fn window_title(project: Option<&Project>, profile: &Profile) -> String {
    let title = match project {
        Some(project) => format!("{} — {APP_NAME}", project.name),
        None => APP_NAME.to_string(),
    };
    sandboxed(title, profile.label())
}

/// `title`, followed by the sandbox's `label` when there is one.
pub(crate) fn sandboxed(title: String, label: Option<&str>) -> String {
    match label {
        Some(label) => format!("{title} — {label}"),
        None => title,
    }
}

/// Where the sandbox's label is kept in the context's memory.
fn sandbox_id() -> egui::Id {
    egui::Id::unique("polywright-sandbox-label")
}

/// Remember the sandbox's `label` for every view to show, or nothing for the
/// real installation.
pub(crate) fn remember_sandbox(ctx: &egui::Context, label: Option<&str>) {
    if let Some(label) = label {
        ctx.data_mut(|data| data.insert_temp(sandbox_id(), label.to_string()));
    }
}

/// The small mono tag that marks the sandbox,
/// `Sandbox`; nothing for the real installation.
pub(crate) fn sandbox_tag(ui: &mut egui::Ui) {
    let label = ui.ctx().data(|data| data.get_temp::<String>(sandbox_id()));
    if let Some(label) = label {
        crate::widgets::indicator::tag(ui, &label, Tone::Warning);
    }
}

/// The eframe options for opening `config`'s window.
pub fn native_options(config: &LaunchConfig) -> eframe::NativeOptions {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(window_title(config.project.as_ref(), &config.profile))
        .with_app_id(APP_ID)
        .with_inner_size(INNER_SIZE)
        .with_min_inner_size(MIN_INNER_SIZE);
    viewport.icon = window_icon(ICON_PNG);
    eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: wgpu_options(),
        centered: true,
        persist_window: true,
        persistence_path: config.profile.storage_file(),
        ..Default::default()
    }
}

/// The wgpu backend live app views' GPU profile needs the window to render
/// with, since the window's device makes their surfaces: Vulkan on Linux
/// (`dmabuf`), Metal on macOS (`iosurface`). Windows' `dxgi` copies through
/// the CPU, so any backend does there.
const VIEWS_BACKEND: Option<wgpu::Backend> = if cfg!(target_os = "linux") {
    Some(wgpu::Backend::Vulkan)
} else if cfg!(target_os = "macos") {
    Some(wgpu::Backend::Metal)
} else {
    None
};

/// eframe's wgpu settings, with [`select_adapter`] choosing the adapter and
/// the device taking the largest pictures it can ([`full_textures`]).
fn wgpu_options() -> WgpuConfiguration {
    let base = WgpuSetupCreateNew::without_display_handle();
    let asked = Arc::clone(&base.device_descriptor);
    let setup = WgpuSetupCreateNew {
        native_adapter_selector: Some(Arc::new(select_adapter)),
        device_descriptor: Arc::new(move |adapter| {
            full_textures(asked(adapter), &adapter.limits())
        }),
        ..base
    };
    WgpuConfiguration {
        wgpu_setup: WgpuSetup::CreateNew(setup),
        ..WgpuConfiguration::default()
    }
}

/// `asked`, eframe's device request, taking pictures as large as the
/// adapter can (`limits`): eframe asks for 8192 a side, where an Apple GPU
/// takes 16384, and a picture larger than the device takes can't be shown
/// at its full size.
pub(crate) fn full_textures(
    mut asked: wgpu::DeviceDescriptor<'static>,
    limits: &wgpu::Limits,
) -> wgpu::DeviceDescriptor<'static> {
    let side = &mut asked.required_limits.max_texture_dimension_2d;
    *side = (*side).max(limits.max_texture_dimension_2d);
    asked
}

/// How much an adapter is wanted, of those that can draw the window: real
/// hardware first, then [`VIEWS_BACKEND`] (so a Linux window with Vulkan
/// never settles for GL), then a discrete GPU over an integrated one.
pub(crate) fn adapter_rank(backend: wgpu::Backend, device: wgpu::DeviceType) -> (bool, bool, u8) {
    let kind = match device {
        wgpu::DeviceType::DiscreteGpu => 3,
        wgpu::DeviceType::IntegratedGpu => 2,
        wgpu::DeviceType::VirtualGpu => 1,
        wgpu::DeviceType::Cpu | wgpu::DeviceType::Other => 0,
    };
    (kind > 1, Some(backend) == VIEWS_BACKEND, kind)
}

/// The adapter the window renders with: of `adapters` that can draw to
/// `surface`, the one [`adapter_rank`] wants most.
fn select_adapter(
    adapters: &[wgpu::Adapter],
    surface: Option<&wgpu::Surface<'_>>,
) -> Result<wgpu::Adapter, String> {
    pick_adapter(adapters, surface, wgpu::Adapter::is_surface_supported)
}

/// Of `adapters` that can draw to `surface` (as `draws` says), the one
/// [`adapter_rank`] wants most.
pub(crate) fn pick_adapter<S>(
    adapters: &[wgpu::Adapter],
    surface: Option<&S>,
    draws: impl Fn(&wgpu::Adapter, &S) -> bool,
) -> Result<wgpu::Adapter, String> {
    let usable = adapters
        .iter()
        .filter(|adapter| surface.is_none_or(|surface| draws(adapter, surface)));
    usable
        .max_by_key(|adapter| {
            let info = adapter.get_info();
            adapter_rank(info.backend, info.device_type)
        })
        .cloned()
        .ok_or_else(|| "no GPU adapter can draw this window".to_owned())
}

/// What the frame loop should do about `--exit-after-frames` this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BudgetStep {
    /// No budget was set: the window stays open until the user closes it.
    Unlimited,
    /// Under budget: ask for another frame so the count keeps moving even
    /// when nothing else would repaint.
    KeepGoing,
    /// The budget was just reached: close the window, once.
    Close,
    /// The close was already sent: do nothing more.
    Closed,
}

/// Counts frames against `--exit-after-frames`.
///
/// egui can run the ui more than once in a frame (a discarded sizing pass),
/// so the budget is driven by the frame number rather than by how often it
/// is asked, and asking twice in one frame gives the same answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FrameBudget {
    limit: Option<u64>,
    closed: bool,
}

impl FrameBudget {
    /// A budget of `limit` frames, or none.
    pub(crate) fn new(limit: Option<u64>) -> Self {
        Self {
            limit,
            closed: false,
        }
    }

    /// What to do during frame number `frame`, counting the first frame as 1.
    pub(crate) fn step(&mut self, frame: u64) -> BudgetStep {
        let Some(limit) = self.limit else {
            return BudgetStep::Unlimited;
        };
        if self.closed {
            BudgetStep::Closed
        } else if frame < limit {
            BudgetStep::KeepGoing
        } else {
            self.closed = true;
            BudgetStep::Close
        }
    }
}

#[cfg(test)]
mod tests;

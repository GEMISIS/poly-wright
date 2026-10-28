//! What a host builds per view: this platform's GPU backend
//! ([`platform_backend`]), and the launched app it answers ([`Launched`]).
//!
//! The host opens a view (and its backend) before it launches the app, and
//! learns the app's pid only once the launch returns. The app can't ask for
//! surfaces before it is welcomed, which is after it connects, but nothing
//! orders the host's note of the pid before that. So [`Launched`] waits, up
//! to [`LAUNCH_WAIT`], for the pid before it answers.

#![forbid(unsafe_code)]

use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use pipeui_surface::Backend;

use crate::{Gpu, GpuSink, Settings};

/// The longest a request waits for the host to note the launched app's pid.
pub const LAUNCH_WAIT: Duration = Duration::from_secs(5);

/// The app a view's GPU profile answers: the launched process, once the
/// host knows it. On macOS it is the `iosurface` profile's
/// `iosurface::PidCheck` (macOS-only, so not linked): that process and its
/// descendants (`iosurface::Descendants`), waiting up to [`LAUNCH_WAIT`] for
/// the pid. Elsewhere the profiles need no pid, and it is only noted.
#[derive(Debug, Default)]
pub struct Launched {
    /// The launched process, once known.
    pid: Mutex<Option<u32>>,
    /// Signalled when it is.
    known: Condvar,
    /// The process tree it roots.
    #[cfg(target_os = "macos")]
    tree: crate::iosurface::Descendants,
}

impl Launched {
    /// The app was launched as `pid`. A restart notes its new pid.
    pub fn started(&self, pid: u32) {
        #[cfg(target_os = "macos")]
        self.tree.set_root(pid);
        *self.pid.lock().unwrap_or_else(PoisonError::into_inner) = Some(pid);
        self.known.notify_all();
    }

    /// The launched app's pid, waiting up to `timeout` for the host to note
    /// it. Blocks: not for a UI thread.
    pub fn wait(&self, timeout: Duration) -> Option<u32> {
        let pid = self.pid.lock().unwrap_or_else(PoisonError::into_inner);
        let waited = self
            .known
            .wait_timeout_while(pid, timeout, |pid| pid.is_none());
        *waited.unwrap_or_else(PoisonError::into_inner).0
    }
}

#[cfg(target_os = "macos")]
impl crate::iosurface::PidCheck for Launched {
    fn allowed(&self, pid: i32) -> bool {
        self.wait(LAUNCH_WAIT).is_some() && self.tree.allowed(pid)
    }
}

/// A backend, boxed.
fn boxed(backend: impl Backend + 'static) -> Box<dyn Backend> {
    Box::new(backend)
}

/// This platform's GPU backend for one view, on `gpu`, handing frames to
/// `sink` and answering `app`: `iosurface` on a Metal device, `dmabuf` on a
/// Vulkan one, `dxgi` while [`Settings::dxgi`] is on. `Ok(None)` when
/// there is none to use, so the view has `file` only.
pub fn platform_backend(
    settings: Settings,
    gpu: Gpu,
    sink: Box<dyn GpuSink>,
    app: Arc<Launched>,
) -> Result<Option<Box<dyn Backend>>, String> {
    platform(settings, gpu, sink, app)
}

/// See [`platform_backend`].
#[cfg(target_os = "macos")]
fn platform(
    _settings: Settings,
    gpu: Gpu,
    sink: Box<dyn GpuSink>,
    app: Arc<Launched>,
) -> Result<Option<Box<dyn Backend>>, String> {
    let metal = gpu.device.adapter_info().backend == wgpu::Backend::Metal;
    let made = metal.then(|| crate::iosurface::IosurfaceBackend::new(gpu, sink, app));
    made.transpose().map(|backend| backend.map(boxed))
}

/// See [`platform_backend`].
#[cfg(target_os = "linux")]
fn platform(
    _settings: Settings,
    gpu: Gpu,
    sink: Box<dyn GpuSink>,
    _app: Arc<Launched>,
) -> Result<Option<Box<dyn Backend>>, String> {
    let vulkan = gpu.device.adapter_info().backend == wgpu::Backend::Vulkan;
    Ok(vulkan.then(|| boxed(crate::dmabuf::DmabufBackend::new(gpu, sink))))
}

/// See [`platform_backend`].
#[cfg(windows)]
fn platform(
    settings: Settings,
    gpu: Gpu,
    sink: Box<dyn GpuSink>,
    _app: Arc<Launched>,
) -> Result<Option<Box<dyn Backend>>, String> {
    let made = settings
        .dxgi
        .then(|| crate::dxgi::DxgiBackend::new(gpu, sink));
    made.transpose().map(|backend| backend.map(boxed))
}

/// See [`platform_backend`]: no GPU profile here.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn platform(
    _settings: Settings,
    _gpu: Gpu,
    _sink: Box<dyn GpuSink>,
    _app: Arc<Launched>,
) -> Result<Option<Box<dyn Backend>>, String> {
    Ok(None)
}

#[cfg(test)]
mod tests;

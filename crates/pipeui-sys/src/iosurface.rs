//! The `iosurface` profile (macOS, protocol §4.1). The host creates each
//! generation's IOSurfaces, checks in a Mach service under a random
//! bootstrap name (`welcome`'s `mach`), and answers each app request with
//! the surfaces' send rights. Only the launched process and its
//! descendants are answered, by the audit trailer's pid ([`PidCheck`]). No
//! global IOSurfaces, no `bootstrap_register`.
//!
//! On `frame`, the slot's IOSurface, imported once per generation as a
//! Metal-backed wgpu texture ([`import_iosurface`]), is blitted into the
//! target the [`GpuSink`] gets.

mod mach;

use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString};
use objc2_io_surface::{
    IOSurfaceRef, kIOSurfaceBytesPerElement, kIOSurfaceHeight, kIOSurfacePixelFormat,
    kIOSurfaceWidth,
};
use objc2_metal::{
    MTLDevice, MTLPixelFormat, MTLStorageMode, MTLTextureDescriptor, MTLTextureType,
    MTLTextureUsage,
};
use pipeui_surface::Backend;
use pipeui_surface::model::Layout;
use pipeui_surface::proto::Rect;
use pipeui_surface::seams::{OsRng, mint_id};
use serde_json::{Map, Value};

pub use mach::{REPLY_ID, REQUEST_ID, STATUS_OK, STATUS_STALE};

use crate::gpu::{Compositor, Gpu, GpuSink, SLOT_FORMAT};

/// The profile's name.
pub const PROFILE: &str = "iosurface";

/// `'BGRA'`, the only pixel format the profile uses.
pub const BGRA: u32 = u32::from_be_bytes(*b"BGRA");

/// The deepest process tree [`Descendants`] walks.
const MAX_DEPTH: usize = 64;

/// An IOSurface, shareable between threads.
#[derive(Debug, Clone)]
pub struct Surface(CFRetained<IOSurfaceRef>);

// SAFETY: IOSurfaceRef is a CoreFoundation type whose retain, release and
// property reads are thread-safe; pixel access is bracketed by
// IOSurfaceLock, which is itself safe to call from any thread.
unsafe impl Send for Surface {}

// SAFETY: as for Send: every method this crate calls through a shared
// reference is thread-safe.
unsafe impl Sync for Surface {}

impl Surface {
    /// A new single-plane BGRA8 surface of `width × height`.
    pub fn new(width: u32, height: u32) -> Result<Self, String> {
        Self::with_format(width, height, BGRA)
    }

    /// A new single-plane, 4 bytes per pixel surface in `format`.
    pub(crate) fn with_format(width: u32, height: u32, format: u32) -> Result<Self, String> {
        let number = |value: u32| CFNumber::new_i64(i64::from(value));
        let values = [number(width), number(height), number(4), number(format)];
        // SAFETY: the keys are IOSurface's own property-key constants,
        // which IOSurface.framework initialises before any code runs.
        let keys: [&CFString; 4] = unsafe {
            [
                kIOSurfaceWidth,
                kIOSurfaceHeight,
                kIOSurfaceBytesPerElement,
                kIOSurfacePixelFormat,
            ]
        };
        let values: Vec<&CFNumber> = values.iter().map(|value| &**value).collect();
        let properties = CFDictionary::from_slices(&keys, &values);
        // SAFETY: every key is an IOSurface property whose value is the
        // CFNumber that IOSurfaceCreate documents for it.
        let surface = unsafe { IOSurfaceRef::new(properties.as_opaque()) };
        surface.map(Self).ok_or(format!(
            "IOSurfaceCreate refused a {width}x{height} surface"
        ))
    }

    /// The surface a Mach port names, which the caller still owns.
    pub fn from_port(port: u32) -> Option<Self> {
        IOSurfaceRef::lookup_from_mach_port(port).map(Self)
    }

    /// A new send right to the surface, which the caller owns.
    pub(crate) fn mach_port(&self) -> u32 {
        self.0.create_mach_port()
    }

    /// The IOSurface.
    pub fn raw(&self) -> &IOSurfaceRef {
        &self.0
    }
}

/// Decides whether a Mach request's sender may have the surfaces.
pub trait PidCheck: Send + Sync {
    /// Whether process `pid`, from the request's audit trailer, may.
    fn allowed(&self, pid: i32) -> bool;
}

impl<F: Fn(i32) -> bool + Send + Sync> PidCheck for F {
    fn allowed(&self, pid: i32) -> bool {
        self(pid)
    }
}

/// The real check: the launched process or one of its descendants.
#[derive(Debug, Default)]
pub struct Descendants {
    /// The launched process, or 0 before it is known.
    root: AtomicI32,
}

impl Descendants {
    /// A check for `root` and its descendants. Before the app is launched,
    /// pass 0 and call [`Descendants::set_root`] once it is.
    pub fn new(root: u32) -> Self {
        let check = Self::default();
        check.set_root(root);
        check
    }

    /// The launched process.
    pub fn set_root(&self, root: u32) {
        self.root
            .store(i32::try_from(root).unwrap_or_default(), Ordering::SeqCst);
    }
}

impl PidCheck for Descendants {
    fn allowed(&self, pid: i32) -> bool {
        let root = self.root.load(Ordering::SeqCst);
        std::iter::successors(Some(pid), |&pid| parent(pid))
            .take(MAX_DEPTH)
            .any(|pid| pid == root && root > 0)
    }
}

/// `pid`'s parent; `None` past launchd or for a process that is gone.
fn parent(pid: i32) -> Option<i32> {
    // SAFETY: proc_bsdinfo is plain integers and byte arrays, for which
    // all zeroes is a valid value.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = i32::try_from(size_of::<libc::proc_bsdinfo>()).unwrap_or_default();
    // SAFETY: `info` is a writable proc_bsdinfo of `size` bytes, which is
    // what PROC_PIDTBSDINFO fills.
    let got =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    let ppid = i32::try_from(info.pbi_ppid).unwrap_or_default();
    (got == size && pid > 1).then_some(ppid)
}

/// Import a BGRA8 IOSurface as a wgpu texture on `device`'s Metal
/// backend, sampled by the blit (`TEXTURE_BINDING | COPY_SRC`). The
/// texture keeps the surface alive.
pub fn import_iosurface(device: &wgpu::Device, surface: &Surface) -> Result<wgpu::Texture, String> {
    let (width, height) = (surface.0.width(), surface.0.height());
    let bgra = surface.0.pixel_format() == BGRA && surface.0.plane_count() <= 1;
    // SAFETY: the hal device is borrowed only within this function, and
    // nothing here destroys or reconfigures it.
    let hal = unsafe { device.as_hal::<wgpu::hal::api::Metal>() };
    let raw = hal.filter(|_| bgra).and_then(|hal| {
        // SAFETY: a plain 2D BGRA8 descriptor of the surface's size,
        // shader-read only, shared storage as IOSurface textures need.
        let descriptor = unsafe {
            let descriptor =
                MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                    MTLPixelFormat::BGRA8Unorm,
                    width,
                    height,
                    false,
                );
            descriptor.setUsage(MTLTextureUsage::ShaderRead);
            descriptor.setStorageMode(MTLStorageMode::Shared);
            descriptor
        };
        hal.raw_device()
            .newTextureWithDescriptor_iosurface_plane(&descriptor, &surface.0, 0)
    });
    let raw = raw.ok_or(format!(
        "can't import a {width}x{height} IOSurface in format {:#010x}: the profile needs a \
         single-plane 'BGRA' surface on a Metal device",
        surface.0.pixel_format()
    ))?;
    let (width, height) = (
        u32::try_from(width).unwrap_or_default(),
        u32::try_from(height).unwrap_or_default(),
    );
    let keep = surface.clone();
    // SAFETY: `raw` is a 2D, one-layer, one-mip BGRA8Unorm texture of
    // width × height, made on this device just now. `keep` holds the
    // IOSurface until wgpu drops the texture.
    let hal_texture = unsafe {
        wgpu::hal::metal::Device::texture_from_raw(
            raw,
            SLOT_FORMAT,
            MTLTextureType::Type2D,
            1,
            1,
            wgpu::hal::CopyExtent {
                width,
                height,
                depth: 1,
            },
            Some(Box::new(move || drop(keep))),
        )
    };
    let descriptor = wgpu::TextureDescriptor {
        label: Some("pipeui-iosurface"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: SLOT_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    };
    // SAFETY: the descriptor matches the hal texture: same size, format,
    // dimension, one mip and one sample; ShaderRead covers TEXTURE_BINDING
    // and Metal blits need no usage flag. It starts sampled.
    Ok(unsafe {
        device.create_texture_from_hal::<wgpu::hal::api::Metal>(
            hal_texture,
            &descriptor,
            wgpu::TextureUses::RESOURCE,
        )
    })
}

/// One generation's surfaces, as the Mach service hands them out.
#[derive(Debug, Default)]
pub(crate) struct Ring {
    /// The generation.
    pub(crate) generation: u64,
    /// Its surfaces, in slot order.
    pub(crate) surfaces: Vec<Surface>,
}

/// The `iosurface` backend. See the [module docs](self).
#[derive(Debug)]
pub struct IosurfaceBackend {
    /// The blit and the sink.
    compositor: Compositor,
    /// The current generation, shared with the service's thread.
    ring: Arc<Mutex<Ring>>,
    /// The Mach service.
    service: mach::Service,
}

impl IosurfaceBackend {
    /// A backend on `gpu` handing frames to `sink`, answering the processes
    /// `pids` allows, under a random bootstrap name.
    pub fn new(gpu: Gpu, sink: Box<dyn GpuSink>, pids: Arc<dyn PidCheck>) -> Result<Self, String> {
        let name = format!(
            "dev.polywright.view.{}",
            mint_id(&OsRng).unwrap_or_default()
        );
        Self::with_name(gpu, sink, pids, &name)
    }

    /// As [`IosurfaceBackend::new`], under bootstrap name `name`.
    pub fn with_name(
        gpu: Gpu,
        sink: Box<dyn GpuSink>,
        pids: Arc<dyn PidCheck>,
        name: &str,
    ) -> Result<Self, String> {
        let ring = Arc::new(Mutex::new(Ring::default()));
        mach::Service::start(name, Arc::clone(&ring), pids).map(|service| Self {
            compositor: Compositor::new(gpu, sink),
            ring,
            service,
        })
    }

    /// The bootstrap name, as `welcome` carries it.
    pub fn name(&self) -> &str {
        self.service.name()
    }
}

impl Backend for IosurfaceBackend {
    fn profile(&self) -> &str {
        PROFILE
    }

    fn create(&mut self, generation: u64, layout: &Layout) -> Result<Map<String, Value>, String> {
        let device = &self.compositor.gpu.device;
        let (width, height) = (layout.width, layout.height);
        let made: Result<Vec<(Surface, wgpu::Texture)>, String> = (0..layout.slots)
            .map(|_| {
                Surface::new(width, height).and_then(|surface| {
                    import_iosurface(device, &surface).map(|texture| (surface, texture))
                })
            })
            .collect();
        made.map(|made| {
            let (surfaces, textures) = made.into_iter().unzip();
            self.compositor.set(textures, width, height);
            *self.ring.lock().unwrap_or_else(PoisonError::into_inner) = Ring {
                generation,
                surfaces,
            };
            Map::from_iter([("mach".to_owned(), Value::from(self.service.name()))])
        })
    }

    fn frame(&mut self, slot: u32, damage: Option<&[Rect]>) -> Result<(), String> {
        self.compositor.frame(slot, damage)
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests;

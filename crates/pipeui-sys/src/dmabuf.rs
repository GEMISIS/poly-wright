//! The `dmabuf` profile (Linux, protocol §4). The host's own Vulkan device
//! allocates each slot as a linear B8G8R8A8 image with exportable
//! DMA-BUF memory ([`export_dmabuf`]) and sends the fds with `SCM_RIGHTS`
//! on the `welcome` or `resize` line, with `fourcc`, `modifier`, `strides`
//! and `offsets`. The same image is the slot's wgpu texture, so the host
//! never imports: on `frame` it blits the slot into the sink's target.
//!
//! Export needs `VK_KHR_external_memory_fd` and
//! `VK_EXT_external_memory_dma_buf`, which wgpu enables by itself when the
//! driver has them, and a driver that can export linear BGRA8 images. When
//! it can't, `create` fails and the view uses the `file` profile.

use std::os::fd::{FromRawFd, OwnedFd};

use ash::prelude::VkResult;
use ash::vk;
use pipeui_surface::model::Layout;
use pipeui_surface::proto::Rect;
use pipeui_surface::{Backend, Handle};
use serde_json::{Map, Value, json};

use crate::gpu::{Compositor, Gpu, GpuSink, SLOT_FORMAT};

/// The profile's name.
pub const PROFILE: &str = "dmabuf";

/// `DRM_FORMAT_ARGB8888` (`'AR24'`): bytes B, G, R, A in memory.
pub const FOURCC_ARGB8888: u32 = u32::from_le_bytes(*b"AR24");

/// `DRM_FORMAT_MOD_LINEAR`.
pub const MODIFIER_LINEAR: u64 = 0;

/// The slot images' Vulkan format, [`SLOT_FORMAT`]'s.
const VK_FORMAT: vk::Format = vk::Format::B8G8R8A8_UNORM;

/// What the host does with a slot image: sample it, and copy it out.
const VK_USAGE: vk::ImageUsageFlags = vk::ImageUsageFlags::from_raw(
    vk::ImageUsageFlags::SAMPLED.as_raw() | vk::ImageUsageFlags::TRANSFER_SRC.as_raw(),
);

/// The memory handle type.
const DMA_BUF: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT;

/// One slot: its DMA-BUF, its layout, and the host's texture of it.
#[derive(Debug)]
pub struct Dmabuf {
    /// The DMA-BUF, for the app.
    pub fd: OwnedFd,
    /// Bytes per row.
    pub stride: u32,
    /// Where the pixels start.
    pub offset: u32,
    /// The DRM format modifier.
    pub modifier: u64,
    /// The host's [`SLOT_FORMAT`] texture of the same memory.
    pub texture: wgpu::Texture,
}

/// Allocates slots, behind a seam so the backend can run where no driver
/// exports DMA-BUFs.
pub trait Allocator: Send {
    /// One slot of `width × height`.
    fn allocate(&mut self, gpu: &Gpu, width: u32, height: u32) -> Result<Dmabuf, String>;

    /// Make `texture`, one of this allocator's, hold what the app wrote,
    /// before it is blitted. GPU memory needs nothing; a CPU stand-in
    /// uploads here.
    fn before_frame(&mut self, gpu: &Gpu, texture: &wgpu::Texture) -> Result<(), String> {
        let _ = (gpu, texture);
        Ok(())
    }
}

/// The real allocator: [`export_dmabuf`] on the host's Vulkan device.
#[derive(Debug, Clone, Copy, Default)]
pub struct VulkanExport;

impl Allocator for VulkanExport {
    fn allocate(&mut self, gpu: &Gpu, width: u32, height: u32) -> Result<Dmabuf, String> {
        export_dmabuf(&gpu.device, width, height)
    }
}

/// Allocate a linear B8G8R8A8 image of `width × height` on `device`'s
/// Vulkan backend, with dedicated memory exported as a DMA-BUF, and wrap
/// it as a wgpu texture (`TEXTURE_BINDING | COPY_SRC`).
pub fn export_dmabuf(device: &wgpu::Device, width: u32, height: u32) -> Result<Dmabuf, String> {
    // SAFETY: the hal device is borrowed only within this function, and
    // nothing here destroys or reconfigures it.
    let hal = unsafe { device.as_hal::<wgpu::hal::api::Vulkan>() };
    let exported = hal
        .as_deref()
        .map(|hal| export(hal, width, height))
        .unwrap_or(Err(
            "the host's wgpu device isn't Vulkan, so it can't export DMA-BUFs".to_owned(),
        ));
    drop(hal);
    exported.map(|(raw, fd, layout)| {
        // SAFETY: `raw` wraps a 2D, one-layer, one-mip B8G8R8A8 image of
        // width × height made on this device, with SAMPLED and TRANSFER_SRC
        // usage, bound to memory wgpu now owns. It starts in UNDEFINED
        // layout, which is wgpu's UNINITIALIZED.
        let texture = unsafe {
            device.create_texture_from_hal::<wgpu::hal::api::Vulkan>(
                raw,
                &texture_descriptor(width, height),
                wgpu::TextureUses::UNINITIALIZED,
            )
        };
        Dmabuf {
            fd,
            stride: u32::try_from(layout.row_pitch).unwrap_or_default(),
            offset: u32::try_from(layout.offset).unwrap_or_default(),
            modifier: MODIFIER_LINEAR,
            texture,
        }
    })
}

/// The wgpu description of a slot image.
fn texture_descriptor(width: u32, height: u32) -> wgpu::TextureDescriptor<'static> {
    wgpu::TextureDescriptor {
        label: Some("pipeui-dmabuf"),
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
    }
}

/// A Vulkan image and its memory, destroyed on drop unless handed on.
struct Pending<'a> {
    /// Their device.
    device: &'a ash::Device,
    /// The image, or null.
    image: vk::Image,
    /// The memory, or null.
    memory: vk::DeviceMemory,
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        // SAFETY: both are this device's and unused by any queue; either may
        // be null, which Vulkan ignores.
        unsafe {
            self.device.free_memory(self.memory, None);
            self.device.destroy_image(self.image, None);
        }
    }
}

/// Dedicated memory for `image`, exportable as a DMA-BUF.
fn allocate(device: &ash::Device, image: vk::Image) -> VkResult<vk::DeviceMemory> {
    // SAFETY: the image is this device's.
    let needs = unsafe { device.get_image_memory_requirements(image) };
    let mut export = vk::ExportMemoryAllocateInfo::default().handle_types(DMA_BUF);
    let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
    let info = vk::MemoryAllocateInfo::default()
        .allocation_size(needs.size)
        .memory_type_index(needs.memory_type_bits.trailing_zeros())
        .push_next(&mut export)
        .push_next(&mut dedicated);
    // SAFETY: a dedicated allocation for the image, whose chain outlives
    // the call.
    unsafe { device.allocate_memory(&info, None) }
}

/// `memory`, bound to `image`, as a new DMA-BUF fd.
fn bind_and_export(
    hal: &wgpu::hal::vulkan::Device,
    image: vk::Image,
    memory: vk::DeviceMemory,
) -> VkResult<OwnedFd> {
    let device = hal.raw_device();
    // SAFETY: the memory was allocated for this image, at offset 0.
    unsafe { device.bind_image_memory(image, memory, 0) }?;
    let fds =
        ash::khr::external_memory_fd::Device::new(hal.shared_instance().raw_instance(), device);
    let get = vk::MemoryGetFdInfoKHR::default()
        .memory(memory)
        .handle_type(DMA_BUF);
    // SAFETY: the memory was allocated exportable as a DMA-BUF.
    let fd = unsafe { fds.get_memory_fd(&get) }?;
    // SAFETY: vkGetMemoryFdKHR returned a new fd that this process owns.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// [`export_dmabuf`]'s Vulkan side: the hal texture, the fd and the
/// image's layout. Needs `VK_KHR_external_memory_fd` and
/// `VK_EXT_external_memory_dma_buf`, and a driver that exports.
fn export(
    hal: &wgpu::hal::vulkan::Device,
    width: u32,
    height: u32,
) -> Result<(wgpu::hal::vulkan::Texture, OwnedFd, vk::SubresourceLayout), String> {
    let device = hal.raw_device();
    let extensions = hal.enabled_device_extensions();
    let enabled = extensions.contains(&ash::khr::external_memory_fd::NAME)
        && extensions.contains(&ash::ext::external_memory_dma_buf::NAME);
    let mut external = vk::ExternalMemoryImageCreateInfo::default().handle_types(DMA_BUF);
    let info = vk::ImageCreateInfo::default()
        .image_type(vk::ImageType::TYPE_2D)
        .format(VK_FORMAT)
        .extent(vk::Extent3D {
            width,
            height,
            depth: 1,
        })
        .mip_levels(1)
        .array_layers(1)
        .samples(vk::SampleCountFlags::TYPE_1)
        .tiling(vk::ImageTiling::LINEAR)
        .usage(VK_USAGE)
        .sharing_mode(vk::SharingMode::EXCLUSIVE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .push_next(&mut external);
    let mut pending = Pending {
        device,
        image: vk::Image::null(),
        memory: vk::DeviceMemory::null(),
    };
    let image = enabled
        // SAFETY: a complete 2D image description whose chain outlives the
        // call, on a device with external DMA-BUF memory enabled.
        .then(|| unsafe { device.create_image(&info, None) })
        .ok_or(vk::Result::ERROR_EXTENSION_NOT_PRESENT)
        .flatten();
    let made = image
        .and_then(|image| {
            pending.image = image;
            allocate(device, image)
        })
        .and_then(|memory| {
            pending.memory = memory;
            bind_and_export(hal, pending.image, memory)
        });
    let fd = made.map_err(|result| {
        format!(
            "the Vulkan driver can't export a {width}x{height} linear B8G8R8A8 image as a \
             DMA-BUF ({result}; external DMA-BUF memory enabled: {enabled})"
        )
    })?;
    let subresource = vk::ImageSubresource {
        aspect_mask: vk::ImageAspectFlags::COLOR,
        mip_level: 0,
        array_layer: 0,
    };
    // SAFETY: a linear colour image of this device, with bound memory.
    let layout = unsafe { device.get_image_subresource_layout(pending.image, subresource) };
    let descriptor = wgpu::hal::TextureDescriptor {
        label: Some("pipeui-dmabuf"),
        size: texture_descriptor(width, height).size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: SLOT_FORMAT,
        usage: wgpu::TextureUses::RESOURCE | wgpu::TextureUses::COPY_SRC,
        memory_flags: wgpu::hal::MemoryFlags::empty(),
        view_formats: Vec::new(),
    };
    let (image, memory) = (pending.image, pending.memory);
    pending.image = vk::Image::null();
    pending.memory = vk::DeviceMemory::null();
    // SAFETY: the image was created to match `descriptor`, without
    // MUTABLE_FORMAT and with no view formats; wgpu-hal takes the image and
    // its dedicated memory.
    let raw = unsafe {
        hal.texture_from_raw(
            image,
            &descriptor,
            None,
            wgpu::hal::vulkan::TextureMemory::Dedicated(memory),
        )
    };
    Ok((raw, fd, layout))
}

/// The `dmabuf` backend. See the [module docs](self).
pub struct DmabufBackend {
    /// The blit and the sink.
    compositor: Compositor,
    /// Where slots come from.
    allocator: Box<dyn Allocator>,
    /// The fds for the next `welcome` or `resize`.
    fds: Vec<OwnedFd>,
}

impl std::fmt::Debug for DmabufBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DmabufBackend")
            .field("compositor", &self.compositor)
            .field("fds", &self.fds)
            .finish_non_exhaustive()
    }
}

impl DmabufBackend {
    /// A backend on `gpu` handing frames to `sink`, exporting from the
    /// host's Vulkan device.
    pub fn new(gpu: Gpu, sink: Box<dyn GpuSink>) -> Self {
        Self::with_allocator(gpu, sink, Box::new(VulkanExport))
    }

    /// As [`DmabufBackend::new`], with slots from `allocator`.
    pub fn with_allocator(gpu: Gpu, sink: Box<dyn GpuSink>, allocator: Box<dyn Allocator>) -> Self {
        Self {
            compositor: Compositor::new(gpu, sink),
            allocator,
            fds: Vec::new(),
        }
    }
}

impl Backend for DmabufBackend {
    fn profile(&self) -> &str {
        PROFILE
    }

    fn create(&mut self, _generation: u64, layout: &Layout) -> Result<Map<String, Value>, String> {
        let (width, height) = (layout.width, layout.height);
        let gpu = &self.compositor.gpu;
        let made: Result<Vec<Dmabuf>, String> = (0..layout.slots)
            .map(|_| self.allocator.allocate(gpu, width, height))
            .collect();
        made.map(|slots| {
            let modifier = slots.first().map_or(MODIFIER_LINEAR, |slot| slot.modifier);
            let strides: Vec<u32> = slots.iter().map(|slot| slot.stride).collect();
            let offsets: Vec<u32> = slots.iter().map(|slot| slot.offset).collect();
            let (fds, textures) = slots
                .into_iter()
                .map(|slot| (slot.fd, slot.texture))
                .unzip();
            self.fds = fds;
            self.compositor.set(textures, width, height);
            self.compositor.prime();
            let fields = json!({
                "fourcc": FOURCC_ARGB8888,
                "modifier": modifier,
                "strides": strides,
                "offsets": offsets,
            });
            fields.as_object().cloned().unwrap_or_default()
        })
    }

    fn frame(&mut self, slot: u32, damage: Option<&[Rect]>) -> Result<(), String> {
        let texture = self.compositor.slots.get(slot as usize).cloned();
        let gpu = &self.compositor.gpu;
        let ready = texture.map_or(Ok(()), |texture| self.allocator.before_frame(gpu, &texture));
        ready.and_then(|()| self.compositor.frame(slot, damage))
    }

    fn take_handles(&mut self) -> Vec<Handle> {
        std::mem::take(&mut self.fds)
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests;

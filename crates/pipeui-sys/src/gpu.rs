//! What every GPU profile shares: the host's [`Gpu`], the [`GpuSink`] each
//! frame goes to, the render-pass swizzle ([`Blit`]) from an app's BGRA8
//! slot into a host-owned Rgba8Unorm texture, and [`read_rgba`], the CPU
//! readback behind snapshots. All safe wgpu.

#![forbid(unsafe_code)]

use std::fmt;

use pipeui_surface::Canvas;
use pipeui_surface::proto::Rect;

/// The format of the texture a [`GpuSink`] is handed: what egui samples.
pub const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The format of an app's slot on every profile.
pub const SLOT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

/// The host's wgpu device and queue: the ones egui renders with, so a
/// sink's texture can be registered as it is.
#[derive(Debug, Clone)]
pub struct Gpu {
    /// The device.
    pub device: wgpu::Device,
    /// Its queue.
    pub queue: wgpu::Queue,
}

impl Gpu {
    /// The host's device and queue.
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        Self { device, queue }
    }

    /// A device on the default adapter, with no window: for tests, the
    /// conformance harness and panels drawn off screen. It takes pictures as
    /// large as the adapter can. `None` when there is no adapter.
    pub fn headless() -> Option<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok();
        adapter
            .and_then(|adapter| {
                let required_limits = wgpu::Limits {
                    max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d,
                    ..wgpu::Limits::default()
                };
                let asked = wgpu::DeviceDescriptor {
                    required_limits,
                    ..Default::default()
                };
                pollster::block_on(adapter.request_device(&asked)).ok()
            })
            .map(|(device, queue)| Self::new(device, queue))
    }

    /// The longest side a picture on this device may have.
    pub fn max_texture_side(&self) -> usize {
        self.device.limits().max_texture_dimension_2d as usize
    }
}

/// Where a GPU profile's frames go: PolyWright's compositor, which owns the
/// egui registration.
pub trait GpuSink: Send {
    /// `texture` ([`TARGET_FORMAT`], the view's size, the same texture for
    /// every frame of a generation) holds the newest frame. `damage` is as
    /// the app sent it. Called on the view's thread once the GPU has
    /// finished writing, so the texture is ready to sample.
    fn frame(&mut self, texture: &wgpu::Texture, damage: Option<&[Rect]>);
}

impl fmt::Debug for dyn GpuSink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("GpuSink")
    }
}

/// A full-screen triangle that samples one texture into a
/// [`TARGET_FORMAT`] target. Sampling a BGRA8 texture yields RGBA in shader
/// order, so this is the swizzle `copy_texture_to_texture` can't do.
#[derive(Debug)]
pub struct Blit {
    /// The pipeline.
    pipeline: wgpu::RenderPipeline,
    /// A nearest sampler: the target is the source's size.
    sampler: wgpu::Sampler,
}

/// The blit's shader.
const BLIT: &str = r"
@group(0) @binding(0) var t: texture_2d<f32>;
@group(0) @binding(1) var s: sampler;
struct V { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return V(vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0), uv);
}
@fragment fn fs(v: V) -> @location(0) vec4<f32> { return textureSample(t, s, v.uv); }
";

impl Blit {
    /// The pipeline, on `device`.
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pipeui-blit"),
            source: wgpu::ShaderSource::Wgsl(BLIT.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("pipeui-blit"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(TARGET_FORMAT.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("pipeui-blit"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        Self { pipeline, sampler }
    }

    /// Record a draw of `source` over all of `target`.
    pub fn encode(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::Texture,
        target: &wgpu::Texture,
    ) {
        let source = source.create_view(&Default::default());
        let target = target.create_view(&Default::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pipeui-blit"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("pipeui-blit"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Draw `source` into `target`, submit, and wait for the GPU to finish.
    pub fn run(
        &self,
        gpu: &Gpu,
        source: &wgpu::Texture,
        target: &wgpu::Texture,
    ) -> Result<(), String> {
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        self.encode(&gpu.device, &mut encoder, source, target);
        let index = gpu.queue.submit([encoder.finish()]);
        let waited = gpu.device.poll(wgpu::PollType::Wait {
            submission_index: Some(index),
            timeout: None,
        });
        waited.as_ref().map(drop).map_err(ToString::to_string)
    }
}

/// A host-owned [`TARGET_FORMAT`] texture of `width × height` that a blit
/// draws into, egui samples and [`read_rgba`] reads.
pub fn target_texture(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("pipeui-live-view"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: TARGET_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// A plain [`SLOT_FORMAT`] texture the CPU writes slots into (`dxgi`) or
/// tests stand in for a shared slot with.
pub fn slot_texture(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("pipeui-slot"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: SLOT_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

/// Write `bytes` (rows `pitch` bytes apart) into all of `texture`.
pub fn write_texture(gpu: &Gpu, texture: &wgpu::Texture, bytes: &[u8], pitch: u32) {
    gpu.queue.write_texture(
        texture.as_image_copy(),
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(pitch),
            rows_per_image: None,
        },
        texture.size(),
    );
}

/// `texture`'s pixels on the CPU, 4 bytes each, as stored: RGBA for a
/// [`TARGET_FORMAT`] texture. Waits for the GPU. For snapshots, never per
/// frame.
pub fn read_rgba(gpu: &Gpu, texture: &wgpu::Texture) -> Result<Canvas, String> {
    let (width, height) = (texture.width(), texture.height());
    let row = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded = row.div_ceil(align) * align;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("pipeui-readback"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        texture.size(),
    );
    gpu.queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, drop);
    let polled = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    let mapped = slice.get_mapped_range();
    polled
        .as_ref()
        .map_err(ToString::to_string)
        .and(mapped.as_ref().map_err(ToString::to_string))
        .map(|data| {
            let mut canvas = Canvas::new(width, height);
            let rows = data.chunks(padded as usize);
            for (out, src) in canvas.rgba.chunks_mut(row as usize).zip(rows) {
                out.copy_from_slice(src.get(..row as usize).unwrap_or_default());
            }
            canvas
        })
}

/// One generation's slot textures, the target they are blitted into, and
/// the sink that gets it: the part of `frame` every profile shares.
#[derive(Debug)]
pub(crate) struct Compositor {
    /// The host's device.
    pub(crate) gpu: Gpu,
    /// The swizzle.
    blit: Blit,
    /// Where frames go.
    sink: Box<dyn GpuSink>,
    /// The current generation's slots, as wgpu textures.
    pub(crate) slots: Vec<wgpu::Texture>,
    /// The current generation's target.
    target: Option<wgpu::Texture>,
}

impl Compositor {
    /// A compositor on `gpu`, handing frames to `sink`.
    pub(crate) fn new(gpu: Gpu, sink: Box<dyn GpuSink>) -> Self {
        Self {
            blit: Blit::new(&gpu.device),
            gpu,
            sink,
            slots: Vec::new(),
            target: None,
        }
    }

    /// Start a generation: its slots, and a new target of `width × height`.
    pub(crate) fn set(&mut self, slots: Vec<wgpu::Texture>, width: u32, height: u32) {
        self.target = Some(target_texture(&self.gpu.device, width, height));
        self.slots = slots;
    }

    /// Blit every slot once, so each is in its sampled layout before the
    /// app first writes it: a layout change from UNDEFINED may discard.
    #[cfg(target_os = "linux")]
    pub(crate) fn prime(&self) {
        let targets = self.target.iter();
        let pairs = targets.flat_map(|target| self.slots.iter().map(move |slot| (target, slot)));
        for (target, slot) in pairs {
            drop(self.blit.run(&self.gpu, slot, target));
        }
    }

    /// Blit `slot` into the target, wait, and hand it to the sink.
    pub(crate) fn frame(&mut self, slot: u32, damage: Option<&[Rect]>) -> Result<(), String> {
        let source = self.slots.get(slot as usize);
        let (Some(source), Some(target)) = (source, &self.target) else {
            return Err(format!("slot {slot} has no texture"));
        };
        let sink = &mut self.sink;
        self.blit
            .run(&self.gpu, source, target)
            .map(|()| sink.frame(target, damage))
    }
}

#[cfg(test)]
mod tests;

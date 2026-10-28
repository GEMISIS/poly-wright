//! Written panels drawn off screen, for their visual check and preview
//! ([`polywright_project_agent::PanelCamera`]): the panel's spec, its
//! bindings resolved by the scene, laid out by panel-egui in PolyWright's
//! own theme and fonts on a page that scrolls as the workspace's does,
//! then rendered by egui's wgpu renderer into a texture and read back as
//! PNG.
//! The page is drawn whole: scrolled down a window at a time, each window
//! rendered, and the windows stitched into one picture as tall as the
//! page, so what sits below the window's fold is seen too.
//!
//! It runs on the service's blocking pool, never the UI thread, on the
//! window's own GPU device when it shares one, else on a device of its own
//! made the first time a panel is drawn. Each picture has an egui context
//! and renderer of its own, so pictures never share state with the window.
//!
//! A bug in drawing a panel (a picture too big for the GPU, once) fails
//! just that picture: [`OffscreenCamera::shoot`] catches the panic and
//! says it couldn't draw the panel. Its items' pictures are decoded and
//! uploaded as its views ask for them ([`SceneHost`]). What the frames left to apply is held
//! in `Deltas`, which clears it on every way out, a panic included: egui
//! panics when a texture change is dropped unapplied, and a panic while
//! unwinding from another ends the process.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex, PoisonError};

use eframe::egui;
use eframe::egui_wgpu::{Renderer, RendererOptions, ScreenDescriptor, wgpu};
use panel_egui::view::ViewHost;
use panel_egui::{PanelHost, PanelView, Registry, Theme};
use panel_spec::catalog::Catalog;
use panel_spec::presets::PresetLayers;
use panel_spec::slice::{ModelSlice, ViewState};
use panel_spec::{Binding, EditPolicy};
use pipeui_egui::page::Scrolled;
use pipeui_sys::{Gpu, TARGET_FORMAT, read_rgba, target_texture};
use polywright_project_agent::{MAX_SHOT_HEIGHT, PanelCamera, Scene};
use polywright_ui::theme::{self, Appearance};
use serde_json::Value;

/// How many frames a picture is laid out over: egui sizes some things
/// from the frame before (a split's panes, a row's height).
pub const SETTLE_FRAMES: usize = 4;

/// The page's background, under the panel, as the workspace's dark one.
const PAGE: wgpu::Color = wgpu::Color {
    r: 0.07,
    g: 0.07,
    b: 0.08,
    a: 1.0,
};

/// Draws panels off screen.
pub struct OffscreenCamera {
    /// The GPU, once there is one: the window's, or one made on first use;
    /// `None` inside when no adapter could be had.
    gpu: Mutex<Option<Option<Gpu>>>,
    /// Makes a GPU of its own when it has none.
    make: fn() -> Option<Gpu>,
}

impl OffscreenCamera {
    /// A camera on `gpu`, the window's device when it shares one; with
    /// none, it makes one the first time it draws.
    pub fn new(gpu: Option<Gpu>) -> Self {
        Self::with_maker(gpu, Gpu::headless)
    }

    /// [`OffscreenCamera::new`], making a device with `make`.
    pub fn with_maker(gpu: Option<Gpu>, make: fn() -> Option<Gpu>) -> Self {
        Self {
            gpu: Mutex::new(gpu.map(Some)),
            make,
        }
    }

    /// Its GPU, made now if it has none yet.
    fn gpu(&self) -> Result<Gpu, String> {
        let mut gpu = self.gpu.lock().unwrap_or_else(PoisonError::into_inner);
        let gpu = gpu.get_or_insert_with(self.make);
        gpu.clone()
            .ok_or_else(|| "no GPU adapter to draw the panel with".to_owned())
    }
}

impl PanelCamera for OffscreenCamera {
    /// [`PanelCamera::shoot`]; a panic while drawing is a bug in
    /// PolyWright, and fails just this picture.
    fn shoot(&self, scene: &Scene<'_>, size: [u32; 2]) -> Result<Vec<u8>, String> {
        let drawn = polywright_core::contain::catch(|| self.draw(scene, size));
        drawn.unwrap_or_else(|panic| Err(format!("PolyWright couldn't draw the panel: {panic}")))
    }
}

impl OffscreenCamera {
    /// [`PanelCamera::shoot`], uncaught.
    fn draw(&self, scene: &Scene<'_>, size: [u32; 2]) -> Result<Vec<u8>, String> {
        let gpu = self.gpu()?;
        let page = lay_out(scene, (size, gpu.max_texture_side()));
        let strips: Result<Vec<Vec<u8>>, String> = page
            .strips
            .iter()
            .map(|strip| {
                render(
                    &gpu,
                    &strip.shapes,
                    page.textures.first(strip.textures),
                    size,
                )
            })
            .collect();
        strips.and_then(|strips| {
            let (height, rgba) = stitch(size, &page, strips);
            png([size[0], height], rgba)
        })
    }
}

/// What a panel drawn off screen is given: the scene's model, slices and
/// pictures, each picture decoded and uploaded the first time a view asks
/// for it, and kept for the frames after.
pub(crate) struct SceneHost<'a> {
    /// The scene.
    scene: &'a Scene<'a>,
    /// The context the pictures are uploaded to.
    ctx: egui::Context,
    /// Each picture asked for, by item and slot: its texture, or `None`
    /// when it has none or it doesn't decode.
    pictures: RefCell<BTreeMap<(String, String), Option<egui::TextureHandle>>>,
}

impl<'a> SceneHost<'a> {
    /// A host for `scene`, uploading to `ctx`.
    pub(crate) fn new(scene: &'a Scene<'a>, ctx: &egui::Context) -> Self {
        Self {
            scene,
            ctx: ctx.clone(),
            pictures: RefCell::default(),
        }
    }

    /// The texture of the picture in `slot` of `item`, decoded and uploaded
    /// now if it hasn't been.
    fn picture(&self, item: &str, slot: &str) -> Option<egui::TextureHandle> {
        let key = (item.to_owned(), slot.to_owned());
        let mut pictures = self.pictures.borrow_mut();
        let known = pictures.entry(key).or_insert_with(|| {
            let bytes = (self.scene.pictures)(item, slot)?;
            let rgba = image::load_from_memory(&bytes).ok()?.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let picture = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            let name = format!("{item}#{slot}");
            Some(self.ctx.load_texture(name, picture, egui::TextureOptions::NEAREST))
        });
        known.clone()
    }
}

impl ViewHost for SceneHost<'_> {
    fn kind_schema(&self, kind: &str) -> Option<Value> {
        self.scene.model.kinds.get(kind)?.schema.clone()
    }

    fn pickable(&self, kind: &str) -> Vec<(String, String)> {
        self.scene.model.pickable.get(kind).cloned().unwrap_or_default()
    }

    fn image(&self, item: &str, slot: &str, _max_side: u32) -> Option<egui::TextureId> {
        self.picture(item, slot).map(|texture| texture.id())
    }

    fn kind_policy(&self, kind: &str) -> EditPolicy {
        self.scene
            .model
            .kinds
            .get(kind)
            .map_or(EditPolicy::Authored, |view| view.policy)
    }

    fn image_size(&self, item: &str, slot: &str) -> Option<[u32; 2]> {
        let [width, height] = self.picture(item, slot)?.size();
        Some([width as u32, height as u32])
    }
}

impl PanelHost for SceneHost<'_> {
    fn resolve(&self, binding: &Binding, state: &ViewState) -> ModelSlice {
        (self.scene.slices)(binding, state)
    }
}

/// Texture changes egui made that are still to be applied, in order:
/// cleared when dropped, however that happens. egui panics (in a debug
/// build) when a change is dropped unapplied, and a panic while unwinding
/// from another, one in [`supply`] say, ends the process.
#[derive(Default)]
struct Deltas(Vec<egui::TexturesDelta>);

impl Deltas {
    /// Add `delta`, the next frame's.
    fn push(&mut self, delta: egui::TexturesDelta) {
        self.0.push(delta);
    }

    /// How many there are.
    fn len(&self) -> usize {
        self.0.len()
    }

    /// The first `count`, or all of them when there are fewer.
    fn first(&self, count: usize) -> &[egui::TexturesDelta] {
        self.0.get(..count).unwrap_or(&self.0)
    }
}

impl Drop for Deltas {
    fn drop(&mut self) {
        for delta in &mut self.0 {
            delta.clear();
        }
    }
}

/// A panel's page laid out: each window of it drawn, and every texture
/// change its frames made, in order.
struct Page {
    /// Each window of the page, top first.
    strips: Vec<Strip>,
    /// Every texture change, in order.
    textures: Deltas,
    /// The first row of a window that shows the page, in pixels: what is
    /// above it is the window's own margin.
    top: u32,
}

/// One window of a page: what it paints, how far down the page is
/// scrolled in it, and how many of the page's texture changes it needs.
struct Strip {
    /// Its shapes.
    shapes: Vec<egui::epaint::ClippedPrimitive>,
    /// How far down the page is scrolled, in pixels.
    offset: u32,
    /// How many of the page's texture changes come before it.
    textures: usize,
}

/// Lay the panel `scene` shows out in a window of `size`, over
/// [`SETTLE_FRAMES`] frames, in PolyWright's dark theme, its pictures
/// uploaded as its views ask for them; then scroll its page down a viewport
/// at a time, until all of it has been drawn or the picture would be taller
/// than [`MAX_SHOT_HEIGHT`]. The window's layout is kept: an editor that
/// sizes itself to the room the window has is drawn as the window draws
/// it. `largest` is the longest side a picture on the camera's GPU may
/// have: egui otherwise assumes 2048, and scales any larger picture down.
fn lay_out(scene: &Scene<'_>, (size, largest): ([u32; 2], usize)) -> Page {
    let ctx = egui::Context::default();
    theme::install(&ctx, Appearance::Dark);
    let mut view = PanelView::new(
        scene.spec.clone(),
        Arc::new(Catalog::builtin()),
        PresetLayers::builtin_ref(),
        Arc::new(Registry::builtin()),
        None,
    );
    view.set_theme(Theme::for_visuals(&ctx.global_style().visuals));
    let host = SceneHost::new(scene, &ctx);
    let rect =
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size[0] as f32, size[1] as f32));
    let input = egui::RawInput {
        screen_rect: Some(rect),
        max_texture_side: Some(largest),
        ..egui::RawInput::default()
    };
    let mut textures = Deltas::default();
    let mut frame = |offset: u32, textures: &mut Deltas| {
        let mut scrolled = Scrolled {
            content_height: 0.0,
            viewport: rect,
        };
        let output = ctx.run_ui(input.clone(), |ui| {
            egui::Frame::central_panel(ui.style()).show(ui, |ui| {
                let salt = "polywright-panel-shot";
                let page = pipeui_egui::page::scroll_to(ui, salt, offset as f32, |ui| {
                    view.show(ui, &host);
                });
                scrolled = page.1;
            });
        });
        textures.push(output.textures_delta);
        let shapes = ctx.tessellate(output.shapes, 1.0);
        (shapes, scrolled)
    };
    let mut drawn = frame(0, &mut textures);
    for _ in 1..SETTLE_FRAMES {
        drawn = frame(0, &mut textures);
    }
    let (shapes, scrolled) = drawn;
    let top = scrolled.viewport.top().clamp(0.0, rect.bottom()) as u32;
    let bottom = scrolled.viewport.bottom().clamp(0.0, rect.bottom()) as u32;
    let seen = bottom.saturating_sub(top).max(1);
    let last = (scrolled.content_height.ceil() as u32).saturating_sub(seen);
    let mut strips = vec![Strip {
        shapes,
        offset: 0,
        textures: textures.len(),
    }];
    let mut offset = 0;
    while offset < last && size[1] + offset < MAX_SHOT_HEIGHT {
        offset = (offset + seen).min(last);
        // A frame to scroll, and one to draw what it scrolled to.
        frame(offset, &mut textures);
        let (shapes, _) = frame(offset, &mut textures);
        strips.push(Strip {
            shapes,
            offset,
            textures: textures.len(),
        });
    }
    Page {
        strips,
        textures,
        top,
    }
}

/// The page's windows, `strips` (RGBA, each `size`), drawn as one picture
/// `size`'s width: the first whole, each after it from the top of the
/// page's viewport down, as far down as it was scrolled. Its height, at
/// most [`MAX_SHOT_HEIGHT`], and its pixels.
fn stitch(size: [u32; 2], page: &Page, strips: Vec<Vec<u8>>) -> (u32, Vec<u8>) {
    let row = size[0] as usize * 4;
    let scrolled = page.strips.last().map_or(0, |strip| strip.offset);
    let height = (size[1] + scrolled).min(MAX_SHOT_HEIGHT.max(size[1]));
    let mut picture = vec![0u8; row * height as usize];
    for (strip, rgba) in page.strips.iter().zip(&strips) {
        let from = match strip.offset {
            0 => 0,
            _ => page.top,
        };
        for y in from..size[1] {
            let (to, source) = ((y + strip.offset) as usize * row, y as usize * row);
            if let (Some(to), Some(source)) = (
                picture.get_mut(to..to + row),
                rgba.get(source..source + row),
            ) {
                to.copy_from_slice(source);
            }
        }
    }
    (height, picture)
}

/// Render `shapes`, after `textures`, into a texture of `size` on `gpu`,
/// and read it back as RGBA.
fn render(
    gpu: &Gpu,
    shapes: &[egui::epaint::ClippedPrimitive],
    textures: &[egui::TexturesDelta],
    size: [u32; 2],
) -> Result<Vec<u8>, String> {
    let (device, queue) = (&gpu.device, &gpu.queue);
    let mut renderer = Renderer::new(device, TARGET_FORMAT, RendererOptions::default());
    // Each delta is applied whole, in order: the font atlas comes first. A
    // picture's renderer goes with it, and every texture in it, so nothing
    // is freed.
    for delta in textures {
        for (id, images) in &delta.set {
            for image in images {
                renderer.update_texture(device, queue, *id, image);
            }
        }
    }
    let screen = ScreenDescriptor {
        size_in_pixels: size,
        pixels_per_point: 1.0,
    };
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let buffers = renderer.update_buffers(device, queue, &mut encoder, shapes, &screen);
    let texture = target_texture(device, size[0], size[1]);
    let target = texture.create_view(&wgpu::TextureViewDescriptor::default());
    {
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("polywright-panel-shot"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(PAGE),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                ..Default::default()
            })
            .forget_lifetime();
        renderer.render(&mut pass, shapes, &screen);
    }
    queue.submit(buffers.into_iter().chain([encoder.finish()]));
    read_rgba(gpu, &texture).map(|canvas| canvas.rgba)
}

/// `rgba`, `size` pixels, as PNG bytes.
fn png(size: [u32; 2], rgba: Vec<u8>) -> Result<Vec<u8>, String> {
    let image = image::RgbaImage::from_raw(size[0], size[1], rgba);
    let encoded = image.and_then(|image| {
        let mut bytes = Cursor::new(Vec::new());
        let written = image.write_to(&mut bytes, image::ImageFormat::Png);
        written.ok().map(|()| bytes.into_inner())
    });
    encoded.ok_or_else(|| "the panel's pixels don't make a picture".to_owned())
}

#[cfg(test)]
#[path = "panel_shot_tests.rs"]
mod tests;

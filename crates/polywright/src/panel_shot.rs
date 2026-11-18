//! Written panels drawn off screen, for their visual check and preview
//! ([`polywright_project_agent::PanelCamera`]): the panel's spec, its
//! bindings resolved by the scene, laid out by panel-egui in PolyWright's
//! own theme and fonts in a window of the size asked for (each component
//! at its natural height, lists taking what is left), with the tabs the
//! scene opens, and drawn whole from its top: a panel taller than the
//! window is drawn on, past the window's bottom, as the page scrolls to
//! it, down to [`SHOT_MOST_HEIGHT`]. Then it is rendered
//! by egui's wgpu renderer into a texture and read back as PNG, with what
//! the last frame measured as cut off.
//!
//! It runs on the service's blocking pool, never the UI thread, on the
//! window's own GPU device when it shares one, else on a device of its own
//! made the first time a panel is drawn. Each picture has an egui context
//! and renderer of its own, so pictures never share state with the window.
//! Its items' files are read as its views ask for them by the scene's
//! host, at once: pictures, a working copy's layers, sounds' timelines and
//! videos' frames ([`polywright_project_agent::SceneMedia`]), so a view
//! shows the project's real media, never a placeholder while it loads.
//!
//! A bug in drawing a panel (a picture too big for the GPU, once) fails
//! just that picture: [`OffscreenCamera::shoot`] catches the panic and
//! says it couldn't draw the panel. What the frames left to apply is held
//! in `Deltas`, which clears it on every way out, a panic included: egui
//! panics when a texture change is dropped unapplied, and a panic while
//! unwinding from another ends the process.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex, PoisonError};

use eframe::egui;
use eframe::egui_wgpu::{Renderer, RendererOptions, ScreenDescriptor, wgpu};
use panel_egui::panel::{LAYOUT_STATE, set_tab};
use panel_egui::view::ViewHost;
use panel_egui::{FrameRequest, PanelHost, PanelView, Registry, SurfaceKind, Theme};
use panel_spec::catalog::Catalog;
use panel_spec::presets::PresetLayers;
use panel_spec::raster::Raster;
use panel_spec::slice::{ModelSlice, ViewState};
use panel_spec::{Binding, EditPolicy};
use pipeui_sys::{Gpu, TARGET_FORMAT, read_rgba, target_texture};
use polywright_core::worker::TrackInfo;
use polywright_project_agent::{
    Measured, PanelCamera, SHOT_MOST_HEIGHT, Scene, Shot, page_height, screens_of,
};
use polywright_ui::theme::{self, Appearance};
use serde_json::Value;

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
    fn shoot(&self, scene: &Scene<'_>, size: [u32; 2]) -> Result<Shot, String> {
        let drawn = polywright_core::contain::catch(|| self.draw(scene, size));
        drawn.unwrap_or_else(|panic| Err(format!("PolyWright couldn't draw the panel: {panic}")))
    }
}

impl OffscreenCamera {
    /// [`PanelCamera::shoot`], uncaught.
    fn draw(&self, scene: &Scene<'_>, size: [u32; 2]) -> Result<Shot, String> {
        let gpu = self.gpu()?;
        let laid = lay_out(scene, (size, gpu.max_texture_side()));
        let (cut, settled) = laid.measured;
        let page = [size[0], page_height(laid.height, size[1])];
        let rgba = render(
            &gpu,
            &laid.shapes,
            laid.textures.first(laid.textures.len()),
            page,
        );
        // What the vision model is sent: the page cut at the window's height;
        // a page of one screen is that screen, sent as it is, encoded once.
        let cuts = screens_of(laid.height, size[1]);
        let cut_up = |rgba: &[u8]| -> Result<Vec<Vec<u8>>, String> {
            cuts.iter()
                .filter(|_| cuts.len() > 1)
                .copied()
                .map(|(top, bottom)| {
                    png([size[0], bottom - top], rows(rgba, size[0], (top, bottom)))
                })
                .collect()
        };
        rgba.and_then(|rgba| {
            cut_up(&rgba).and_then(|screens| {
                png(page, rgba).map(|png| Shot {
                    png,
                    screens,
                    height: laid.height,
                    cut,
                    settled,
                })
            })
        })
    }
}

/// The rows `top` to `bottom` of `rgba`, a picture `width` pixels wide.
fn rows(rgba: &[u8], width: u32, (top, bottom): (u32, u32)) -> Vec<u8> {
    let row = width as usize * 4;
    rgba[top as usize * row..bottom as usize * row].to_vec()
}

/// What a panel laid out off screen left to draw ([`lay_out`]).
struct Laid {
    /// The last frame's shapes.
    shapes: Vec<egui::epaint::ClippedPrimitive>,
    /// Every texture change the frames made, in order.
    textures: Deltas,
    /// What it cut off once settled, in words, and whether it settled.
    measured: (Vec<Measured>, bool),
    /// How tall the whole panel is, from the window's top, in points.
    height: u32,
}

/// A picture asked for: uploaded, and its pixels.
type Shown = Option<(egui::TextureHandle, Arc<Raster>)>;

/// A working copy's layer asked for, by item, slot and layer.
type Layers = BTreeMap<(String, String, String), Option<Arc<Raster>>>;

/// What a panel drawn off screen is given: the scene's model, slices and
/// media, each file read the first time a view asks for it (a picture
/// uploaded too), and kept for the frames after.
pub(crate) struct SceneHost<'a> {
    /// The scene.
    scene: &'a Scene<'a>,
    /// The context the pictures are uploaded to.
    ctx: egui::Context,
    /// Each picture asked for, by item and slot; `None` when it has none.
    pictures: RefCell<BTreeMap<(String, String), Shown>>,
    /// Each layer asked for, by item, slot and layer.
    layers: RefCell<Layers>,
    /// Each sound's or video's timeline asked for, by item and slot.
    tracks: RefCell<BTreeMap<(String, String), Option<TrackInfo>>>,
    /// Each video frame asked for, by item, slot and time.
    frames: RefCell<BTreeMap<(String, String, u64), Shown>>,
}

impl<'a> SceneHost<'a> {
    /// A host for `scene`, uploading to `ctx`.
    pub(crate) fn new(scene: &'a Scene<'a>, ctx: &egui::Context) -> Self {
        Self {
            scene,
            ctx: ctx.clone(),
            pictures: RefCell::default(),
            layers: RefCell::default(),
            tracks: RefCell::default(),
            frames: RefCell::default(),
        }
    }

    /// The picture in `slot` of `item`, read and uploaded now if it hasn't
    /// been.
    fn picture(&self, item: &str, slot: &str) -> Shown {
        let key = (item.to_owned(), slot.to_owned());
        let mut pictures = self.pictures.borrow_mut();
        let known = pictures.entry(key).or_insert_with(|| {
            let raster = self.scene.media.picture(item, slot)?;
            Some(self.upload(&format!("{item}#{slot}"), raster))
        });
        known.clone()
    }

    /// `raster` uploaded as the texture `name`, with its pixels.
    fn upload(&self, name: &str, raster: Raster) -> (egui::TextureHandle, Arc<Raster>) {
        let size = [raster.width as usize, raster.height as usize];
        let picture = egui::ColorImage::from_rgba_unmultiplied(size, &raster.rgba());
        let texture = self
            .ctx
            .load_texture(name, picture, egui::TextureOptions::NEAREST);
        (texture, Arc::new(raster))
    }

    /// The timeline of the sound or video in `slot` of `item`, read now if
    /// it hasn't been.
    fn track(&self, item: &str, slot: &str) -> Option<TrackInfo> {
        let key = (item.to_owned(), slot.to_owned());
        let mut tracks = self.tracks.borrow_mut();
        let known = tracks
            .entry(key)
            .or_insert_with(|| self.scene.media.track(item, slot));
        known.clone()
    }
}

impl ViewHost for SceneHost<'_> {
    fn kind_schema(&self, kind: &str) -> Option<Value> {
        self.scene.model.kinds.get(kind)?.schema.clone()
    }

    fn kind_extends(&self, kind: &str) -> Option<String> {
        self.scene.model.kinds.get(kind)?.extends.clone()
    }

    fn pickable(
        &self,
        kind: &str,
        filter: &serde_json::Map<String, Value>,
    ) -> std::sync::Arc<Vec<panel_spec::Pick>> {
        self.scene.model.pickable.picks(kind, filter)
    }

    fn pick_misfit(
        &self,
        kind: &str,
        filter: &serde_json::Map<String, Value>,
        key: &str,
    ) -> Option<String> {
        self.scene.model.pickable.misfit(kind, filter, key)
    }

    fn image(&self, item: &str, slot: &str, _max_side: u32) -> Option<egui::TextureId> {
        self.picture(item, slot).map(|(texture, _)| texture.id())
    }

    fn raster(&self, item: &str, slot: &str) -> Option<Arc<Raster>> {
        self.picture(item, slot).map(|(_, raster)| raster)
    }

    fn layer_raster(&self, item: &str, slot: &str, layer: &str) -> Option<Arc<Raster>> {
        let key = (item.to_owned(), slot.to_owned(), layer.to_owned());
        let mut layers = self.layers.borrow_mut();
        let known = layers
            .entry(key)
            .or_insert_with(|| self.scene.media.layer(item, slot, layer).map(Arc::new));
        known.clone()
    }

    fn waveform(&self, item: &str, slot: &str, buckets: usize) -> Option<Vec<f32>> {
        self.track(item, slot)?.peaks_in(buckets)
    }

    fn duration_ms(&self, item: &str, slot: &str) -> Option<u64> {
        self.track(item, slot)?.duration_ms
    }

    /// A video's frame at its playhead; a preview, a model and a page have
    /// nothing to show headless.
    fn frame(&self, request: &FrameRequest<'_>) -> Option<egui::TextureId> {
        let slot = request
            .slot
            .filter(|_| request.kind == SurfaceKind::Video)?;
        let (source, at) = (request.source, request.position_ms);
        let key = (source.to_owned(), slot.to_owned(), at);
        let mut frames = self.frames.borrow_mut();
        let known = frames.entry(key).or_insert_with(|| {
            let frame = self.scene.media.frame(source, slot, at)?;
            Some(self.upload(&format!("{source}#{slot}@{at}"), frame))
        });
        known.as_ref().map(|(texture, _)| texture.id())
    }

    fn agent_unavailable(&self, agent: &str) -> Option<String> {
        self.scene.model.unavailable.get(agent).cloned()
    }

    fn command_unavailable(&self, command: &str) -> Option<String> {
        self.scene.model.unavailable.get(command).cloned()
    }

    fn kind_policy(&self, kind: &str) -> EditPolicy {
        self.scene
            .model
            .kinds
            .get(kind)
            .map_or(EditPolicy::Authored, |view| view.policy)
    }

    fn image_size(&self, item: &str, slot: &str) -> Option<[u32; 2]> {
        let (_, raster) = self.picture(item, slot)?;
        Some([raster.width, raster.height])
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
/// from another ends the process.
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

/// Lay the panel `scene` shows out in a window of `size` until it settles
/// ([`settle`]: egui sizes a split's panes and a row's height from the
/// frame before), in PolyWright's dark theme, its pictures uploaded as its
/// views ask for them, and draw it whole from its top on a page as tall as
/// the most a picture is ([`SHOT_MOST_HEIGHT`]): laid out as in the
/// window, the part the window scrolls to drawn under it
/// ([`PanelView::draw_whole`]). What it leaves: the last frame's shapes,
/// every texture change the frames made, in order, what it cut off once
/// settled ([`panel_egui::cutoff::cut_off`]), in words, with whether it
/// settled, and how tall the whole panel is. `largest` is the longest side
/// a picture on the camera's GPU may have: egui otherwise assumes 2048, and
/// scales any larger picture down.
fn lay_out(scene: &Scene<'_>, (size, largest): ([u32; 2], usize)) -> Laid {
    let ctx = egui::Context::default();
    theme::install(&ctx, Appearance::Dark);
    let mut view = PanelView::new(
        scene.spec.clone(),
        Arc::new(Catalog::builtin()),
        PresetLayers::builtin_ref(),
        Arc::new(Registry::builtin()),
        opened(scene.tabs),
    );
    view.set_theme(Theme::for_visuals(&ctx.global_style().visuals));
    let host = SceneHost::new(scene, &ctx);
    let page = SHOT_MOST_HEIGHT.max(size[1]);
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size[0] as f32, page as f32));
    let input = egui::RawInput {
        screen_rect: Some(rect),
        max_texture_side: Some(largest),
        ..egui::RawInput::default()
    };
    let mut textures = Deltas::default();
    let mut shapes = Vec::new();
    let mut height = size[1];
    let laid = settle(MOST_FRAMES, &mut || {
        let output = ctx.run_ui(input.clone(), |ui| {
            let frame = egui::Frame::central_panel(ui.style());
            // The room the window's scroll would give it, inside the frame.
            let room = size[1] as f32 - frame.total_margin().sum().y;
            view.draw_whole(Some(room));
            frame.show(ui, |ui| {
                view.show(ui, &host);
            });
            // The panel as it drew itself, and the frame around it, to the
            // nearest point: a fraction past the window is no more of it.
            let whole = view.drawn_height() + frame.total_margin().sum().y;
            height = whole.round().max(0.0) as u32;
        });
        textures.push(output.textures_delta);
        shapes = ctx.tessellate(output.shapes, 1.0);
        let cut = panel_egui::cutoff::cut_off(&ctx)
            .iter()
            .map(measured)
            .collect();
        (panel_egui::cutoff::settled(&ctx), cut)
    });
    Laid {
        shapes,
        textures,
        measured: laid,
        height,
    }
}

/// `cut` as the look reads it: its component, its words, what to do and
/// whether it blocks.
pub fn measured(cut: &panel_egui::cutoff::Cut) -> Measured {
    Measured {
        component: cut.component.clone(),
        words: cut.words(),
        fix: cut.fix.clone(),
        blocks: cut.blocks,
    }
}

/// The most frames a picture is laid out over before it is taken as it
/// is: a layout settles over a frame or two for each level its splits go
/// down, and real panels nest a few deep.
pub const MOST_FRAMES: usize = 24;

/// What a layout settled on, drawn by `frame` (which says whether it moved
/// no measure, and what it cut off, in words) until a frame measures what
/// the one before it did, at most `most` frames: what was cut off, and
/// whether it settled. One that never settles says nothing was cut: what
/// a frame still moving cut off is not the panel's.
pub fn settle<T: PartialEq>(
    most: usize,
    frame: &mut dyn FnMut() -> (bool, Vec<T>),
) -> (Vec<T>, bool) {
    let mut before: Option<Vec<T>> = None;
    for _ in 0..most {
        let (still, cut) = frame();
        if still && before.as_ref() == Some(&cut) {
            return (cut, true);
        }
        before = Some(cut);
    }
    (Vec::new(), false)
}

/// The view state that opens each tab row at its path on the tab `tabs`
/// names; `None`, as it opens, when it names none.
fn opened(tabs: &[(String, usize)]) -> Option<ViewState> {
    if tabs.is_empty() {
        return None;
    }
    let mut layout = Value::Null;
    for (path, at) in tabs {
        set_tab(&mut layout, path, *at);
    }
    let mut state = ViewState::default();
    state.components.insert(LAYOUT_STATE.to_owned(), layout);
    Some(state)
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

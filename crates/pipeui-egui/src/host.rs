//! What a host gives the renderer: its controls and theme, the web
//! surfaces it places, decoded pictures, live app views' frames, the
//! approval strip, and where "Ask the agent to fix" goes. [`StandaloneHost`] is a complete host for
//! standalone use and tests.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use egui::{
    Align2, ColorImage, Context, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureId, Ui,
    Vec2,
};
use pipeui_core::diag::Diagnostic;
use pipeui_core::doc::Element;
use pipeui_core::payload::{ContentHash, Payload, Signal};

use crate::controls::{Controls, RawControls};
use crate::frame::FrameHost;
use crate::theme::Theme;

/// One web-surface element (`video`, `audio`, `model3d`, `webview`) to
/// place this frame. The host keeps a webview per [`Surface::key`] and
/// moves it over [`Surface::rect`]; a key it is not asked for in a frame
/// is off screen (park it).
#[derive(Debug)]
pub struct Surface<'a> {
    /// A stable key: the element's id, or its JSON Pointer in the tree.
    pub key: &'a str,
    /// The element's node id, when it has one.
    pub node: Option<&'a str>,
    /// The builtin page (`video`, `audio`, `model3d`) or `webview`.
    pub kind: &'a str,
    /// Where it goes, in egui points.
    pub rect: Rect,
    /// The element: its props (`src`, `serve`, `autoplay`...).
    pub element: &'a Element,
    /// The latest value on each accepted value port, by port.
    pub values: &'a BTreeMap<String, Signal>,
    /// Events and stream chunks delivered since the last frame, in order
    /// (`play`, `pause`, `seek`...).
    pub inbox: Vec<(String, Signal)>,
}

/// Where a picture comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageSource<'a> {
    /// A project path or panel-folder asset (an `src` prop, a file-ref, a
    /// Markdown image).
    Path(&'a str),
    /// Encoded bytes that arrived on a port.
    Bytes(&'a Payload),
}

impl ImageSource<'_> {
    /// Its cache key.
    pub fn key(&self) -> ImageKey {
        match self {
            Self::Path(path) => ImageKey::Path((*path).to_owned()),
            Self::Bytes(payload) => ImageKey::Hash(payload.hash()),
        }
    }
}

/// A picture to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageRequest<'a> {
    /// The element asking, when it has an id.
    pub node: Option<&'a str>,
    /// Where it comes from.
    pub source: ImageSource<'a>,
    /// Whether the asker edits the picture and needs its pixels
    /// ([`Picture::Pixels`]) rather than only a texture.
    pub pixels: bool,
}

/// What identifies a picture in an [`ImageCache`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ImageKey {
    /// By path.
    Path(String),
    /// By the content hash of its payload.
    Hash(ContentHash),
}

impl ImageKey {
    /// The path of a picture asked for by path.
    pub fn path(&self) -> Option<&str> {
        match self {
            Self::Path(path) => Some(path),
            Self::Hash(_) => None,
        }
    }
}

/// A picture's state.
#[derive(Debug, Clone, PartialEq)]
pub enum Picture {
    /// Decoded and uploaded: its texture and size in pixels.
    Ready(TextureId, Vec2),
    /// Asked for, not decoded yet.
    Loading,
    /// The file is not there.
    Missing,
    /// It can't be shown, and why.
    Failed(String),
    /// Decoded, its pixels kept for a request that edits them
    /// ([`ImageRequest::pixels`]).
    Pixels(Arc<ColorImage>),
}

impl Picture {
    /// Its texture and size, when ready.
    pub fn ready(&self) -> Option<(TextureId, Vec2)> {
        match self {
            Self::Ready(texture, size) => Some((*texture, *size)),
            _ => None,
        }
    }
}

/// A picture the renderer asked for that the host has not supplied yet:
/// decode it off the UI thread and hand the result to
/// [`ImageCache::insert`] (or [`ImageCache::fail`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WantedImage {
    /// Its key.
    pub key: ImageKey,
    /// The encoded bytes, for a picture that arrived on a port.
    pub bytes: Option<Payload>,
}

/// Decoded pictures by key, uploaded as textures. It never decodes: a miss
/// is recorded once in [`ImageCache::take_wanted`] and shows as loading
/// until the host inserts the decoded image.
#[derive(Default)]
pub struct ImageCache {
    /// What is known about each key asked for.
    known: HashMap<ImageKey, Picture>,
    /// The uploaded textures, kept alive while cached.
    textures: HashMap<ImageKey, TextureHandle>,
    /// Keys asked for and not yet known, in order.
    wanted: Vec<WantedImage>,
    /// The keys in `wanted` or already handed out.
    asked: HashSet<ImageKey>,
    /// The keys an editor asked for with their pixels.
    keep: HashSet<ImageKey>,
    /// The pixels of those of them that are decoded.
    pixels: HashMap<ImageKey, Arc<ColorImage>>,
}

impl ImageCache {
    /// An empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// The picture `request` names; a first miss is recorded as wanted.
    /// One asked for with its pixels is decoded again when it was decoded
    /// without them.
    pub fn get(&mut self, request: &ImageRequest<'_>) -> Picture {
        let key = request.source.key();
        if request.pixels && self.keep.insert(key.clone()) {
            self.asked.remove(&key);
        }
        match (request.pixels, self.pixels.get(&key), self.known.get(&key)) {
            (true, Some(pixels), _) => return Picture::Pixels(pixels.clone()),
            (true, None, Some(Picture::Ready(..))) | (_, _, None) => {}
            (_, _, Some(picture)) => return picture.clone(),
        }
        if self.asked.insert(key.clone()) {
            let bytes = match request.source {
                ImageSource::Bytes(payload) => Some(payload.clone()),
                ImageSource::Path(_) => None,
            };
            self.wanted.push(WantedImage { key, bytes });
        }
        Picture::Loading
    }

    /// Every picture asked for since the last call.
    pub fn take_wanted(&mut self) -> Vec<WantedImage> {
        std::mem::take(&mut self.wanted)
    }

    /// Upload a decoded picture.
    pub fn insert(&mut self, ctx: &Context, key: ImageKey, image: ColorImage) {
        if self.keep.contains(&key) {
            self.pixels.insert(key.clone(), Arc::new(image.clone()));
        }
        let name = format!("pipeui-image-{key:?}");
        let texture = crate::texture::load(ctx, name, image, egui::TextureOptions::LINEAR);
        let picture = Picture::Ready(texture.id(), texture.size_vec2());
        self.known.insert(key.clone(), picture);
        self.textures.insert(key, texture);
    }

    /// Record that a picture can't be shown ([`Picture::Missing`] or
    /// [`Picture::Failed`]).
    pub fn fail(&mut self, key: ImageKey, picture: Picture) {
        self.known.insert(key, picture);
    }

    /// Forget a picture (its file changed), so it is asked for again.
    pub fn forget(&mut self, key: &ImageKey) {
        self.known.remove(key);
        self.textures.remove(key);
        self.asked.remove(key);
        self.pixels.remove(key);
    }
}

/// An element whose kind the baseline doesn't have (a host extension such
/// as PolyWright's `diagram`).
#[derive(Debug)]
pub struct Extension<'a> {
    /// A stable key: the element's id, or its JSON Pointer in the tree.
    pub key: &'a str,
    /// The element.
    pub element: &'a Element,
    /// The latest value on each accepted value port, by port.
    pub values: &'a BTreeMap<String, Signal>,
}

/// What the renderer needs from its host.
pub trait RenderHost {
    /// The widgets elements draw through.
    fn controls(&self) -> &dyn Controls;
    /// The look.
    fn theme(&self) -> &Theme;
    /// Place a web surface over `surface.rect` (or draw its placeholder);
    /// what the page emitted since the last frame, as `(port, payload)`.
    fn surface(&mut self, ui: &mut Ui, surface: Surface<'_>) -> Vec<(String, Payload)>;
    /// A decoded picture. Never decode on the UI thread: return
    /// [`Picture::Loading`] and decode elsewhere ([`ImageCache`] does this).
    fn image(&mut self, ctx: &Context, request: &ImageRequest<'_>) -> Picture;
    /// Draw the panel's approval strip (commands waiting for the user),
    /// above its elements; draw nothing when none wait.
    fn approvals(&mut self, ui: &mut Ui);
    /// The user pressed "Ask the agent to fix" on `node`'s issue.
    fn ask_fix(&mut self, node: &str, issue: &Diagnostic);
    /// Draw an element of a kind the baseline doesn't have; what it
    /// emitted, as `(port, payload)`.
    fn extension(&mut self, ui: &mut Ui, extension: Extension<'_>) -> Vec<(String, Payload)>;
    /// Where live app views get their frames and send input first; `None`
    /// (the default) for a host with no live views, whose `live_view`s show
    /// their status and send input on their `input` port.
    fn frames(&mut self) -> Option<&mut dyn FrameHost> {
        None
    }
}

/// What a standalone host's surface placeholder says.
pub fn surface_note(kind: &str) -> String {
    format!("{kind} (web surface)")
}

/// What a standalone host's placeholder for `surface` says. A sound or a
/// clip can't play off screen, so it names what it would play: its file,
/// from its `src` port's file ref or its `src` prop, and how long it runs
/// when the ref says (`audio: theme.wav, 0:30`), or that it has nothing
/// to play yet; anything else says what kind of web surface it is
/// ([`surface_note`]). A panel's look is judged from a picture its camera
/// draws with this host, so a sound shows as more than a box.
pub fn surface_label(surface: &Surface<'_>) -> String {
    let kind = surface.kind;
    if !matches!(kind, "audio" | "video") {
        return surface_note(kind);
    }
    let port = match surface.values.get("src") {
        Some(Signal::Value(payload))
            if payload.mime.essence() == pipeui_core::wellknown::FILE_REF =>
        {
            payload.from_json::<serde_json::Value>().ok()
        }
        _ => None,
    };
    let path = match &port {
        Some(file) => file.get("path").and_then(serde_json::Value::as_str),
        None => surface
            .element
            .props
            .get("src")
            .and_then(serde_json::Value::as_str),
    };
    let Some(path) = path.filter(|path| !path.is_empty()) else {
        return format!("{kind}: nothing to play yet");
    };
    let name = path.rsplit('/').next().unwrap_or(path);
    let millis = port.as_ref().and_then(|file| file.get("duration_ms"));
    match millis.and_then(serde_json::Value::as_u64) {
        Some(ms) => {
            let seconds = ms.div_ceil(1000);
            format!("{kind}: {name}, {}:{:02}", seconds / 60, seconds % 60)
        }
        None => format!("{kind}: {name}"),
    }
}

/// What an unknown element says.
pub fn unknown_note(kind: &str) -> String {
    format!("Unknown element: {kind}")
}

/// A complete host for standalone use and tests: raw egui controls, the
/// default theme, an [`ImageCache`], placeholders for web surfaces and
/// unknown kinds, and the fix requests it was given.
#[derive(Default)]
pub struct StandaloneHost {
    /// The controls.
    pub controls: RawControls,
    /// The look.
    pub theme: Theme,
    /// Decoded pictures.
    pub images: ImageCache,
    /// Every "Ask the agent to fix" pressed, in order.
    pub fixes: Vec<(String, Diagnostic)>,
    /// Every surface placed in the last frame, by key, and where.
    pub surfaces: BTreeMap<String, Rect>,
    /// What each surface's page emits next frame, by key.
    pub surface_events: BTreeMap<String, Vec<(String, Payload)>>,
    /// Every signal surfaces received, by key, in order.
    pub surface_inbox: BTreeMap<String, Vec<(String, Signal)>>,
    /// Live app views' frames, when it has any.
    pub frames: Option<Box<dyn FrameHost>>,
}

impl StandaloneHost {
    /// A host with `theme`.
    pub fn new(theme: Theme) -> Self {
        Self {
            theme,
            ..Self::default()
        }
    }
}

/// A quiet framed box with a centered note over `rect` (already
/// allocated by the caller).
pub fn placeholder(
    ui: &mut Ui,
    theme: &Theme,
    id: egui::Id,
    rect: Rect,
    note: &str,
) -> egui::Response {
    let response = ui.interact(rect, id, Sense::hover());
    let painter = ui.painter();
    painter.rect(
        rect,
        theme.radius,
        theme.inset,
        Stroke::new(1.0, theme.hairline),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        note,
        theme.font(theme.caption_size),
        theme.text_secondary,
    );
    let note = note.to_owned();
    response.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Label, true, note.clone()));
    response
}

impl RenderHost for StandaloneHost {
    fn controls(&self) -> &dyn Controls {
        &self.controls
    }

    fn theme(&self) -> &Theme {
        &self.theme
    }

    fn surface(&mut self, ui: &mut Ui, surface: Surface<'_>) -> Vec<(String, Payload)> {
        let id = egui::Id::unique(("pipeui-surface", surface.key));
        placeholder(ui, &self.theme, id, surface.rect, &surface_label(&surface));
        self.surfaces.insert(surface.key.to_owned(), surface.rect);
        self.surface_inbox
            .entry(surface.key.to_owned())
            .or_default()
            .extend(surface.inbox);
        self.surface_events.remove(surface.key).unwrap_or_default()
    }

    fn image(&mut self, _ctx: &Context, request: &ImageRequest<'_>) -> Picture {
        self.images.get(request)
    }

    fn approvals(&mut self, _ui: &mut Ui) {}

    fn ask_fix(&mut self, node: &str, issue: &Diagnostic) {
        self.fixes.push((node.to_owned(), issue.clone()));
    }

    fn extension(&mut self, ui: &mut Ui, extension: Extension<'_>) -> Vec<(String, Payload)> {
        let theme = &self.theme;
        let note = unknown_note(&extension.element.kind);
        ui.label(egui::RichText::new(note).color(theme.warn));
        Vec::new()
    }

    fn frames(&mut self) -> Option<&mut dyn FrameHost> {
        self.frames
            .as_mut()
            .map(|frames| frames.as_mut() as &mut dyn FrameHost)
    }
}

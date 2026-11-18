//! A picture, sound or video on the file page, drawn by the media views
//! panels use: the image canvas (fitted, zoomed, its size in pixels), the
//! sound's waveform and the video's poster, each with its controls.
//!
//! The page is a one-component panel ([`FilePage`]) over the file alone:
//! its one item, [`ITEM`], holds the file as its part [`SLOT`]. What its
//! views ask of the host (the picture, the timeline, a frame) is asked of
//! the worker by the file's path ([`Command::LoadFileMedia`]) instead of
//! by an item's part, and what comes back is handed to the same pictures,
//! timelines and frames a panel keeps, so nothing is read on the UI
//! thread. A file read again is shown afresh.
//!
//! ```mermaid
//! flowchart LR
//!   view[media view] -->|image / waveform / frame| host[FileHost]
//!   host -->|first ask| wanted[asks after the frame]
//!   wanted -->|LoadFileMedia path| worker
//!   worker -->|FileMedia| arrived[FilePage::arrived]
//!   arrived --> host
//! ```

use std::sync::Arc;

use eframe::egui::{Context, TextureId, Ui};
use panel_egui::{FrameRequest, PanelHost, PanelView, Registry, ViewHost};
use panel_spec::presets::PresetLayers;
use panel_spec::raster::Raster;
use panel_spec::slice::{ModelSlice, SliceItem, SlicePart, ViewState};
use panel_spec::spec::PanelSpec;
use panel_spec::{Binding, Catalog};
use polywright_core::Command;
use polywright_core::project_file::MediaKind;
use polywright_core::worker::{FileAsk, FileMedia, ModelSnapshot, PanelCommand};
use serde_json::Value;

use super::PanelViews;
use super::frames::VideoFrames;
use super::host::{Pictures, SliceCache, UiHost};
use super::media::{LiveFrames, Media};
use crate::model::files::Files;

/// The id the file page's view goes by, as a panel's would.
pub(crate) const FILE_PANEL: &str = "file";

/// The one item the file page's view shows.
pub(crate) const ITEM: &str = "file/shown";

/// The part of [`ITEM`] that is the file.
pub(crate) const SLOT: &str = "file";

/// The spec of the file page's view for `media`: the media view panels
/// use for it, with what lets the user look and listen (zoom, play).
fn spec(media: MediaKind) -> PanelSpec {
    let (component, controllers) = match media {
        MediaKind::Picture => ("view.image_canvas", "ctl.navigate"),
        MediaKind::Sound => ("view.audio", "ctl.transport"),
        MediaKind::Video => ("view.video", "ctl.transport"),
    };
    let source = format!(
        "panel_id: {FILE_PANEL}\ntitle: File\nlayout: media\ncomponents:\n  - slot: media\n    component: \
         {component}\n    bind: {{ item: {ITEM} }}\n    controllers: [{controllers}]\n"
    );
    panel_spec::parse_panel(&source).expect("the file page's spec is fixed and parses")
}

/// The slice of the file at `path`, of the media type `mime`: [`ITEM`],
/// named after the file, holding it as [`SLOT`].
fn slice(path: &str, mime: &str) -> ModelSlice {
    let mut item = SliceItem::new("file", "shown");
    let name = crate::views::editor::file_name(path);
    item.fields
        .insert("title".to_owned(), Value::String(name.to_owned()));
    item.parts.push(SlicePart::made(SLOT, path, mime));
    ModelSlice::Item { item }
}

/// What the worker is asked for a view's ask of the panel host, when it is
/// one the file page answers.
pub(crate) fn ask_of(command: &PanelCommand) -> Option<FileAsk> {
    match command {
        PanelCommand::LoadPicture { .. } => Some(FileAsk::Picture),
        PanelCommand::LoadTrack { .. } => Some(FileAsk::Track),
        PanelCommand::LoadFrame { at_ms, .. } => Some(FileAsk::Frame(*at_ms)),
        _ => None,
    }
}

/// A picture, sound or video on the file page, and what its view draws
/// from.
pub(crate) struct FilePage {
    /// The file.
    pub(crate) path: String,
    /// Which read of the file it shows ([`crate::model::files::OpenFile::reads`]).
    pub(crate) reads: u64,
    /// The view.
    view: PanelView,
    /// What the view shows: the file, as [`ITEM`]'s part.
    slice: ModelSlice,
    /// An empty cache, for the host's fingerprints: the file has none.
    cache: SliceCache,
    /// Its picture.
    pictures: Pictures,
    /// Its timeline.
    media: Media,
    /// Its video's frames.
    frames: VideoFrames,
    /// Why its picture, its timeline and its frames couldn't be read, in
    /// the worker's words, as the last answer the views took of each said.
    failures: [Option<String>; 3],
    /// Whether it was last themed dark.
    dark: Option<bool>,
}

impl FilePage {
    /// The page of the file at `path`, read for the `reads`th time, a
    /// `media` of the media type `mime`.
    pub(crate) fn new(
        path: &str,
        reads: u64,
        (media, mime): (MediaKind, &str),
        catalog: Arc<Catalog>,
    ) -> Self {
        let mut view = PanelView::new(
            spec(media),
            catalog,
            PresetLayers::builtin_ref(),
            Arc::new(Registry::builtin()),
            None,
        );
        // The view takes the room the page has, at any window size.
        view.fill_room(true);
        Self {
            path: path.to_owned(),
            reads,
            view,
            slice: slice(path, mime),
            cache: SliceCache::default(),
            pictures: Pictures::default(),
            media: Media::default(),
            frames: VideoFrames::default(),
            failures: [None, None, None],
            dark: None,
        }
    }

    /// What was asked of the file arrived: handed to its picture, timeline
    /// or frames as a panel's would be. Each answer the views take says
    /// whether that sort of ask failed, so a later good one clears an
    /// earlier failure.
    pub(crate) fn arrived(
        &mut self,
        egui: &Context,
        ask: FileAsk,
        media: Result<FileMedia, String>,
    ) {
        let at = (ITEM, SLOT, None);
        match ask {
            FileAsk::Picture => {
                let picture = image(media);
                self.failures[0] = picture.as_ref().err().cloned();
                self.pictures.arrived(egui, at, picture);
            }
            FileAsk::Track => {
                let track = match media {
                    Ok(FileMedia::Track(track)) => Ok(track),
                    Ok(FileMedia::Image(_)) => Err(WRONG_ANSWER.to_owned()),
                    Err(why) => Err(why),
                };
                self.failures[1] = track.as_ref().err().cloned();
                self.media.track_arrived(at, track);
            }
            FileAsk::Frame(at_ms) => {
                let frame = image(media);
                let why = frame.as_ref().err().cloned();
                if self.frames.arrived(egui, at, at_ms, frame) {
                    self.failures[2] = why;
                }
            }
        }
    }

    /// Why the file couldn't be read, when the last answer of some sort
    /// failed: its frames first, then its timeline, then its picture.
    pub(crate) fn failure(&self) -> Option<&String> {
        self.failures.iter().rev().flatten().next()
    }

    /// Draw the view into `ui` with the window's `live` frames, and return
    /// what to ask the worker for.
    pub(crate) fn show(&mut self, ui: &mut Ui, live: &LiveFrames) -> Vec<Command> {
        let dark = ui.visuals().dark_mode;
        if self.dark != Some(dark) {
            self.view
                .set_theme(crate::theme::panel::panel_theme_for(ui.visuals()));
            self.dark = Some(dark);
        }
        let model = ModelSnapshot::default();
        // Its timeline, unique to this read of this file: another file, or
        // this one read afresh, is another, and stops its sound.
        let place = crate::sound::Place::File {
            path: self.path.clone(),
            read: self.reads,
        };
        let host = FileHost {
            slice: &self.slice,
            inner: UiHost {
                panel: FILE_PANEL,
                cache: &self.cache,
                pictures: &self.pictures,
                media: &self.media,
                frames: &self.frames,
                web_live: false,
                live,
                model: &model,
                actions: &[],
                tasks: &[],
                sound: crate::sound::here(ui.ctx(), &place),
            },
        };
        // Only the view state changes (a zoom, the playhead): nothing to
        // save or send.
        let out = self.view.show(ui, &host);
        let state = self.view.view_state();
        super::media::listen(ui.ctx(), &place, &out, state, (&self.media, false));
        self.pictures
            .take_wanted(FILE_PANEL)
            .into_iter()
            .chain(self.media.take_wanted())
            .chain(self.frames.take_wanted())
            .filter_map(|command| ask_of(&command))
            .map(|ask| Command::LoadFileMedia {
                path: self.path.clone(),
                read: self.reads,
                ask,
            })
            .collect()
    }
}

/// What an answer of the wrong sort says: a picture asked, a timeline
/// given, or the other way about.
pub(crate) const WRONG_ANSWER: &str = "The worker answered with something else.";

/// The pixels `media` holds, or why there are none.
fn image(
    media: Result<FileMedia, String>,
) -> Result<polywright_core::worker::DecodedImage, String> {
    match media {
        Ok(FileMedia::Image(image)) => Ok(image),
        Ok(FileMedia::Track(_)) => Err(WRONG_ANSWER.to_owned()),
        Err(why) => Err(why),
    }
}

/// The file page's host: the file's one slice, and the window's pictures,
/// timelines and frames for the rest.
struct FileHost<'a> {
    /// The slice of the file.
    slice: &'a ModelSlice,
    /// The pictures, timelines and frames.
    inner: UiHost<'a>,
}

impl ViewHost for FileHost<'_> {
    fn image(&self, item: &str, slot: &str, max_side: u32) -> Option<TextureId> {
        self.inner.image(item, slot, max_side)
    }

    fn image_failure(&self, item: &str, slot: &str) -> Option<String> {
        self.inner.image_failure(item, slot)
    }

    fn raster(&self, item: &str, slot: &str) -> Option<Arc<Raster>> {
        self.inner.raster(item, slot)
    }

    fn image_size(&self, item: &str, slot: &str) -> Option<[u32; 2]> {
        self.inner.image_size(item, slot)
    }

    fn waveform(&self, item: &str, slot: &str, buckets: usize) -> Option<Vec<f32>> {
        self.inner.waveform(item, slot, buckets)
    }

    fn duration_ms(&self, item: &str, slot: &str) -> Option<u64> {
        self.inner.duration_ms(item, slot)
    }

    fn heard(&self, instance: &str) -> Option<panel_egui::Heard> {
        self.inner.heard(instance)
    }

    fn playback_note(&self, instance: &str) -> Option<String> {
        self.inner.playback_note(instance)
    }

    fn frame(&self, request: &FrameRequest<'_>) -> Option<TextureId> {
        self.inner.frame(request)
    }

    fn frames_failed(&self, item: &str, slot: &str) -> bool {
        self.inner.frames_failed(item, slot)
    }
}

impl PanelHost for FileHost<'_> {
    fn resolve(&self, _binding: &Binding, _state: &ViewState) -> ModelSlice {
        self.slice.clone()
    }
}

impl PanelViews {
    /// Before the window draws: hand the file page what the worker read of
    /// its file since the last frame. What was read of a file it no longer
    /// shows, or for an earlier read of it, is dropped.
    pub(crate) fn sync_file(&mut self, egui: &Context, files: &mut Files) {
        for (path, read, ask, media) in files.take_media() {
            let page = self.file.as_mut();
            if let Some(page) = page.filter(|page| page.path == path && page.reads == read) {
                page.arrived(egui, ask, media);
            }
        }
    }

    /// Draw the picture, sound or video at `path`, read for the `reads`th
    /// time, a `media` of the media type `mime`: the page made for it,
    /// made afresh for another file or another read. Returns what to ask
    /// the worker for.
    pub(crate) fn show_file(
        &mut self,
        ui: &mut Ui,
        (path, reads): (&str, u64),
        media: (MediaKind, &str),
    ) -> Vec<Command> {
        let stale = self
            .file
            .as_ref()
            .is_none_or(|page| page.path != path || page.reads != reads);
        if stale {
            self.file = None;
        }
        let catalog = &self.catalog;
        let page = self
            .file
            .get_or_insert_with(|| FilePage::new(path, reads, media, Arc::clone(catalog)));
        page.show(ui, &self.live)
    }

    /// The least height the view of the file shows whole in, as the view
    /// last drew; nothing before it has drawn.
    pub(crate) fn file_least(&self) -> f32 {
        let least = self.file.as_ref().and_then(|page| page.view.least_height());
        least.unwrap_or(0.0)
    }

    /// Why the picture, sound or video at `path`, read for the `reads`th
    /// time, couldn't be read, when the file page shows it and it couldn't.
    pub(crate) fn file_failure(&self, (path, reads): (&str, u64)) -> Option<String> {
        let page = self.file.as_ref()?;
        let shown = page.path == path && page.reads == reads;
        page.failure().filter(|_| shown).cloned()
    }
}

#[cfg(test)]
mod tests;

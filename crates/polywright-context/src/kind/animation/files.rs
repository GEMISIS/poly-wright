//! An animated part's files: a JSON index, the frames it names (one sprite
//! sheet, or one picture per frame, as the part's `storage` says), and the
//! key pose the frames were drawn from.
//!
//! The index is the part's first file, where the item's kind keeps it
//! (`art/hero/sprite.json`); the pictures sit beside it, named after it:
//! `sprite.png` (the sheet, one row per state and one column per frame),
//! `sprite-walk-1.png` (a frame, counting from 1) and `sprite-key.png`.
//! The index names them relative to its own folder, so the folder moves as
//! one:
//!
//! ```json
//! {"frame_size": "64x64", "fps": 8, "storage": "sheet", "sheet": "sprite.png",
//!  "key": "sprite-key.png",
//!  "states": [{"name": "walk", "loop": true, "frames": [{"x": 0, "y": 0}, {"x": 64, "y": 0}]}]}
//! ```
//!
//! This index is the one contract for an animated part, whoever reads it:
//! the panel's views (the raw sheet's cells outlined, its playback a tab
//! per state), the project's code, and any other tool. `frame_size` is
//! every frame's `<width>x<height>` in pixels and `fps` the speed of a
//! state without its own; each state has a `name`, `loop` (whether it plays
//! over and over, `true` when left out), maybe its own `fps`, and its
//! `frames` in play order, each the top left of its frame-sized cell in
//! the sheet (`x`, `y`, in pixels), or, when the frames are files, the
//! frame's `file`. `sheet` and `key` name the
//! sheet and the key pose beside the index.
//!
//! An editor is sent the same index with project paths ([`editor_doc`]),
//! and saves a bundle: the states and one sheet picture holding them, in
//! base64 ([`from_bundle`]). Whatever comes in, [`write()`] lays the frames
//! out as the part's storage says, records each file on the item, and
//! removes the part's files it no longer names.

use std::io::Cursor;
use std::path::Path;

use base64::Engine as _;
use image::{ImageFormat, Rgba, RgbaImage};
use leviath_core::mime::MimeRegistry;
use panel_spec::address::{Facts, Parts, is_inline_json};
use panel_spec::path::ProjectPath;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{AnimationSpec, AnimationStorage};
use crate::files::write_atomic;
use crate::item::{ItemRecord, PartRef};
use crate::kind::Layout;

/// The extension of an animated part's index.
pub const INDEX_EXT: &str = "json";

/// An animated part's index, as kept beside its pictures.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Index {
    /// Every frame's size, `<width>x<height>`.
    pub frame_size: String,
    /// The fps a state without its own plays at.
    pub fps: u32,
    /// How the frames are kept.
    #[serde(default)]
    pub storage: AnimationStorage,
    /// The sprite sheet, when the frames are cells of one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    /// The key pose the frames were drawn from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// The states, in order.
    pub states: Vec<IndexState>,
}

/// One state in an [`Index`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexState {
    /// Its name.
    pub name: String,
    /// Its own fps, when it differs from the index's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<u32>,
    /// Whether it plays over and over.
    #[serde(default = "looping", rename = "loop")]
    pub looping: bool,
    /// Its frames, in order.
    #[serde(default)]
    pub frames: Vec<Frame>,
}

fn looping() -> bool {
    true
}

/// Where one frame is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Frame {
    /// A cell of the sheet: its top left, in pixels.
    Cell {
        /// Pixels from the sheet's left.
        x: u32,
        /// Pixels from the sheet's top.
        y: u32,
    },
    /// A picture of its own.
    File {
        /// Its name, beside the index (or a project path, in an editor's
        /// document).
        file: String,
    },
}

/// An animation's pictures.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Animation {
    /// The key pose, when there is one.
    pub key: Option<RgbaImage>,
    /// The states, in order.
    pub states: Vec<Strip>,
}

/// One state's frames.
#[derive(Debug, Clone, PartialEq)]
pub struct Strip {
    /// Its name.
    pub name: String,
    /// Its own fps, when it differs from the animation's.
    pub fps: Option<u32>,
    /// Whether it plays over and over.
    pub looping: bool,
    /// Its frames, in order.
    pub frames: Vec<RgbaImage>,
}

impl Animation {
    /// The state named `name`, made (with no frames, as `spec` declares
    /// it) when there is none yet.
    pub fn strip(&mut self, name: &str, spec: &AnimationSpec) -> &mut Strip {
        let at = match self.states.iter().position(|strip| strip.name == name) {
            Some(at) => at,
            None => {
                let declared = spec.state(name);
                self.states.push(Strip {
                    name: name.to_owned(),
                    fps: declared.and_then(|state| state.fps),
                    looping: declared.is_none_or(|state| state.looping),
                    frames: Vec::new(),
                });
                self.states.len() - 1
            }
        };
        &mut self.states[at]
    }
}

/// The names of the files beside an index.
struct Names {
    /// The folder they are in, `""` at the project's root.
    folder: String,
    /// The index's name without its extension.
    stem: String,
}

impl Names {
    fn of(index: &ProjectPath) -> Self {
        let name = index.file_name();
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        Self {
            folder: index.parent().unwrap_or_default().to_owned(),
            stem: stem.to_owned(),
        }
    }

    /// `name`, beside the index, as a project path.
    fn beside(&self, name: &str) -> String {
        match self.folder.is_empty() {
            true => name.to_owned(),
            false => format!("{}/{name}", self.folder),
        }
    }

    fn sheet(&self) -> String {
        format!("{}.png", self.stem)
    }

    fn key(&self) -> String {
        format!("{}-key.png", self.stem)
    }

    fn frame(&self, state: &str, n: usize) -> String {
        format!("{}-{state}-{n}.png", self.stem)
    }

    /// What `name`, a file beside the index `old`, is called beside this
    /// one: named after this index as it was after the old one
    /// (`slime-sprite-key.png` beside `slime-sprite.json` is
    /// `boss-sprite-key.png` beside `boss-sprite.json`); a file not named
    /// after the old index keeps its name, behind this one's.
    fn renamed(&self, old: &Names, name: &str) -> String {
        match name.strip_prefix(old.stem.as_str()) {
            Some(rest) => format!("{}{rest}", self.stem),
            None => format!("{}-{name}", self.stem),
        }
    }
}

/// Where `file`, one of the files of a part whose index is at `old`, goes
/// when the index moves to `new`: beside the new index, named after it as
/// it was named after the old one. It is the name [`renamed`] gives the
/// file in the index, so the index and its files move as one.
pub fn moved_beside(old: &ProjectPath, new: &ProjectPath, file: &ProjectPath) -> String {
    let (old, new) = (Names::of(old), Names::of(new));
    let beside = file
        .as_str()
        .strip_prefix(&format!("{}/", old.folder))
        .unwrap_or(file.file_name());
    new.beside(&new.renamed(&old, beside))
}

/// The index `bytes`, kept at `old`, as it reads kept at `new`: the sheet,
/// the key pose and each frame's file it names called what
/// [`moved_beside`] calls them. `None` when `bytes` are no index.
pub fn renamed(bytes: &[u8], old: &ProjectPath, new: &ProjectPath) -> Option<Vec<u8>> {
    let mut index: Index = serde_json::from_slice(bytes).ok()?;
    let (old, new) = (Names::of(old), Names::of(new));
    let rename = |name: &mut String| *name = new.renamed(&old, name);
    index.sheet.iter_mut().for_each(rename);
    index.key.iter_mut().for_each(rename);
    for frame in index.states.iter_mut().flat_map(|state| &mut state.frames) {
        if let Frame::File { file } = frame {
            rename(file);
        }
    }
    Some(serde_json::to_vec_pretty(&index).expect("an index always serializes"))
}

/// Whether `part` is an index of `slot`: the one definition, for every
/// reader of an index, here and in the panel's slice. A part is an index
/// when the slice can carry its content ([`is_inline_json`]: a JSON type,
/// at most [`panel_spec::address::MAX_INLINE_JSON`] bytes), so no side
/// treats as an index what the other cannot read.
fn is_index(part: &PartRef, slot: &str) -> bool {
    part.slot == slot && is_inline_json(part.blob.mime_type.as_str(), part.blob.size)
}

/// `record`'s index of `slot`: its first part there that is JSON the slice
/// can carry (`is_index`).
pub fn index_part<'a>(record: &'a ItemRecord, slot: &str) -> Option<&'a PartRef> {
    record.parts.iter().find(|part| is_index(part, slot))
}

/// Where `record`'s index of `slot` is, or goes: where it is already, else
/// where `layout` keeps the slot's first file.
pub fn index_path(record: &ItemRecord, slot: &str, layout: &Layout) -> Result<ProjectPath, String> {
    match index_part(record, slot) {
        Some(part) => Ok(part.path.clone()),
        None => layout.path_for(&record.id.0, slot, 1, INDEX_EXT),
    }
}

/// `record`'s index of `slot` in the project at `root`, with where it is;
/// `None` while there is none, or it is not an index.
pub fn load_index(root: &Path, record: &ItemRecord, slot: &str) -> Option<(ProjectPath, Index)> {
    let part = index_part(record, slot)?;
    let bytes = std::fs::read(root.join(part.path.as_str())).ok()?;
    let index = serde_json::from_slice(&bytes).ok()?;
    Some((part.path.clone(), index))
}

/// What reads a project file's bytes: the file system under a project's
/// root, or whatever a test counts reads with.
pub type ReadFile<'a> = &'a dyn Fn(&ProjectPath) -> Option<Vec<u8>>;

/// Where among `record`'s parts the file of `slot` of type `mime` is, in
/// the project at `root`: for a picture (`image/`), the sheet the slot's
/// index names, when it names one that is a part of the slot, never the
/// key pose beside it, whatever order they were recorded in; else the
/// slot's first part whose type starts with `mime`; else its first. An
/// address `slot#n` names the slot's `n`th file, whatever its type. The
/// panel's slice reads an address the same way ([`panel_spec::address`]).
pub fn picture_part(
    root: Option<&Path>,
    record: &ItemRecord,
    slot: &str,
    mime: &str,
) -> Option<usize> {
    let read = |path: &ProjectPath| std::fs::read(root?.join(path.as_str())).ok();
    picture_part_with(&read, record, slot, mime)
}

/// [`picture_part`], reading the index with `read`. The index is read only
/// when the answer can depend on it: a bare slot, asked for as a picture.
pub fn picture_part_with(
    read: ReadFile<'_>,
    record: &ItemRecord,
    slot: &str,
    mime: &str,
) -> Option<usize> {
    let sheets = match mime.starts_with("image/") {
        true => sheets(read, record, slot),
        false => vec![None; record.parts.len()],
    };
    panel_spec::address::place(&parts(record, &sheets), slot, mime)
}

/// Where among `record`'s parts the file a media view of the address
/// `slot` shows is, in the project at `root`: its picture (as
/// [`picture_part`] finds it), sound, video or model, else the slot's
/// first. This is what a bare slot means to a panel; a view that wants
/// another part of the slot sends its `slot#n`, which never reads an
/// index.
pub fn media_part(root: Option<&Path>, record: &ItemRecord, slot: &str) -> Option<usize> {
    let read = |path: &ProjectPath| std::fs::read(root?.join(path.as_str())).ok();
    media_part_with(&read, record, slot)
}

/// [`media_part`], reading the index with `read`.
pub fn media_part_with(read: ReadFile<'_>, record: &ItemRecord, slot: &str) -> Option<usize> {
    let sheets = sheets(read, record, slot);
    panel_spec::address::media_place(&parts(record, &sheets), slot)
}

/// The sheet the index of the slot `address` names, at the index's place
/// among `record`'s parts (the others `None`): read only for a bare slot,
/// and only up to the first index that names one. An index is a part the
/// slice reads as JSON too ([`panel_spec::address::is_inline_json`]).
fn sheets(read: ReadFile<'_>, record: &ItemRecord, address: &str) -> Vec<Option<String>> {
    let mut sheets = vec![None; record.parts.len()];
    let (slot, place) = panel_spec::slice::split_slot(address);
    // A sheet is a picture: a slot holding none (a sound, a video) has no
    // sheet to find, however many JSON parts it keeps.
    let pictures = record
        .parts
        .iter()
        .any(|part| part.slot == slot && part.blob.mime_type.as_str().starts_with("image/"));
    if place.is_some() || !pictures {
        return sheets;
    }
    for (at, part) in record.parts.iter().enumerate() {
        if !is_index(part, slot) {
            continue;
        }
        let named = read(&part.path)
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .and_then(|index| Some(index.get("sheet")?.as_str()?.to_owned()));
        if named.is_some() {
            sheets[at] = named;
            break;
        }
    }
    sheets
}

/// What [`panel_spec::address`] needs to know of each of `record`'s parts.
fn parts<'a>(
    record: &'a ItemRecord,
    sheets: &'a [Option<String>],
) -> Parts<impl Fn(usize) -> Facts<'a> + 'a> {
    Parts::new(record.parts.len(), move |at| {
        let part = &record.parts[at];
        Facts {
            slot: &part.slot,
            mime: Some(part.blob.mime_type.as_str()),
            file: Some(part.path.file_name()),
            sheet: sheets[at].as_deref(),
        }
    })
}

/// What an editor is sent for `record`'s animated `slot` in the project at
/// `root`: its index with project paths, or, before it has one, `spec`'s
/// states as blank frames. A state `spec` declares that the index lacks is
/// added blank: its frames in the index's shape, the cells [`write()`]
/// lays a state out in, with no picture yet. A field
/// the index leaves out (a state's own fps, a sheet or key it has none
/// of) is left out, never null.
pub fn editor_doc(root: &Path, record: &ItemRecord, slot: &str, spec: &AnimationSpec) -> Value {
    let size = spec.frame_dimensions().unwrap_or((1, 1));
    let mut doc = match load_index(root, record, slot) {
        Some((path, index)) => {
            let names = Names::of(&path);
            let at = |name: &String| names.beside(name);
            let states: Vec<Value> = index
                .states
                .iter()
                .map(|state| {
                    let frames: Vec<Value> = state
                        .frames
                        .iter()
                        .map(|frame| match frame {
                            Frame::Cell { x, y } => json!({"x": x, "y": y}),
                            Frame::File { file } => json!({"file": at(file)}),
                        })
                        .collect();
                    given(json!({"name": state.name, "fps": state.fps,
                                 "loop": state.looping, "frames": frames}))
                })
                .collect();
            given(json!({"frame_size": index.frame_size, "fps": index.fps,
                         "sheet": index.sheet.as_ref().map(at),
                         "key": index.key.as_ref().map(at), "states": states}))
        }
        None => json!({"frame_size": spec.frame_size, "fps": spec.fps, "states": []}),
    };
    let states = doc["states"].as_array_mut().expect("made as a list");
    for declared in &spec.states {
        if !states.iter().any(|state| state["name"] == declared.name) {
            let row = u32::try_from(states.len()).unwrap_or(u32::MAX);
            let frames = blank_frames(declared.frames, row, size);
            states.push(given(json!({"name": declared.name, "fps": declared.fps,
                                     "loop": declared.looping, "frames": frames})));
        }
    }
    doc
}

/// `count` frames of a state on sheet row `row`, none drawn yet, where
/// [`write()`] lays them: the cells `size` big across the row, left to
/// right.
fn blank_frames(count: u32, row: u32, (width, height): (u32, u32)) -> Vec<Value> {
    (0..count)
        .map(|column| json!({"x": column * width, "y": row * height}))
        .collect()
}

/// `object` with only the fields it has: one that is `None` is left out,
/// never sent as null.
fn given(object: Value) -> Value {
    let fields = object.as_object().into_iter().flatten();
    let kept = fields.filter(|(_, value)| !value.is_null());
    Value::Object(
        kept.map(|(name, value)| (name.clone(), value.clone()))
            .collect(),
    )
}

/// A blank frame of `size`.
fn blank((width, height): (u32, u32)) -> RgbaImage {
    RgbaImage::from_pixel(width, height, Rgba([0, 0, 0, 0]))
}

/// The picture `bytes` hold, or `None` when they hold none.
fn decode(bytes: &[u8]) -> Option<RgbaImage> {
    image::load_from_memory(bytes)
        .ok()
        .map(|image| image.to_rgba8())
}

/// `picture` as PNG.
pub fn encode(picture: &RgbaImage) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    picture
        .write_to(&mut out, ImageFormat::Png)
        .expect("a picture in memory always encodes");
    out.into_inner()
}

/// `picture` on a blank frame of `size`, from its top left: cut down when
/// larger, padded when smaller.
fn framed(picture: &RgbaImage, size: (u32, u32)) -> RgbaImage {
    if picture.dimensions() == size {
        return picture.clone();
    }
    let mut frame = blank(size);
    image::imageops::replace(&mut frame, picture, 0, 0);
    frame
}

/// The cell of `sheet` at `x`, `y`, `size` big.
fn cell(sheet: &RgbaImage, x: u32, y: u32, size: (u32, u32)) -> RgbaImage {
    let cut = image::imageops::crop_imm(sheet, x, y, size.0, size.1).to_image();
    framed(&cut, size)
}

/// `record`'s animation in `slot`, from its files in the project at
/// `root`, each frame `spec`'s size; a frame whose picture is missing is
/// blank. Before the part has an index, it has no states.
pub fn read(root: &Path, record: &ItemRecord, slot: &str, spec: &AnimationSpec) -> Animation {
    let Some((path, index)) = load_index(root, record, slot) else {
        return Animation::default();
    };
    let size = spec.frame_dimensions().unwrap_or((1, 1));
    let names = Names::of(&path);
    let picture = |name: &String| {
        let file = root.join(names.beside(name));
        std::fs::read(file).ok().and_then(|bytes| decode(&bytes))
    };
    let sheet = index.sheet.as_ref().and_then(picture);
    let states = index
        .states
        .iter()
        .map(|state| Strip {
            name: state.name.clone(),
            fps: state.fps,
            looping: state.looping,
            frames: state
                .frames
                .iter()
                .map(|frame| {
                    let found = match frame {
                        Frame::Cell { x, y } => sheet.as_ref().map(|s| cell(s, *x, *y, size)),
                        Frame::File { file } => picture(file).map(|p| framed(&p, size)),
                    };
                    found.unwrap_or_else(|| blank(size))
                })
                .collect(),
        })
        .collect();
    Animation {
        key: index.key.as_ref().and_then(picture),
        states,
    }
}

/// The frames of `record`'s animation in `slot`, in the project at
/// `root`, that its files don't hold, by state and number from 1: a cell
/// of a sheet that can't be read or that the sheet doesn't reach, `spec`'s
/// frame size, or a frame's own file that can't be read. [`read`] gives
/// each of them a blank frame; a change, which redraws a frame from the
/// one the part has, has nothing to redraw it from. None before the part
/// has an index.
pub fn unheld(
    root: &Path,
    record: &ItemRecord,
    slot: &str,
    spec: &AnimationSpec,
) -> Vec<(String, u32)> {
    let Some((path, index)) = load_index(root, record, slot) else {
        return Vec::new();
    };
    let (width, height) = spec.frame_dimensions().unwrap_or((1, 1));
    let names = Names::of(&path);
    let picture = |name: &String| {
        let file = root.join(names.beside(name));
        std::fs::read(file).ok().and_then(|bytes| decode(&bytes))
    };
    let sheet = index.sheet.as_ref().and_then(picture);
    let held = |frame: &Frame| match frame {
        Frame::Cell { x, y } => sheet
            .as_ref()
            .is_some_and(|sheet| x + width <= sheet.width() && y + height <= sheet.height()),
        Frame::File { file } => picture(file).is_some(),
    };
    let mut lacking = Vec::new();
    for state in &index.states {
        for (frame, n) in state.frames.iter().zip(1..) {
            if !held(frame) {
                lacking.push((state.name.clone(), n));
            }
        }
    }
    lacking
}

/// The animation an editor saved: `{"frame_size", "states": [{"name",
/// "fps", "loop", "frames": n}], "sheet": "<base64 PNG>"}`, the sheet one
/// row per state and one column per frame, each `spec`'s frame size. It has
/// no key pose: an editor never changes it.
pub fn from_bundle(bundle: &Value, spec: &AnimationSpec) -> Result<Animation, String> {
    #[derive(Deserialize)]
    struct Bundle {
        states: Vec<BundleState>,
        sheet: String,
    }
    #[derive(Deserialize)]
    struct BundleState {
        name: String,
        #[serde(default)]
        fps: Option<u32>,
        #[serde(default = "looping", rename = "loop")]
        looping: bool,
        frames: u32,
    }
    let bundle: Bundle = serde_json::from_value(bundle.clone())
        .map_err(|error| format!("this is not an animation an editor saved: {error}"))?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(bundle.sheet.trim())
        .map_err(|error| format!("its sheet is not base64: {error}"))?;
    let sheet = decode(&bytes).ok_or("its sheet is not a picture")?;
    let size = spec.frame_dimensions().unwrap_or((1, 1));
    let states = bundle
        .states
        .into_iter()
        .zip(0..)
        .map(|(state, row)| Strip {
            name: state.name,
            fps: state.fps,
            looping: state.looping,
            frames: (0..state.frames)
                .map(|column| cell(&sheet, column * size.0, row * size.1, size))
                .collect(),
        })
        .collect();
    Ok(Animation { key: None, states })
}

/// A file to write: its project path and bytes.
type Written = (String, Vec<u8>);

/// Lay `animation` out as `spec`'s storage says, beside the index at
/// `names`: the files, and the index naming them.
fn lay_out(names: &Names, spec: &AnimationSpec, animation: &Animation) -> (Index, Vec<Written>) {
    let size = spec.frame_dimensions().unwrap_or((1, 1));
    let mut files: Vec<Written> = Vec::new();
    let key = animation.key.as_ref().map(|key| {
        files.push((names.beside(&names.key()), encode(key)));
        names.key()
    });
    let columns = animation
        .states
        .iter()
        .map(|strip| strip.frames.len())
        .max()
        .unwrap_or_default()
        .max(1) as u32;
    let rows = animation.states.len().max(1) as u32;
    let mut sheet = blank((size.0 * columns, size.1 * rows));
    let mut states = Vec::new();
    for (strip, row) in animation.states.iter().zip(0..) {
        let mut frames = Vec::new();
        for (picture, column) in strip.frames.iter().zip(0..) {
            let picture = framed(picture, size);
            frames.push(match spec.storage {
                AnimationStorage::Sheet => {
                    let (x, y) = (column * size.0, row * size.1);
                    image::imageops::replace(&mut sheet, &picture, x.into(), y.into());
                    Frame::Cell { x, y }
                }
                AnimationStorage::Frames => {
                    let file = names.frame(&strip.name, column as usize + 1);
                    files.push((names.beside(&file), encode(&picture)));
                    Frame::File { file }
                }
            });
        }
        states.push(IndexState {
            name: strip.name.clone(),
            fps: strip.fps,
            looping: strip.looping,
            frames,
        });
    }
    let sheet = (spec.storage == AnimationStorage::Sheet).then(|| {
        files.push((names.beside(&names.sheet()), encode(&sheet)));
        names.sheet()
    });
    let index = Index {
        frame_size: spec.frame_size.clone(),
        fps: spec.fps,
        storage: spec.storage,
        sheet,
        key,
        states,
    };
    (index, files)
}

/// Write `animation` as `record`'s animated `slot` in the project at
/// `root`, laid out as `spec` says, where `layout` keeps the item's files:
/// the index, the key pose and the frames are written, recorded as the
/// slot's parts (the index first), and the slot's files they replace are
/// removed.
pub fn write(
    root: &Path,
    record: &mut ItemRecord,
    (slot, spec): (&str, &AnimationSpec),
    layout: &Layout,
    animation: &Animation,
    registry: &MimeRegistry,
) -> Result<(), String> {
    let path = index_path(record, slot, layout)?;
    let names = Names::of(&path);
    let (index, pictures) = lay_out(&names, spec, animation);
    let text = serde_json::to_vec_pretty(&index).expect("an index always serializes");
    let mut files = vec![(path.as_str().to_owned(), text)];
    files.extend(pictures);
    let mut parts = Vec::new();
    for (path, bytes) in files {
        write_atomic(&root.join(&path), &bytes)
            .map_err(|error| format!("couldn't write {path}: {error}"))?;
        let path = ProjectPath::new(&path).expect("a file beside a project path is one");
        parts.push(PartRef::detect(slot, path, bytes, registry));
    }
    let kept: Vec<&str> = parts.iter().map(|part| part.path.as_str()).collect();
    for old in record.parts.iter().filter(|part| part.slot == slot) {
        if !kept.contains(&old.path.as_str()) {
            // Gone already is as good as removed.
            let _ = std::fs::remove_file(root.join(old.path.as_str()));
        }
    }
    record.parts.retain(|part| part.slot != slot);
    record.parts.extend(parts);
    Ok(())
}

#[cfg(test)]
mod tests;

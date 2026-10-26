//! What `animation` edits: named states (idle, walk, ...), each an ordered
//! run of equal frames played at a speed. It is read from the element's
//! document ([`Plan`], then [`Plan::build`] once its pictures are
//! decoded), edited by the structure ops ([`Animation::apply`]) and the
//! raster's pixel ops, and written back as a bundle: the states, and one
//! sheet picture with a row per state and a column per frame.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use egui::{Color32, ColorImage};
use serde_json::{Value, json};

use super::sheet::{MAX_SIDE, Sheet};
use super::{index, sides};

/// The most states a document may have.
pub const MAX_STATES: usize = 64;
/// The most frames a state may have.
pub const MAX_FRAMES: usize = 256;
/// The fastest a state plays, in frames a second.
pub const MAX_FPS: u32 = 60;
/// What new states are called, numbered: `state-2`.
pub const NEW_STATE: &str = "state";

/// A decoded picture, the same as another only when it is the very same
/// one (a picture decoded again is new).
#[derive(Debug, Clone)]
pub(crate) struct Shared(pub Arc<ColorImage>);

impl PartialEq for Shared {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The pictures a document names, by path: decoded, or `None` when missing
/// or broken (its frames start blank).
pub(crate) type Pictures = BTreeMap<String, Option<Shared>>;

/// Where a frame's pixels come from.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Source {
    /// The cell of the sheet whose top left is at these pixels.
    Cell([usize; 2]),
    /// A picture of its own.
    File(String),
    /// Nothing: transparent.
    Blank,
}

/// One state as a document names it.
#[derive(Debug, Clone, PartialEq)]
struct Planned {
    name: String,
    fps: u32,
    looped: bool,
    frames: Vec<Source>,
}

/// A document read, its pictures not yet decoded.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Plan {
    /// A frame's size in pixels.
    pub size: [usize; 2],
    /// The speed of a state that names none.
    pub fps: u32,
    /// The sheet its cells are cut from.
    pub sheet: Option<String>,
    /// The key pose, shown beside the preview.
    pub key: Option<String>,
    /// The states.
    states: Vec<Planned>,
}

/// What a new document has: the element's props.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Blank {
    /// A frame's size in pixels.
    pub size: [usize; 2],
    /// The speed of each state.
    pub fps: u32,
    /// The states' names.
    pub names: Vec<String>,
}

/// One state: its name, speed, whether it loops, and its frames.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Clip {
    /// What it is called: lowercase letters, digits, `-` and `_`.
    pub name: String,
    /// Frames a second.
    pub fps: u32,
    /// Whether it plays again from the start.
    pub looped: bool,
    /// Its frames, in order.
    pub sheet: Sheet,
}

/// The document being edited.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Animation {
    /// A frame's size in pixels.
    pub size: [usize; 2],
    /// The speed of a new state.
    pub fps: u32,
    /// The states, in order.
    pub clips: Vec<Clip>,
}

/// The state and frame shown and edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Pick {
    /// The state, by index.
    pub clip: usize,
    /// Its frame, by index.
    pub frame: usize,
}

/// A speed: a number of frames a second, rounded, 1 to [`MAX_FPS`].
pub(crate) fn speed(value: &Value) -> Option<u32> {
    let fps = value.as_f64()?.round().clamp(1.0, f64::from(MAX_FPS));
    Some(fps as u32)
}

/// A name as states take it: lowercase, spaces as `-`, and only letters,
/// digits, `-` and `_`.
pub(crate) fn sanitize(text: &str) -> String {
    text.trim()
        .to_lowercase()
        .replace(char::is_whitespace, "-")
        .chars()
        .filter(|c| matches!(c, 'a'..='z' | '0'..='9' | '-' | '_'))
        .collect()
}

/// Where a frame entry says its pixels come from: `{"x", "y"}`,
/// `{"file"}` or null.
fn source(value: &Value) -> Option<Source> {
    if value.is_null() {
        return Some(Source::Blank);
    }
    match value.get("file").and_then(Value::as_str) {
        Some(path) => Some(Source::File(path.to_owned())),
        None => Some(Source::Cell([index(value, "x")?, index(value, "y")?])),
    }
}

/// The frames a state lists, or how many blank ones it counts.
fn frames(name: &str, value: Option<&Value>) -> Result<Vec<Source>, String> {
    let listed = match value {
        Some(Value::Array(list)) => list.iter().map(source).collect::<Option<Vec<_>>>(),
        Some(count) => count
            .as_u64()
            .map(|count| vec![Source::Blank; count.min(MAX_FRAMES as u64 + 1) as usize]),
        None => Some(vec![Source::Blank]),
    };
    let mut frames = listed.ok_or(format!(
        "{name}: frames is a count or a list of {{x, y}}, {{file}} or null."
    ))?;
    if frames.len() > MAX_FRAMES {
        return Err(format!("{name}: more than {MAX_FRAMES} frames."));
    }
    if frames.is_empty() {
        frames.push(Source::Blank);
    }
    Ok(frames)
}

/// The field `key` of `value`, unless it is left out or null: a null
/// field gives way to its default, as one left out does.
fn given<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|given| !given.is_null())
}

/// One state a document lists, the document's speed `fps` its default.
fn planned(at: usize, value: &Value, fps: u32) -> Result<Planned, String> {
    let named = value.get("name").and_then(Value::as_str);
    let name = named.ok_or(format!("State {} has no name.", at + 1))?;
    let fps = match given(value, "fps") {
        Some(given) => speed(given).ok_or(format!("{name}: fps is a number."))?,
        None => fps,
    };
    Ok(Planned {
        name: name.to_owned(),
        fps,
        looped: value.get("loop").and_then(Value::as_bool).unwrap_or(true),
        frames: frames(name, value.get("frames"))?,
    })
}

impl Plan {
    /// Read a document; `blank` gives what it leaves out. Why it isn't one.
    pub fn read(value: &Value, blank: &Blank) -> Result<Self, String> {
        if !value.is_object() {
            return Err("An animation is a JSON object.".to_owned());
        }
        let size = match given(value, "frame_size") {
            Some(text) => text
                .as_str()
                .and_then(|text| sides(text, MAX_SIDE))
                .ok_or(format!("frame_size is \"WxH\", each 1 to {MAX_SIDE}."))?,
            None => blank.size,
        };
        let fps = match given(value, "fps") {
            Some(given) => speed(given).ok_or("fps is a number.".to_owned())?,
            None => blank.fps,
        };
        let listed = match value.get("states") {
            Some(Value::Array(list)) => list.clone(),
            Some(_) => return Err("states is a list.".to_owned()),
            None => Vec::new(),
        };
        if listed.len() > MAX_STATES {
            return Err(format!("More than {MAX_STATES} states."));
        }
        let mut states = Vec::new();
        for (at, state) in listed.iter().enumerate() {
            states.push(planned(at, state, fps)?);
        }
        if states.is_empty() {
            states = blank_states(blank, fps);
        }
        let path = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
        let plan = Self {
            size,
            fps,
            sheet: path("sheet"),
            key: path("key"),
            states,
        };
        match plan.sheet.is_none() && plan.cells() {
            true => Err("Frames name cells of a sheet, but no sheet is named.".to_owned()),
            false => Ok(plan),
        }
    }

    /// A new document from `blank`.
    pub fn blank(blank: &Blank) -> Self {
        Self {
            size: blank.size,
            fps: blank.fps,
            sheet: None,
            key: None,
            states: blank_states(blank, blank.fps),
        }
    }

    /// Whether any frame is a cell of the sheet.
    fn cells(&self) -> bool {
        self.sources()
            .any(|source| matches!(source, Source::Cell(_)))
    }

    /// Every frame's source.
    fn sources(&self) -> impl Iterator<Item = &Source> {
        self.states.iter().flat_map(|state| &state.frames)
    }

    /// The pictures to decode: the sheet, when cells are cut from it, and
    /// every frame's own picture.
    pub fn paths(&self) -> BTreeSet<String> {
        let mut paths: BTreeSet<String> = self
            .sources()
            .filter_map(|source| match source {
                Source::File(path) => Some(path.clone()),
                _ => None,
            })
            .collect();
        if self.cells() {
            paths.extend(self.sheet.clone());
        }
        paths
    }

    /// The document, its frames cut from `pictures`.
    pub fn build(&self, pictures: &Pictures) -> Animation {
        let picture = |path: Option<&String>| {
            path.and_then(|path| pictures.get(path))
                .and_then(|picture| picture.as_ref())
                .map(|shared| shared.0.as_ref())
        };
        let sheet = picture(self.sheet.as_ref());
        let clips = self.states.iter().map(|state| {
            let frames = state.frames.iter().map(|source| match source {
                Source::Cell(at) => cut(sheet, *at, self.size),
                Source::File(path) => cut(picture(Some(path)), [0, 0], self.size),
                Source::Blank => cut(None, [0, 0], self.size),
            });
            Clip {
                name: state.name.clone(),
                fps: state.fps,
                looped: state.looped,
                sheet: Sheet {
                    width: self.size[0],
                    height: self.size[1],
                    frames: frames.collect(),
                },
            }
        });
        Animation {
            size: self.size,
            fps: self.fps,
            clips: clips.collect(),
        }
    }
}

/// The states of a new document: one blank frame each.
fn blank_states(blank: &Blank, fps: u32) -> Vec<Planned> {
    blank
        .names
        .iter()
        .map(|name| Planned {
            name: name.clone(),
            fps,
            looped: true,
            frames: vec![Source::Blank],
        })
        .collect()
}

/// The `size` pixels of `image` whose top left is at `at`; transparent off
/// it, or without it.
fn cut(image: Option<&ColorImage>, [x, y]: [usize; 2], [w, h]: [usize; 2]) -> Vec<Color32> {
    let mut pixels = vec![Color32::TRANSPARENT; w * h];
    let Some(image) = image else {
        return pixels;
    };
    let [width, height] = image.size;
    for row in 0..h.min(height.saturating_sub(y)) {
        let start = (y + row) * width + x;
        let across = w.min(width.saturating_sub(x));
        pixels[row * w..row * w + across].copy_from_slice(&image.pixels[start..start + across]);
    }
    pixels
}

impl Animation {
    /// The bundle's fields but its sheet: `frame_size`, `fps` and each
    /// state's `name`, `fps`, `loop` and number of `frames`.
    pub fn meta(&self) -> Value {
        let states: Vec<Value> = self
            .clips
            .iter()
            .map(|clip| {
                json!({"name": clip.name, "fps": clip.fps, "loop": clip.looped,
                       "frames": clip.sheet.frames.len()})
            })
            .collect();
        json!({"frame_size": format!("{}x{}", self.size[0], self.size[1]),
               "fps": self.fps, "states": states})
    }

    /// The sheet as straight RGBA bytes, and its size: a row per state and
    /// a column per frame, the cells no state reaches transparent.
    pub fn compose(&self) -> ([usize; 2], Vec<u8>) {
        let [w, h] = self.size;
        let columns = self
            .clips
            .iter()
            .map(|clip| clip.sheet.frames.len())
            .max()
            .unwrap_or(1);
        let width = w * columns;
        let mut rgba = vec![0; width * h * self.clips.len() * 4];
        for (row, clip) in self.clips.iter().enumerate() {
            for (column, frame) in clip.sheet.frames.iter().enumerate() {
                for (at, pixel) in frame.iter().enumerate() {
                    let (x, y) = (column * w + at % w, row * h + at / w);
                    let start = (y * width + x) * 4;
                    rgba[start..start + 4].copy_from_slice(&pixel.to_srgba_unmultiplied());
                }
            }
        }
        ([width, h * self.clips.len()], rgba)
    }

    /// The state `value` names: by name, or by index.
    pub fn clip_named(&self, value: &Value) -> Option<usize> {
        match value.as_str() {
            Some(name) => self.clips.iter().position(|clip| clip.name == name),
            None => index_of(value).filter(|at| *at < self.clips.len()),
        }
    }

    /// `text` as a state's name, unless it is empty or another state than
    /// `except` has it.
    pub fn usable(&self, text: &str, except: usize) -> Option<String> {
        let name = sanitize(text);
        let taken = self
            .clips
            .iter()
            .enumerate()
            .any(|(at, clip)| at != except && clip.name == name);
        (!name.is_empty() && !taken).then_some(name)
    }

    /// A new state's name: `asked` when usable, else the first free
    /// `state-N`.
    fn fresh(&self, asked: Option<&str>) -> String {
        let free = (self.clips.len() + 1..)
            .map(|n| format!("{NEW_STATE}-{n}"))
            .find(|name| self.usable(name, usize::MAX).is_some())
            .unwrap_or_default();
        asked
            .and_then(|asked| self.usable(asked, usize::MAX))
            .unwrap_or(free)
    }

    /// Keep `pick` on a state and frame that exist.
    pub fn clamp(&self, pick: &mut Pick) {
        pick.clip = pick.clip.min(self.clips.len() - 1);
        let frames = self.clips[pick.clip].sheet.frames.len();
        pick.frame = pick.frame.min(frames - 1);
    }

    /// Apply the structure op `op` with `pick` shown: whether it was one
    /// (else it is a pixel op, for the raster).
    pub fn apply(&mut self, pick: &mut Pick, op: &Value) -> bool {
        let named = op.get("state").and_then(|state| self.clip_named(state));
        let at = named.unwrap_or(pick.clip);
        let count = self.clips[pick.clip].sheet.frames.len();
        let room = count < MAX_FRAMES;
        match op.get("op").and_then(Value::as_str).unwrap_or_default() {
            "state_add" if self.clips.len() < MAX_STATES => {
                let name = self.fresh(op.get("name").and_then(Value::as_str));
                self.clips.push(Clip {
                    name,
                    fps: self.fps,
                    looped: true,
                    sheet: Sheet::blank(self.size, 1),
                });
                *pick = Pick {
                    clip: self.clips.len() - 1,
                    frame: 0,
                };
            }
            "state_remove" if self.clips.len() > 1 => {
                self.clips.remove(at);
                match at.cmp(&pick.clip) {
                    Ordering::Less => pick.clip -= 1,
                    Ordering::Equal => pick.frame = 0,
                    Ordering::Greater => {}
                }
            }
            "state_rename" => {
                let name = op.get("name").and_then(Value::as_str);
                if let Some(name) = name.and_then(|name| self.usable(name, at)) {
                    self.clips[at].name = name;
                }
            }
            "state_select" => {
                if let Some(clip) = named {
                    *pick = Pick { clip, frame: 0 };
                }
            }
            "frame_add" if room => {
                let blank = vec![Color32::TRANSPARENT; self.size[0] * self.size[1]];
                let frames = &mut self.clips[pick.clip].sheet.frames;
                frames.insert(pick.frame + 1, blank);
                pick.frame += 1;
            }
            "frame_duplicate" if room => {
                pick.frame = self.clips[pick.clip].sheet.add_frame(pick.frame);
            }
            "frame_remove" => pick.frame = self.clips[pick.clip].sheet.remove_frame(pick.frame),
            "frame_move" => {
                if let Some(to) = index(op, "to") {
                    let frames = &mut self.clips[pick.clip].sheet.frames;
                    let to = to.min(count - 1);
                    let frame = frames.remove(pick.frame);
                    frames.insert(to, frame);
                    pick.frame = to;
                }
            }
            "frame_select" => {
                if let Some(frame) = index(op, "frame").filter(|frame| *frame < count) {
                    pick.frame = frame;
                }
            }
            "fps" => {
                if let Some(fps) = op.get("fps").and_then(speed) {
                    self.clips[at].fps = fps;
                }
            }
            "state_add" | "frame_add" | "frame_duplicate" | "state_remove" => {}
            _ => return false,
        }
        self.clamp(pick);
        true
    }
}

/// A whole number at least 0.
fn index_of(value: &Value) -> Option<usize> {
    value.as_u64().map(|n| n as usize)
}

//! What `timeline` edits: an edit list of tracks of clips, each clip a part
//! (`in` to `out`) of a source placed at `start` on the timeline, all in
//! seconds. Fields it doesn't know are kept.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The shortest a clip gets, in seconds.
pub const MIN_CLIP: f64 = 0.1;
/// How long a clip that names no length (a picture) is, in seconds.
pub const DEFAULT_CLIP: f64 = 5.0;
/// The kinds a track may be.
pub const KINDS: [&str; 4] = ["video", "audio", "image", "any"];

/// An edit list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct EditList {
    /// Its tracks, top first.
    #[serde(default)]
    pub tracks: Vec<Track>,
    /// Every other field, kept as it was.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Track {
    /// Its id, unique in the list.
    #[serde(default)]
    pub id: String,
    /// What it is called.
    #[serde(default)]
    pub name: String,
    /// What it holds: one of [`KINDS`].
    #[serde(default = "any")]
    pub kind: String,
    /// Its clips.
    #[serde(default)]
    pub clips: Vec<Clip>,
    /// Every other field, kept as it was.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Clip {
    /// Its id, unique in the list.
    #[serde(default)]
    pub id: String,
    /// Its source: a project path, or an item reference.
    #[serde(default)]
    pub src: String,
    /// What it is called.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Where it begins on the timeline.
    #[serde(default)]
    pub start: f64,
    /// Where in its source it begins.
    #[serde(rename = "in", default)]
    pub from: f64,
    /// Where in its source it ends.
    #[serde(default)]
    pub out: f64,
    /// Every other field, kept as it was.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A track that holds anything.
fn any() -> String {
    "any".to_owned()
}

impl Clip {
    /// How long it plays.
    pub fn length(&self) -> f64 {
        self.out - self.from
    }

    /// Where it ends on the timeline.
    pub fn end(&self) -> f64 {
        self.start + self.length()
    }

    /// Whether it plays at `time`.
    pub fn covers(&self, time: f64) -> bool {
        self.start <= time && time < self.end()
    }

    /// What it shows: its name, or its source's file name.
    pub fn label(&self) -> &str {
        match self.name.is_empty() {
            true => self.src.rsplit('/').next().unwrap_or_default(),
            false => &self.name,
        }
    }
}

/// What a source is, by its extension: video, audio, image, or any.
pub fn kind_of(src: &str) -> &'static str {
    let extension = src
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "mp4" | "mov" | "webm" | "mkv" | "m4v" | "avi" => "video",
        "mp3" | "wav" | "flac" | "ogg" | "aac" | "m4a" => "audio",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" => "image",
        _ => "any",
    }
}

/// Whether a track of `track` kind takes a clip of `clip` kind.
pub fn fits(track: &str, clip: &str) -> bool {
    track == "any" || clip == "any" || track == clip
}

/// `time` moved onto the nearest of `targets` within `tolerance`.
pub fn snap(time: f64, targets: &[f64], tolerance: f64) -> f64 {
    targets
        .iter()
        .copied()
        .filter(|target| (target - time).abs() <= tolerance)
        .min_by(|a, b| (a - time).abs().total_cmp(&(b - time).abs()))
        .unwrap_or(time)
}

impl EditList {
    /// An empty list with a video track and an audio track.
    pub fn blank() -> Self {
        let mut list = Self {
            tracks: Vec::new(),
            extra: Map::new(),
        };
        list.normalize();
        list
    }

    /// The list `value` holds, made whole.
    pub fn read(value: &Value) -> Result<Self, String> {
        let mut list: Self = serde_json::from_value(value.clone())
            .map_err(|error| format!("Not an edit list: {error}"))?;
        list.normalize();
        Ok(list)
    }

    /// Make it whole: at least one track, every track and clip with a
    /// unique id, track kinds known, clips no shorter than [`MIN_CLIP`].
    fn normalize(&mut self) {
        if self.tracks.is_empty() {
            self.tracks.push(track("Video", "video"));
            self.tracks.push(track("Audio", "audio"));
        }
        let mut seen = Vec::new();
        for (at, track) in self.tracks.iter_mut().enumerate() {
            if !KINDS.contains(&track.kind.as_str()) {
                track.kind = any();
            }
            if track.id.is_empty() || seen.contains(&track.id) {
                track.id = format!("t{}", at + 1);
            }
            seen.push(track.id.clone());
            if track.name.is_empty() {
                track.name = track.id.clone();
            }
        }
        let mut clips = Vec::new();
        for track in &mut self.tracks {
            for clip in &mut track.clips {
                clip.from = clip.from.max(0.0);
                clip.start = clip.start.max(0.0);
                if clip.out <= clip.from {
                    clip.out = clip.from + DEFAULT_CLIP;
                }
                if clip.id.is_empty() || clips.contains(&clip.id) {
                    clip.id = String::new();
                }
                clips.push(clip.id.clone());
            }
        }
        for (track, clip) in self.positions() {
            if self.tracks[track].clips[clip].id.is_empty() {
                self.tracks[track].clips[clip].id = self.fresh_id();
            }
        }
    }

    /// Every clip's track and index.
    fn positions(&self) -> Vec<(usize, usize)> {
        self.tracks
            .iter()
            .enumerate()
            .flat_map(|(track, t)| (0..t.clips.len()).map(move |clip| (track, clip)))
            .collect()
    }

    /// The list as JSON.
    pub fn json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    /// Where the last clip ends.
    pub fn duration(&self) -> f64 {
        self.clips().map(Clip::end).fold(0.0, f64::max)
    }

    /// Every clip.
    pub fn clips(&self) -> impl Iterator<Item = &Clip> {
        self.tracks.iter().flat_map(|track| track.clips.iter())
    }

    /// The track and index of clip `id`.
    pub fn find(&self, id: &str) -> Option<(usize, usize)> {
        self.positions()
            .into_iter()
            .find(|(track, clip)| self.tracks[*track].clips[*clip].id == id)
    }

    /// Clip `id`.
    pub fn clip(&self, id: &str) -> Option<&Clip> {
        let (track, clip) = self.find(id)?;
        Some(&self.tracks[track].clips[clip])
    }

    /// Clip `id`, to change.
    fn clip_mut(&mut self, id: &str) -> Option<&mut Clip> {
        let (track, clip) = self.find(id)?;
        Some(&mut self.tracks[track].clips[clip])
    }

    /// The kind of clip `clip` on track `track`: the track's, or its
    /// source's on a track of any.
    pub fn kind(&self, track: usize, clip: &Clip) -> &'static str {
        match self.tracks[track].kind.as_str() {
            "any" => kind_of(&clip.src),
            _ => KINDS
                .iter()
                .find(|kind| **kind == self.tracks[track].kind)
                .copied()
                .unwrap_or("any"),
        }
    }

    /// Every clip edge but clip `id`'s own, to snap to.
    pub fn edges(&self, id: &str) -> Vec<f64> {
        self.clips()
            .filter(|clip| clip.id != id)
            .flat_map(|clip| [clip.start, clip.end()])
            .collect()
    }

    /// An id no clip has yet.
    fn fresh_id(&self) -> String {
        (1..)
            .map(|n| format!("c{n}"))
            .find(|id| self.clips().all(|clip| clip.id != *id))
            .unwrap_or_default()
    }

    /// Move clip `id` to `start` on track `to`, when that track takes it
    /// (else on its own track).
    pub fn move_clip(&mut self, id: &str, to: usize, start: f64) {
        let Some((track, at)) = self.find(id) else {
            return;
        };
        let kind = self.kind(track, &self.tracks[track].clips[at]);
        let to = match self.tracks.get(to).is_some_and(|t| fits(&t.kind, kind)) {
            true => to,
            false => track,
        };
        let mut clip = self.tracks[track].clips.remove(at);
        clip.start = start.max(0.0);
        self.tracks[to].clips.push(clip);
        self.tracks[to]
            .clips
            .sort_by(|a, b| a.start.total_cmp(&b.start));
    }

    /// Move clip `id`'s beginning to `time`, trimming its source to match.
    pub fn trim_in(&mut self, id: &str, time: f64) {
        if let Some(clip) = self.clip_mut(id) {
            let earliest = clip.start - clip.from;
            let time = time.clamp(earliest.max(0.0), clip.end() - MIN_CLIP);
            clip.from += time - clip.start;
            clip.start = time;
        }
    }

    /// Move clip `id`'s end to `time`.
    pub fn trim_out(&mut self, id: &str, time: f64) {
        if let Some(clip) = self.clip_mut(id) {
            clip.out = clip.from + (time - clip.start).max(MIN_CLIP);
        }
    }

    /// Cut clip `id` in two at `time`; the second half's id, when `time`
    /// is inside it.
    pub fn split(&mut self, id: &str, time: f64) -> Option<String> {
        let (track, at) = self.find(id)?;
        let clip = &self.tracks[track].clips[at];
        if time <= clip.start + MIN_CLIP || time >= clip.end() - MIN_CLIP {
            return None;
        }
        let mut second = clip.clone();
        second.id = self.fresh_id();
        let cut = clip.from + (time - clip.start);
        second.from = cut;
        second.start = time;
        self.tracks[track].clips[at].out = cut;
        let new = second.id.clone();
        self.tracks[track].clips.insert(at + 1, second);
        Some(new)
    }

    /// Remove clip `id`.
    pub fn remove(&mut self, id: &str) {
        if let Some((track, at)) = self.find(id) {
            self.tracks[track].clips.remove(at);
        }
    }

    /// Add the clip `value` describes (`src`, and maybe `kind`, `name`,
    /// `in`, `out`, `duration`) at the end of the first track that takes
    /// it, or of a new track of its kind; its id.
    pub fn add(&mut self, value: &Value) -> Option<String> {
        let src = value.get("src").and_then(Value::as_str)?.to_owned();
        let number = |key: &str| value.get(key).and_then(Value::as_f64);
        let kind = value
            .get("kind")
            .and_then(Value::as_str)
            .and_then(|kind| KINDS.iter().find(|have| **have == kind).copied())
            .unwrap_or_else(|| kind_of(&src));
        let from = number("in").unwrap_or(0.0).max(0.0);
        let length = number("duration").unwrap_or(DEFAULT_CLIP);
        let out = number("out").unwrap_or(from + length).max(from + MIN_CLIP);
        let track = match self.tracks.iter().position(|t| fits(&t.kind, kind)) {
            Some(track) => track,
            None => {
                let name = match kind {
                    "video" => "Video",
                    "audio" => "Audio",
                    _ => "Pictures",
                };
                let mut new = self::track(name, kind);
                new.id = format!("t{}", self.tracks.len() + 1);
                self.tracks.push(new);
                self.tracks.len() - 1
            }
        };
        let start = self.tracks[track]
            .clips
            .iter()
            .map(Clip::end)
            .fold(0.0, f64::max);
        let id = self.fresh_id();
        let name = value
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        self.tracks[track].clips.push(Clip {
            id: id.clone(),
            src,
            name: name.to_owned(),
            start,
            from,
            out,
            extra: Map::new(),
        });
        Some(id)
    }
}

/// An empty track called `name` holding `kind`.
fn track(name: &str, kind: &str) -> Track {
    Track {
        id: String::new(),
        name: name.to_owned(),
        kind: kind.to_owned(),
        clips: Vec::new(),
        extra: Map::new(),
    }
}

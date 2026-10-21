//! What `lanes` edits: lanes of spans placed in time, each span `duration`
//! seconds from `start`; a span with a source (`src`) plays it from `in`
//! seconds. Fields it doesn't know are kept.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The shortest a span gets, in seconds.
pub const MIN_SPAN: f64 = 0.1;
/// How long a span that names no length is, in seconds.
pub const DEFAULT_SPAN: f64 = 5.0;
/// The kind of a lane or span that takes or is anything.
pub const ANY: &str = "any";

/// A document of lanes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Lanes {
    /// Its lanes, top first.
    #[serde(default)]
    pub lanes: Vec<Lane>,
    /// Every other field, kept as it was.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One lane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Lane {
    /// Its id, unique in the document.
    #[serde(default)]
    pub id: String,
    /// What it is called.
    #[serde(default)]
    pub name: String,
    /// The kind of span it takes, or `any`.
    #[serde(default = "any")]
    pub kind: String,
    /// Its spans.
    #[serde(default)]
    pub spans: Vec<Span>,
    /// Every other field, kept as it was.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One span.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub(crate) struct Span {
    /// Its id, unique in the document.
    #[serde(default)]
    pub id: String,
    /// What it is called.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// What it plays or stands for: a project path, an item reference.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub src: String,
    /// Its kind, when its source's doesn't say.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// Where it begins.
    #[serde(default)]
    pub start: f64,
    /// How long it lasts.
    #[serde(default)]
    pub duration: f64,
    /// Where in its source it begins.
    #[serde(rename = "in", default, skip_serializing_if = "is_zero")]
    pub from: f64,
    /// Every other field, kept as it was.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A lane that takes anything.
fn any() -> String {
    ANY.to_owned()
}

/// Whether `value` is 0: a span from its source's start says nothing.
fn is_zero(value: &f64) -> bool {
    *value == 0.0
}

impl Span {
    /// Where it ends.
    pub fn end(&self) -> f64 {
        self.start + self.duration
    }

    /// Whether it is on at `time`.
    pub fn covers(&self, time: f64) -> bool {
        self.start <= time && time < self.end()
    }

    /// What it shows: its name, or its source's file name, or its id.
    pub fn label(&self) -> &str {
        match (self.name.is_empty(), self.src.is_empty()) {
            (false, _) => &self.name,
            (true, false) => self.src.rsplit('/').next().unwrap_or_default(),
            (true, true) => &self.id,
        }
    }

    /// Its kind: its own, or its source's by extension, or any.
    pub fn kind(&self) -> &str {
        match self.kind.is_empty() {
            true => kind_of(&self.src),
            false => &self.kind,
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
        _ => ANY,
    }
}

/// Whether a lane of `lane` kind takes a span of `span` kind.
pub fn fits(lane: &str, span: &str) -> bool {
    lane == ANY || span == ANY || lane == span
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

impl Lanes {
    /// An empty document with one lane that takes anything.
    pub fn blank() -> Self {
        let mut lanes = Self {
            lanes: Vec::new(),
            extra: Map::new(),
        };
        lanes.normalize();
        lanes
    }

    /// The document `value` holds, made whole.
    pub fn read(value: &Value) -> Result<Self, String> {
        let mut lanes: Self = serde_json::from_value(value.clone())
            .map_err(|error| format!("Not a lanes document: {error}"))?;
        lanes.normalize();
        Ok(lanes)
    }

    /// Make it whole: at least one lane, every lane and span with a unique
    /// id, spans no shorter than [`MIN_SPAN`].
    fn normalize(&mut self) {
        if self.lanes.is_empty() {
            self.lanes.push(lane("Lane 1", ANY));
        }
        let mut seen = Vec::new();
        for (at, lane) in self.lanes.iter_mut().enumerate() {
            if lane.kind.is_empty() {
                lane.kind = any();
            }
            if lane.id.is_empty() || seen.contains(&lane.id) {
                lane.id = format!("l{}", at + 1);
            }
            seen.push(lane.id.clone());
            if lane.name.is_empty() {
                lane.name = lane.id.clone();
            }
        }
        let mut spans = Vec::new();
        for lane in &mut self.lanes {
            for span in &mut lane.spans {
                span.from = span.from.max(0.0);
                span.start = span.start.max(0.0);
                if span.duration < MIN_SPAN {
                    span.duration = DEFAULT_SPAN;
                }
                if span.id.is_empty() || spans.contains(&span.id) {
                    span.id = String::new();
                }
                spans.push(span.id.clone());
            }
        }
        for (lane, span) in self.positions() {
            if self.lanes[lane].spans[span].id.is_empty() {
                self.lanes[lane].spans[span].id = self.fresh_id();
            }
        }
    }

    /// Every span's lane and index.
    fn positions(&self) -> Vec<(usize, usize)> {
        self.lanes
            .iter()
            .enumerate()
            .flat_map(|(lane, l)| (0..l.spans.len()).map(move |span| (lane, span)))
            .collect()
    }

    /// The document as JSON.
    pub fn json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    /// Where the last span ends.
    pub fn duration(&self) -> f64 {
        self.spans().map(Span::end).fold(0.0, f64::max)
    }

    /// Every span.
    pub fn spans(&self) -> impl Iterator<Item = &Span> {
        self.lanes.iter().flat_map(|lane| lane.spans.iter())
    }

    /// The lane and index of span `id`.
    pub fn find(&self, id: &str) -> Option<(usize, usize)> {
        self.positions()
            .into_iter()
            .find(|(lane, span)| self.lanes[*lane].spans[*span].id == id)
    }

    /// Span `id`.
    pub fn span(&self, id: &str) -> Option<&Span> {
        let (lane, span) = self.find(id)?;
        Some(&self.lanes[lane].spans[span])
    }

    /// Span `id`, to change.
    fn span_mut(&mut self, id: &str) -> Option<&mut Span> {
        let (lane, span) = self.find(id)?;
        Some(&mut self.lanes[lane].spans[span])
    }

    /// The kind of `span` on lane `lane`: the lane's, or the span's own on
    /// a lane of any.
    pub fn kind_on<'a>(&'a self, lane: usize, span: &'a Span) -> &'a str {
        match self.lanes[lane].kind.as_str() {
            ANY => span.kind(),
            kind => kind,
        }
    }

    /// The lane `value` names: its index or its id.
    pub fn lane_named(&self, value: &Value) -> Option<usize> {
        let index = match value.as_str() {
            Some(id) => self.lanes.iter().position(|lane| lane.id == id),
            None => value.as_u64().map(|n| n as usize),
        };
        index.filter(|index| *index < self.lanes.len())
    }

    /// Every span edge but span `id`'s own, to snap to.
    pub fn edges(&self, id: &str) -> Vec<f64> {
        self.spans()
            .filter(|span| span.id != id)
            .flat_map(|span| [span.start, span.end()])
            .collect()
    }

    /// An id no span has yet.
    fn fresh_id(&self) -> String {
        (1..)
            .map(|n| format!("s{n}"))
            .find(|id| self.spans().all(|span| span.id != *id))
            .unwrap_or_default()
    }

    /// Move span `id` to `start` on lane `to`, when that lane takes it
    /// (else on its own lane).
    pub fn move_span(&mut self, id: &str, to: usize, start: f64) {
        let Some((lane, at)) = self.find(id) else {
            return;
        };
        let kind = self.kind_on(lane, &self.lanes[lane].spans[at]).to_owned();
        let to = match self.lanes.get(to).is_some_and(|l| fits(&l.kind, &kind)) {
            true => to,
            false => lane,
        };
        let mut span = self.lanes[lane].spans.remove(at);
        span.start = start.max(0.0);
        self.lanes[to].spans.push(span);
        self.lanes[to]
            .spans
            .sort_by(|a, b| a.start.total_cmp(&b.start));
    }

    /// Move span `id`'s beginning to `time`; a span with a source starts
    /// that much later in it, and can't begin before its source does.
    pub fn trim_in(&mut self, id: &str, time: f64) {
        if let Some(span) = self.span_mut(id) {
            let earliest = match span.src.is_empty() {
                true => 0.0,
                false => (span.start - span.from).max(0.0),
            };
            let time = time.clamp(earliest, span.end() - MIN_SPAN);
            let moved = time - span.start;
            if !span.src.is_empty() {
                span.from += moved;
            }
            span.start = time;
            span.duration -= moved;
        }
    }

    /// Move span `id`'s end to `time`.
    pub fn trim_out(&mut self, id: &str, time: f64) {
        if let Some(span) = self.span_mut(id) {
            span.duration = (time - span.start).max(MIN_SPAN);
        }
    }

    /// Cut span `id` in two at `time`; the second half's id, when `time`
    /// is inside it.
    pub fn split(&mut self, id: &str, time: f64) -> Option<String> {
        let (lane, at) = self.find(id)?;
        let span = &self.lanes[lane].spans[at];
        if time <= span.start + MIN_SPAN || time >= span.end() - MIN_SPAN {
            return None;
        }
        let mut second = span.clone();
        second.id = self.fresh_id();
        let first = time - span.start;
        if !second.src.is_empty() {
            second.from += first;
        }
        second.start = time;
        second.duration -= first;
        self.lanes[lane].spans[at].duration = first;
        let new = second.id.clone();
        self.lanes[lane].spans.insert(at + 1, second);
        Some(new)
    }

    /// Remove span `id`.
    pub fn remove(&mut self, id: &str) {
        if let Some((lane, at)) = self.find(id) {
            self.lanes[lane].spans.remove(at);
        }
    }

    /// Add the span `value` describes (`src`, `name`, `kind`, `start`,
    /// `duration`, `in`, and its other fields) on lane `lane` when given
    /// and it takes it, else the first lane that does, else a new lane of
    /// its kind; at its `start`, or after the lane's last span. Its id.
    pub fn add(&mut self, value: &Value, lane: Option<usize>) -> String {
        let mut span: Span = serde_json::from_value(value.clone()).unwrap_or_default();
        span.extra.remove("op");
        span.extra.remove("lane");
        span.from = span.from.max(0.0);
        if span.duration < MIN_SPAN {
            span.duration = DEFAULT_SPAN;
        }
        let kind = span.kind().to_owned();
        let takes = |l: &Lane| fits(&l.kind, &kind);
        let on = lane
            .filter(|at| self.lanes.get(*at).is_some_and(takes))
            .or_else(|| self.lanes.iter().position(takes));
        let on = match on {
            Some(on) => on,
            None => {
                let mut letters = kind.chars();
                let first = letters.next().map(|c| c.to_uppercase().to_string());
                let name = first.unwrap_or_default() + letters.as_str();
                self.add_lane(&name, &kind)
            }
        };
        let last = self.lanes[on]
            .spans
            .iter()
            .map(Span::end)
            .fold(0.0, f64::max);
        span.start = match value.get("start").and_then(Value::as_f64) {
            Some(start) => start.max(0.0),
            None => last,
        };
        if span.id.is_empty() || self.find(&span.id).is_some() {
            span.id = self.fresh_id();
        }
        let id = span.id.clone();
        self.lanes[on].spans.push(span);
        self.lanes[on]
            .spans
            .sort_by(|a, b| a.start.total_cmp(&b.start));
        id
    }

    /// Add an empty lane called `name` taking `kind`; its index.
    pub fn add_lane(&mut self, name: &str, kind: &str) -> usize {
        let mut new = lane(name, kind);
        new.id = (1..)
            .map(|n| format!("l{n}"))
            .find(|id| self.lanes.iter().all(|lane| lane.id != *id))
            .unwrap_or_default();
        self.lanes.push(new);
        self.lanes.len() - 1
    }
}

/// An empty lane called `name` taking `kind`.
fn lane(name: &str, kind: &str) -> Lane {
    Lane {
        id: String::new(),
        name: name.to_owned(),
        kind: kind.to_owned(),
        spans: Vec::new(),
        extra: Map::new(),
    }
}

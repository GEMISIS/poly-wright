//! The visual check: every panel a designer's writer writes is drawn
//! headless and looked at before the writer submits it.
//!
//! When a writer asks for a look (`look_panel`, through the look desk:
//! [`crate::look_desk`]), its spec is drawn by the window's own renderer,
//! off screen, in a window of [`SHOT_SIZE`], which a panel fits (what
//! doesn't fit scrolls inside its component). It is drawn twice
//! ([`PanelCamera`]): with its bindings
//! resolved against the project's items as they are, and with every binding
//! empty. The picture with items is kept as the panel's preview
//! ([`PREVIEWS_DIR`]). Both go to Muse, with the panel's brief and a
//! usability rubric ([`RUBRIC`]): layout and hierarchy, the primary action
//! visible without scrolling, nothing stretched, clipped or overlapping,
//! guidance when empty, clear labels, and the native editor the brief asks
//! for.
//!
//! Muse sorts what it finds by category, and the categories by severity
//! ([`BLOCKING`]): content missing or wrong, an empty or broken area,
//! something unreadable or overlapping, a control missing, or a table where
//! an editor belongs sends the panel back to its writer, once; a duplicate
//! heading, emphasis, spacing, alignment or naming is polish, kept with the
//! panel in its task's summary for a later pass.
//!
//! The look runs off the designer's polling thread, so a slow model never
//! holds up the other writers. A bug in it, the camera's or another, is
//! contained: the look is still answered, unjudged.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use leviath_core::mime::{Blob, MimeRegistry, Part};
use panel_spec::slice::{ModelSlice, ViewState};
use panel_spec::{Binding, PanelSpec};
use polywright_backend::{BlobSource, CancelToken, Reasoner, TurnItem, TurnRequest};
use polywright_core::contain;
use polywright_core::panel::{PanelStorage, panel_path};
use polywright_core::worker::ModelSnapshot;
use serde::Deserialize;

use crate::look_desk::{self, Judged, LookRequest, LookVerdict};
use crate::scene_media::{NoMedia, SceneMedia, StoreMedia};
use crate::service::{BusyGuard, Service};

/// Resolves a panel's binding, with the selections it reads, to the slice
/// it shows.
pub type Slices<'a> = dyn Fn(&Binding, &ViewState) -> ModelSlice + Send + Sync + 'a;

/// What a panel is drawn from: its spec, the model's kinds and items as
/// views read them, its bindings' slices and its items' files.
pub struct Scene<'a> {
    /// The panel.
    pub spec: &'a PanelSpec,
    /// Each kind's schema and edit policy, and each kind's items.
    pub model: &'a ModelSnapshot,
    /// Its bindings, resolved.
    pub slices: &'a Slices<'a>,
    /// Its items' files: pictures, layers, sounds and video frames.
    pub media: &'a dyn SceneMedia,
}

/// Draws a panel headless, for its visual check and its preview.
pub trait PanelCamera: Send + Sync {
    /// The panel `scene` shows, laid out and drawn in a window of `size`
    /// (width and height in points), as PNG bytes, or why it could not be.
    fn shoot(&self, scene: &Scene<'_>, size: [u32; 2]) -> Result<Vec<u8>, String>;
}

/// The most tokens Muse may spend on a critique, its reasoning included:
/// it reasons over two screenshots at length before it answers, and a
/// budget it spends thinking leaves no answer.
pub(crate) const LOOK_TOKENS: u32 = 8_000;

/// The window a panel is laid out in: a laptop's workspace.
pub const SHOT_SIZE: [u32; 2] = [1200, 800];

/// Where each panel's preview is kept, in the project: `<id>.png` with
/// items, `<id>-empty.png` without.
pub(crate) const PREVIEWS_DIR: &str = ".polywright/local/panel-previews";

/// What a verdict says when the panel's spec can't be read, so can't be
/// drawn.
pub(crate) const UNREADABLE: &str = "its spec couldn't be read, so it couldn't be drawn";

/// What a verdict says when there is no camera to draw with.
pub(crate) const NO_CAMERA: &str = "PolyWright has no camera to draw it with";

/// What Muse is told to look for.
pub(crate) const RUBRIC: &str = "You review a screenshot of one panel of a desktop app in a \
1200x800-point window, which the panel fits: what doesn't fit scrolls inside its component. \
First with the project's items, then with no items. The panel already passed \
PolyWright's check of its spec against the catalog and the project's items: judge what it looks \
like, against its brief, as a demanding product designer, and sort every finding by what it \
is about. Each finding takes one category:
Blocking (the panel is sent back for these alone):
- missing: content, data or a section the brief asks for is not there.
- wrong: it shows wrong data or content, or a status stuck on a static placeholder.
- empty: an area shows nothing (a blank pane, tab or card) and no message says why; or, with \
no items, nothing says what to do first.
- broken: something is drawn broken, or shows an error.
- unreadable: text can't be read: clipped, cut off, too faint or too small.
- overlapping: elements overlap, or one is stretched to fill the window (a badge or a row as \
tall as the panel).
- controls: a control the brief asks for is not there, or the primary action is not visible \
without scrolling inside a component.
- editor: the brief asks for an editor (pixel art, a tile map, a timeline) and the panel shows \
a table or a form of numbers instead.
Polish (kept with the panel for a later pass; it is accepted with them):
- heading: a duplicate or a missing heading or title.
- emphasis: an action that should look primary doesn't, or the wrong one stands out.
- spacing, alignment: uneven gaps, ragged edges, cramped or loose layout.
- layout: grouping, order, or a list not beside its detail.
- naming: labels or words that could be clearer or closer to the project's own.
A finding that fits no blocking category is polish. Answer with one JSON object and nothing \
else: {\"findings\": [{\"category\": one of the categories above, \"problem\": the finding in a \
sentence, with what to change}], \"summary\": one sentence}. Each problem names the component \
it is about by its slot, in backticks, from the list of components you are given (or says \"the \
whole panel\"), and says which prop or binding to change and to what: \"`status` is as tall as \
the panel: put it in the header, not in a split slot\". List only what a user would notice; no \
findings when there is nothing.
What PolyWright draws from the data is not the spec's to fix: a picture still \"Loading...\", \
a control's hint such as \"Nothing here to ask about yet\" or \"Nothing to save yet\", a \
\"Select a ...\" prompt while nothing is selected, and every message the screenshot without \
items shows are runtime and empty states. Judge the content, layout and controls on the \
screenshot with items, which shows the project's real data; on the one without, judge only that \
it says what to do first. Never ask for such a state's words to be changed, and never report one \
as missing, wrong or empty.";

/// The categories of a finding that keeps a panel from being used or
/// trusted ([`RUBRIC`]): only these send it back.
pub(crate) const BLOCKING: [&str; 8] = [
    "missing",
    "wrong",
    "empty",
    "broken",
    "unreadable",
    "overlapping",
    "controls",
    "editor",
];

/// The most components the look is told of.
const OUTLINE_CAP: usize = 80;

/// The components of `spec`, as `slot (component)`, header first, in order
/// and comma-separated, for a critique to name the one it is about.
pub(crate) fn outline(spec: &PanelSpec) -> String {
    let mut found: Vec<String> = spec
        .header
        .iter()
        .chain(&spec.components)
        .map(|instance| {
            let slot = instance.slot.as_deref().unwrap_or("header");
            let component = instance.component.as_deref().unwrap_or("controls");
            format!("{slot} ({component})")
        })
        .collect();
    found.truncate(OUTLINE_CAP);
    found.join(", ")
}

/// Muse's answer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub(crate) struct Critique {
    /// What it found, each with its category ([`RUBRIC`]).
    #[serde(default)]
    pub(crate) findings: Vec<Finding>,
    /// `good` or `repair`, in the answer's older shape.
    #[serde(default)]
    pub(crate) verdict: String,
    /// What to change, in the answer's older shape: blocking when its
    /// verdict asks for a repair, polish otherwise.
    #[serde(default)]
    pub(crate) problems: Vec<String>,
    /// In a sentence.
    #[serde(default)]
    pub(crate) summary: String,
}

/// One thing a look found.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub(crate) enum Finding {
    /// A finding with its category, as [`RUBRIC`] asks.
    Sorted {
        /// One of [`RUBRIC`]'s categories.
        #[serde(default)]
        category: String,
        /// The finding, with what to change.
        #[serde(default)]
        problem: String,
    },
    /// A finding with no category: polish.
    Plain(String),
}

impl Finding {
    /// Whether it keeps the panel from being used or trusted: its category
    /// is one of [`BLOCKING`].
    fn blocking(&self) -> bool {
        match self {
            Self::Sorted { category, .. } => {
                let category = category.trim().to_lowercase();
                BLOCKING.contains(&category.as_str())
            }
            Self::Plain(_) => false,
        }
    }

    /// What it says, with its category first when it has one; nothing when
    /// it says nothing.
    fn said(&self) -> String {
        let (category, problem) = match self {
            Self::Sorted { category, problem } => (category.trim().to_lowercase(), problem.trim()),
            Self::Plain(problem) => (String::new(), problem.trim()),
        };
        match (category.is_empty(), problem.is_empty()) {
            (_, true) => String::new(),
            (true, false) => problem.to_string(),
            (false, false) => format!("{category}: {problem}"),
        }
    }
}

impl Critique {
    /// What keeps the panel from being used or trusted, and what would
    /// only polish it, each with what to change.
    pub(crate) fn sorted(&self) -> (Vec<String>, Vec<String>) {
        let (blocking, polish): (Vec<&Finding>, Vec<&Finding>) =
            self.findings.iter().partition(|finding| finding.blocking());
        let mut blocking: Vec<String> = blocking.into_iter().map(Finding::said).collect();
        let mut polish: Vec<String> = polish.into_iter().map(Finding::said).collect();
        let older = self
            .problems
            .iter()
            .map(|problem| problem.trim().to_string());
        match self.verdict.trim().eq_ignore_ascii_case("repair") {
            true => blocking.extend(older),
            false => polish.extend(older),
        }
        blocking.retain(|finding| !finding.is_empty());
        polish.retain(|finding| !finding.is_empty());
        (blocking, polish)
    }

    /// It as the verdict on the panel file `hash`: a repair for what is
    /// blocking, the polish kept beside it either way.
    fn verdict(self, hash: &str) -> LookVerdict {
        let (problems, polish) = self.sorted();
        LookVerdict {
            hash: hash.to_string(),
            judged: match problems.is_empty() {
                true => Judged::Good,
                false => Judged::Repair,
            },
            problems,
            polish,
            summary: self.summary,
        }
    }
}

/// What a look says when Muse took longer than its budget.
pub(crate) const TOO_SLOW: &str = "Muse didn't answer in time";

/// The most of a reply that isn't a critique a verdict quotes.
const QUOTED: usize = 160;

/// Why Muse's reply `text` is no critique, quoting its start.
pub(crate) fn unparsed(text: &str) -> String {
    let text = text.trim();
    if text.is_empty() {
        return format!(
            "Muse answered with no text: its {LOOK_TOKENS} tokens may have gone to its reasoning"
        );
    }
    let quoted: String = text.chars().take(QUOTED).collect();
    let more = if text.chars().count() > QUOTED {
        "..."
    } else {
        ""
    };
    format!("Muse's answer wasn't a critique: \"{quoted}{more}\"")
}

/// The critique in Muse's reply `text`: its first JSON object.
pub(crate) fn critique_of(text: &str) -> Option<Critique> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    let json = text.get(start..=end)?;
    serde_json::from_str(json).ok()
}

/// What one look needs, gathered on the polling thread so the look itself
/// runs on its own.
pub(crate) struct Look {
    /// The service, which resolves the panel's bindings and reads its
    /// pictures.
    service: Arc<Service>,
    /// Draws the panel.
    camera: Arc<dyn PanelCamera>,
    /// Asks Muse.
    reasoner: Arc<dyn Reasoner>,
    /// The model Muse is, as the user chose it.
    model: String,
    /// The types it takes.
    inputs: Vec<String>,
    /// The project.
    root: PathBuf,
    /// The designer's copy of the project.
    work: PathBuf,
    /// The panel's id.
    id: String,
    /// The panel.
    spec: PanelSpec,
    /// What its writer asked, with the hash of the file to judge.
    request: LookRequest,
    /// How long asking Muse may take.
    budget: Duration,
}

impl Service {
    /// Judge the panel `id` a writer asked about with `request`, kept in
    /// `storage` in the copy at `work`: draw it and ask Muse, on a thread of
    /// its own. Said at once when there is no camera, or its spec can't be
    /// read.
    pub(crate) fn judge_panel(
        self: &Arc<Self>,
        work: &Path,
        storage: PanelStorage,
        id: &str,
        request: &LookRequest,
    ) {
        let hash = &request.hash;
        let Some(camera) = self.camera.clone() else {
            return look_desk::write_verdict(work, id, &LookVerdict::unjudged(hash, NO_CAMERA));
        };
        let text = std::fs::read_to_string(panel_path(work, storage, id)).unwrap_or_default();
        let Ok(spec) = panel_spec::yaml::parse_panel(&text) else {
            return look_desk::write_verdict(work, id, &LookVerdict::unjudged(hash, UNREADABLE));
        };
        let model = self.user_settings().model;
        let budget = Duration::from_millis(self.look_budget_ms.load(Ordering::SeqCst));
        let look = Look {
            service: Arc::clone(self),
            camera,
            reasoner: Arc::clone(&self.reasoner),
            inputs: self.model_inputs(&model),
            model,
            root: self.project.root.clone(),
            work: work.to_path_buf(),
            id: id.to_owned(),
            spec,
            request: request.clone(),
            budget,
        };
        self.busy.fetch_add(1, Ordering::SeqCst);
        let guard = BusyGuard(Arc::clone(&self.busy));
        let runtime = self.runtime.clone();
        self.runtime.spawn_blocking(move || {
            let _guard = guard;
            let (work, id, hash) = (
                look.work.clone(),
                look.id.clone(),
                look.request.hash.clone(),
            );
            // A bug in the look, the camera's or another, still answers the
            // writer, so it never waits on it.
            if let Err(panic) = contain::catch(|| look.run(&runtime)) {
                tracing::error!(panel = %id, %panic, "a bug in a panel's look was contained");
                let why = format!("PolyWright hit a bug looking at it: {panic}");
                look_desk::write_verdict(&work, &id, &LookVerdict::unjudged(&hash, &why));
            }
        });
    }
}

impl Look {
    /// Draw, keep, ask and leave the verdict: one that can't be had is left
    /// as unjudged, so the writer never waits on it.
    fn run(self, runtime: &tokio::runtime::Handle) {
        let hash = &self.request.hash;
        let judged = self
            .draw()
            .and_then(|(populated, empty)| self.judge(runtime, hash, &populated, &empty));
        let verdict = judged.unwrap_or_else(|why| LookVerdict::unjudged(hash, &why));
        look_desk::write_verdict(&self.work, &self.id, &verdict);
    }

    /// Draw the panel with the project's items and with none, and keep both
    /// as its preview: the two shots, or why it couldn't be drawn.
    fn draw(&self) -> Result<(Vec<u8>, Vec<u8>), String> {
        let service = &self.service;
        let model = crate::panel_host::snapshot(service.model());
        let named = self.spec.bindings.clone();
        let slices = move |binding: &Binding, state: &ViewState| {
            let at = (service.model(), service.transforms());
            crate::panel_host::resolve(at, binding, state, &named)
        };
        let empty = |_: &Binding, _: &ViewState| ModelSlice::Empty {
            hint: "Nothing here yet.".to_owned(),
        };
        let media = StoreMedia::new(&self.root, service.model());
        let blank = ModelSnapshot::default();
        let full = Scene {
            spec: &self.spec,
            model: &model,
            slices: &slices,
            media: &media,
        };
        let bare = Scene {
            spec: &self.spec,
            model: &blank,
            slices: &empty,
            media: &NoMedia,
        };
        let shots = self
            .camera
            .shoot(&full, SHOT_SIZE)
            .and_then(|populated| Ok((populated, self.camera.shoot(&bare, SHOT_SIZE)?)));
        let id = &self.id;
        let (populated, empty) = shots.map_err(|error| {
            tracing::warn!(panel = %id, %error, "a written panel could not be drawn");
            format!("it couldn't be drawn: {error}")
        })?;
        let previews = self.root.join(PREVIEWS_DIR);
        let kept = std::fs::create_dir_all(&previews)
            .and_then(|()| std::fs::write(previews.join(format!("{id}.png")), &populated))
            .and_then(|()| std::fs::write(previews.join(format!("{id}-empty.png")), &empty));
        if let Err(error) = kept {
            tracing::warn!(panel = %id, %error, "a panel's preview could not be kept");
        }
        Ok((populated, empty))
    }

    /// Muse's verdict on the panel file `hash`, drawn as `populated` and
    /// `empty`, within the look's budget; or why there is none.
    fn judge(
        &self,
        runtime: &tokio::runtime::Handle,
        hash: &str,
        populated: &[u8],
        empty: &[u8],
    ) -> Result<LookVerdict, String> {
        let id = &self.id;
        let asked = runtime.block_on(tokio::time::timeout(
            self.budget,
            self.ask(populated, empty),
        ));
        let critique = match asked {
            Ok(Ok(critique)) => critique,
            Ok(Err(why)) => {
                tracing::warn!(panel = %id, %why, "a written panel's look could not be judged");
                return Err(why);
            }
            Err(_) => {
                tracing::warn!(panel = %id, "a written panel's look wasn't judged in time");
                return Err(TOO_SLOW.to_string());
            }
        };
        let (blocking, polish) = critique.sorted();
        let (blocking, polish) = (blocking.len(), polish.len());
        match blocking {
            0 => tracing::info!(panel = %id, polish, "a written panel looks right"),
            _ => {
                tracing::info!(panel = %id, blocking, polish, "a written panel's look needs a repair")
            }
        }
        Ok(critique.verdict(hash))
    }

    /// Muse's critique of the shots `populated` and `empty`, against the
    /// panel's brief; or why it can't be had.
    async fn ask(&self, populated: &[u8], empty: &[u8]) -> Result<Critique, String> {
        let registry = MimeRegistry::builtin();
        let png: leviath_core::mime::MimeType = "image/png".parse().expect("a well-known type");
        let shots = [("with-items.png", populated), ("empty.png", empty)];
        let blobs: Vec<(String, Arc<[u8]>)> = shots
            .iter()
            .map(|(_, bytes)| {
                let sha = Blob::new(png.clone(), bytes.to_vec())
                    .describe(&registry)
                    .sha256;
                (sha, Arc::from(*bytes))
            })
            .collect();
        let parts = shots
            .iter()
            .map(|(name, bytes)| {
                let blob = Blob::new(png.clone(), bytes.to_vec()).named(*name);
                Part::stored(blob.describe(&registry))
            })
            .collect();
        let text = format!(
            "The panel {} ({}): {}\n\nIts brief:\n{}\n\nIts components, by slot: {}\n\nThe \
             screenshots: with items, then empty.",
            self.request.title,
            self.id,
            self.request.description,
            self.request.brief.trim(),
            outline(&self.spec)
        );
        let request = TurnRequest {
            instructions: RUBRIC.to_string(),
            context: Vec::new(),
            history: vec![TurnItem::User { text, parts }],
            tools: Vec::new(),
            model: self.model.clone(),
            input_types: self.inputs.clone(),
            blobs: BlobSource::new(move |blob| {
                blobs
                    .iter()
                    .find(|(sha, _)| *sha == blob.sha256)
                    .map(|(_, bytes)| Arc::clone(bytes))
            }),
            effort: Some("low".to_string()),
            max_output_tokens: Some(LOOK_TOKENS),
            cancel: CancelToken::new(),
        };
        let sink = Arc::new(|_| {});
        let outcome = self.reasoner.turn(request, sink).await;
        let outcome = outcome.map_err(|error| format!("Muse couldn't be asked: {error}"))?;
        let reply: String = outcome
            .items
            .iter()
            .filter_map(|item| match item {
                TurnItem::Agent { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        critique_of(&reply).ok_or_else(|| unparsed(&reply))
    }
}

#[cfg(test)]
mod tests;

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
//! Muse is told what each component on screen takes, by the catalog
//! ([`shapes`]), and which states are the runtime's: a blocking finding
//! that asks for what the catalog can't do (a tile map bound to a file, an
//! agent's status made "live", a pack the component carries already) is
//! never a reason to send the panel back. It is kept as polish, flagged
//! with why ([`undoable`]). A panel written again after its look is looked
//! at again, up to [`crate::look_desk::MOST_LOOKS`] times, told what it was
//! to fix, and counts as repaired only when a later look finds it gone.
//! The look is told which parts of the project's items are not made yet
//! ([`unmade_words`]): a view bound to one shows a placeholder.
//!
//! The look runs off the designer's polling thread, so a slow model never
//! holds up the other writers. A bug in it, the camera's or another, is
//! contained: the look is still answered, unjudged.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use leviath_core::mime::{Blob, MimeRegistry, Part};
use panel_spec::catalog::Catalog;
use panel_spec::presets::PresetLayers;
use panel_spec::shape::{Shape, matches};
use panel_spec::slice::{ModelSlice, ViewState};
use panel_spec::{Binding, Layout, PanelSpec};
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
    /// Which tab each of its tab rows shows, by the row's path in the
    /// layout, as the renderer names its nodes; a row not named shows its
    /// first.
    pub tabs: &'a [(String, usize)],
}

/// One way a panel with tabs is drawn for its look: which tab each of its
/// tab rows shows. A panel's header draws an entry that works on a tab's
/// selection only while that tab is open, so a look at its first tab alone
/// never sees the others' buttons (live run 8 sent music-and-sfx back for
/// a Sound Designer header that its Sound Effects tab shows).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TabView {
    /// The open tabs' titles, outermost first.
    pub(crate) titles: Vec<String>,
    /// Each tab row's path in the layout, as the renderer names its nodes
    /// (`root`, then `/a` and `/b` in a split, `/<n>` in a grid's cell
    /// and `/tab<n>` in a tab), with the tab it shows.
    pub(crate) open: Vec<(String, usize)>,
}

impl TabView {
    /// `self` and `other` together: the tabs open in either.
    fn and(&self, other: &TabView) -> TabView {
        TabView {
            titles: self.titles.iter().chain(&other.titles).cloned().collect(),
            open: self.open.iter().chain(&other.open).cloned().collect(),
        }
    }
}

/// The most ways a panel with tabs is drawn for its look.
pub(crate) const MOST_TAB_VIEWS: usize = 6;

/// The ways `layout` (templates expanded) is drawn so that every tab in it
/// is open in one: one for each tab of each tab row, the other rows on
/// their first. A layout without tabs is drawn once, as it opens. At most
/// [`MOST_TAB_VIEWS`].
pub(crate) fn tab_views(layout: &Layout) -> Vec<TabView> {
    let mut views = views_at(layout, "root");
    views.truncate(MOST_TAB_VIEWS);
    views
}

/// [`tab_views`] for the node `layout` at `path`: never empty, its first
/// the node as it opens.
fn views_at(layout: &Layout, path: &str) -> Vec<TabView> {
    match layout {
        Layout::Template { .. } | Layout::Single(_) => vec![TabView::default()],
        Layout::Split(split) => side_by_side(vec![
            views_at(&split.a, &format!("{path}/a")),
            views_at(&split.b, &format!("{path}/b")),
        ]),
        Layout::Grid(grid) => side_by_side(
            grid.cells
                .iter()
                .enumerate()
                .map(|(at, cell)| views_at(cell, &format!("{path}/{at}")))
                .collect(),
        ),
        Layout::Tabs(tabs) => {
            let mut views = Vec::new();
            for (at, tab) in tabs.iter().enumerate() {
                let opened = TabView {
                    titles: vec![tab.title.clone()],
                    open: vec![(path.to_owned(), at)],
                };
                let inner = views_at(&tab.content, &format!("{path}/tab{at}"));
                views.extend(inner.iter().map(|view| opened.and(view)));
            }
            if views.is_empty() {
                views.push(TabView::default());
            }
            views
        }
    }
}

/// The ways of nodes drawn side by side (`parts`, each never empty): each
/// part's every way once, the others as they open.
fn side_by_side(parts: Vec<Vec<TabView>>) -> Vec<TabView> {
    let opening = |except: usize| {
        parts
            .iter()
            .enumerate()
            .filter(|(at, _)| *at != except)
            .fold(TabView::default(), |all, (_, ways)| all.and(&ways[0]))
    };
    let mut views = vec![opening(usize::MAX)];
    for (at, ways) in parts.iter().enumerate() {
        for way in ways.iter().skip(1) {
            views.push(opening(at).and(way));
        }
    }
    views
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
as missing, wrong or empty. An agent's status (`view.agent_status`) is the agent's state as \
PolyWright knows it at run time, unknown until it has run: never ask for it to be made live. \
The tool buttons a pack draws are the renderer's. Ask only for what the catalog allows: each \
component takes only the shapes listed for it, with the packs listed; never ask to bind one to \
anything else (a file, when it takes no file), and never to add a pack it carries already.";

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

/// What each component of `spec` takes, by the `catalog`: a line each,
/// `slot (component): takes <shape>; props <names>; packs <ids>`, for a
/// critique to ask only for what can be done.
pub(crate) fn shapes(spec: &PanelSpec, catalog: &Catalog) -> String {
    let mut lines: Vec<String> = spec
        .header
        .iter()
        .chain(&spec.components)
        .filter_map(|instance| {
            let id = instance.component.as_deref()?;
            let slot = instance.slot.as_deref().unwrap_or("header");
            let known = catalog.component(id)?;
            let props = known.props["properties"]
                .as_object()
                .map(|props| props.keys().cloned().collect::<Vec<_>>().join(", "))
                .unwrap_or_default();
            let packs: Vec<&str> = instance
                .controllers
                .iter()
                .map(|pack| pack.id.as_str())
                .collect();
            Some(format!(
                "- {slot} ({id}): takes {}; props: {}; packs on it: {}",
                known.accepts,
                if props.is_empty() { "none" } else { &props },
                if packs.is_empty() {
                    "none".to_owned()
                } else {
                    packs.join(", ")
                }
            ))
        })
        .collect();
    lines.truncate(OUTLINE_CAP);
    lines.join("\n")
}

/// The components that show a runtime state no spec changes.
const RUNTIME: [&str; 1] = ["view.agent_status"];

/// The words of a finding about a runtime state.
const RUNTIME_WORDS: [&str; 5] = ["status", "live", "unknown", "placeholder", "static"];

/// The files a finding may name, by what they are kept as.
const SAMPLE_FILES: [&str; 5] = [
    "application/json",
    "image/png",
    "text/plain",
    "audio/mpeg",
    "video/mp4",
];

/// The words in backticks in `text`.
fn backticked(text: &str) -> Vec<&str> {
    text.split('`').skip(1).step_by(2).collect()
}

/// Why `problem`, a blocking finding on `spec`, asks for what the catalog
/// can't do, when it does: the component it names shows a runtime state it
/// asks to change; it asks to bind a component to a file when the
/// component takes none; or it asks for packs the component carries
/// already. `None` when it can be done, as far as PolyWright can tell.
pub(crate) fn undoable(problem: &str, spec: &PanelSpec, catalog: &Catalog) -> Option<String> {
    let named = backticked(problem);
    let lower = problem.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '_')
        .collect();
    let instances = spec
        .header
        .iter()
        .chain(&spec.components)
        .filter(|instance| {
            let slot = instance.slot.as_deref().unwrap_or("header");
            let id = instance.component.as_deref().unwrap_or_default();
            named.contains(&slot) || named.contains(&id)
        });
    for instance in instances {
        let Some(id) = instance.component.as_deref() else {
            continue;
        };
        if RUNTIME.contains(&id) && RUNTIME_WORDS.iter().any(|word| words.contains(word)) {
            return Some(format!(
                "`{id}` shows the agent's state as PolyWright knows it at run time; no change \
                 to the spec makes it live"
            ));
        }
        let Some(known) = catalog.component(id) else {
            continue;
        };
        let file = words.iter().any(|word| {
            *word == "asset" || *word == "file" || word.ends_with(".json") || word.ends_with(".png")
        });
        let files = SAMPLE_FILES.iter().any(|mime| {
            let one = Shape::asset(mime);
            matches(&known.accepts, &one).is_ok()
                || matches(&known.accepts, &Shape::collection(one)).is_ok()
        });
        let binds = words.contains(&"bind");
        if file && binds && !files {
            return Some(format!(
                "`{id}` takes {}, never a file; a JSON part is read through its props",
                known.accepts
            ));
        }
        let packs: Vec<&str> = named
            .iter()
            .copied()
            .filter(|word| word.starts_with("ctl."))
            .collect();
        let carried = |pack: &&str| instance.controllers.iter().any(|on| on.id == *pack);
        if words.contains(&"add") && !packs.is_empty() && packs.iter().all(carried) {
            return Some(format!(
                "`{id}` carries {} already; what they show is the renderer's",
                packs.join(" and ")
            ));
        }
    }
    None
}

/// What a finding the catalog can't do says, kept as polish.
pub(crate) const NOT_DOABLE: &str = "not doable as asked";

/// `blocking` and `polish` with each blocking finding that asks for what
/// the catalog can't do on `spec` moved to polish, flagged with why
/// ([`undoable`]).
pub(crate) fn grounded(
    (blocking, mut polish): (Vec<String>, Vec<String>),
    spec: &PanelSpec,
    catalog: &Catalog,
) -> (Vec<String>, Vec<String>) {
    let mut kept = Vec::new();
    for finding in blocking {
        match undoable(&finding, spec, catalog) {
            Some(why) => polish.push(format!("{NOT_DOABLE} ({why}): {finding}")),
            None => kept.push(finding),
        }
    }
    (kept, polish)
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

    /// It as the verdict on the panel `spec`, the file `request` asked
    /// about: a repair for what is blocking that the catalog can do
    /// ([`grounded`]), the polish kept beside it either way.
    fn verdict(self, request: &LookRequest, spec: &PanelSpec) -> LookVerdict {
        let (problems, polish) = grounded(self.sorted(), spec, &Catalog::builtin());
        LookVerdict {
            hash: request.hash.clone(),
            judged: match problems.is_empty() {
                true => Judged::Good,
                false => Judged::Repair,
            },
            problems,
            polish,
            summary: self.summary,
            round: request.round,
            repairing: request.repairing.clone(),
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

/// The most parts not made yet a look is told of.
const UNMADE_CAP: usize = 20;

/// What the judge is told of the parts not made yet, `unmade`: a view
/// bound to one shows the runtime's placeholder, never a binding to
/// change. Live run 12's tile set had no tiles yet, and both its looks sent
/// the level editor back for a tile gallery showing one card with
/// the set's initial. `None` when every part is made.
pub(crate) fn unmade_words(unmade: &[String]) -> Option<String> {
    let (first, rest) = unmade.split_at(unmade.len().min(UNMADE_CAP));
    let more = match rest.len() {
        0 => String::new(),
        more => format!(", and {more} more"),
    };
    (!first.is_empty()).then(|| {
        format!(
            "\n\nNot made yet (no file, so a view bound to one shows the runtime's placeholder: \
             a card with the item's initial or name, an empty well, a hint; never a binding or a \
             prop to change, and never missing, wrong or empty): {}{more}.",
            first.join(", ")
        )
    })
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
    /// The parts of the project's items not made yet, as
    /// `tileset/pond's tiles` ([`Service::unmade_parts`]).
    unmade: Vec<String>,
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
            unmade: self.unmade_parts(),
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

/// What a look drew: the panel with items, once for each way it opens
/// its tabs ([`tab_views`]), and with none.
struct Shots {
    /// With items: which tabs were open, and the picture.
    populated: Vec<(TabView, Vec<u8>)>,
    /// With no items, as it opens.
    empty: Vec<u8>,
}

impl Shots {
    /// Each picture with its file name, in order: with items, then empty.
    fn named(&self) -> Vec<(String, &[u8])> {
        let many = self.populated.len() > 1;
        let populated = self.populated.iter().enumerate().map(|(at, (_, shot))| {
            let name = match many {
                true => format!("with-items-{}.png", at + 1),
                false => "with-items.png".to_owned(),
            };
            (name, shot.as_slice())
        });
        let empty = ("empty.png".to_owned(), self.empty.as_slice());
        populated.chain([empty]).collect()
    }

    /// What the screenshots are, in order, for Muse.
    fn said(&self) -> String {
        let tabs: Vec<String> = self
            .populated
            .iter()
            .filter(|(view, _)| !view.titles.is_empty())
            .enumerate()
            .map(|(at, (view, _))| format!("{}. the tab {}", at + 1, view.titles.join(" > ")))
            .collect();
        if tabs.is_empty() {
            return "The screenshots: with items, then empty.".to_owned();
        }
        format!(
            "The panel has tabs, and one screenshot with items for each, in this order:\n{}\n\
             then one empty, on its first tab. Its header shows an entry (an agent's status, its \
             buttons) that works on a tab's selection only while that tab is open: judge each \
             header entry on its tab's screenshot, and the panel across all of them; what any \
             tab shows is not missing.",
            tabs.join("\n")
        )
    }
}

/// The agents `spec` names: its agent buttons' and its agent status
/// views', each once.
pub(crate) fn named_agents(spec: &PanelSpec) -> Vec<String> {
    let mut agents: Vec<String> = Vec::new();
    for instance in spec.header.iter().chain(&spec.components) {
        let buttons = instance
            .controllers
            .iter()
            .filter(|pack| pack.id == "ctl.invoke");
        let named = buttons.filter_map(|pack| pack.param_str("agent"));
        let shown = instance
            .bind
            .as_ref()
            .and_then(|binding| match &binding.source {
                panel_spec::Source::Item(panel_spec::ItemRef::Key(key)) => {
                    key.strip_prefix("agent/")
                }
                _ => None,
            });
        for agent in named.chain(shown) {
            if !agents.iter().any(|known| known == agent) {
                agents.push(agent.to_owned());
            }
        }
    }
    agents
}

impl Look {
    /// Draw, keep, ask and leave the verdict: one that can't be had is left
    /// as unjudged, so the writer never waits on it.
    fn run(self, runtime: &tokio::runtime::Handle) {
        let hash = &self.request.hash;
        let judged = self.draw().and_then(|shots| self.judge(runtime, &shots));
        let verdict =
            judged.unwrap_or_else(|why| LookVerdict::unjudged(hash, &why).answering(&self.request));
        look_desk::write_verdict(&self.work, &self.id, &verdict);
    }

    /// Draw the panel with the project's items, once for each of its tabs
    /// ([`tab_views`]), and with none, and keep the first with items and
    /// the one without as its preview: the shots, or why it couldn't be
    /// drawn.
    fn draw(&self) -> Result<Shots, String> {
        let service = &self.service;
        let mut model = crate::panel_host::snapshot(service.model());
        // Which of its agents can run, checked now as the app checks it, so
        // the look sees the badges and buttons the user would.
        let agents = named_agents(&self.spec);
        service.check_agents(Some(&agents));
        model.unavailable = service.panels.availability.blocked();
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
        let views = PresetLayers::builtin_ref()
            .expand_layout(&self.spec.layout)
            .map_or(vec![TabView::default()], |layout| tab_views(&layout));
        let mut populated = Vec::new();
        let id = &self.id;
        let failed = |error: String| {
            tracing::warn!(panel = %id, %error, "a written panel could not be drawn");
            format!("it couldn't be drawn: {error}")
        };
        for view in views {
            let full = Scene {
                spec: &self.spec,
                model: &model,
                slices: &slices,
                media: &media,
                tabs: &view.open,
            };
            let shot = self.camera.shoot(&full, SHOT_SIZE).map_err(failed)?;
            populated.push((view, shot));
        }
        let bare = Scene {
            spec: &self.spec,
            model: &blank,
            slices: &empty,
            media: &NoMedia,
            tabs: &[],
        };
        let empty = self.camera.shoot(&bare, SHOT_SIZE).map_err(failed)?;
        let previews = self.root.join(PREVIEWS_DIR);
        let kept = std::fs::create_dir_all(&previews)
            .and_then(|()| std::fs::write(previews.join(format!("{id}.png")), &populated[0].1))
            .and_then(|()| std::fs::write(previews.join(format!("{id}-empty.png")), &empty));
        if let Err(error) = kept {
            tracing::warn!(panel = %id, %error, "a panel's preview could not be kept");
        }
        Ok(Shots { populated, empty })
    }

    /// Muse's verdict on the panel file its request names, drawn as
    /// `shots`, within the look's budget; or why there is none.
    fn judge(
        &self,
        runtime: &tokio::runtime::Handle,
        shots: &Shots,
    ) -> Result<LookVerdict, String> {
        let id = &self.id;
        let asked = runtime.block_on(tokio::time::timeout(self.budget, self.ask(shots)));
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
        Ok(critique.verdict(&self.request, &self.spec))
    }

    /// Muse's critique of `shots`, against the panel's brief; or why it
    /// can't be had.
    async fn ask(&self, shots: &Shots) -> Result<Critique, String> {
        let registry = MimeRegistry::builtin();
        let png: leviath_core::mime::MimeType = "image/png".parse().expect("a well-known type");
        let said = shots.said();
        let shots = shots.named();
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
                let blob = Blob::new(png.clone(), bytes.to_vec()).named(name.as_str());
                Part::stored(blob.describe(&registry))
            })
            .collect();
        let mut text = format!(
            "The panel {} ({}): {}\n\nIts brief:\n{}\n\nIts components, by slot: {}\n\nWhat \
             each takes, by the catalog (ask for nothing else):\n{}\n\n{said}",
            self.request.title,
            self.id,
            self.request.description,
            self.request.brief.trim(),
            outline(&self.spec),
            shapes(&self.spec, &Catalog::builtin())
        );
        if let Some(unmade) = unmade_words(&self.unmade) {
            text.push_str(&unmade);
        }
        if !self.request.repairing.is_empty() {
            let listed: Vec<String> = self
                .request
                .repairing
                .iter()
                .map(|problem| format!("- {problem}"))
                .collect();
            text.push_str(&format!(
                "\n\nIt was written again to fix what its last look found blocking:\n{}\nReport \
                 each that is still there, in its category; leave out each that is fixed.",
                listed.join("\n")
            ));
        }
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

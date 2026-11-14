//! The visual check: every panel a designer's writer writes is drawn
//! headless and looked at before the writer submits it.
//!
//! When a writer asks for a look (`look_panel`, through the look desk:
//! [`crate::look_desk`]), its spec is drawn by the window's own renderer,
//! off screen, laid out in a window of [`SHOT_SIZE`] (each component at its
//! natural height, lists taking what is left) and drawn whole from its top,
//! past the window's bottom, as the page scrolls to it, down to
//! [`SHOT_MOST_HEIGHT`]. The vision model is sent that page cut at the
//! window's height into screens, each named with the points it covers
//! ([`screens`]), and told what was left out of one cut short: a part below
//! the first screen is judged, never taken for missing. What it
//! holds but doesn't show is measured ([`Shot::cut`]) and told the vision
//! model. It is drawn twice
//! ([`PanelCamera`]): with its bindings
//! resolved against the project's items as they are, and with every binding
//! empty. The picture with items is kept as the panel's preview
//! ([`PREVIEWS_DIR`]). Both go to the vision model, with the panel's brief and a
//! usability rubric ([`RUBRIC`]): layout and hierarchy, the primary action
//! visible without scrolling, nothing stretched, clipped or overlapping,
//! guidance when empty, clear labels, and the native editor the brief asks
//! for.
//!
//! The vision model answers in fields, by calling a tool whose schema closes them
//! ([`critique`]): whether the panel is `ok`, and each finding's severity,
//! the component it is about, what it asks for and what to change. A
//! critique that doesn't hold to it is refused back to the vision model and asked
//! again. A blocking finding (content missing or wrong, an empty or broken
//! area, something unreadable or overlapping, a control missing, or a
//! table where an editor belongs) sends the panel back to its writer with
//! the findings as fields; polish (a duplicate heading, emphasis, spacing,
//! alignment or naming) is kept with the panel in its task's summary for a
//! later pass. What the camera measured as cut off sends the panel back by
//! the measure alone, whatever the vision model made of it
//! ([`measured::hold`]); the one cut accepted as it is, a chart too wide for
//! the whole panel, is kept with its polish.
//!
//! The vision model is told what each component on screen takes, by the catalog
//! ([`shapes`]), and which states are the runtime's: a blocking finding
//! that asks for what the catalog can't do (a tile map bound to a file, an
//! agent's status made "live", a pack the component carries already) is
//! never a reason to send the panel back. It is kept as polish, flagged
//! with why ([`critique::undoable`]). A panel written again after its look is looked
//! at again, up to [`crate::look_desk::MOST_LOOKS`] times, told what it was
//! to fix, and counts as repaired only when a later look finds it gone.
//! The look is told which parts of the project's items are not made yet
//! ([`unmade_words`]): a view bound to one shows a placeholder. It is told
//! too which of the panel's lists of a kind's items resolved, as they were
//! drawn, to no items ([`itemless_words`]): the screenshot with items then
//! shows their empty states, which are right (live run B1's Levels panel,
//! over a level kind just added, was sent back for showing "No levels
//! yet"). A list that resolved to anything else (pending, or an empty
//! state with a reason) is told nothing of.
//!
//! The look runs off the designer's polling thread, so a slow model never
//! holds up the other writers. A bug in it, the camera's or another, is
//! contained: the look is still answered, unjudged.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::look_desk::{self, LookRequest, LookVerdict};
use leviath_core::mime::{Blob, MimeRegistry, Part};
use panel_spec::catalog::Catalog;
use panel_spec::presets::PresetLayers;
use panel_spec::slice::{ModelSlice, ViewState};
use panel_spec::{Binding, Layout, PanelSpec};
use polywright_backend::{BlobSource, CancelToken, Reasoner, TurnItem, TurnRequest};
use polywright_core::TaskId;
use polywright_core::capability::roles::Role;
use polywright_core::contain;
use polywright_core::panel::{PanelStorage, panel_path};
use polywright_core::worker::ModelSnapshot;

mod critique;
mod measured;
mod screens;

pub use measured::Measured;
pub use screens::{page_height, screens_of};

use crate::scene_media::{NoMedia, SceneMedia, StoreMedia};
use crate::service::{BusyGuard, Service};
pub(crate) use critique::{CALL_THE_TOOL, CRITIQUE_TRIES, Critique, SUBMIT_CRITIQUE};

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
/// tab rows shows. A panel draws an agent's status and buttons that work
/// on a tab's selection under the strip of the tabs that show it, on
/// those tabs alone, so a look at its first tab alone never sees the
/// others' buttons (live run 8 sent music-and-sfx back for a Sound
/// Designer header that its Sound Effects tab shows).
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
    /// The panel `scene` shows, laid out in a window of `size` (width and
    /// height in points) and drawn whole from its top, past the window's
    /// bottom, as the page scrolls to it: a picture as tall as the page
    /// ([`page_height`]), and the same cut at the window's height into the
    /// screens the vision model is sent ([`screens_of`]). Or why it could
    /// not be.
    fn shoot(&self, scene: &Scene<'_>, size: [u32; 2]) -> Result<Shot, String>;
}

/// A panel drawn by a [`PanelCamera`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shot {
    /// The picture of the whole page, as PNG bytes: kept as the panel's
    /// preview.
    pub png: Vec<u8>,
    /// The same cut at the window's height from the top ([`screens_of`]), as
    /// PNG bytes: what the vision model is sent, never larger than the
    /// window. Empty for a page of one screen, which is the picture itself,
    /// encoded once: the picture is sent as it is.
    pub screens: Vec<Vec<u8>>,
    /// How tall the whole panel is, in points, from its top: the picture is
    /// [`page_height`] of it. 0 when it was not measured.
    pub height: u32,
    /// What was measured as cut off once its layout settled
    /// (`panel_egui::cutoff::Cut`): what a component holds that it doesn't
    /// show.
    pub cut: Vec<Measured>,
    /// Whether its layout settled before it was drawn: when it didn't,
    /// nothing was measured (`cut` is empty), since what a layout still
    /// moving cuts off is not the panel's.
    pub settled: bool,
}

/// The most tokens the vision model may spend on a critique, its reasoning included:
/// it reasons over two screenshots at length before it answers, and a
/// budget it spends thinking leaves no answer.
pub(crate) const LOOK_TOKENS: u32 = 8_000;

/// The window a panel is laid out in: a laptop's workspace.
pub const SHOT_SIZE: [u32; 2] = [1200, 800];

/// The tallest a picture of a panel is drawn: three windows. A panel
/// longer than that is drawn down to it, and the look is told how much was
/// left out.
pub const SHOT_MOST_HEIGHT: u32 = 3 * SHOT_SIZE[1];

/// Where each panel's preview is kept, in the project: `<id>.png` with
/// items, `<id>-empty.png` without.
pub(crate) const PREVIEWS_DIR: &str = ".polywright/local/panel-previews";

/// What a verdict says when the panel's spec can't be read, so can't be
/// drawn.
pub(crate) const UNREADABLE: &str = "its spec couldn't be read, so it couldn't be drawn";

/// What a verdict says when there is no camera to draw with.
pub(crate) const NO_CAMERA: &str = "PolyWright has no camera to draw it with";

/// What the vision model is told to look for.
pub(crate) const RUBRIC: &str = "You review screenshots of one panel of a desktop app laid out \
in a window 1200 points wide and 800 tall. A panel may be longer than one screen: the page \
scrolls as a whole, and a longer panel is sent as consecutive screens of its page from the top, \
each named with the points it covers. The screens are one page cut at the window's height: a \
part that runs across a join continues on the next screen and is whole on the page, never a \
finding by itself. A part below the first screen is there, not missing: judge it like any \
other. A diagram never scrolls inside its part: it takes the height its chart needs, and the \
page scrolls. A long list (table rows, a log, a file tree, long text, a gallery) scrolls inside \
its own part, and so does a pane beside another: that is right and never a finding; a part too \
small to show a useful amount of what it holds is. The screenshots come first with the \
project's items, then with no items. The panel already passed \
PolyWright's check of its spec against the catalog and the project's items: judge what it looks \
like, against its brief, as a demanding product designer, and say how severe each finding is.
Blocking (the panel is sent back for these alone):
- missing: content, data or a section the brief asks for is not there.
- wrong: it shows wrong data or content, or a status stuck on a static placeholder.
- empty: an area shows nothing (a blank pane, tab or card) and no message says why; or, with \
no items, nothing says what to do first.
- broken: something is drawn broken, or shows an error.
- unreadable: text can't be read: clipped, cut off, too faint or too small.
- cut: something measured as cut off (listed after the screenshots), or a diagram whose chart \
opens with part of it hidden past a faded edge, behind \"Show all\": a chart doesn't scroll \
inside its component. Never one listed as accepted: no layout shows it whole.
- overlapping: elements overlap, or one is stretched to fill the window (a badge or a row as \
tall as the panel).
- controls: a control the brief asks for is not there, or the primary action is not on the \
first screen.
- editor: the brief asks for an editor (pixel art, a tile map, a timeline) and the panel shows \
a table or a form of numbers instead.
Polish (kept with the panel for a later pass; it is accepted with them):
- heading: a duplicate or a missing heading or title.
- emphasis: an action that should look primary doesn't, or the wrong one stands out.
- spacing, alignment: uneven gaps, ragged edges, cramped or loose layout.
- layout: grouping, order, or a list not beside its detail.
- naming: labels or words that could be clearer or closer to the project's own.
A finding that fits no blocking category is polish.
A diagram's height, and which way its chart flows, are the diagram view's, not the panel \
file's: it takes the height its chart needs at a readable size, and the parts under it follow \
below, on the page. Never report a diagram as too tall, as filling the window, as pushing what is \
under it below the first screen, or as needing another split or ratio to fit the window: no \
change to the panel's file changes that. Only a chart cut across, behind \"Show all\", is the \
panel's to fix. What sits under a diagram and must be reached first (the panel's main buttons, \
its picker) is the writer's: name that control as the finding's component, with a fix that moves \
it above or beside the diagram; name the diagram only for its own drawing. Answer by calling \
submit_critique once: \
`ok` true when no finding is blocking; each finding with its severity, the component it is about \
by its slot from the list you are given (or panel), what it asks for (`action`, with `pack` when \
it adds one), the problem in a sentence, and in `fix` which prop, binding or pack to change and \
to what (\"put `status` in the header, not in a split slot\"). List only what a user would \
notice; no findings when there is nothing. Report only what is drawn and could be better: \
never something the brief asked for that the panel leaves out (a missing column, field or part), \
which is reported elsewhere.
What PolyWright draws from the data is not the spec's to fix: a picture still \"Loading...\", \
a control's hint such as \"Nothing here to ask about yet\" or \"Nothing to save yet\", a \
\"Select a ...\" prompt while nothing is selected, and every message the screenshot without \
items shows are runtime and empty states. Judge the content, layout and controls on the \
screenshot with items, which shows the project's real data; on the one without, judge only that \
it says what to do first. Never ask for such a state's words to be changed, and never report one \
as missing, wrong or empty. An agent's status (`view.agent_status`) is the agent's state as \
PolyWright knows it at run time, unknown until it has run: never ask for it to be made live. \
A size column reads in one unit for all its rows (bytes, KB, MB or GB), chosen from its largest \
value: that is intended, so never report the unit, or that it isn't the one the brief names \
(bytes), as a finding. A component's caption is a small line of secondary text directly under \
it: under a table's rows, or under its empty-state line when it has none. Each caption the panel \
sets is listed with its words: look for it there before calling it missing, and report one that \
is not drawn whole (clipped or cut off). The tool buttons a pack draws are the renderer's. Ask only for what the \
catalog allows: each component takes only the shapes listed for it, with the packs listed; never \
ask to bind one to anything else (a file, when it takes no file), and never to add a pack it \
carries already.";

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

/// What a look says when the vision model took longer than its budget.
pub(crate) const TOO_SLOW: &str = "The vision model didn't answer in time";

/// The most of a reply that isn't a critique a verdict quotes.
const QUOTED: usize = 160;

/// Why the vision model's reply `text` is no critique, quoting its start.
pub(crate) fn unparsed(text: &str) -> String {
    let text = text.trim();
    if text.is_empty() {
        return format!(
            "The vision model answered with no text: its {LOOK_TOKENS} tokens may have gone to its reasoning"
        );
    }
    let quoted: String = text.chars().take(QUOTED).collect();
    let more = if text.chars().count() > QUOTED {
        "..."
    } else {
        ""
    };
    format!("The vision model's answer wasn't a critique: \"{quoted}{more}\"")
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

/// What the judge is told of the captions `spec` sets, by slot, in
/// order: the words to expect under each component, under its empty state
/// when it has no rows. In the live recheck of #184, the Enemies panel's
/// look took the caption under "No enemies yet" for part of the empty
/// state and reported the table as having none. Expected, never excused:
/// one really clipped is still reported. `None` when it sets none.
pub(crate) fn caption_words(spec: &PanelSpec) -> Option<String> {
    let captions: Vec<String> = spec
        .header
        .iter()
        .chain(&spec.components)
        .filter_map(|instance| {
            let said = instance.props.get("caption")?.as_str()?.trim();
            let slot = instance.slot.as_deref().unwrap_or("header");
            (!said.is_empty()).then(|| format!("- {slot}: \"{said}\""))
        })
        .collect();
    (!captions.is_empty()).then(|| {
        format!(
            "\n\nCaptions the panel sets, each expected as a small line of secondary text \
             directly under its component (under its rows, or under its empty-state line when it \
             has none), on both screenshots:\n{}",
            captions.join("\n")
        )
    })
}

/// The kind `binding` lists every item of (`items: [kind]`, or a named
/// binding that does), within `named`.
fn listed_kind<'a>(binding: &'a Binding, named: &'a BTreeMap<String, Binding>) -> Option<&'a str> {
    let source = match &binding.source {
        panel_spec::Source::Named(name) => &named.get(name)?.source,
        source => source,
    };
    match source {
        panel_spec::Source::Items { kind, .. } => Some(kind),
        _ => None,
    }
}

/// Note in `itemless` the kind `binding` lists (within `named`) when it
/// resolved as `slice`, a collection of no items, once.
fn note_itemless(
    itemless: &Mutex<Vec<String>>,
    binding: &Binding,
    named: &BTreeMap<String, Binding>,
    slice: &ModelSlice,
) {
    let empty = matches!(slice, ModelSlice::Collection { items } if items.is_empty());
    let Some(kind) = listed_kind(binding, named).filter(|_| empty) else {
        return;
    };
    let mut noted = itemless.lock().unwrap_or_else(PoisonError::into_inner);
    if !noted.iter().any(|known| known == kind) {
        noted.push(kind.to_owned());
    }
}

/// What the judge is told of the kinds whose lists showed no items,
/// `itemless`: the screenshot with items shows their empty states,
/// which are right, and never a binding, a column or a row to change.
/// `None` when each has items.
pub(crate) fn itemless_words(itemless: &[String]) -> Option<String> {
    let kinds: Vec<&str> = itemless.iter().map(String::as_str).collect();
    (!kinds.is_empty()).then(|| {
        format!(
            "\n\nNo items yet: the panel's list of {} items has none to show, so the screenshot \
             with items shows it empty, as the one without items does. That is right, not a \
             defect: an empty table or list, its message (such as \"No levels yet\") and its New \
             button are what it shows until an item is made. Never report it, or rows, columns \
             or values not drawn for want of items, as missing, wrong or empty, and never ask for \
             a binding or columns to change for it; judge the headers, controls and layout that \
             are drawn.",
            crate::panels::join(&kinds)
        )
    })
}

/// What one look needs, gathered on the polling thread so the look itself
/// runs on its own.
pub(crate) struct Look {
    /// The service, which resolves the panel's bindings and reads its
    /// pictures.
    service: Arc<Service>,
    /// The panel designer's task, which the vision model's calls cost.
    task: TaskId,
    /// Draws the panel.
    camera: Arc<dyn PanelCamera>,
    /// Asks the vision model.
    reasoner: Arc<dyn Reasoner>,
    /// The models it runs on, best first: the user's pick, then the vision
    /// role's models a configured provider serves
    /// ([`crate::own_model::role_models`]).
    models: Vec<String>,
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
    /// How long asking the vision model may take.
    budget: Duration,
    /// How long, past the budget, the call it stopped is waited for.
    grace: Duration,
    /// The parts of the project's items not made yet, as
    /// `tileset/pond's tiles` ([`Service::unmade_parts`]).
    unmade: Vec<String>,
}

impl Service {
    /// Judge the panel `id` a writer of `task` asked about with `request`,
    /// kept in `storage` in the copy at `work`: draw it and ask the vision
    /// model, on a thread of its own, the task paying for its calls. Said
    /// at once when there is no camera, or its spec can't be read.
    pub(crate) fn judge_panel(
        self: &Arc<Self>,
        (task, work): (&TaskId, &Path),
        storage: PanelStorage,
        id: &str,
        request: &LookRequest,
    ) {
        // Said as the answer to its request, so a look after a repair
        // that couldn't be had still says what it was to check again.
        let unjudged = |why: &str| LookVerdict::unjudged(&request.hash, why).answering(request);
        let Some(camera) = self.camera.clone() else {
            return look_desk::write_verdict(work, id, &unjudged(NO_CAMERA));
        };
        let text = std::fs::read_to_string(panel_path(work, storage, id)).unwrap_or_default();
        let Ok(spec) = panel_spec::yaml::parse_panel(&text) else {
            return look_desk::write_verdict(work, id, &unjudged(UNREADABLE));
        };
        let models = self.turn_models(&self.user_settings(), Role::Vision);
        let budget = Duration::from_millis(self.look_budget_ms.load(Ordering::SeqCst));
        let grace = Duration::from_millis(self.look_grace_ms.load(Ordering::SeqCst));
        let look = Look {
            service: Arc::clone(self),
            task: task.clone(),
            camera,
            reasoner: Arc::clone(&self.reasoner),
            models,
            root: self.project.root.clone(),
            work: work.to_path_buf(),
            id: id.to_owned(),
            spec,
            request: request.clone(),
            budget,
            grace,
            unmade: self.unmade_parts(),
        };
        self.busy.fetch_add(1, Ordering::SeqCst);
        let guard = BusyGuard(Arc::clone(&self.busy));
        let runtime = self.runtime.clone();
        self.runtime.spawn_blocking(move || {
            let _guard = guard;
            let (work, id, request) = (look.work.clone(), look.id.clone(), look.request.clone());
            // A bug in the look, the camera's or another, still answers the
            // writer, so it never waits on it.
            if let Err(panic) = contain::catch(|| look.run(&runtime)) {
                tracing::error!(panel = %id, %panic, "a bug in a panel's look was contained");
                let why = format!("PolyWright hit a bug looking at it: {panic}");
                let verdict = LookVerdict::unjudged(&request.hash, &why).answering(&request);
                look_desk::write_verdict(&work, &id, &verdict);
            }
        });
    }
}

/// What a look drew: the panel with items, once for each way it opens
/// its tabs ([`tab_views`]), and with none.
struct Shots {
    /// With items: which tabs were open, and the picture.
    populated: Vec<(TabView, Shot)>,
    /// The kinds its lists of a kind's items showed no items of, drawn
    /// with the project's items ([`note_itemless`]).
    itemless: Vec<String>,
    /// With no items, as it opens.
    empty: Shot,
}

impl Shots {
    /// Each shot with its file name, in order: with items, then empty.
    fn shots(&self) -> Vec<(String, &Shot)> {
        let many = self.populated.len() > 1;
        let populated = self.populated.iter().enumerate().map(|(at, (_, shot))| {
            let name = match many {
                true => format!("with-items-{}.png", at + 1),
                false => "with-items.png".to_owned(),
            };
            (name, shot)
        });
        populated
            .chain([("empty.png".to_owned(), &self.empty)])
            .collect()
    }

    /// What was measured as cut off in the shots, beside them, for the
    /// vision model; `None` when nothing was.
    fn cut_words(&self) -> Option<String> {
        let shots = self.shots();
        let listed = |blocks: bool| -> Vec<String> {
            shots
                .iter()
                .flat_map(|(name, shot)| {
                    let cuts = shot.cut.iter().filter(move |cut| cut.blocks == blocks);
                    cuts.map(move |cut| format!("- {name}: {}", cut.words))
                })
                .collect()
        };
        let (lines, accepted) = (listed(true), listed(false));
        let unsettled: Vec<&str> = shots
            .iter()
            .filter(|(_, shot)| !shot.settled)
            .map(|(name, _)| name.as_str())
            .collect();
        let mut words = String::new();
        if !lines.is_empty() {
            words.push_str(&format!(
                "\n\nMeasured as it was drawn, not judged by eye, these show less than they \
                 hold:\n{}\nReport each as a blocking finding on its component: what it holds \
                 is cut off.",
                lines.join("\n")
            ));
        }
        if !accepted.is_empty() {
            words.push_str(&format!(
                "\n\nMeasured too, and accepted as they are (no layout of the panel shows them \
                 whole at a readable size): never report these, nor ask for them to fit:\n{}",
                accepted.join("\n")
            ));
        }
        if !unsettled.is_empty() {
            words.push_str(&format!(
                "\n\nIn {} the layout was still moving when it was drawn, so nothing in it was \
                 measured as cut off: judge it by eye.",
                unsettled.join(", ")
            ));
        }
        (!words.is_empty()).then_some(words)
    }

    /// What the screenshots are, in order, for the vision model.
    fn said(&self) -> String {
        let tabs: Vec<String> = self
            .populated
            .iter()
            .filter(|(view, _)| !view.titles.is_empty())
            .enumerate()
            .map(|(at, (view, _))| {
                format!("tab view {}: the tab {}", at + 1, view.titles.join(" > "))
            })
            .collect();
        if tabs.is_empty() {
            return "The pictures: the panel with items, then empty. A page longer than one \
                    screen comes as several screens, in order, as listed below."
                .to_owned();
        }
        format!(
            "The panel has tabs, and one view of it with items for each, in this order:\n{}\n\
             then one empty, on its first tab. A view longer than one screen comes as several \
             screens, in order, as listed below. What is above the tab strip is there on every \
             tab. A tab's own agent status and buttons (those that work on a selection only \
             that tab shows) sit under the strip of the tabs that show it, on those tabs alone, \
             and such a button is off until something is picked: judge each tab on its own \
             pictures, and the panel across all of them; what any tab shows is not missing.",
            tabs.join("\n")
        )
    }
}

/// The agents `spec`'s agent buttons start, one for each button.
pub(crate) fn started_agents(spec: &PanelSpec) -> impl Iterator<Item = &str> {
    let instances = spec.header.iter().chain(&spec.components);
    let packs = instances.flat_map(|instance| &instance.controllers);
    packs.filter_map(panel_spec::PackRef::started_agent)
}

/// The agents `spec` names: its agent buttons' and its agent status
/// views', each once.
pub(crate) fn named_agents(spec: &PanelSpec) -> Vec<String> {
    let mut agents: Vec<String> = Vec::new();
    for instance in spec.header.iter().chain(&spec.components) {
        let named = instance
            .controllers
            .iter()
            .filter_map(panel_spec::PackRef::started_agent);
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
    /// as unjudged, so the writer never waits on it. The measure needs no
    /// model: a look drawn but not judged is held to what it measured, a
    /// repair when a cut blocks.
    fn run(self, runtime: &tokio::runtime::Handle) {
        let hash = &self.request.hash;
        let unjudged = |why: String| LookVerdict::unjudged(hash, &why).answering(&self.request);
        let verdict = match self.draw() {
            Err(why) => unjudged(why),
            Ok(shots) => self.judge(runtime, &shots).unwrap_or_else(|why| {
                measured::hold(
                    unjudged(why),
                    (&shots.measured(), shots.settled()),
                    &self.spec,
                )
            }),
        };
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
        let itemless = Mutex::new(Vec::new());
        // A document the run wrote under docs/ is read from its copy, where
        // it is until it lands.
        let docs = crate::run_docs::RunDocs::new(&self.work);
        let slices = |binding: &Binding, state: &ViewState| {
            let at = (
                docs.store_for(binding, &named, service.model()),
                service.transforms(),
            );
            let slice = crate::panel_host::resolve(at, binding, state, &named);
            note_itemless(&itemless, binding, &named, &slice);
            slice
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
            .and_then(|()| std::fs::write(previews.join(format!("{id}.png")), &populated[0].1.png))
            .and_then(|()| std::fs::write(previews.join(format!("{id}-empty.png")), &empty.png));
        if let Err(error) = kept {
            tracing::warn!(panel = %id, %error, "a panel's preview could not be kept");
        }
        let itemless = itemless
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner);
        Ok(Shots {
            populated,
            itemless,
            empty,
        })
    }

    /// The vision model's verdict on the panel file its request names, drawn as
    /// `shots`, within the look's budget; or why there is none.
    fn judge(
        &self,
        runtime: &tokio::runtime::Handle,
        shots: &Shots,
    ) -> Result<LookVerdict, String> {
        let id = &self.id;
        let cancel = CancelToken::new();
        let asked = runtime.block_on(async {
            let mut ask = std::pin::pin!(self.ask(shots, &cancel));
            tokio::select! {
                asked = &mut ask => Some(asked),
                () = tokio::time::sleep(self.budget) => {
                    // Out of time: the call is stopped through its cancel
                    // token and waited for, for a short grace, so what the
                    // provider billed for it is still counted; a critique
                    // that came back meanwhile is used.
                    cancel.cancel();
                    match tokio::time::timeout(self.grace, ask).await {
                        Ok(Ok(critique)) => Some(Ok(critique)),
                        Ok(Err(_)) => None,
                        Err(_) => {
                            // A reasoner that ignored the stop: the look
                            // ends all the same, and the call it had sent
                            // counts as made, at a cost nobody said.
                            self.service.task_call_spent(&self.task, &unanswered());
                            None
                        }
                    }
                }
            }
        });
        let critique = match asked {
            Some(Ok(critique)) => critique,
            Some(Err(why)) => {
                tracing::warn!(panel = %id, %why, "a written panel's look could not be judged");
                return Err(why);
            }
            None => {
                tracing::warn!(panel = %id, "a written panel's look wasn't judged in time");
                return Err(TOO_SLOW.to_string());
            }
        };
        let verdict = critique.verdict(&self.request, &self.spec);
        // What was measured blocks whatever the vision model made of it.
        let verdict = measured::hold(verdict, (&shots.measured(), shots.settled()), &self.spec);
        let (blocking, polish) = (verdict.problems.len(), verdict.polish.len());
        match blocking {
            0 => tracing::info!(panel = %id, polish, "a written panel looks right"),
            _ => {
                tracing::info!(panel = %id, blocking, polish, "a written panel's look needs a repair")
            }
        }
        Ok(verdict)
    }

    /// The vision model's critique of `shots`, against the panel's brief, as a call of
    /// [`SUBMIT_CRITIQUE`] that holds to its fields; asked again with why,
    /// up to [`CRITIQUE_TRIES`] times, when it doesn't; or why it can't be
    /// had. Each call's cost counts toward the look's task, answered,
    /// failed or stopped by `cancel`, which ends the asking.
    async fn ask(&self, shots: &Shots, cancel: &CancelToken) -> Result<Critique, String> {
        let registry = MimeRegistry::builtin();
        let png: leviath_core::mime::MimeType = "image/png".parse().expect("a well-known type");
        let said = format!("{}{}", shots.said(), shots.page_words());
        let cut = shots.cut_words();
        let itemless = shots.itemless.clone();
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
        text.push_str(&unmade_words(&self.unmade).unwrap_or_default());
        text.push_str(&itemless_words(&itemless).unwrap_or_default());
        text.push_str(&caption_words(&self.spec).unwrap_or_default());
        text.push_str(&cut.unwrap_or_default());
        if !self.request.repairing.is_empty() {
            let listed: Vec<String> = self
                .request
                .repairing
                .iter()
                .map(|found| format!("- {}", found.said()))
                .collect();
            text.push_str(&format!(
                "\n\nIt was written again to fix what its last look found blocking:\n{}\nReport \
                 each that is still there, as blocking; leave out each that is fixed.",
                listed.join("\n")
            ));
        }
        let catalog = Catalog::builtin();
        let tool = critique::tool(&self.spec, &catalog);
        let blobs = BlobSource::new(move |blob| {
            blobs
                .iter()
                .find(|(sha, _)| *sha == blob.sha256)
                .map(|(_, bytes)| Arc::clone(bytes))
        });
        let mut history = vec![TurnItem::User { text, parts }];
        let mut why = String::new();
        for _ in 0..CRITIQUE_TRIES {
            // Out of time: no call is sent again.
            if cancel.is_cancelled() {
                return Err(TOO_SLOW.to_string());
            }
            let request = TurnRequest {
                instructions: RUBRIC.to_string(),
                context: Vec::new(),
                history: history.clone(),
                tools: vec![tool.clone()],
                models: self.models.clone(),
                blobs: blobs.clone(),
                effort: Some("low".to_string()),
                max_output_tokens: Some(LOOK_TOKENS),
                cancel: cancel.clone(),
            };
            let sink = Arc::new(|_| {});
            let ended = self.reasoner.turn(request, sink).await;
            let usage = ended.as_ref().map_or_else(|f| f.usage, |o| o.usage);
            self.service.task_call_spent(&self.task, &usage);
            // An answer is used whatever the clock says; a failure once the
            // budget stopped the call is the budget's.
            let outcome = match ended {
                Ok(outcome) => outcome,
                Err(_) if cancel.is_cancelled() => return Err(TOO_SLOW.to_string()),
                Err(failure) => {
                    return Err(format!("The vision model couldn't be asked: {failure}"));
                }
            };
            let (reply, call) = answered(&outcome.items);
            history.extend(outcome.items);
            let Some((id, arguments)) = call else {
                why = unparsed(&reply);
                history.push(TurnItem::user(CALL_THE_TOOL));
                continue;
            };
            match critique::read(&arguments, &self.spec, &catalog) {
                Ok(critique) => return Ok(critique),
                Err(wrong) => {
                    why = format!("The vision model's critique didn't hold to its fields: {wrong}");
                    history.push(TurnItem::ToolResult {
                        id,
                        output: format!(
                            "{} {wrong}. Call submit_critique again.",
                            critique::REFUSED
                        ),
                        is_error: true,
                    });
                }
            }
        }
        Err(why)
    }
}

/// One call that was sent and never answered: made, at a cost nobody said.
fn unanswered() -> polywright_backend::Usage {
    polywright_backend::Usage {
        spent: polywright_core::spend::CallSpend {
            priced_micros: 0,
            unpriced: true,
            calls: 1,
        },
        ..polywright_backend::Usage::default()
    }
}

/// What the vision model's turn `items` said, and its call of [`SUBMIT_CRITIQUE`] with
/// the call's id, when it made one.
fn answered(items: &[TurnItem]) -> (String, Option<(String, serde_json::Value)>) {
    let mut reply = String::new();
    let mut call = None;
    for item in items {
        match item {
            TurnItem::Agent { text } => reply.push_str(text),
            TurnItem::ToolCall {
                id,
                name,
                arguments,
                ..
            } if name == SUBMIT_CRITIQUE => call = Some((id.clone(), arguments.clone())),
            _ => {}
        }
    }
    (reply, call)
}

#[cfg(test)]
pub(crate) mod tests;

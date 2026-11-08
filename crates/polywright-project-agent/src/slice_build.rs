//! Building a project's slice: small, well-defined pieces, each started
//! the moment the pieces it reads are over ([`pieces`], [`step`]).
//!
//! 1. Its items, saved by PolyWright itself as `save_item` saves one: no
//!    model, no cost.
//! 2. Each piece of media, made by the project's own agent for that kind,
//!    with its target item, in one take at what its part's spec says
//!    ([`ONE_TAKE`]): its sizes, frames and lengths are the spec's, never
//!    the plan's, and media is never made as code. They start at once, but
//!    for a piece whose item links to another item the slice makes media
//!    for: it waits for that piece alone ([`waited_for`]), never for the
//!    rest, and is told what it landed, as the code is (a level's map drawn
//!    by its own agent names its tile set's tiles). One whose input wasn't
//!    made is blocked ([`blocked_by`]): drawn from nothing, it could only
//!    guess, so it never runs, and the record says what it waited for.
//! 3. Once the media is in: all of its code and files, with the wiring that
//!    joins them up, as one coder task ([`code_brief`]): each piece of code
//!    is a goal of its own with its own acceptance, and the smoke commands
//!    are in its acceptance, so the coder's own verify stage runs them. The
//!    first slice is one small codebase, so one task reads and reviews it
//!    once. It is told what landed ([`crate::slice_landed`]): the files the
//!    media agents made, by their items, with a sheet's index, what they
//!    didn't make, and the items' values, so the code loads what is there
//!    and reads what a panel tunes, never a guess. The parts of its items
//!    no media piece makes (a level's tile map) are listed with the exact
//!    paths their kinds keep them at ([`Service::laid_out_parts`]), so a
//!    file the code writes for one lands on its item ([`crate::laid_out`]).
//!    With no code to make, the wiring (a coder task) runs here instead,
//!    and then a smoke run of the project's build, run and test commands,
//!    from its map, and the slice's own checks (a coder task that runs each
//!    once and fixes only what stops it running).
//!
//! Each piece plays a part of its own in the creation record
//! ([`SLICE_PART`]), and is marked over in [`CreationRecord::slice_done`]
//! with how it went, so a restart starts only what never started. A piece
//! that fails is reported, and the rest go on: the code runs with what
//! landed, told what didn't.
//!
//! What it would cost is worked out before the user is asked
//! ([`cost`]): each piece of media at its agent's model's price per unit,
//! for what its part's spec takes ([`Takes`]), and each coder task at an
//! estimate of the tokens one takes, at Muse Spark's price, both from the
//! backend's catalog.

use std::sync::Arc;

use leviath_core::mime::MimeType;
use panel_spec::contract::media::{AudioSpec, VideoSpec};
use polywright_backend::tools::{SliceMedia, SlicePlanned};
use polywright_core::capability::{ModelInfo, ModelRoute};
use polywright_core::creation::{CreationRecord, SLICE_PART};
use polywright_core::item::ItemKey;
use polywright_core::kind::animation::job::AnimationAsk;
use polywright_core::kind::{Contract, DEFAULT_LAYOUT_FILE, Layout, PartSlot, PartSpec};
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::worker::{CreationStep, StepState};

use crate::designing::Ready;
use crate::live_view::CODER;
use crate::media::is_media;
use crate::service::Service;
use crate::slice::setup_args;
use crate::slice_landed::Landed;

/// What every piece of the slice's media is held to: one take, at exactly
/// what the part's contract specifies. The media agents read it in their
/// constraints.
pub(crate) const ONE_TAKE: &str = "This is the project's first working slice: make it in one \
    take, at exactly what the part's contract specifies (its sizes, frames and lengths), nothing \
    more and nothing less. Never make media as code or text.";

/// What every coder task of the slice is held to.
pub(crate) const SLICE_SCOPE: &str = "This is the project's first working slice: keep it \
    small and real. Make only what this task names.";

/// What the smoke run is asked to do.
pub(crate) const SMOKE_TASK: &str = "Smoke-run the project's slice: run each command below \
    once and say whether it passed, with the output that shows it. When one fails, make the \
    smallest fix that gets it running and run it again; change nothing else.";

/// The tokens a coder task of the slice is estimated to read and write:
/// the one task that makes all of its code runs the whole coder graph once,
/// over every piece.
pub(crate) const CODER_TOKENS: (f64, f64) = (600_000.0, 60_000.0);

/// What the slice's one code task is asked to do, before its goals.
pub(crate) const CODE_TASK: &str = "Build the code of the project's first working slice, \
    in one go: make each goal below, in order, then wire them together. Each goal's own \
    acceptance is in the acceptance list.";

/// The media families an agent makes and code never does.
pub(crate) const MEDIA: [&str; 3] = ["image/", "audio/", "video/"];

/// The stages of the project's map whose commands the smoke run runs.
pub(crate) const SMOKE_STAGES: [&str; 3] = ["build", "run", "test"];

/// How a piece whose task succeeded went.
pub(crate) const DONE: &str = "done";

/// The items piece's part.
pub(crate) const ITEMS_PIECE: &str = "slice_items";

/// How a media piece went that never ran because a piece it waited for
/// wasn't made: what follows says which.
pub(crate) const BLOCKED: &str = "blocked: ";

/// The part the media piece at `at` of the plan plays in the creation
/// record.
pub(crate) fn media_part(at: usize) -> String {
    format!("{SLICE_PART}media_{at}")
}

/// What a piece of the slice does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Work {
    /// Save its items.
    Items,
    /// Make all of its code, and wire it up.
    Code,
    /// Make its media piece at this place in the plan.
    Media(usize),
    /// Join the pieces up.
    Wire,
    /// Run its commands once.
    Smoke,
}

/// One piece of building the slice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Piece {
    /// Its part in the creation record.
    pub(crate) part: String,
    /// The pieces it reads, by their parts: it starts once every one of
    /// them is over, and waits for no other.
    pub(crate) after: Vec<String>,
    /// What it does.
    pub(crate) work: Work,
}

/// What building the slice does next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    /// Start these pieces.
    Start(Vec<Piece>),
    /// Wait for the pieces running.
    Wait,
    /// Every piece is over.
    Done,
}

/// What a media piece that waited for others is told before what they
/// landed.
pub(crate) const GOES_WITH: &str = "It goes with media this slice made before it, for the \
    items its item links to. Use what they landed exactly as listed (their files, and a tile \
    set's tiles by its names), never a guess of your own.";

/// What a media piece that waited for others is held to when something
/// landed for it.
pub(crate) const USES_LANDED: &str = "What it makes uses the media of the items its item links \
    to as listed as landed: their files at their paths, a tile set's tiles by its names";

/// The media pieces each media piece of `plan` links to, by their places:
/// those whose item the plan saves its item linked to (by any of its
/// links), other than its own item.
pub(crate) fn links_of(plan: &SlicePlanned) -> Vec<Vec<usize>> {
    plan.media
        .iter()
        .map(|media| {
            let linked: Vec<&String> = plan
                .items
                .iter()
                .filter(|item| format!("{}/{}", item.kind, item.item) == media.item)
                .flat_map(|item| &item.links)
                .flat_map(|links| &links.items)
                .collect();
            let made = |other: &SliceMedia| {
                other.item != media.item && linked.iter().any(|key| key.trim() == other.item)
            };
            plan.media
                .iter()
                .enumerate()
                .filter(|(_, other)| made(other))
                .map(|(at, _)| at)
                .collect()
        })
        .collect()
}

/// How many media pieces each media piece of `plan` waits for, one after
/// another ([`links_of`]): 0 for one that links to none. A cycle of links
/// is broken where it closes, so the piece met first waits for the rest
/// and none waits forever.
pub(crate) fn media_depths(plan: &SlicePlanned) -> Vec<usize> {
    /// The depth of the piece `at`, by `links`, with the pieces `open`
    /// being worked out now passed over.
    fn depth(
        at: usize,
        links: &[Vec<usize>],
        depths: &mut [Option<usize>],
        open: &mut [bool],
    ) -> usize {
        if let Some(known) = depths[at] {
            return known;
        }
        open[at] = true;
        let mut deepest = 0;
        for &other in &links[at] {
            if !open[other] {
                deepest = deepest.max(depth(other, links, depths, open) + 1);
            }
        }
        open[at] = false;
        depths[at] = Some(deepest);
        deepest
    }
    let links = links_of(plan);
    let mut depths = vec![None; links.len()];
    let mut open = vec![false; links.len()];
    (0..links.len())
        .map(|at| depth(at, &links, &mut depths, &mut open))
        .collect()
}

/// The media pieces each media piece of `plan` waits for, by their places:
/// those it links to ([`links_of`]) in a wave before its own.
pub(crate) fn waited_for(plan: &SlicePlanned) -> Vec<Vec<usize>> {
    let depths = media_depths(plan);
    links_of(plan)
        .into_iter()
        .enumerate()
        .map(|(at, links)| {
            let before = |other: &usize| depths[*other] < depths[at];
            links.into_iter().filter(before).collect()
        })
        .collect()
}

/// The pieces of building `plan`, with a smoke run when `smoke`, each
/// with the pieces it waits for. Every piece waits for the items. A media
/// piece waits for the media of the slice's items its item links to
/// ([`waited_for`]), and for nothing else: a level's map drawn by its own
/// agent, after the tile set it is drawn from, while the characters are
/// still being drawn. The code (or the wiring) loads what every media
/// agent landed, so it waits for all of them; the smoke run, for the
/// wiring.
pub(crate) fn pieces(plan: &SlicePlanned, smoke: bool) -> Vec<Piece> {
    let piece = |part: String, after: Vec<String>, work: Work| Piece { part, after, work };
    let mut pieces = Vec::new();
    let mut items = Vec::new();
    if !plan.items.is_empty() {
        pieces.push(piece(ITEMS_PIECE.to_string(), Vec::new(), Work::Items));
        items.push(ITEMS_PIECE.to_string());
    }
    for (at, waited) in waited_for(plan).into_iter().enumerate() {
        let mut after = items.clone();
        after.extend(waited.into_iter().map(media_part));
        pieces.push(piece(media_part(at), after, Work::Media(at)));
    }
    let mut media = items;
    media.extend((0..plan.media.len()).map(media_part));
    let code = !plan.code.is_empty();
    if code {
        pieces.push(piece(
            format!("{SLICE_PART}code"),
            media.clone(),
            Work::Code,
        ));
    }
    let wire = !code && !plan.wire.trim().is_empty();
    if wire {
        pieces.push(piece(
            format!("{SLICE_PART}wire"),
            media.clone(),
            Work::Wire,
        ));
    }
    if !code && smoke {
        let after = match wire {
            true => vec![format!("{SLICE_PART}wire")],
            false => media,
        };
        pieces.push(piece(format!("{SLICE_PART}smoke"), after, Work::Smoke));
    }
    pieces
}

/// Why the media piece at `at` of `plan` is blocked, by `record`: a media
/// piece it waited for ([`waited_for`]) is over without being made, so what
/// it is drawn from isn't there. `None` while every piece it waited for was
/// made, or is still to come.
pub(crate) fn blocked_by(
    plan: &SlicePlanned,
    record: &CreationRecord,
    at: usize,
) -> Option<String> {
    let unmade = |input: usize| {
        let over = record.slice_done.get(&media_part(input));
        let how = over.filter(|how| how.as_str() != DONE)?;
        let media = &plan.media[input];
        let slot = media.slot.trim();
        Some(match slot.is_empty() {
            true => format!("{} wasn't made: {how}", media.item),
            false => format!("{}'s {slot} wasn't made: {how}", media.item),
        })
    };
    let unmade: Vec<String> = waited_for(plan)
        .swap_remove(at)
        .into_iter()
        .filter_map(unmade)
        .collect();
    match unmade.is_empty() {
        true => None,
        false => Some(format!("{BLOCKED}{}", unmade.join("; "))),
    }
}

/// What the slice's code task is held to when media landed before it.
pub(crate) const LOADS_LANDED: &str = "Every file the code loads that an agent made is one \
    listed as landed, at its listed path, read as its listed type, a sheet cut as its index says";

/// What the slice's code task is held to when its items have values.
pub(crate) const READS_VALUES: &str = "Each item value the code uses is bound to it, through \
    the item's values file or a marked constant, and used in its listed unit (a height in px is \
    how high, never a speed), and no code reads `.polywright/`";

/// What the slice's code task is held to of the project's own docs: live
/// run 8's README still called the scripts placeholders once their code
/// had landed.
pub(crate) const KEEPS_DOCS: &str = "The project's README, and any doc of its own that says \
    what its files are, describes them as this task leaves them: nothing it made is still \
    called a placeholder or missing";

/// What the slice's code task is told of its items' parts no other agent
/// makes, before the list of them and their paths.
pub(crate) const LAID_OUT: &str = "These parts of the slice's items are made by no other \
    agent. When the code makes or needs one, write it exactly at its path, so it lands on \
    its item, and load it from there:";

/// What a line of [`LAID_OUT`] says of a part beyond its path, when its
/// kind names its contract ([`Service::layout_words`]).
pub(crate) const LAYOUT_SAID: &str = " It holds to its contract, exactly: ";

/// What the slice's code task (or an agent's) is held to when a data part
/// it writes names its contract.
pub(crate) const LAYOUT_HELD: &str = "Each part listed holds to its contract exactly, as \
    its contract context says: its size, and each cell a tile its tile set names or null";

/// The slice's one code task for `plan`: its task, with each piece of code
/// a goal (and the files it makes), the wiring, what its media agents
/// `landed` before it, and the parts of its items no one else makes, each
/// at the path its kind keeps it (`laid_out`, a line each); and its
/// acceptance, a line for each goal, the wiring, the landed files and
/// values, those parts, and each of the smoke `commands`.
pub(crate) fn code_brief(
    plan: &SlicePlanned,
    commands: &[String],
    laid_out: &[String],
    landed: &Landed,
) -> (String, Vec<String>) {
    let mut task = CODE_TASK.to_string();
    let mut acceptance = Vec::new();
    for (at, code) in plan.code.iter().enumerate() {
        let goal = at + 1;
        let what = code.what.trim();
        task.push_str(&format!("\n\nGoal {goal}: {what}"));
        let mut done = format!("Goal {goal} is done: {what}");
        if !code.files.is_empty() {
            let files = code.files.join(", ");
            task.push_str(&format!("\nThe files it makes: {files}."));
            done.push_str(&format!(" (in {files})"));
        }
        acceptance.push(done);
    }
    let wire = plan.wire.trim();
    if !wire.is_empty() {
        task.push_str(&format!("\n\nThen wire them together: {wire}"));
        acceptance.push(format!("The goals are wired together: {wire}"));
    }
    let words = landed.words();
    if !words.is_empty() {
        task.push_str(&format!("\n\n{words}"));
    }
    if !landed.parts.is_empty() {
        acceptance.push(LOADS_LANDED.to_string());
    }
    if !landed.values.is_empty() {
        acceptance.push(READS_VALUES.to_string());
    }
    if !laid_out.is_empty() {
        task.push_str(&format!("\n\n{LAID_OUT}\n{}", laid_out.join("\n")));
        acceptance.push(
            "Each item's part listed that the code makes or needs is written whole at its \
             listed path, as its contract says, never only its size"
                .to_string(),
        );
        if laid_out.iter().any(|line| line.contains(LAYOUT_SAID)) {
            acceptance.push(LAYOUT_HELD.to_string());
        }
    }
    acceptance.push(KEEPS_DOCS.to_string());
    if !commands.is_empty() {
        task.push_str(&format!(
            "\n\nIn verifying it, run each of these once; when one fails, make the smallest \
             fix that gets it running:\n{}",
            commands.join("\n")
        ));
    }
    acceptance.extend(
        commands
            .iter()
            .map(|command| format!("This runs and passes: {command}")),
    );
    (task, acceptance)
}

/// What building the slice does next, by `record`: every piece not over
/// whose pieces waited for are all over starts, unless it has started
/// already; with none to start, it waits for those running. A piece `held`
/// is not started yet, such as media whose agent is still being designed,
/// and holds up only the pieces that wait for it.
pub(crate) fn step(
    pieces: &[Piece],
    record: &CreationRecord,
    held: &dyn Fn(&Piece) -> bool,
) -> Step {
    let over = |part: &String| record.slice_done.contains_key(part);
    let open: Vec<&Piece> = pieces.iter().filter(|piece| !over(&piece.part)).collect();
    if open.is_empty() {
        return Step::Done;
    }
    let start: Vec<Piece> = open
        .into_iter()
        .filter(|piece| piece.after.iter().all(over))
        .filter(|piece| record.task(&piece.part).is_none() && !held(piece))
        .cloned()
        .collect();
    match start.is_empty() {
        true => Step::Wait,
        false => Step::Start(start),
    }
}

/// The commands the smoke run runs: the map's build, run and test
/// commands, then the slice's own checks, each once.
pub(crate) fn smoke_commands(map: &[(String, String)], checks: &[String]) -> Vec<String> {
    let mut commands: Vec<String> = Vec::new();
    let from_map = map
        .iter()
        .filter(|(stage, _)| SMOKE_STAGES.contains(&stage.as_str()))
        .map(|(_, command)| command.trim().to_string());
    for command in from_map.chain(checks.iter().map(|check| check.trim().to_string())) {
        if !command.is_empty() && !commands.contains(&command) {
            commands.push(command);
        }
    }
    commands
}

/// What a slice would cost, as worked out from the catalog's prices.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Cost {
    /// The dollars known.
    pub(crate) dollars: f64,
    /// What has no known price, in words.
    pub(crate) unknown: Vec<String>,
}

impl Cost {
    /// The cost in words: "about $0.42", with what is not priced.
    pub(crate) fn words(&self) -> String {
        let known = format!("about ${:.2}", self.dollars);
        match self.unknown.is_empty() {
            true => known,
            false => format!(
                "{known}, plus what isn't priced yet: {}",
                self.unknown.join("; ")
            ),
        }
    }
}

/// A price in dollars, when it reads as one.
fn dollars(text: &str) -> Option<f64> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|value| *value >= 0.0)
}

/// What a media piece's model bills for, as its part's spec says: never a
/// count of the plan's own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Takes {
    /// How many pictures: one for a still, a sheet's tiles, a sprite's
    /// frames (of the states asked for).
    pub(crate) pictures: u32,
    /// How long a sound or clip runs, from its spec's `seconds`; `None`
    /// when the spec gives none.
    pub(crate) seconds: Option<f64>,
}

impl Default for Takes {
    /// One picture, and no length.
    fn default() -> Self {
        Self {
            pictures: 1,
            seconds: None,
        }
    }
}

impl Takes {
    /// How many of `unit` (a price's, in Leviath's words: `IMAGE`,
    /// `VIDEO_SECOND`, `AUDIO_HOUR`, else one of the thing) it comes to;
    /// `None` for a time the spec doesn't give.
    fn of(self, unit: &str) -> Option<f64> {
        match unit {
            "IMAGE" => Some(f64::from(self.pictures)),
            "VIDEO_SECOND" => self.seconds,
            "AUDIO_HOUR" => self.seconds.map(|seconds| seconds / 3600.0),
            _ => Some(1.0),
        }
    }
}

/// What `coders` coder tasks and `media` (each with what its spec takes
/// and its agent's model) would cost at `models`' prices.
pub(crate) fn cost(
    coders: usize,
    media: &[(&SliceMedia, Takes, Option<ModelRoute>)],
    models: &[ModelInfo],
) -> Cost {
    let mut cost = Cost::default();
    if coders > 0 {
        let muse = models
            .iter()
            .filter(|model| {
                model.model == polywright_agents::MUSE_MODEL
                    || model
                        .model
                        .ends_with(&format!("/{}", polywright_agents::MUSE_MODEL))
            })
            .max_by_key(|model| model.configured)
            .and_then(|model| model.pricing.as_ref())
            .and_then(|price| {
                Some((
                    dollars(&price.input_per_mtok)?,
                    dollars(&price.output_per_mtok)?,
                ))
            });
        match muse {
            Some((input, output)) => {
                let (read, write) = CODER_TOKENS;
                let each = (input * read + output * write) / 1_000_000.0;
                cost.dollars += each * coders as f64;
            }
            None => cost.unknown.push(format!("{coders} coder tasks")),
        }
    }
    for (piece, takes, route) in media {
        let model = route.as_ref().and_then(|route| {
            models
                .iter()
                .find(|model| model.provider == route.provider && model.model == route.model)
        });
        let unit = model
            .and_then(|model| model.pricing.as_ref())
            .and_then(|price| price.unit.as_ref())
            .and_then(|unit| Some((dollars(&unit.usd)?, takes.of(&unit.unit)?)));
        match unit {
            Some((usd, count)) => cost.dollars += usd * count,
            None => cost
                .unknown
                .push(format!("{} by {}", piece.item, piece.agent)),
        }
    }
    cost
}

/// Where the model `named` (by its bare name, or a saved design's
/// `provider/model`) is priced: the configured model of its bare name on
/// the first provider of the user's `order` that serves it, as Leviath
/// routes a bare name, else on any provider serving it. PolyWright names
/// models bare, so the provider a saved design names is not where it runs.
pub(crate) fn routed(named: &str, models: &[ModelInfo], order: &[String]) -> Option<ModelRoute> {
    let id = polywright_core::capability::resolve::bare_id(named);
    let place = |model: &&ModelInfo| {
        let at = order
            .iter()
            .position(|provider| *provider == model.provider);
        at.unwrap_or(order.len())
    };
    let serving = models
        .iter()
        .filter(|model| model.configured)
        .filter(|model| polywright_core::capability::resolve::bare_id(&model.model) == id);
    serving.min_by_key(place).map(|model| ModelRoute {
        provider: model.provider.clone(),
        model: model.model.clone(),
    })
}

impl Service {
    /// What building `plan` would cost, in words.
    pub(crate) fn slice_cost(&self, plan: &SlicePlanned) -> String {
        let (models, order) = self
            .snapshot()
            .map(|(models, _, order)| (models, order))
            .unwrap_or_default();
        let smoke = !self.smoke_commands(plan).is_empty();
        let coders = match plan.code.is_empty() {
            false => 1,
            true => usize::from(!plan.wire.trim().is_empty()) + usize::from(smoke),
        };
        let media: Vec<(&SliceMedia, Takes, Option<ModelRoute>)> = plan
            .media
            .iter()
            .map(|piece| {
                // Pricing follows the models declared by the agent's
                // blueprint. A legacy saved route must not stand in for its
                // stage model choices.
                let route = self.project_specialist(&piece.agent).and_then(|agent| {
                    let writer = crate::repair::stage_needs(
                        &agent.graph,
                        &leviath_core::mime::MimeRegistry::builtin(),
                    )
                    .into_iter()
                    .find(|need| !need.writes.is_empty())?;
                    let model = polywright_core::specialist::stage_models(&agent.graph)
                        .into_iter()
                        .find(|stage| stage.stage == writer.stage)
                        .and_then(|stage| stage.models.first().cloned())?;
                    routed(&model, &models, &order)
                });
                (piece, self.takes(piece), route)
            })
            .collect();
        cost(coders, &media, &models).words()
    }

    /// What the part `media` fills takes to make, by its item's resolved
    /// spec ([`Self::media_spec`]): a sheet's tiles and a sprite's asked
    /// frames as pictures, a sound's or clip's `seconds`; one picture when
    /// the spec says nothing of it.
    pub(crate) fn takes(&self, media: &SliceMedia) -> Takes {
        let Some(spec) = self.media_spec(media) else {
            return Takes::default();
        };
        let mut takes = Takes::default();
        if let Some(sheet) = spec.sheet() {
            takes.pictures = u32::try_from(sheet.tiles.len()).unwrap_or(u32::MAX);
        }
        if let Some(animation) = spec.animation() {
            let asked = self.asked_states(media);
            let frames = animation
                .states
                .iter()
                .filter(|state| asked.is_empty() || asked.contains(&state.name))
                .map(|state| state.frames)
                .sum();
            takes.pictures = frames;
        }
        takes.seconds = match spec.contract.contract {
            Contract::Audio => AudioSpec::of(&spec.spec).and_then(|audio| audio.seconds),
            Contract::Video => VideoSpec::of(&spec.spec).and_then(|video| video.seconds),
            _ => None,
        };
        takes
    }

    /// The resolved spec of the part `media` fills: its slot of its item's
    /// kind, or the kind's first part that holds media when it names none,
    /// at its item's fields as saved. `None` when the item isn't one, the
    /// kind has no such part, or the spec isn't complete.
    pub(crate) fn media_spec(&self, media: &SliceMedia) -> Option<PartSpec> {
        let (catalog, registry) = self.kinds().ok()?;
        let key = ItemKey::parse(&media.item).ok()?;
        let def = catalog.get(key.kind.as_str())?;
        let named = media.slot.trim();
        let holds_media = |slot: &&PartSlot| slot.accepts.iter().any(|m| is_media(m, &registry));
        let slot = match named.is_empty() {
            true => def.parts.iter().find(holds_media)?,
            false => def.parts.iter().find(|slot| slot.name == named)?,
        };
        let fields = self
            .store
            .load_item(&key)
            .ok()
            .flatten()
            .map(|item| item.fields)
            .unwrap_or_default();
        catalog
            .part_spec(key.kind.as_str(), &slot.name, &fields)?
            .ok()
    }

    /// The parts of `plan`'s items no media piece makes and that hold no
    /// file yet, as lines for the code task: `- level/forest's tilemap:
    /// levels/forest-tilemap.json`, the path its kind's layout gives the
    /// part. Media (pictures, sound, video) and animated parts are left
    /// out: they are made by an agent, never as code.
    pub(crate) fn laid_out_parts(&self, plan: &SlicePlanned) -> Vec<String> {
        let Ok((catalog, registry)) = self.kinds() else {
            return Vec::new();
        };
        let media = |mime: &String| MEDIA.iter().any(|family| mime.starts_with(family));
        let mut lines = Vec::new();
        for planned in &plan.items {
            let Some(kind) = catalog.get(&planned.kind) else {
                continue;
            };
            let key = format!("{}/{}", planned.kind, planned.item);
            let held = ItemKey::parse(&key)
                .ok()
                .and_then(|key| self.store.load_item(&key).ok().flatten());
            let layout = kind
                .layout
                .clone()
                .unwrap_or_else(|| Layout::new(&planned.kind, DEFAULT_LAYOUT_FILE));
            for slot in &kind.parts {
                let made = plan
                    .media
                    .iter()
                    .any(|piece| piece.item == key && piece.slot.trim() == slot.name);
                let filled = held
                    .as_ref()
                    .is_some_and(|item| item.parts.iter().any(|part| part.slot == slot.name));
                if made || filled || slot.animation().is_some() || slot.accepts.iter().any(media) {
                    continue;
                }
                let ext = slot
                    .accepts
                    .iter()
                    .filter(|mime| !mime.contains('*'))
                    .filter_map(|mime| MimeType::parse(mime).ok())
                    .find_map(|mime| registry.info(&mime).extensions.first().cloned());
                let path =
                    ext.and_then(|ext| layout.path_for(&planned.item, &slot.name, 1, &ext).ok());
                let words = held
                    .as_ref()
                    .map(|item| self.layout_words(item, &slot.name))
                    .unwrap_or_default();
                if let Some(path) = path {
                    lines.push(format!("- {key}'s {}: {path}{words}", slot.name));
                }
            }
        }
        lines
    }

    /// The smoke run's commands for `plan`.
    pub(crate) fn smoke_commands(&self, plan: &SlicePlanned) -> Vec<String> {
        let map: Vec<(String, String)> = self
            .project_map()
            .workflows
            .into_iter()
            .map(|workflow| (workflow.stage, workflow.command))
            .collect();
        let commands = smoke_commands(&map, &plan.checks);
        // Each called the way a shell here runs it: by its full path when
        // its program is installed off PATH.
        commands
            .iter()
            .map(|command| self.callable(command))
            .collect()
    }

    /// Start what building the slice needs next, or say it is over.
    pub(crate) fn build_slice(self: &Arc<Self>, record: &CreationRecord) {
        let plan = record
            .slice
            .clone()
            .and_then(|slice| serde_json::from_value::<SlicePlanned>(slice).ok());
        let Some(plan) = plan.filter(|_| record.approved) else {
            self.progress(CreationStep::SliceBuild, StepState::Skipped, None);
            return self.spawn(Box::new(|service| service.advance_setup()));
        };
        let commands = self.smoke_commands(&plan);
        let pieces = pieces(&plan, !commands.is_empty());
        let held = |piece: &Piece| match piece.work {
            Work::Media(at) => self.agent_starting(&plan.media[at].agent),
            _ => false,
        };
        match step(&pieces, record, &held) {
            Step::Done => {
                let detail = Some(built_words(&pieces, record));
                self.progress(CreationStep::SliceBuild, StepState::Done, detail);
                self.spawn(Box::new(|service| service.advance_setup()));
            }
            Step::Wait => {}
            Step::Start(start) => {
                let detail = Some(left_words(&pieces, record));
                self.progress(CreationStep::SliceBuild, StepState::Running, detail);
                let mut over = false;
                for piece in start {
                    over |= self.start_piece(&piece, &plan, &commands, record);
                }
                if over {
                    self.spawn(Box::new(|service| service.advance_setup()));
                }
            }
        }
    }

    /// Start `piece` of `plan`. Says whether it is over already: the items
    /// are saved at once, and a piece that cannot start is over, a media
    /// piece whose input wasn't made among them ([`blocked_by`]).
    fn start_piece(
        self: &Arc<Self>,
        piece: &Piece,
        plan: &SlicePlanned,
        commands: &[String],
        record: &CreationRecord,
    ) -> bool {
        let started = match piece.work {
            Work::Items => Err(self.save_slice_items(plan)),
            Work::Code => {
                let landed = self.slice_landed(plan, record);
                let brief = code_brief(plan, commands, &self.laid_out_parts(plan), &landed);
                let part = (piece.part.as_str(), true);
                self.start_coder(part, "Slice: code", brief, &landed.attached, plan)
            }
            Work::Media(at) => match blocked_by(plan, record, at) {
                Some(why) => Err(why),
                None => self.start_media(&piece.part, (plan, at), record),
            },
            Work::Wire => {
                let task = format!(
                    "Wire the project's slice together: {}\n\nWhat the slice made:\n{}",
                    plan.wire.trim(),
                    done_lines(record)
                );
                let part = (piece.part.as_str(), false);
                self.start_coder(part, "Slice: wire it up", (task, Vec::new()), &[], plan)
            }
            Work::Smoke => {
                let task = format!("{SMOKE_TASK}\n\n{}", commands.join("\n"));
                let part = (piece.part.as_str(), false);
                self.start_coder(part, "Slice: smoke run", (task, Vec::new()), &[], plan)
            }
        };
        let part = piece.part.clone();
        let Err(outcome) = started else {
            let after = piece.after.join(", ");
            tracing::info!(part, after, "a slice piece started");
            return false;
        };
        tracing::info!(part, outcome, "a slice piece is over before it ran");
        self.change_record(&mut |record| {
            record.slice_done.insert(part.clone(), outcome.clone());
        });
        true
    }

    /// Save `plan`'s items, in order; says how it went.
    fn save_slice_items(&self, plan: &SlicePlanned) -> String {
        let mut failed = Vec::new();
        for item in &self.without_stubs(&plan.items) {
            if let Err(why) = self.save_item(item) {
                failed.push(why);
            }
        }
        let made = plan.items.len() - failed.len();
        let mut words = format!("made {made} of {} items", plan.items.len());
        if !failed.is_empty() {
            words.push_str(&format!(": {}", failed.join(" ")));
        }
        words
    }

    /// Start a coder task of the slice, as `part`, held to `acceptance`,
    /// handed the `items` whose files it must read whole (an index too
    /// long to show it); the slice's code task (`code`) also adds the live
    /// view client that waits for it. Err says why it could not start.
    fn start_coder(
        self: &Arc<Self>,
        (part, code): (&str, bool),
        title: &str,
        (task, acceptance): (String, Vec<String>),
        items: &[String],
        plan: &SlicePlanned,
    ) -> Result<(), String> {
        let definition = self.catalog.specialist(CODER).cloned();
        let definition =
            definition.ok_or_else(|| "couldn't start: there is no coder".to_string())?;
        let mut args = setup_args(CODER, title, task);
        args.constraints.push(SLICE_SCOPE.to_string());
        args.acceptance = acceptance;
        args.items = items.to_vec();
        if code {
            self.fold_live_view(&mut args);
        }
        let mut context = vec![("request".to_string(), plan.summary.clone())];
        let program = std::env::current_exe().ok();
        context.extend(crate::live_view::give(&args, program.as_deref()));
        self.launch_part(part, args, definition, context)
            .map(drop)
            .map_err(|why| format!("couldn't start: {why}"))
    }

    /// Why the agent `id` is not there: its design failed, with the reason,
    /// or it was never made.
    fn no_agent(&self, id: &str) -> String {
        match self.state().failed_agents.get(id) {
            Some((name, why)) => format!("no agent: the {name} agent couldn't be set up: {why}"),
            None => format!("couldn't start: there is no agent {id:?}"),
        }
    }

    /// Start the agent that makes the media piece at `at` of `plan`, on its
    /// item, as `part`, at what its part's spec says ([`ONE_TAKE`]). It is
    /// told what landed for the pieces it waited for, by `record`
    /// ([`Self::tell_linked`]). Err says why it could not start.
    fn start_media(
        self: &Arc<Self>,
        part: &str,
        (plan, at): (&SlicePlanned, usize),
        record: &CreationRecord,
    ) -> Result<(), String> {
        let media = &plan.media[at];
        let agent = self
            .project_specialist(&media.agent)
            .ok_or_else(|| self.no_agent(&media.agent))?;
        // No model makes what it needs: its agent would only say so. Nor
        // one as long as its spec asks ([`crate::limits`]).
        if let Some(why) = self.media_unmade(media) {
            return Err(why);
        }
        let slot = Some(media.slot.trim()).filter(|slot| !slot.is_empty());
        if let Some(why) = self.length_refusal(&media.item, slot) {
            return Err(why);
        }
        let definition = match self
            .ready(&agent)
            .map_err(|why| format!("couldn't start: {why}"))?
        {
            Ready::Run(definition) => *definition,
            Ready::Hold(waiting) => {
                let home = self.creation_record().and_then(|record| record.agent);
                let _asked = home.map(|home| self.ask_for_stage(&home, &agent, *waiting));
                return Err(
                    "waits for a model that can make it: connect one, then ask for it \
                            again"
                        .to_string(),
                );
            }
        };
        let mut args = setup_args(
            &agent.id,
            &format!("Slice: {}", media.item),
            media.what.clone(),
        );
        let slot = media.slot.trim();
        let data = media
            .item
            .split_once('/')
            .is_some_and(|(kind, _)| self.data_slot(kind, slot));
        match data {
            true => {
                args.constraints
                    .push(crate::data_parts::WHOLE_DATA.to_string());
                let every = crate::data_parts::EVERY_CELL;
                args.acceptance
                    .push(format!("The item's {slot} part is written whole: {every}"));
            }
            false => args.constraints.push(ONE_TAKE.to_string()),
        }
        // An animated part is drawn for the states the plan lists for its
        // item, when it lists some, each with the frames its spec declares.
        args.animation = Some(AnimationAsk {
            states: self.asked_states(media),
            ..AnimationAsk::default()
        });
        args.target = Some(media.item.clone());
        args.slot = Some(media.slot.trim().to_string()).filter(|slot| !slot.is_empty());
        self.tell_linked(&mut args, (plan, at), record);
        if let Some(slot) = args.slot.clone() {
            args.task.push_str(&fills(&slot));
        }
        self.launch_part(part, args, definition, Vec::new())
            .map(drop)
            .map_err(|why| format!("couldn't start: {why}"))
    }

    /// Tell `args`, the media piece at `at` of `plan`, what the slice's
    /// media pieces it waited for ([`waited_for`]) landed by `record`, as
    /// the code task is told ([`Self::media_landed`]); and, when it fills a
    /// grid such as a level's map, what that is drawn from and the size it
    /// is planned at, as the code task is told of one it writes
    /// ([`Self::layout_words`]).
    fn tell_linked(
        &self,
        args: &mut polywright_backend::tools::DispatchArgs,
        (plan, at): (&SlicePlanned, usize),
        record: &CreationRecord,
    ) {
        let waited = waited_for(plan).swap_remove(at);
        if !waited.is_empty() {
            let landed = self.media_landed(plan, record, &waited);
            args.task
                .push_str(&format!("\n\n{GOES_WITH}\n\n{}", landed.words()));
            if !landed.parts.is_empty() {
                args.acceptance.push(USES_LANDED.to_string());
            }
        }
        let media = &plan.media[at];
        let slot = media.slot.trim();
        let item = ItemKey::parse(&media.item)
            .ok()
            .and_then(|key| self.store.load_item(&key).ok().flatten());
        let words = item
            .map(|item| self.layout_words(&item, slot))
            .unwrap_or_default();
        if !words.is_empty() {
            args.task
                .push_str(&format!("\n\nThe item's {slot} part:{words}"));
            // A data part is held to it already ([`crate::data_parts::EVERY_CELL`]).
        }
    }

    /// The states of the animated part `media` fills (its slot, or its
    /// kind's first animated part when it names none) that the plan lists
    /// for it ([`SliceMedia::states`]): a frog's idle and hop of a character
    /// kind whose beetles walk. The part's spec is its item's, resolved as
    /// saved ([`KindCatalog::part_spec`]): only states it declares are
    /// kept, and a name it doesn't is left out, never drawn. Empty, for
    /// every state, when it lists none, the part isn't animated, or its spec
    /// isn't complete.
    ///
    /// The plan says them outright, never read from its words: live run 7's
    /// "hit feedback done in code" asked for the hit it was ruling out.
    ///
    /// [`KindCatalog::part_spec`]: polywright_core::kind::KindCatalog::part_spec
    pub(crate) fn asked_states(&self, media: &SliceMedia) -> Vec<String> {
        let (Ok((catalog, _)), Ok(key)) = (self.kinds(), ItemKey::parse(&media.item)) else {
            return Vec::new();
        };
        let slot = media.slot.trim();
        let fields = self
            .store
            .load_item(&key)
            .ok()
            .flatten()
            .map(|item| item.fields)
            .unwrap_or_default();
        let parts = catalog
            .get(key.kind.as_str())
            .map(|def| def.parts.clone())
            .unwrap_or_default();
        let Some(spec) = parts
            .iter()
            .filter(|part| slot.is_empty() || part.name == slot)
            .find_map(|part| {
                catalog
                    .part_spec(key.kind.as_str(), &part.name, &fields)?
                    .ok()?
                    .animation()
            })
        else {
            return Vec::new();
        };
        media
            .states
            .iter()
            .map(|name| name.trim())
            .filter(|name| spec.state(name).is_some())
            .map(str::to_owned)
            .collect()
    }

    /// The slice's piece `part` ended as `task`: mark it over, with how it
    /// went. A piece another task plays now, a redraw of the states it
    /// left out ([`crate::redraw`]), is over when that one is; and it made
    /// its item, so it is done, whatever its redraw came to (a state that
    /// stays missing is held on its own).
    pub(crate) fn piece_ended(&self, part: &str, task: &TaskRecord) {
        let playing = self
            .creation_record()
            .and_then(|record| record.task(part).cloned());
        if playing.is_some_and(|playing| playing != task.id) {
            return;
        }
        let plan = task
            .landing
            .as_ref()
            .and_then(|landing| landing.items.as_ref());
        let redraw = plan
            .and_then(|plan| plan.animation.as_ref())
            .is_some_and(|job| job.redraw.is_some());
        let words = match task.status {
            TaskStatus::Succeeded => DONE.to_string(),
            _ if redraw => DONE.to_string(),
            _ => crate::context::status_label(&task.status),
        };
        let part = part.to_string();
        self.change_record(&mut |record| {
            record
                .slice_done
                .entry(part.clone())
                .or_insert_with(|| words.clone());
        });
    }

    /// What the slice built, in words, for the job deriver: what it is, its
    /// items, how each piece went and the files its tasks changed; empty
    /// when there is no slice (the project is its own).
    pub(crate) fn slice_words(&self, record: &CreationRecord) -> String {
        let plan = record
            .slice
            .clone()
            .and_then(|slice| serde_json::from_value::<SlicePlanned>(slice).ok());
        let Some(plan) = plan.filter(|_| !record.slice_done.is_empty()) else {
            return String::new();
        };
        let mut lines = vec![plan.summary.trim().to_string(), done_lines(record)];
        let mut files: Vec<String> = Vec::new();
        for (part, task) in &record.tasks {
            if !part.starts_with(SLICE_PART) {
                continue;
            }
            let changed = self
                .task_record(task)
                .and_then(|task| task.result)
                .map(|result| result.changed_files)
                .unwrap_or_default();
            files.extend(changed.into_iter().map(|file| file.path));
        }
        files.sort();
        files.dedup();
        if !files.is_empty() {
            lines.push(format!(
                "Files its tasks made or changed:\n- {}",
                crate::task_report::capped(files).join("\n- ")
            ));
        }
        lines.join("\n\n")
    }
}

/// How each piece of the slice that is over went, a line each.
pub(crate) fn done_lines(record: &CreationRecord) -> String {
    let lines: Vec<String> = record
        .slice_done
        .iter()
        .map(|(part, how)| format!("- {part}: {how}"))
        .collect();
    lines.join("\n")
}

/// What the SliceBuild step says while it runs: "2 of 5 pieces done".
pub(crate) fn left_words(pieces: &[Piece], record: &CreationRecord) -> String {
    let done = pieces
        .iter()
        .filter(|piece| record.slice_done.contains_key(&piece.part))
        .count();
    format!("{done} of {} pieces done", pieces.len())
}

/// What the SliceBuild step says once it is over: "5 pieces", or "5
/// pieces, 2 didn't finish (1 blocked)" when some never ran for want of
/// their input.
pub(crate) fn built_words(pieces: &[Piece], record: &CreationRecord) -> String {
    let outcomes = pieces
        .iter()
        .filter_map(|piece| record.slice_done.get(&piece.part));
    let (mut failed, mut blocked) = (0, 0);
    for how in outcomes {
        if how != DONE && !how.starts_with("made") {
            failed += 1;
        }
        if how.starts_with(BLOCKED) {
            blocked += 1;
        }
    }
    let mut words = match failed {
        0 => format!("{} pieces", pieces.len()),
        failed => format!("{} pieces, {failed} didn't finish", pieces.len()),
    };
    if blocked > 0 {
        words.push_str(&format!(" ({blocked} blocked)"));
    }
    words
}

/// What a media task is told of the part `slot` it fills.
pub(crate) fn fills(slot: &str) -> String {
    format!("\n\nIt fills the item's {slot} part.")
}

#[cfg(test)]
pub(crate) mod tests;

//! Building a project's slice: small, well-defined pieces, fanned out, in
//! waves ([`pieces`], [`step`]).
//!
//! 1. Its items, saved by PolyWright itself as `save_item` saves one: no
//!    model, no cost.
//! 2. Each piece of media, made by the project's own agent for that kind,
//!    with its target item, at cheap quality ([`CHEAP`]): media is never
//!    made as code. They start at once, but for a piece whose item links to
//!    another item the slice makes media for: it waits for that piece
//!    ([`media_depths`]), and is told what it landed, as the code is (a
//!    level's map drawn by its own agent names its tile set's tiles).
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
//! that fails is reported, and the rest go on.
//!
//! What it would cost is worked out before the user is asked
//! ([`cost`]): each piece of media at its agent's model's price per unit,
//! and each coder task at an estimate of the tokens one takes, at Muse
//! Spark's price, both from the backend's catalog.

use std::sync::Arc;

use leviath_core::mime::MimeType;
use polywright_backend::tools::{SliceMedia, SlicePlanned};
use polywright_core::capability::{ModelInfo, ModelRoute};
use polywright_core::creation::{CreationRecord, SLICE_PART};
use polywright_core::item::ItemKey;
use polywright_core::kind::animation::job::{AnimationAsk, Budget};
use polywright_core::kind::{DEFAULT_LAYOUT_FILE, Layout};
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::worker::{CreationStep, StepState};

use crate::designing::Ready;
use crate::live_view::CODER;
use crate::service::Service;
use crate::slice::setup_args;
use crate::slice_landed::Landed;

/// The hint every piece of the slice's media carries: low effort, for the
/// first slice. The media agents read it in their constraints.
pub(crate) const CHEAP: &str = "quality: cheap. This is the project's first working slice: \
    make a low-effort version, the smallest that shows the idea (2-4 frames per animation \
    state, short loops, small sizes, one take). Never make media as code or text.";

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

/// What a piece of the slice does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Work {
    /// Save its items.
    Items,
    /// Make all of its code, and wire it up.
    Code,
    /// Make its media piece at this place in the plan.
    Media(usize),
    /// Make one of the files of the media piece at this place in the plan:
    /// the first number of the second, from one, for an agent that makes
    /// one picture a run ([`fanned`]).
    MediaPiece(usize, u32, u32),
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
    /// The wave it runs in: every piece of a wave waits for the waves
    /// before it.
    pub(crate) wave: usize,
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

/// The pieces of building `plan`, with a smoke run when `smoke`. A media
/// piece waits for the media of the slice's items its item links to
/// ([`media_depths`]): a level's map drawn by its own agent, after the
/// tile set it is drawn from.
pub(crate) fn pieces(plan: &SlicePlanned, smoke: bool) -> Vec<Piece> {
    let piece = |part: String, wave: usize, work: Work| Piece { part, wave, work };
    let mut pieces = Vec::new();
    if !plan.items.is_empty() {
        pieces.push(piece(ITEMS_PIECE.to_string(), 0, Work::Items));
    }
    let depths = media_depths(plan);
    for (at, depth) in depths.iter().enumerate() {
        let part = format!("{SLICE_PART}media_{at}");
        pieces.push(piece(part, 1 + depth, Work::Media(at)));
    }
    // The code loads what the media agents landed, so it waits for them.
    let after = 2 + depths.into_iter().max().unwrap_or_default();
    let code = !plan.code.is_empty();
    if code {
        pieces.push(piece(format!("{SLICE_PART}code"), after, Work::Code));
    }
    if !code && !plan.wire.trim().is_empty() {
        pieces.push(piece(format!("{SLICE_PART}wire"), after, Work::Wire));
    }
    if !code && smoke {
        pieces.push(piece(format!("{SLICE_PART}smoke"), after + 1, Work::Smoke));
    }
    pieces
}

/// `pieces` with each media piece that `fan` says makes its files one a
/// run (a count of them) as that many pieces, one a file, in its wave:
/// `slice_media_3_1` to `slice_media_3_6` for six tiles drawn one at a time.
pub(crate) fn fanned(pieces: Vec<Piece>, fan: &dyn Fn(usize) -> Option<u32>) -> Vec<Piece> {
    let mut out = Vec::new();
    for piece in pieces {
        let Work::Media(at) = piece.work else {
            out.push(piece);
            continue;
        };
        let Some(count) = fan(at) else {
            out.push(piece);
            continue;
        };
        out.extend((1..=count).map(|index| Piece {
            part: format!("{}_{index}", piece.part),
            wave: piece.wave,
            work: Work::MediaPiece(at, index, count),
        }));
    }
    out
}

/// Whether the agent's `graph` makes one picture a run: one stage writes
/// pictures, declaring at most one, nothing comes after it, and no stage
/// fans out. Such an agent asked for six tiles makes one.
pub(crate) fn draws_one_picture(graph: &serde_json::Value) -> bool {
    let registry = leviath_core::mime::MimeRegistry::builtin();
    let needs = crate::repair::stage_needs(graph, &registry);
    let pictures = |pattern: &String| pattern.starts_with("image/");
    let drawing: Vec<&str> = needs
        .iter()
        .filter(|need| need.writes.iter().any(pictures))
        .map(|need| need.stage.as_str())
        .collect();
    let [stage] = drawing.as_slice() else {
        return false;
    };
    let stages = graph["stages"].as_array().into_iter().flatten();
    let mut fans = false;
    let mut declared = 0;
    for each in stages {
        fans |= each["mode"].get("fan_out").is_some();
        if each["name"] == *stage {
            let artifacts = each["output"]["artifacts"].as_array().into_iter().flatten();
            declared = artifacts
                .filter(|artifact| {
                    artifact["mime_type"]
                        .as_str()
                        .is_some_and(|m| m.starts_with("image/"))
                })
                .count();
        }
    }
    let edges = graph["edges"].as_array().into_iter().flatten();
    let onward = edges.into_iter().any(|edge| edge["from"] == *stage);
    !fans && !onward && declared <= 1
}

/// What one run of a media piece made one file a run is told: which of
/// the `count` files it makes.
pub(crate) fn one_of(slot: &str, index: u32, count: u32) -> String {
    format!(
        "\n\nIt fills the item's {slot} part, which keeps one file per piece. This run makes \
         piece {index} of {count}, and only it: one file on its own (when the pieces are named \
         above, the one named {index}th), never one picture of them all."
    )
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

/// What a line of [`LAID_OUT`] says of a layout beyond its path, when it
/// says something ([`crate::layouts`]): its tile set or its planned size.
pub(crate) const LAYOUT_SAID: &str = " It is ";

/// What the slice's code task is held to when a layout it writes is drawn
/// from a tile set or planned at a size.
pub(crate) const LAYOUT_HELD: &str = "Each layout listed names only the tiles its tile set \
    has, exactly as listed (or by their places from 0), and is the size listed";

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
             listed path: a grid such as a tile map with every cell written (an empty one as \
             `null`), never only its size"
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

/// What building the slice does next, by `record`: the first wave with a
/// piece not over starts its pieces not yet started, or waits. A piece
/// `held` is not started yet, such as media whose agent is still being
/// designed.
pub(crate) fn step(
    pieces: &[Piece],
    record: &CreationRecord,
    held: &dyn Fn(&Piece) -> bool,
) -> Step {
    let open: Vec<&Piece> = pieces
        .iter()
        .filter(|piece| !record.slice_done.contains_key(&piece.part))
        .collect();
    let Some(wave) = open.iter().map(|piece| piece.wave).min() else {
        return Step::Done;
    };
    let start: Vec<Piece> = open
        .into_iter()
        .filter(|piece| piece.wave == wave && record.task(&piece.part).is_none() && !held(piece))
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

/// What `coders` coder tasks and `media` (each with its agent's model)
/// would cost at `models`' prices.
pub(crate) fn cost(
    coders: usize,
    media: &[(&SliceMedia, Option<ModelRoute>)],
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
    for (piece, route) in media {
        let model = route.as_ref().and_then(|route| {
            models
                .iter()
                .find(|model| model.provider == route.provider && model.model == route.model)
        });
        let unit = model
            .and_then(|model| model.pricing.as_ref())
            .and_then(|price| price.unit.as_ref())
            .and_then(|unit| dollars(&unit.usd));
        match unit {
            Some(usd) => cost.dollars += usd * f64::from(piece.units.max(1)),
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
        let media: Vec<(&SliceMedia, Option<ModelRoute>)> = plan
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
                (piece, route)
            })
            .collect();
        cost(coders, &media, &models).words()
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
                if made || filled || slot.animation.is_some() || slot.accepts.iter().any(media) {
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
                let grid =
                    crate::data_parts::is_json(&slot.accepts) && crate::data_parts::is_grid(slot);
                let words = held
                    .as_ref()
                    .filter(|_| grid)
                    .map(|item| self.layout_words(item))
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
        let pieces = fanned(pieces, &|at| self.fan_count(&plan.media[at]));
        let held = |piece: &Piece| match piece.work {
            Work::Media(at) | Work::MediaPiece(at, _, _) => {
                self.agent_starting(&plan.media[at].agent)
            }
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
    /// are saved at once, and a piece that cannot start is over.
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
                self.start_coder((&piece.part, true), "Slice: code", brief, plan)
            }
            Work::Media(at) => self.start_media(&piece.part, (plan, at), None, record),
            Work::MediaPiece(at, index, count) => {
                self.start_media(&piece.part, (plan, at), Some((index, count)), record)
            }
            Work::Wire => {
                let task = format!(
                    "Wire the project's slice together: {}\n\nWhat the slice made:\n{}",
                    plan.wire.trim(),
                    done_lines(record)
                );
                let part = (piece.part.as_str(), false);
                self.start_coder(part, "Slice: wire it up", (task, Vec::new()), plan)
            }
            Work::Smoke => {
                let task = format!("{SMOKE_TASK}\n\n{}", commands.join("\n"));
                let part = (piece.part.as_str(), false);
                self.start_coder(part, "Slice: smoke run", (task, Vec::new()), plan)
            }
        };
        let Err(outcome) = started else {
            return false;
        };
        let part = piece.part.clone();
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

    /// Start a coder task of the slice, as `part`, held to `acceptance`;
    /// the slice's code task (`code`) also adds the live view client that
    /// waits for it. Err says why it could not start.
    fn start_coder(
        self: &Arc<Self>,
        (part, code): (&str, bool),
        title: &str,
        (task, acceptance): (String, Vec<String>),
        plan: &SlicePlanned,
    ) -> Result<(), String> {
        let definition = self.catalog.specialist(CODER).cloned();
        let definition =
            definition.ok_or_else(|| "couldn't start: there is no coder".to_string())?;
        let mut args = setup_args(CODER, title, task);
        args.constraints.push(SLICE_SCOPE.to_string());
        args.acceptance = acceptance;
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

    /// Start the agent that makes the media piece at `at` of `plan`,
    /// cheaply, on its item, as `part`: all of it, or the one file of it
    /// `one` names (its place, of how many). It is told what landed for the
    /// pieces it waited for, by `record` ([`Self::tell_linked`]). Err says
    /// why it could not start.
    fn start_media(
        self: &Arc<Self>,
        part: &str,
        (plan, at): (&SlicePlanned, usize),
        one: Option<(u32, u32)>,
        record: &CreationRecord,
    ) -> Result<(), String> {
        let media = &plan.media[at];
        let agent = self
            .project_specialist(&media.agent)
            .ok_or_else(|| self.no_agent(&media.agent))?;
        // No model makes what it needs: its agent would only say so.
        if let Some(why) = self.media_unmade(media) {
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
            false => args.constraints.push(CHEAP.to_string()),
        }
        // An animated part is planned at the same cheap budget the hint
        // asks for, so the frames planned are the frames drawn; and for
        // the states the plan lists for its item, when it lists some.
        args.animation = Some(AnimationAsk {
            budget: Budget::Cheap,
            states: self.asked_states(media),
            ..AnimationAsk::default()
        });
        args.target = Some(media.item.clone());
        args.slot = Some(media.slot.trim().to_string()).filter(|slot| !slot.is_empty());
        self.tell_linked(&mut args, (plan, at), record);
        if let (Some(slot), Some((index, count))) = (args.slot.clone(), one) {
            args.task.push_str(&one_of(&slot, index, count));
            args.acceptance.push(format!(
                "One file in the item's {slot} part: piece {index} of {count}"
            ));
        } else if let Some(slot) = args.slot.clone() {
            args.count = self.piece_count(media, &slot);
            args.task.push_str(&fills(&slot, args.count));
            if let Some(count) = args.count {
                args.acceptance
                    .push(format!("{count} separate files in the item's {slot} part"));
            }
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
        let grid = self.kinds().ok().is_some_and(|(catalog, _)| {
            let (kind, _) = media.item.split_once('/').unwrap_or_default();
            catalog.slot(kind, slot).is_some_and(|part| {
                crate::data_parts::is_json(&part.accepts) && crate::data_parts::is_grid(part)
            })
        });
        let item = ItemKey::parse(&media.item)
            .ok()
            .and_then(|key| self.store.load_item(&key).ok().flatten());
        let words = item
            .filter(|_| grid)
            .map(|item| self.layout_words(&item))
            .unwrap_or_default();
        if !words.is_empty() {
            args.task
                .push_str(&format!("\n\nThe item's {slot} part:{words}"));
            args.acceptance.push(LAYOUT_HELD.to_string());
        }
    }

    /// How many files `media` makes for the item's `slot`: its units, when
    /// the slot keeps many pictures, one per piece (six tiles are six
    /// files); `None` for one file, for an animation's frames, a sound's
    /// seconds, and a slot the item's kind doesn't have.
    pub(crate) fn piece_count(&self, media: &SliceMedia, slot: &str) -> Option<u32> {
        let (catalog, _) = self.kinds().ok()?;
        let (kind, _) = media.item.split_once('/')?;
        let part = catalog.slot(kind, slot)?;
        let pictures = part.accepts.iter().any(|mime| mime.starts_with("image/"));
        let pieces = part.many && pictures && part.animation.is_none();
        (pieces && media.units > 1).then_some(media.units)
    }

    /// The states of the animated part `media` fills (its slot, or its
    /// kind's first animated part when it names none) that the plan lists
    /// for it ([`SliceMedia::states`]): a frog's idle and hop of a character
    /// kind whose beetles walk. Only states its kind declares are kept: a
    /// name it doesn't is left out, never drawn. Empty, for every state,
    /// when it lists none or the part isn't animated.
    ///
    /// The plan says them outright, never read from its words: live run 7's
    /// "hit feedback done in code" asked for the hit it was ruling out.
    pub(crate) fn asked_states(&self, media: &SliceMedia) -> Vec<String> {
        let (Ok((catalog, _)), Some((kind, _))) = (self.kinds(), media.item.split_once('/')) else {
            return Vec::new();
        };
        let slot = media.slot.trim();
        let parts = catalog
            .get(kind)
            .map(|def| def.parts.clone())
            .unwrap_or_default();
        let Some(spec) = parts
            .iter()
            .filter(|part| slot.is_empty() || part.name == slot)
            .find_map(|part| part.animation.as_ref())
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

    /// How many runs `media` takes, one a file, when its agent makes one
    /// picture a run ([`draws_one_picture`]) and it asks for more
    /// ([`Self::piece_count`]); `None` when one run makes them all, as one
    /// does whose design the pieces' graph is built from
    /// ([`crate::pieces::draws_pieces`]): it draws them a file a piece.
    pub(crate) fn fan_count(&self, media: &SliceMedia) -> Option<u32> {
        let count = self.piece_count(media, media.slot.trim())?;
        let agent = self.project_specialist(&media.agent)?;
        let one = draws_one_picture(&agent.graph) && !crate::pieces::draws_pieces(&agent.graph);
        one.then_some(count)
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

/// What the SliceBuild step says once it is over: "5 pieces".
pub(crate) fn built_words(pieces: &[Piece], record: &CreationRecord) -> String {
    let failed = pieces
        .iter()
        .filter(|piece| {
            record
                .slice_done
                .get(&piece.part)
                .is_some_and(|how| how != DONE && !how.starts_with("made"))
        })
        .count();
    match failed {
        0 => format!("{} pieces", pieces.len()),
        failed => format!("{} pieces, {failed} didn't finish", pieces.len()),
    }
}

/// What a media task is told of the part `slot` it fills: and, when it
/// keeps many, the `count` of files to make.
pub(crate) fn fills(slot: &str, count: Option<u32>) -> String {
    match count {
        None => format!("\n\nIt fills the item's {slot} part."),
        Some(count) => format!(
            "\n\nIt fills the item's {slot} part, which keeps one file per piece: make {count} \
             files, each one piece on its own, never one picture of them all."
        ),
    }
}

#[cfg(test)]
pub(crate) mod tests;

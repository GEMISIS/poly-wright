//! Building a project's slice: small, well-defined pieces, fanned out, in
//! waves ([`pieces`], [`step`]).
//!
//! 1. Its items, saved by PolyWright itself as `save_item` saves one: no
//!    model, no cost.
//! 2. At once: each piece of code or files (a coder task each), and each
//!    piece of media, made by the project's own agent for that kind, with
//!    its target item, at cheap quality ([`CHEAP`]): media is never made as
//!    code.
//! 3. The wiring that joins them up (a coder task), once they are all in.
//! 4. A smoke run of the project's build, run and test commands, from its
//!    map, and the slice's own checks (a coder task that runs each once and
//!    fixes only what stops it running).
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

use polywright_backend::tools::{SliceMedia, SlicePlanned};
use polywright_core::capability::{ModelInfo, ModelRoute};
use polywright_core::creation::{CreationRecord, SLICE_PART};
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::worker::{CreationStep, StepState};

use crate::designing::Ready;
use crate::live_view::CODER;
use crate::service::Service;
use crate::slice::setup_args;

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

/// The tokens a coder task of the slice is estimated to read and write.
pub(crate) const CODER_TOKENS: (f64, f64) = (400_000.0, 40_000.0);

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
    /// Make its code piece at this place in the plan.
    Code(usize),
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
    /// The wave it runs in: every piece of a wave waits for the waves
    /// before it.
    pub(crate) wave: u8,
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

/// The pieces of building `plan`, with a smoke run when `smoke`.
pub(crate) fn pieces(plan: &SlicePlanned, smoke: bool) -> Vec<Piece> {
    let piece = |part: String, wave: u8, work: Work| Piece { part, wave, work };
    let mut pieces = Vec::new();
    if !plan.items.is_empty() {
        pieces.push(piece(ITEMS_PIECE.to_string(), 0, Work::Items));
    }
    for at in 0..plan.code.len() {
        pieces.push(piece(format!("{SLICE_PART}code_{at}"), 1, Work::Code(at)));
    }
    for at in 0..plan.media.len() {
        pieces.push(piece(format!("{SLICE_PART}media_{at}"), 1, Work::Media(at)));
    }
    if !plan.wire.trim().is_empty() {
        pieces.push(piece(format!("{SLICE_PART}wire"), 2, Work::Wire));
    }
    if smoke {
        pieces.push(piece(format!("{SLICE_PART}smoke"), 3, Work::Smoke));
    }
    pieces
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

impl Service {
    /// What building `plan` would cost, in words.
    pub(crate) fn slice_cost(&self, plan: &SlicePlanned) -> String {
        let models = self
            .snapshot()
            .map(|(models, _, _)| models)
            .unwrap_or_default();
        let smoke = !self.smoke_commands(plan).is_empty();
        let coders =
            plan.code.len() + usize::from(!plan.wire.trim().is_empty()) + usize::from(smoke);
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
                    let stage = polywright_core::specialist::stage_models(&agent.graph)
                        .into_iter()
                        .find(|stage| stage.stage == writer.stage)?;
                    let model = stage.models.first()?;
                    let (provider, model) = model.split_once('/')?;
                    Some(ModelRoute {
                        provider: provider.to_string(),
                        model: model.to_string(),
                    })
                });
                (piece, route)
            })
            .collect();
        cost(coders, &media, &models).words()
    }

    /// The smoke run's commands for `plan`.
    pub(crate) fn smoke_commands(&self, plan: &SlicePlanned) -> Vec<String> {
        let map: Vec<(String, String)> = self
            .project_map()
            .workflows
            .into_iter()
            .map(|workflow| (workflow.stage, workflow.command))
            .collect();
        smoke_commands(&map, &plan.checks)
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
            Work::Code(at) => {
                let code = &plan.code[at];
                let mut task = code.what.trim().to_string();
                if !code.files.is_empty() {
                    task.push_str(&format!(
                        "\n\nThe files it makes: {}.",
                        code.files.join(", ")
                    ));
                }
                self.start_coder(&piece.part, "Slice: code", task, plan)
            }
            Work::Media(at) => self.start_media(&piece.part, &plan.media[at]),
            Work::Wire => {
                let task = format!(
                    "Wire the project's slice together: {}\n\nWhat the slice made:\n{}",
                    plan.wire.trim(),
                    done_lines(record)
                );
                self.start_coder(&piece.part, "Slice: wire it up", task, plan)
            }
            Work::Smoke => {
                let task = format!("{SMOKE_TASK}\n\n{}", commands.join("\n"));
                self.start_coder(&piece.part, "Slice: smoke run", task, plan)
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
        for item in &plan.items {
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

    /// Start a coder task of the slice, as `part`. Err says why it could
    /// not start.
    fn start_coder(
        self: &Arc<Self>,
        part: &str,
        title: &str,
        task: String,
        plan: &SlicePlanned,
    ) -> Result<(), String> {
        let definition = self.catalog.specialist(CODER).cloned();
        let definition =
            definition.ok_or_else(|| "couldn't start: there is no coder".to_string())?;
        let mut args = setup_args(CODER, title, task);
        args.constraints.push(SLICE_SCOPE.to_string());
        let request = vec![("request".to_string(), plan.summary.clone())];
        self.launch_part(part, args, definition, request)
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

    /// Start the agent that makes `media`, cheaply, on its item, as
    /// `part`. Err says why it could not start.
    fn start_media(self: &Arc<Self>, part: &str, media: &SliceMedia) -> Result<(), String> {
        let agent = self
            .project_specialist(&media.agent)
            .ok_or_else(|| self.no_agent(&media.agent))?;
        let definition = match self
            .ready(&agent)
            .map_err(|why| format!("couldn't start: {why}"))?
        {
            Ready::Run(definition) => *definition,
            Ready::Hold(_) => {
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
        args.constraints.push(CHEAP.to_string());
        args.target = Some(media.item.clone());
        if !media.slot.trim().is_empty() {
            args.task.push_str(&format!(
                "\n\nIt fills the item's {} part.",
                media.slot.trim()
            ));
        }
        self.launch_part(part, args, definition, Vec::new())
            .map(drop)
            .map_err(|why| format!("couldn't start: {why}"))
    }

    /// The slice's piece `part` ended as `task`: mark it over, with how it
    /// went.
    pub(crate) fn piece_ended(&self, part: &str, task: &TaskRecord) {
        let words = match task.status {
            TaskStatus::Succeeded => DONE.to_string(),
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
                files.join("\n- ")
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

#[cfg(test)]
mod tests;

//! The visual check: every built panel is drawn headless and looked at
//! before it is accepted.
//!
//! Once a panel passes its smoke test ([`crate::panel_smoke`]), it is drawn
//! by the window's own renderer, off screen, in a window of [`SHOT_SIZE`],
//! whole: as tall as the page scrolls, up to [`MAX_SHOT_HEIGHT`], so the
//! look sees what is below the window's fold too (a live run's sprite
//! editor sat below an 800-point picture, and its look never saw the
//! sprite). It is drawn in the two states the smoke test left it in: with
//! the project's items and the first picked, and with none
//! ([`PanelCamera`]). The picture with items is
//! kept as the panel's preview ([`PREVIEWS_DIR`]). Both go to Muse, with
//! the panel's brief and a usability rubric ([`RUBRIC`]): layout and
//! hierarchy, the primary action visible without scrolling, nothing
//! stretched, clipped or overlapping, guidance when empty, clear labels,
//! and the native editor the brief asks for.
//!
//! The look is part of the builder's own check, never something that may
//! or may not arrive in time: the check asks for it through the look desk
//! ([`crate::look_desk`]) and waits for its verdict, within a time budget,
//! before it calls the panel clean, and every submission is judged by that
//! check before Leviath records it. A panel whose look needs work is
//! therefore fixed by its own builder, in the same turn, before it is
//! accepted; each panel is critiqued once, so a repair costs one more
//! check. A panel accepted after that is drawn again for its preview only
//! ([`Service::preview_panel`]). The look runs off the builder's polling
//! thread, so a slow model never holds up the other panels.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use leviath_core::mime::{Blob, MimeRegistry, Part};
use pipeui_core::compile::Compiled;
use pipeui_core::engine::Update;
use polywright_backend::{BlobSource, CancelToken, Reasoner, TurnItem, TurnRequest};
use polywright_core::panel::{PanelFile, PanelStorage};
use serde::Deserialize;
use serde_json::json;

use crate::look_desk::{self, Judged, LookRequest, LookVerdict};
use crate::panel_check::BRIEFS_DIR;
use crate::panel_smoke::Smoke;
use crate::panels::{PanelAt, checked};
use crate::pipeline::LandingAssets;
use crate::service::{BusyGuard, Service};

/// Draws a panel headless, for its visual check and its preview.
pub trait PanelCamera: Send + Sync {
    /// The panel `compiled`, after `updates` (what its engine presented),
    /// laid out in a window of `size` (width and height in points) and
    /// drawn whole, `size`'s width and as tall as its page scrolls (never
    /// less than `size`'s height, nor more than [`MAX_SHOT_HEIGHT`]), as
    /// PNG bytes, or why it could not be; the pictures it shows (an
    /// image's or a raster's file) read through `files`, by project path.
    fn shoot(
        &self,
        compiled: &Compiled,
        updates: &[Update],
        size: [u32; 2],
        files: &ProjectFiles,
    ) -> Result<Vec<u8>, String>;
}

/// Reads a project file by its project path, for the pictures a panel
/// shows; `None` when there is none.
pub type ProjectFiles = dyn Fn(&str) -> Option<Arc<[u8]>> + Send + Sync;

/// The most tokens Muse may spend on a critique, its reasoning included:
/// it reasons over two screenshots at length before it answers, and a
/// budget it spends thinking leaves no answer.
pub(crate) const LOOK_TOKENS: u32 = 8_000;

/// The window a panel is laid out in: a laptop's workspace.
pub const SHOT_SIZE: [u32; 2] = [1200, 800];

/// The tallest a panel is drawn: four windows of its page.
pub const MAX_SHOT_HEIGHT: u32 = 3_200;

/// Where each panel's preview is kept, in the project: `<id>.png` with
/// items, `<id>-empty.png` without.
pub(crate) const PREVIEWS_DIR: &str = ".polywright/local/panel-previews";

/// What a verdict says when the panel didn't compile, so can't be drawn.
pub(crate) const UNCOMPILED: &str = "it didn't compile, so it couldn't be drawn";

/// What a verdict says when there is no camera to draw with.
pub(crate) const NO_CAMERA: &str = "PolyWright has no camera to draw it with";

/// What Muse is told to look for.
pub(crate) const RUBRIC: &str = "You review a screenshot of one panel of a desktop app in a \
1200x800-point window, drawn whole: 1200 points wide and as tall as the panel scrolls, so its \
top 800 points are what the window shows without scrolling, and the rest is what scrolling \
shows. First with the project's items and the first one picked, then with no items. Judge it \
against its brief and this rubric, as a demanding product designer:
1. Layout and hierarchy: one clear heading and toolbar row at the top; sections grouped in \
cards; a list beside its detail in a split; nothing important buried.
2. The primary action is visible without scrolling (in the top 800 points), and looks \
primary.
3. Nothing is stretched to fill the window (a badge or a row as tall as the panel), clipped, \
cut off or overlapping.
4. With no items, the panel says what to do first, and that action is there.
5. Labels and status read clearly, in the project's words; no status is stuck on a static \
placeholder.
6. Where the brief asks for an editor (pixel art, a tile map, a timeline), the panel uses that \
editor, not a table or a form of numbers.
Answer with one JSON object and nothing else: {\"verdict\": \"good\" or \"repair\", \
\"problems\": [each problem in a sentence, with what to change], \"summary\": one sentence}. \
Each problem names the element it is about by its id, in backticks, from the list of elements \
you are given (or says \"the whole panel\"), and says which prop to change and to what: \
\"`status` is as tall as the panel: put it in the toolbar row, not as a split pane\". \
Say repair only for problems a user would notice; say good otherwise.";

/// The most elements the look is told of.
const OUTLINE_CAP: usize = 80;

/// The elements under `ui` that have an id, as `id (kind)`, in order and
/// comma-separated, for a critique to name the element it is about.
pub(crate) fn outline(ui: &serde_json::Value) -> String {
    fn walk(element: &serde_json::Value, found: &mut Vec<String>) {
        let id = element.get("id").and_then(serde_json::Value::as_str);
        let kind = element.get("kind").and_then(serde_json::Value::as_str);
        if let (Some(id), Some(kind)) = (id, kind) {
            found.push(format!("{id} ({kind})"));
        }
        let children = element
            .get("children")
            .and_then(serde_json::Value::as_array);
        children
            .into_iter()
            .flatten()
            .for_each(|child| walk(child, found));
    }
    let mut found = Vec::new();
    walk(ui, &mut found);
    found.truncate(OUTLINE_CAP);
    found.join(", ")
}

/// Muse's answer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub(crate) struct Critique {
    /// `good` or `repair`.
    #[serde(default)]
    pub(crate) verdict: String,
    /// What to change.
    #[serde(default)]
    pub(crate) problems: Vec<String>,
    /// In a sentence.
    #[serde(default)]
    pub(crate) summary: String,
}

impl Critique {
    /// Whether it asks for a repair.
    pub(crate) fn repair(&self) -> bool {
        self.verdict.trim().eq_ignore_ascii_case("repair")
    }

    /// It as the verdict on the panel file `hash`.
    fn verdict(self, hash: &str) -> LookVerdict {
        LookVerdict {
            hash: hash.to_string(),
            judged: match self.repair() {
                true => Judged::Repair,
                false => Judged::Good,
            },
            problems: self.problems,
            summary: self.summary,
        }
    }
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
    /// The builder's workspace.
    work: PathBuf,
    /// The panel.
    panel: PanelFile,
    /// What its smoke test left it showing.
    smoke: Smoke,
    /// The hash of the panel file to judge, when its check asked for a
    /// verdict; `None` draws it for its preview only.
    judge: Option<String>,
    /// How long asking Muse may take.
    budget: Duration,
}

impl Service {
    /// Answer the looks the builder's checks asked for in the workspace at
    /// `work`, where panels are kept in `storage`: each on a thread of its
    /// own, once, as `looking` (each request's id and hash) records. The
    /// verdict goes back through the desk.
    pub(crate) fn answer_looks(
        &self,
        work: &Path,
        storage: PanelStorage,
        looking: &mut BTreeSet<String>,
    ) {
        for (id, request) in look_desk::requests(work) {
            if looking.insert(format!("{id} {}", request.hash)) {
                self.judge_panel(work, storage, &id, &request);
            }
        }
    }

    /// Judge the panel `id` a check asked about with `request`: draw it as
    /// its smoke test leaves it and ask Muse, on a thread of its own. Said
    /// at once when there is no camera, or it can't be used.
    fn judge_panel(&self, work: &Path, storage: PanelStorage, id: &str, request: &LookRequest) {
        let hash = &request.hash;
        let Some(camera) = self.camera.clone() else {
            return look_desk::write_verdict(work, id, &LookVerdict::unjudged(hash, NO_CAMERA));
        };
        let content = json!({"id": id, "title": request.title, "description": request.description});
        let root = &self.project.root;
        let landing = |id: &str| LandingAssets::new(work, root, storage, id, None);
        let at = PanelAt::own(work, storage);
        let used =
            checked(&self.validate_panel, &content.to_string(), at, landing).and_then(|panel| {
                let smoke = self.smoke_fit(&panel, &landing(&panel.id), work)?;
                Ok((panel, smoke))
            });
        match used {
            Ok((panel, smoke)) => self.look(camera, work, panel, smoke, Some(hash.clone())),
            Err((_, why)) => {
                let why = format!("it couldn't be used: {why}");
                look_desk::write_verdict(work, id, &LookVerdict::unjudged(hash, &why));
            }
        }
    }

    /// Draw `panel`, accepted from the workspace at `work`, for its
    /// preview, on a thread of its own, as its smoke test left it. Nothing
    /// is done without a camera.
    pub(crate) fn preview_panel(&self, work: &Path, panel: &PanelFile, smoke: Smoke) {
        if let Some(camera) = self.camera.clone() {
            self.look(camera, work, panel.clone(), smoke, None);
        }
    }

    /// Look at `panel` with `camera` on a thread of its own: draw it, keep
    /// its preview, and when `judge` names its file's hash, leave Muse's
    /// verdict on it.
    fn look(
        &self,
        camera: Arc<dyn PanelCamera>,
        work: &Path,
        panel: PanelFile,
        smoke: Smoke,
        judge: Option<String>,
    ) {
        let model = self.user_settings().model;
        let budget = Duration::from_millis(self.look_budget_ms.load(Ordering::SeqCst));
        let look = Look {
            camera,
            reasoner: Arc::clone(&self.reasoner),
            inputs: self.model_inputs(&model),
            model,
            root: self.project.root.clone(),
            work: work.to_path_buf(),
            panel,
            smoke,
            judge,
            budget,
        };
        self.busy.fetch_add(1, Ordering::SeqCst);
        let guard = BusyGuard(Arc::clone(&self.busy));
        let runtime = self.runtime.clone();
        self.runtime.spawn_blocking(move || {
            let _guard = guard;
            look.run(&runtime);
        });
    }
}

impl Look {
    /// Draw, keep, and when judging, ask and leave the verdict: one that
    /// can't be had is left as unjudged, so the check never waits on it.
    fn run(self, runtime: &tokio::runtime::Handle) {
        let drawn = self.draw();
        let Some(hash) = &self.judge else {
            return;
        };
        let judged =
            drawn.and_then(|(populated, empty)| self.judge(runtime, hash, &populated, &empty));
        let verdict = judged.unwrap_or_else(|why| LookVerdict::unjudged(hash, &why));
        look_desk::write_verdict(&self.work, &self.panel.id, &verdict);
    }

    /// Draw the panel with items and empty, and keep both as its preview:
    /// the two shots, or why it couldn't be drawn.
    fn draw(&self) -> Result<(Vec<u8>, Vec<u8>), String> {
        let id = self.panel.id.clone();
        let Some(compiled) = self.smoke.compiled.as_ref() else {
            return Err(UNCOMPILED.to_string());
        };
        let read = crate::panel_smoke::reader(Some(self.work.clone()), self.root.clone());
        let shoot = |updates: &[Update]| {
            self.camera
                .shoot(compiled, updates, SHOT_SIZE, read.as_ref())
        };
        let shots = shoot(&self.smoke.populated)
            .and_then(|populated| Ok((populated, shoot(&self.smoke.empty)?)));
        let (populated, empty) = shots.map_err(|error| {
            tracing::warn!(panel = %id, %error, "a built panel could not be drawn");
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
        let id = &self.panel.id;
        let asked = runtime.block_on(tokio::time::timeout(
            self.budget,
            self.ask(populated, empty),
        ));
        let critique = match asked {
            Ok(Some(critique)) => critique,
            Ok(None) => {
                tracing::info!(panel = %id, "a built panel's look could not be judged");
                return Err("Muse didn't judge it".to_string());
            }
            Err(_) => {
                tracing::info!(panel = %id, "a built panel's look wasn't judged in time");
                return Err("Muse didn't judge it in time".to_string());
            }
        };
        match critique.repair() {
            true => tracing::info!(panel = %id, "a built panel's look needs a repair"),
            false => tracing::info!(panel = %id, "a built panel looks right"),
        }
        Ok(critique.verdict(hash))
    }

    /// Muse's critique of the shots `populated` and `empty`, against the
    /// panel's brief; `None` when it can't be had.
    async fn ask(&self, populated: &[u8], empty: &[u8]) -> Option<Critique> {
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
        let brief =
            std::fs::read_to_string(self.work.join(format!("{BRIEFS_DIR}/{}.md", self.panel.id)));
        let text = format!(
            "The panel {} ({}): {}\n\nIts brief:\n{}\n\nIts elements, by id: {}\n\nThe \
             screenshots: with items, then empty.",
            self.panel.title,
            self.panel.id,
            self.panel.description,
            brief.unwrap_or_default().trim(),
            outline(&self.panel.doc["ui"])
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
        let outcome = self.reasoner.turn(request, sink).await.ok()?;
        let reply: String = outcome
            .items
            .iter()
            .filter_map(|item| match item {
                TurnItem::Agent { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        critique_of(&reply)
    }
}

#[cfg(test)]
mod tests;

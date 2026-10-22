//! The visual check: every built panel is drawn headless and looked at
//! before the user sees it.
//!
//! Once a panel passes its smoke test ([`crate::panel_smoke`]), it is drawn
//! by the window's own renderer, off screen, at [`SHOT_SIZE`], in the two
//! states the smoke test left it in: with the project's items and the
//! first picked, and with none ([`PanelCamera`]). The picture with items is
//! kept as the panel's preview ([`PREVIEWS_DIR`]). Both go to Muse, with
//! the panel's brief and a usability rubric ([`RUBRIC`]): layout and
//! hierarchy, the primary action visible without scrolling, nothing
//! stretched, clipped or overlapping, guidance when empty, clear labels,
//! and the native editor the brief asks for.
//!
//! A panel Muse says needs work is never held back: it lands as built. Its
//! critique goes to the builder's check stage through the task's workspace
//! ([`VISUAL_DIR`]), which sends it to the run's one repair round, tagged
//! [`VISUAL_TAG`]; a panel built again in that round is drawn for its
//! preview, never critiqued again, and one that wasn't rebuilt keeps its
//! first build. The look runs off the builder's polling thread, so a slow
//! model never holds up the other panels.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use leviath_core::mime::{Blob, MimeRegistry, Part};
use pipeui_core::compile::Compiled;
use pipeui_core::engine::Update;
use polywright_backend::{BlobSource, CancelToken, Reasoner, TurnItem, TurnRequest};
use polywright_core::panel::PanelFile;
use serde::Deserialize;

use crate::panel_check::BRIEFS_DIR;
use crate::panel_smoke::Smoke;
use crate::service::{BusyGuard, Service};
use crate::verdict::CHECK_DIR;

/// Draws a panel headless, for its visual check and its preview.
pub trait PanelCamera: Send + Sync {
    /// The panel `compiled`, after `updates` (what its engine presented),
    /// drawn at `size` (width and height in points) as PNG bytes, or why it
    /// could not be; the pictures it shows (an image's or a raster's file)
    /// read through `files`, by project path.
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

/// The size a panel is drawn at: a laptop's workspace.
pub const SHOT_SIZE: [u32; 2] = [1200, 800];

/// Where each panel's preview is kept, in the project: `<id>.png` with
/// items, `<id>-empty.png` without.
pub(crate) const PREVIEWS_DIR: &str = ".polywright/local/panel-previews";

/// Where, in a panel builder's workspace, PolyWright leaves each critique
/// that asks for a repair, as `<id>.md`, beside [`VISUAL_LIST`].
pub(crate) const VISUAL_DIR: &str = ".polywright/local/panel-check/visual";

/// The list of panels whose look needs a repair, in [`CHECK_DIR`].
pub(crate) const VISUAL_LIST: &str = "visual.md";

/// What starts the check stage's line for a panel sent back for its look:
/// one not built again keeps its first build.
pub(crate) const VISUAL_TAG: &str = "visual:";

/// What starts [`VISUAL_LIST`]'s line for a panel whose screenshot is still
/// being looked at: the check stage reads the list again before it ends.
pub(crate) const PENDING_TAG: &str = "pending:";

/// Held while [`VISUAL_LIST`] is changed: looks run side by side.
static LIST: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// What Muse is told to look for.
pub(crate) const RUBRIC: &str = "You review a screenshot of one panel of a desktop app, drawn \
at 1200x800 points: first with the project's items and the first one picked, then with no \
items. Judge it against its brief and this rubric, as a demanding product designer:
1. Layout and hierarchy: one clear heading and toolbar row at the top; sections grouped in \
cards; a list beside its detail in a split; nothing important buried.
2. The primary action is visible without scrolling, and looks primary.
3. Nothing is stretched to fill the window (a badge or a row as tall as the panel), clipped, \
cut off or overlapping.
4. With no items, the panel says what to do first, and that action is there.
5. Labels and status read clearly, in the project's words; no status is stuck on a static \
placeholder.
6. Where the brief asks for an editor (pixel art, a tile map, a timeline), the panel uses that \
editor, not a table or a form of numbers.
Answer with one JSON object and nothing else: {\"verdict\": \"good\" or \"repair\", \
\"problems\": [each problem in a sentence, with what to change], \"summary\": one sentence}. \
Say repair only for problems a user would notice; say good otherwise.";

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

    /// It as the file the check stage reads for the panel `id`, titled
    /// `title`.
    fn text(&self, id: &str, title: &str) -> String {
        let problems: Vec<String> = self.problems.iter().map(|p| format!("- {p}")).collect();
        format!(
            "# How the {title} panel ({id}) looks\n\n{}\n\nWhat to change:\n{}\n\nIts screenshots \
             are {PREVIEWS_DIR}/{id}.png (with items) and {PREVIEWS_DIR}/{id}-empty.png (empty), \
             in the project.\n",
            self.summary.trim(),
            problems.join("\n")
        )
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
    /// Whether it was built again in the repair round: then it is drawn
    /// for its preview, and not critiqued again.
    again: bool,
}

impl Service {
    /// Look at `panel`, built in the workspace at `work`, once its smoke
    /// test passed, on a thread of its own: draw it, keep its preview, and
    /// unless it was built `again`, leave Muse's critique for the check
    /// stage when it asks for a repair. Nothing is done without a camera.
    pub(crate) fn inspect_panel(&self, work: &Path, panel: &PanelFile, smoke: Smoke, again: bool) {
        let Some(camera) = self.camera.clone() else {
            return;
        };
        let model = self.user_settings().model;
        let look = Look {
            camera,
            reasoner: Arc::clone(&self.reasoner),
            inputs: self.model_inputs(&model),
            model,
            root: self.project.root.clone(),
            work: work.to_path_buf(),
            panel: panel.clone(),
            smoke,
            again,
        };
        // Said at once, so a check stage that starts before the look ends
        // knows to read the list again.
        if !again {
            let line = format!(
                "- {}: {PENDING_TAG} its screenshot is still being looked at; read this list \
                 again before you finish\n",
                panel.id
            );
            edit_list(work, &|text| format!("{text}{line}"));
        }
        self.busy.fetch_add(1, Ordering::SeqCst);
        let guard = BusyGuard(Arc::clone(&self.busy));
        let runtime = self.runtime.clone();
        self.runtime.spawn_blocking(move || {
            let _guard = guard;
            look.run(&runtime);
        });
    }
}

/// Change [`VISUAL_LIST`] in the workspace at `work` with `change` (its
/// text, empty when there is none): written back, or removed once empty.
/// One that can't be written is only logged.
fn edit_list(work: &Path, change: &dyn Fn(&str) -> String) {
    let _held = LIST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let list = work.join(CHECK_DIR).join(VISUAL_LIST);
    let text = std::fs::read_to_string(&list).unwrap_or_default();
    let changed = change(&text);
    let written = match changed.trim().is_empty() {
        true => std::fs::remove_file(&list).or_else(|error| match error.kind() {
            std::io::ErrorKind::NotFound => Ok(()),
            _ => Err(error),
        }),
        false => list
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&list, changed)),
    };
    if let Err(error) = written {
        tracing::warn!(%error, "the list of panels to look at again could not be written");
    }
}

impl Look {
    /// Look, then take back the panel's pending line.
    fn run(self, runtime: &tokio::runtime::Handle) {
        self.look(runtime);
        if !self.again {
            let pending = format!("- {}: {PENDING_TAG}", self.panel.id);
            edit_list(&self.work, &|text| {
                text.lines()
                    .filter(|line| !line.starts_with(&pending))
                    .map(|line| format!("{line}\n"))
                    .collect()
            });
        }
    }

    /// Draw, keep, ask, and leave the critique.
    fn look(&self, runtime: &tokio::runtime::Handle) {
        let id = self.panel.id.clone();
        let Some(compiled) = self.smoke.compiled.as_ref() else {
            return;
        };
        let read = crate::panel_smoke::reader(Some(self.work.clone()), self.root.clone());
        let shoot = |updates: &[Update]| {
            self.camera
                .shoot(compiled, updates, SHOT_SIZE, read.as_ref())
        };
        let shots = shoot(&self.smoke.populated)
            .and_then(|populated| Ok((populated, shoot(&self.smoke.empty)?)));
        let (populated, empty) = match shots {
            Ok(shots) => shots,
            Err(error) => {
                tracing::warn!(panel = %id, %error, "a built panel could not be drawn");
                return;
            }
        };
        let previews = self.root.join(PREVIEWS_DIR);
        let kept = std::fs::create_dir_all(&previews)
            .and_then(|()| std::fs::write(previews.join(format!("{id}.png")), &populated))
            .and_then(|()| std::fs::write(previews.join(format!("{id}-empty.png")), &empty));
        if let Err(error) = kept {
            tracing::warn!(panel = %id, %error, "a panel's preview could not be kept");
        }
        if self.again {
            return;
        }
        match runtime.block_on(self.ask(&populated, &empty)) {
            Some(critique) if critique.repair() => self.leave(&critique),
            Some(_) => tracing::info!(panel = %id, "a built panel looks right"),
            None => tracing::info!(panel = %id, "a built panel's look could not be judged"),
        }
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
            "The panel {} ({}): {}\n\nIts brief:\n{}\n\nThe screenshots: with items, then empty.",
            self.panel.title,
            self.panel.id,
            self.panel.description,
            brief.unwrap_or_default().trim()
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

    /// Leave `critique` for the check stage: the panel's file in
    /// [`VISUAL_DIR`], and its line in [`VISUAL_LIST`].
    fn leave(&self, critique: &Critique) {
        let id = &self.panel.id;
        let dir = self.work.join(VISUAL_DIR);
        let line = format!("- {id}: {VISUAL_TAG} {}\n", critique.summary.trim());
        let left = std::fs::create_dir_all(&dir).and_then(|()| {
            std::fs::write(
                dir.join(format!("{id}.md")),
                critique.text(id, &self.panel.title),
            )
        });
        match left {
            Ok(()) => {
                edit_list(&self.work, &|text| format!("{text}{line}"));
                tracing::info!(panel = %id, "a built panel's look needs a repair");
            }
            Err(error) => {
                tracing::warn!(panel = %id, %error, "a panel's critique could not be left")
            }
        }
    }
}

#[cfg(test)]
mod tests;

//! What setting a project up made, said once it is over
//! ([`Event::CreationFinished`](polywright_core::worker::Event::CreationFinished)):
//! its agents (and those that couldn't be set up), its panels, the slice's
//! media that landed on its items or is held, its data parts and whether
//! each holds what it is for ([`crate::data_parts`]), and the model requests still
//! open. `polywright chat` prints it under how each step ended, so the end
//! of setting up says what there is, not only that it is over.

use polywright_backend::tools::SlicePlanned;
use polywright_core::creation::{CreationRecord, SLICE_PART};
use polywright_core::item::ItemKey;
use polywright_core::panel;

use crate::retired::RETRIED_WITH;
use crate::service::Service;
use crate::slice_build::DONE;
use crate::specialists::describe_needs;

/// Why a slice's media is held when its task said it was done.
pub(crate) const NOTHING_LANDED: &str = "nothing landed";

impl Service {
    /// A line for each thing setting up made: its agents, its panels, the
    /// slice's media landed and held, and the requests still open.
    pub(crate) fn setup_made(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let agents: Vec<String> = self
            .project_specialists()
            .into_iter()
            .map(|agent| agent.name)
            .collect();
        lines.push(listed("Agents", &agents, ", "));
        let failed: Vec<String> = self
            .state()
            .failed_agents
            .values()
            .map(|(name, why)| format!("{name} ({why})"))
            .collect();
        if !failed.is_empty() {
            lines.push(listed("Agents not set up", &failed, "; "));
        }
        let panels: Vec<String> = panel::read_panels(&self.project.root)
            .into_iter()
            .filter_map(|(_, panel)| panel.ok().map(|panel| panel.title))
            .collect();
        lines.push(listed("Panels", &panels, ", "));
        if let Some(record) = self.creation_record() {
            let (landed, held) = self.slice_media(&record);
            if !landed.is_empty() {
                lines.push(listed("Media landed", &landed, ", "));
            }
            if !held.is_empty() {
                lines.push(listed("Media held", &held, "; "));
            }
            let plan = record
                .slice
                .clone()
                .and_then(|slice| serde_json::from_value::<SlicePlanned>(slice).ok());
            let (real, stubs) = plan.map(|plan| self.slice_data(&plan)).unwrap_or_default();
            if !real.is_empty() {
                lines.push(listed("Data parts", &real, ", "));
            }
            if !stubs.is_empty() {
                lines.push(listed("Data parts held", &stubs, "; "));
            }
        }
        let open: Vec<String> = self
            .state()
            .capabilities
            .values()
            .map(|request| {
                let needs = describe_needs(&request.needs);
                format!("{} needs a model that can {needs}", request.for_what)
            })
            .collect();
        lines.push(listed("Open requests", &open, "; "));
        lines
    }

    /// The slice's media in `record`, each as `kind/id slot`: the parts
    /// that landed on their items, each slot once, with how many files it
    /// holds when more than one (two tasks may fill one slot that holds
    /// many); and the rest, with why. A piece that failed is held, though
    /// its slot holds another piece's file; so is each state of an
    /// animation that stays missing.
    fn slice_media(&self, record: &CreationRecord) -> (Vec<String>, Vec<String>) {
        let plan = record
            .slice
            .clone()
            .and_then(|slice| serde_json::from_value::<SlicePlanned>(slice).ok());
        let (mut landed, mut held) = (Vec::new(), Vec::new());
        for (at, media) in plan.into_iter().flat_map(|plan| plan.media).enumerate() {
            let slot = media.slot.trim();
            let item = ItemKey::parse(&media.item)
                .ok()
                .and_then(|key| self.store.load_item(&key).ok().flatten());
            let files = item.map_or(0, |item| {
                let parts = item.parts.iter();
                parts
                    .filter(|part| slot.is_empty() || part.slot == slot)
                    .count()
            });
            let what = format!("{} {slot}", media.item).trim_end().to_string();
            let part = crate::slice_build::media_part(at);
            let said = record.slice_done.get(&part);
            let failed = said.filter(|said| *said != DONE);
            // A piece started again because its models were gone says so.
            let retried = self.retried(record, &part);
            let also = |text: String| {
                let open = text.strip_suffix(')').map(str::to_string);
                match (&retried, open) {
                    (Some(note), Some(open)) => format!("{open}; {note})"),
                    (Some(note), None) => format!("{text} ({note})"),
                    (None, _) => text,
                }
            };
            match (failed, files) {
                (None, 0) => held.push(also(format!("{what} ({NOTHING_LANDED})"))),
                (None, 1) => landed.push(also(what.clone())),
                (None, files) => landed.push(also(format!("{what} ({files} files)"))),
                (Some(why), _) => held.push(also(format!("{what} ({why})"))),
            }
            // An animation's states that stay missing, though the rest
            // landed ([`crate::redraw`]).
            let states = format!("{SLICE_PART}media_{at}/");
            for (key, why) in &record.slice_done {
                if let Some(state) = key.strip_prefix(&states) {
                    held.push(format!("{what}'s {state} ({why})"));
                }
            }
        }
        let mut seen = Vec::new();
        landed.retain(|what| {
            let new = !seen.contains(what);
            seen.push(what.clone());
            new
        });
        (landed, held)
    }

    /// What happened to the first try of the task playing `part` in
    /// `record`, when it was started again because its models were gone
    /// ([`crate::retired`]).
    fn retried(&self, record: &CreationRecord, part: &str) -> Option<String> {
        let result = record
            .task(part)
            .and_then(|task| self.task_record(task))
            .and_then(|task| task.result);
        let note = result.and_then(|result| {
            let mut notes = result.notes.into_iter();
            notes.find(|note| note.contains(RETRIED_WITH))
        });
        note.map(|note| note.trim_end_matches('.').to_string())
    }
}

/// `names` after `what`, or that there are none.
fn listed(what: &str, names: &[String], between: &str) -> String {
    match names.is_empty() {
        true => format!("{what}: none"),
        false => format!("{what}: {}", names.join(between)),
    }
}

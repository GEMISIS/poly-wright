//! What setting a project up made, said once it is over
//! ([`Event::CreationFinished`](polywright_core::worker::Event::CreationFinished)):
//! its agents (and those that couldn't be set up), its panels, the slice's
//! media that landed on its items or is held, and the model requests still
//! open. `polywright chat` prints it under how each step ended, so the end
//! of setting up says what there is, not only that it is over.

use polywright_backend::tools::SlicePlanned;
use polywright_core::creation::{CreationRecord, SLICE_PART};
use polywright_core::item::ItemKey;
use polywright_core::panel;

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

    /// The slice's media in `record`, each as `kind/id slot`: those whose
    /// item now has a part in their slot, and the rest, with why.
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
            let kept = item.is_some_and(|item| {
                item.parts
                    .iter()
                    .any(|part| slot.is_empty() || part.slot == slot)
            });
            let what = format!("{} {slot}", media.item).trim_end().to_string();
            if kept {
                landed.push(what);
                continue;
            }
            let why = match record.slice_done.get(&format!("{SLICE_PART}media_{at}")) {
                Some(said) if said != DONE => said.clone(),
                _ => NOTHING_LANDED.to_string(),
            };
            held.push(format!("{what} ({why})"));
        }
        (landed, held)
    }
}

/// `names` after `what`, or that there are none.
fn listed(what: &str, names: &[String], between: &str) -> String {
    match names.is_empty() {
        true => format!("{what}: none"),
        false => format!("{what}: {}", names.join(between)),
    }
}

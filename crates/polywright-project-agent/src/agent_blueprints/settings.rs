//! Settings' "PolyWright's agents in Leviath": where each built-in stands,
//! read only when the user asks, and the buttons that install, update or
//! replace one, each a user gesture. A copy that would be replaced was
//! confirmed in the window first, and is replaced only at the revision the
//! user saw. Tasks waiting on a question about a copy settled here start
//! from it.

use std::sync::Arc;

use polywright_backend::{InstalledBlueprint, ShippedBlueprint};
use polywright_core::blueprints::AgentBlueprint;
use polywright_core::settings::UserSettings;
use polywright_core::worker::Event;

use super::{changes, state_of};
use crate::service::Service;

/// Why a task runner that keeps no installed agents lists none: a Leviath
/// from before the blueprint API, which runs every task's agent inline.
pub(crate) const NO_BLUEPRINTS: &str = "Update Leviath to keep PolyWright’s agents installed. \
    Until then each task sends its own copy of its agent.";

impl Service {
    /// CheckAgentBlueprints: read where each built-in stands, on its own
    /// task, and say.
    pub(crate) fn check_agent_blueprints(self: &Arc<Self>) {
        self.spawn(Box::new(|service| {
            service.emit(Event::AgentBlueprints {
                rows: service.agent_rows(),
                installed: None,
            });
        }));
    }

    /// InstallAgentBlueprint: install, update or replace the built-in
    /// installed as `name` with this build's, as long as Leviath still has
    /// the revision `seen` the user saw (`None`: nothing), then say where
    /// each stands.
    pub(crate) fn install_agent_blueprint(self: &Arc<Self>, name: String, seen: Option<String>) {
        self.spawn(Box::new(move |service| {
            service.install_named(&name, seen.as_deref());
            service.emit(Event::AgentBlueprints {
                rows: service.agent_rows(),
                installed: Some(name),
            });
        }));
    }

    /// Where each built-in stands in Leviath, or why that can't be read.
    fn agent_rows(&self) -> Result<Vec<AgentBlueprint>, String> {
        if !self.backend.keeps_blueprints() {
            return Err(NO_BLUEPRINTS.to_string());
        }
        let shipped = self.shipped_blueprints();
        let names = shipped.iter().map(|s| s.name.clone()).collect();
        let listed = self
            .runtime
            .block_on(self.backend.blueprints(names))
            .map_err(|error| {
                format!("PolyWright couldn't read the agents installed in Leviath: {error}")
            })?;
        let settings = self.user_settings();
        let rows = shipped.iter().map(|shipped| {
            let installed = listed.iter().find(|b| b.name == shipped.name);
            row(shipped, installed, &settings)
        });
        Ok(rows.collect())
    }

    /// Bring the built-in installed as `name` up to date, if Leviath still
    /// has the revision `seen`; say why not otherwise.
    fn install_named(self: &Arc<Self>, name: &str, seen: Option<&str>) {
        let shipped = self.shipped_blueprints().iter().find(|s| s.name == name);
        let Some(shipped) = shipped.cloned() else {
            return self.warn(format!("PolyWright has no agent installed as {name}."));
        };
        let names = vec![name.to_string()];
        let listed = match self.runtime.block_on(self.backend.blueprints(names)) {
            Ok(listed) => listed,
            Err(error) => {
                return self.warn(format!(
                    "PolyWright couldn't read the agents installed in Leviath, so it left the {} \
                     agent as it is: {error}",
                    shipped.agent
                ));
            }
        };
        let installed = listed.into_iter().find(|b| b.name == name);
        if installed.as_ref().map(|b| b.digest.as_str()) != seen {
            return self.warn(format!(
                "The {} agent in Leviath changed since you last looked, so PolyWright left it as \
                 it is. Look again, then choose.",
                shipped.agent
            ));
        }
        match installed {
            None => {
                let _ = self.install_shipped(&shipped);
            }
            Some(installed) => {
                let ready = self.replace_shipped(&shipped, &installed.digest);
                // The tasks asking about the copy just replaced start too.
                self.settled_elsewhere(name, &installed.digest, &ready);
            }
        }
    }
}

/// Where `shipped` stands, `installed` as it is in Leviath (`None`: not
/// at all), with what `settings` recorded of it.
fn row(
    shipped: &ShippedBlueprint,
    installed: Option<&InstalledBlueprint>,
    settings: &UserSettings,
) -> AgentBlueprint {
    let recorded = settings.installed_agents.get(&shipped.name);
    let state = state_of(shipped, installed, settings);
    AgentBlueprint {
        name: shipped.name.clone(),
        agent: shipped.agent.clone(),
        state,
        kept: installed
            .is_some_and(|b| settings.keeps_agent(&shipped.name, &b.digest, &shipped.graph_digest)),
        installed_version: installed.map(|b| b.version.clone()),
        installed_digest: installed.map(|b| b.digest.clone()),
        changes: installed
            .map(|b| changes(state, b, recorded, shipped))
            .unwrap_or_default(),
    }
}

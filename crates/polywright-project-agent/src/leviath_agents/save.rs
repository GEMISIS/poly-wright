//! Saving a project agent for every project, and removing one the user
//! saved: each only from a gesture on an agent's page.
//!
//! What is saved depends on what the agent is ([`saving`]):
//!
//! - **One with a blueprint of its own** ([`crate::own_blueprint`]) is
//!   installed in Leviath a second time, as a copy under a shared name with
//!   no project prefix, its manifest under
//!   [`blueprints::SAVED_HEADER`]. Its stages hand work only to blocks, so
//!   the copy runs anywhere; one that hands work to another of the
//!   project's agents is refused, since other projects don't have it.
//! - **A block with its instructions** is kept by PolyWright as a preset:
//!   the block is in Leviath already, so a copy of its graph would only
//!   stop it getting the block's updates. The preset is the agent's
//!   hookup, which another project hooks up to its own kinds
//!   ([`super::shared`]).
//!
//! Either way PolyWright records it in the user's settings, with the
//! agent's hookup ([`SavedAgent`]), and the shared name is the agent's id.
//! A copy PolyWright saved from this agent is replaced without a question,
//! as a block's copy is; anything else under the name (a copy changed in
//! Leviath since, another agent's, or one installed another way) is asked
//! about first ([`AgentPageEvent::NameTaken`]), and replaced only at the
//! revision the user saw. Each save, replacement and removal is recorded as
//! the user's decision.

use polywright_backend::{BackendError, BoxFuture, InstalledBlueprint};
use polywright_core::agent_page::{AgentPageEvent, Share};
use polywright_core::blueprints;
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door, Impact};
use polywright_core::hookup::Hookup;
use polywright_core::saved_agents::{LeviathCopy, NameTaken, SavedAgent, is_built_in};
use polywright_core::worker::Event;

use crate::own_blueprint::worker_names;
use crate::run::block_named;
use crate::service::Service;
use crate::specialists::user_decision;

/// Why an agent PolyWright didn't save can't be removed here.
pub(crate) const NOT_SAVED: &str =
    "PolyWright removes only the agents you saved from it. This one was installed another way.";

/// Why an agent with a blueprint of its own can't be saved into a task
/// runner that keeps no installed agents.
pub(crate) const NO_SAVING: &str = "Update Leviath to save this agent for every project.";

/// How a save is undone.
pub(crate) const UNSAVE: &str = "Remove it from every project on the agent's page.";

/// What saving an agent for every project writes.
#[derive(Debug, Clone)]
pub(crate) struct Saving {
    /// The shared name.
    pub(crate) name: String,
    /// The hookup another project starts from, as a hookup file's text.
    pub(crate) hookup: String,
    /// For an agent with a blueprint of its own, the manifest installed in
    /// Leviath; `None` for a preset.
    pub(crate) manifest: Option<String>,
}

impl Saving {
    /// The digest of what PolyWright writes: what tells whether the agent
    /// changed since it was saved.
    fn source(&self) -> String {
        blueprints::digest(self.manifest.as_deref().unwrap_or(&self.hookup))
    }
}

/// What holds a shared name now.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Held {
    /// Nothing.
    Free,
    /// A preset PolyWright keeps, at this digest.
    Preset(String),
    /// A blueprint installed in Leviath, at this digest.
    Installed(String),
}

impl Held {
    /// The revision that holds the name, if anything does.
    fn digest(&self) -> Option<&str> {
        match self {
            Self::Free => None,
            Self::Preset(digest) | Self::Installed(digest) => Some(digest),
        }
    }
}

/// What a page's request came to.
enum Answer {
    /// Show the page again.
    Page,
    /// The name is held by something else: ask.
    Taken(NameTaken),
    /// Why not, in plain words.
    Refused(String),
}

/// The name an agent with the id `id` is saved under for every project.
/// The message says why it can't be: names starting with PolyWright's own
/// prefix are its built-ins'.
pub(crate) fn shared_name(id: &str) -> Result<String, String> {
    let name = id.to_ascii_lowercase();
    match is_built_in(&name) {
        true => Err(format!(
            "Its id, \"{id}\", starts the way PolyWright's own agents' names do, so it can't be \
             saved for every project under it."
        )),
        false => Ok(name),
    }
}

impl Service {
    /// What saving `hookup`'s agent for every project writes, or why it
    /// can't be saved: `None` for one that runs an agent already for every
    /// project.
    pub(crate) fn saving(&self, hookup: &Hookup) -> Option<Result<Saving, String>> {
        if block_named(&hookup.blueprint).is_some() {
            return Some(shared_name(&hookup.id).map(|name| Saving {
                name,
                hookup: hookup.to_toml(),
                manifest: None,
            }));
        }
        let own = self.own_shipped(hookup)?;
        let named = shared_name(&hookup.id);
        Some(named.and_then(|name| self.copy_saving((hookup, name), own)))
    }

    /// What saving `hookup`'s agent, whose own blueprint renders as `own`,
    /// writes: a copy of the blueprint under the shared name `name`.
    fn copy_saving(
        &self,
        (hookup, name): (&Hookup, String),
        own: Result<polywright_backend::ShippedBlueprint, String>,
    ) -> Result<Saving, String> {
        let own = own.map_err(|why| format!("Its blueprint can't be read: {why}."))?;
        let mine = worker_names(&own.graph);
        if let Some(agent) = mine.iter().find(|name| block_named(name).is_none()) {
            return Err(format!(
                "It hands work to `{agent}`, another of this project's agents, which other \
                 projects don't have."
            ));
        }
        if !self.backend.keeps_blueprints() {
            return Err(NO_SAVING.to_owned());
        }
        let version = version_of(&own.manifest);
        let manifest = blueprints::saved_manifest(&name, &version, &hookup.description, &own.graph)
            .expect("a rendered blueprint is written as TOML");
        let mut shared = hookup.clone();
        shared.blueprint.clone_from(&name);
        Ok(Saving {
            name,
            hookup: shared.to_toml(),
            manifest: Some(manifest),
        })
    }

    /// Where `hookup`'s agent stands for every project, for its page:
    /// `None` for one that runs an agent already for every project.
    pub(crate) fn share_of(&self, hookup: &Hookup) -> Option<Share> {
        let saving = match self.saving(hookup)? {
            Ok(saving) => saving,
            Err(why) => return Some(Share::Cannot(why)),
        };
        let root = self.project.root.display().to_string();
        let settings = self.user_settings();
        let record = settings.saved_agents.get(&saving.name);
        let unsaved = || Share::Unsaved {
            name: saving.name.clone(),
        };
        let Some(record) = record.filter(|record| record.from(&root, &hookup.id)) else {
            return Some(unsaved());
        };
        let copy = match saving.manifest {
            None => LeviathCopy {
                name: saving.name.clone(),
                digest: record.digest.clone(),
                version: String::new(),
                saved: true,
                preset: true,
            },
            Some(_) => {
                let listed = self.leviath_agents();
                let installed = listed.iter().find(|agent| agent.name == saving.name);
                match installed.filter(|agent| agent.digest == record.digest) {
                    Some(agent) => self.copy_of(agent),
                    None => return Some(unsaved()),
                }
            }
        };
        Some(Share::Saved {
            copy,
            current: record.source == saving.source(),
        })
    }

    /// Save: save the project agent `agent` for every project, replacing
    /// what holds its name at the revision `replace` if the user chose
    /// to; then tell its page.
    pub(crate) fn save_shared(&self, agent: &str, replace: Option<&str>) {
        let answer = self.save_agent(agent, replace);
        let agent = agent.to_owned();
        let event = match answer {
            Answer::Page => {
                self.emit(Event::Agents(self.agent_summaries()));
                return self.emit_page(&agent);
            }
            Answer::Taken(taken) => AgentPageEvent::NameTaken { agent, taken },
            Answer::Refused(problem) => AgentPageEvent::Refused {
                agent,
                problems: vec![problem],
            },
        };
        self.emit(Event::AgentPage(event));
    }

    /// Save `agent`, replacing the revision `replace` if the user chose
    /// to.
    fn save_agent(&self, agent: &str, replace: Option<&str>) -> Answer {
        let Some(hookup) = self.hooked(agent) else {
            return Answer::Refused(format!(
                "There's no agent called \"{agent}\" in this project to save."
            ));
        };
        let saving = match self.saving(&hookup) {
            Some(Ok(saving)) => saving,
            Some(Err(why)) => return Answer::Refused(why),
            None => {
                return Answer::Refused(format!(
                    "It runs `{}`, which every project lists already.",
                    hookup.blueprint
                ));
            }
        };
        let held = match self.name_held(&saving.name) {
            Ok(held) => held,
            Err(error) => {
                return Answer::Refused(format!(
                    "Leviath couldn't say what it has under \"{}\" ({error}).",
                    saving.name
                ));
            }
        };
        let root = self.project.root.display().to_string();
        let record = self.user_settings().saved_agents.get(&saving.name).cloned();
        let ours = record.as_ref().is_some_and(|record| {
            record.from(&root, agent) && held.digest() == Some(record.digest.as_str())
        });
        match (held.digest(), replace) {
            (None, _) => {}
            (Some(_), _) if ours => {}
            (Some(digest), Some(seen)) if digest == seen => {}
            (Some(_), Some(_)) => {
                return Answer::Refused(format!(
                    "\"{}\" changed since you looked: look again before replacing it.",
                    saving.name
                ));
            }
            (Some(digest), None) => {
                return Answer::Taken(NameTaken {
                    name: saving.name,
                    digest: digest.to_owned(),
                    saved: record.is_some_and(|record| record.digest == digest),
                });
            }
        }
        match self.write_saved(&hookup, &saving, &held) {
            Ok(()) => Answer::Page,
            Err(problem) => Answer::Refused(problem),
        }
    }

    /// What holds `name` now: a preset PolyWright keeps, a blueprint
    /// Leviath has installed, or nothing.
    fn name_held(&self, name: &str) -> Result<Held, BackendError> {
        let settings = self.user_settings();
        let preset = settings.saved_agents.get(name);
        if let Some(preset) = preset.filter(|preset| preset.is_preset()) {
            return Ok(Held::Preset(preset.digest.clone()));
        }
        if !self.backend.keeps_blueprints() {
            return Ok(Held::Free);
        }
        let names = vec![name.to_owned()];
        let listed = self.runtime.block_on(self.backend.blueprints(names))?;
        let installed = listed.into_iter().find(|copy| copy.name == name);
        Ok(installed.map_or(Held::Free, |copy| Held::Installed(copy.digest)))
    }

    /// Write `saving` for `hookup`'s agent in place of what `held` the
    /// name, and record it.
    fn write_saved(&self, hookup: &Hookup, saving: &Saving, held: &Held) -> Result<(), String> {
        let name = &saving.name;
        let written = match (&saving.manifest, held) {
            (None, Held::Installed(digest)) => self
                .leviath_write(|| self.backend.remove_blueprint(name.clone(), digest.clone()))
                .map(|()| None),
            (None, _) => Ok(None),
            (Some(manifest), Held::Installed(digest)) => self
                .leviath_write(|| {
                    let manifest = manifest.clone();
                    self.backend
                        .update_blueprint(name.clone(), digest.clone(), manifest)
                })
                .map(Some),
            (Some(manifest), _) => self
                .leviath_write(|| {
                    self.backend
                        .install_blueprint(name.clone(), manifest.clone())
                })
                .map(Some),
        };
        let installed: Option<InstalledBlueprint> = written.map_err(|error| {
            format!(
                "Leviath couldn't save \"{name}\" ({error}). It may have changed since you \
                 looked: try again."
            )
        })?;
        let digest = installed.map_or_else(|| blueprints::digest(&saving.hookup), |i| i.digest);
        let saved = SavedAgent {
            digest,
            project: self.project.root.display().to_string(),
            agent: hookup.id.clone(),
            hookup: Some(saving.hookup.clone()),
            source: saving.source(),
        };
        self.record_in_settings(&format!("that you saved {name}"), &mut |settings| {
            settings.saved_agents.insert(name.clone(), saved.clone());
        });
        let (door, choice) = match held {
            Held::Free => (
                Door::TwoWay,
                format!("Save it for every project as \"{name}\""),
            ),
            _ => (
                Door::OneWay,
                format!("Replace what every project lists as \"{name}\""),
            ),
        };
        let record = user_decision(
            None,
            format!("Saved the agent \"{}\" for every project", hookup.name),
            choice,
            (door, DecisionCategory::Code, Impact::Low),
            DecisionStatus::Accepted,
            Some(UNSAVE.to_string()),
        );
        self.record_decision(&mut self.state(), record);
        Ok(())
    }

    /// Run the write `write` against Leviath, then forget what it listed.
    fn leviath_write<'a, T>(
        &'a self,
        write: impl FnOnce() -> BoxFuture<'a, Result<T, BackendError>>,
    ) -> Result<T, BackendError> {
        let written = self.runtime.block_on(write());
        self.forget_leviath();
        written
    }

    /// Uninstall: remove `name`, at the revision `digest`, asked from the
    /// page of `agent`; then tell that page: the page again when it is the
    /// project's agent it was saved from, else that it is gone; or why not.
    pub(crate) fn uninstall_agent(&self, agent: &str, name: &str, digest: &str) {
        let agent = agent.to_string();
        let event = match self.remove_saved(name, digest) {
            Ok(()) => {
                self.emit(Event::Agents(self.agent_summaries()));
                if self.hooked(&agent).is_some() {
                    return self.emit_page(&agent);
                }
                AgentPageEvent::Removed { agent }
            }
            Err(problem) => AgentPageEvent::Refused {
                agent,
                problems: vec![problem],
            },
        };
        self.emit(Event::AgentPage(event));
    }

    /// Remove `name` at `digest`, which the user saved: a preset is
    /// forgotten; a copy is removed from Leviath, and one Leviath no
    /// longer has is gone already.
    fn remove_saved(&self, name: &str, digest: &str) -> Result<(), String> {
        let Some(saved) = self.still_saved(name, digest) else {
            return Err(NOT_SAVED.to_string());
        };
        let removed = match saved.is_preset() {
            true => Ok(()),
            false => self.leviath_write(|| {
                self.backend
                    .remove_blueprint(name.to_string(), digest.to_string())
            }),
        };
        match removed {
            Ok(()) | Err(BackendError::NotFound(_)) => {}
            Err(error) => {
                return Err(format!(
                    "Leviath couldn't remove “{name}” ({error}). It may have changed since you \
                     looked: try again."
                ));
            }
        }
        self.record_in_settings(&format!("that you removed {name}"), &mut |settings| {
            settings.saved_agents.remove(name);
        });
        let record = user_decision(
            None,
            format!("Removed the agent \"{name}\" from every project"),
            "Remove it from every project".to_string(),
            (Door::TwoWay, DecisionCategory::Code, Impact::Low),
            DecisionStatus::Accepted,
            Some("Save it again from its project's agent page.".to_string()),
        );
        self.record_decision(&mut self.state(), record);
        Ok(())
    }

    /// What PolyWright recorded saving as `name`, while that is the
    /// revision `digest`. A record of another revision is stale (something
    /// else was installed there since), and is dropped now the user acts
    /// on it.
    fn still_saved(&self, name: &str, digest: &str) -> Option<SavedAgent> {
        let saved = self.user_settings().saved_agents.get(name).cloned()?;
        if saved.digest == digest {
            return Some(saved);
        }
        self.record_in_settings(&format!("that {name} changed"), &mut |settings| {
            settings.saved_agents.remove(name);
        });
        None
    }
}

/// The `[blueprint] version` of `manifest`, a blueprint as rendered, which
/// always names one ([`crate::own_blueprint::render`]).
fn version_of(manifest: &str) -> String {
    let file: toml::Table = toml::from_str(manifest).expect("a rendered blueprint is TOML");
    let version = file["blueprint"]["version"].as_str();
    version
        .expect("a rendered blueprint names its version")
        .to_owned()
}

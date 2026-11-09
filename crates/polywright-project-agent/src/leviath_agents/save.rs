//! Saving a project agent into Leviath, so every project lists it, and
//! removing one the user saved: each only from a gesture on the agent's
//! page.
//!
//! A save installs the agent's graph after the repairs every launch
//! applies that don't depend on the project (region shapes, the inputs
//! PolyWright sends declared with their regions, media stages briefed, its
//! dialogue kept, its report holding a verdict, its models by bare name)
//! under the name the user chose, which is never one of PolyWright's own.
//! What a launch adds for one project (the project's items and the context
//! tools that reach them, routing by kind, models re-routed for a run) the
//! saved copy doesn't carry, and the page says so; an agent that can't run
//! without them (one that works on the project's items) is refused, as is
//! one whose output workflow a launch would refuse. Leviath refuses a name already installed, so
//! nothing is replaced silently: the page is told what holds the name
//! ([`AgentPageEvent::NameTaken`]) and asks whether to replace it (pinned
//! to the revision the user saw), keep it, or choose another name.
//!
//! A removal is offered only for what the user saved from PolyWright
//! ([`polywright_core::saved_agents::SavedAgent`]), pinned to the revision
//! the user saw. Each save, replacement and removal is recorded as the
//! user's decision.

use polywright_backend::BackendError;
use polywright_core::agent_page::AgentPageEvent;
use polywright_core::agent_versions;
use polywright_core::blueprints;
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door, Impact};
use polywright_core::saved_agents::{self, NameTaken, SavedAgent};
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::worker::Event;

use crate::service::Service;
use crate::specialists::{as_definition, user_decision};

/// Why a project agent can't be saved into a task runner that keeps no
/// installed agents.
pub(crate) const NO_SAVING: &str = "Update Leviath to save agents for every project.";

/// Why a name can't be one of PolyWright's built-ins' ids.
pub(crate) const BUILT_IN_NAME: &str =
    "That’s the name of one of PolyWright’s built-in agents. Choose another.";

/// Why an agent PolyWright didn't save can't be removed here.
pub(crate) const NOT_SAVED: &str =
    "PolyWright removes only the agents you saved from it. This one was installed another way.";

/// How a save is undone.
pub(crate) const UNSAVE: &str = "Remove it from Leviath on the agent's page.";

/// What a page's request about Leviath came to.
pub(crate) enum Answer {
    /// Show the page as it is now.
    Page,
    /// The name is taken: ask.
    Taken(NameTaken),
    /// The installed agent the page showed is gone.
    Removed,
    /// Why not, in plain words.
    Refused(String),
}

impl Service {
    /// Install: save the project agent `agent` into Leviath as `name`, or
    /// replace what is installed there at the revision `replace` the user
    /// chose to replace; then tell its page.
    pub(crate) fn install_agent(&self, agent: &str, name: &str, replace: Option<&str>) {
        let answer = self.save_agent(agent, name.trim(), replace);
        self.answer_leviath(agent, answer);
    }

    /// Uninstall: remove the blueprint `name`, at the revision `digest`,
    /// asked from the page of `agent`; then tell that page.
    pub(crate) fn uninstall_agent(&self, agent: &str, name: &str, digest: &str) {
        let answer = self.remove_saved(agent, name, digest);
        self.answer_leviath(agent, answer);
    }

    /// Tell the page of `agent` what its request came to, and list the
    /// agents again when anything changed.
    fn answer_leviath(&self, agent: &str, answer: Answer) {
        let agent = agent.to_string();
        let event = match answer {
            Answer::Page => {
                self.emit(Event::Agents(self.agent_summaries()));
                return self.emit_page(&agent);
            }
            Answer::Taken(taken) => AgentPageEvent::NameTaken { agent, taken },
            Answer::Removed => {
                self.emit(Event::Agents(self.agent_summaries()));
                AgentPageEvent::Removed { agent }
            }
            Answer::Refused(problem) => AgentPageEvent::Refused {
                agent,
                problems: vec![problem],
            },
        };
        self.emit(Event::AgentPage(event));
    }

    /// Save `agent` as `name`, replacing the revision `replace` if the
    /// user chose to.
    fn save_agent(&self, agent: &str, name: &str, replace: Option<&str>) -> Answer {
        let Some(specialist) = self.project_specialist(agent) else {
            return Answer::Refused(format!(
                "There's no agent called \"{agent}\" in this project any more."
            ));
        };
        if !self.backend.keeps_blueprints() {
            return Answer::Refused(NO_SAVING.to_string());
        }
        if let Some(problem) = saved_agents::name_problem(name) {
            return Answer::Refused(problem);
        }
        if self.catalog.specialist(name).is_some() {
            return Answer::Refused(BUILT_IN_NAME.to_string());
        }
        if let Some(why) = bound_to_project(&specialist) {
            return Answer::Refused(why);
        }
        let manifest = match self.saved_manifest(&specialist, name) {
            Ok(manifest) => manifest,
            Err(problem) => {
                return Answer::Refused(format!("PolyWright couldn't write this agent: {problem}"));
            }
        };
        let (name, manifest) = (name.to_string(), manifest);
        let written = match replace {
            None => self
                .runtime
                .block_on(self.backend.install_blueprint(name.clone(), manifest)),
            Some(digest) => self.runtime.block_on(self.backend.update_blueprint(
                name.clone(),
                digest.to_string(),
                manifest,
            )),
        };
        self.forget_leviath();
        match (written, replace) {
            (Ok(installed), _) => {
                self.saved(
                    &specialist,
                    &installed.name,
                    &installed.digest,
                    replace.is_some(),
                );
                Answer::Page
            }
            (Err(error), None) => self.taken_or(&name, &error),
            (Err(error), Some(_)) => Answer::Refused(format!(
                "Leviath couldn't replace “{name}” ({error}). It may have changed since you \
                 looked: try again."
            )),
        }
    }

    /// The manifest `specialist` is saved as, as `name`: its graph after
    /// the repairs every launch applies that don't depend on the project
    /// ([`Service::ready`]'s and the launch's), every model by its bare
    /// name; or why it can't run.
    fn saved_manifest(&self, specialist: &ProjectSpecialist, name: &str) -> Result<String, String> {
        let mut graph = as_definition(specialist).graph;
        crate::repair::region_shapes(&mut graph);
        let facts = crate::regions::Facts {
            read_only: specialist.read_only,
            drawing: false,
        };
        crate::regions::declare_inputs(&mut graph, &facts);
        let registry = leviath_core::mime::MimeRegistry::builtin();
        crate::repair::media_stages(&mut graph, &registry);
        let problems = crate::repair::workflow_problems(&graph);
        if expects_output(&graph) && !problems.is_empty() {
            return Err(format!(
                "its output workflow is invalid ({}), so it wouldn't run",
                problems.join("; ")
            ));
        }
        crate::regions::keep_dialogue(&mut graph);
        crate::self_check::hold(&mut graph);
        let given = |name: &str| (name.to_string(), name.to_string());
        crate::declared::declare_context(&mut graph, &[given("project"), given("request")]);
        let brief = ["-".to_string()];
        crate::declared::declare_brief(&mut graph, &brief, &brief);
        crate::context_mcp::unmark(&mut graph);
        crate::bare_names::bare_models(&mut graph);
        let versions = agent_versions::list(&self.project.root, &specialist.id);
        let version = versions.first().map_or(1, |newest| newest.seq).to_string();
        blueprints::saved_manifest(name, &version, &specialist.description, &graph)
    }

    /// A save refused with `error`: what holds `name` when Leviath has it,
    /// else why the save failed.
    fn taken_or(&self, name: &str, error: &BackendError) -> Answer {
        let listed = self
            .runtime
            .block_on(self.backend.blueprints(vec![name.to_string()]));
        let holder = listed.ok().into_iter().flatten().find(|b| b.name == name);
        match holder {
            Some(holder) => Answer::Taken(NameTaken {
                saved: self.still_saved(name, &holder.digest),
                name: holder.name,
                digest: holder.digest,
            }),
            None => Answer::Refused(format!("Leviath couldn't save this agent ({error}).")),
        }
    }

    /// Record that `specialist` was saved as `name` at revision `digest`,
    /// replacing what was there if `replaced`.
    fn saved(&self, specialist: &ProjectSpecialist, name: &str, digest: &str, replaced: bool) {
        let saved = SavedAgent {
            digest: digest.to_string(),
            project: self.project.root.display().to_string(),
            agent: specialist.id.clone(),
        };
        self.record_in_settings(&format!("that you saved {name}"), &mut |settings| {
            settings
                .saved_agents
                .insert(name.to_string(), saved.clone());
        });
        let (door, choice) = match replaced {
            true => (
                Door::OneWay,
                format!("Replace the agent installed as \"{name}\""),
            ),
            false => (Door::TwoWay, format!("Save it into Leviath as \"{name}\"")),
        };
        let record = user_decision(
            None,
            format!("Saved the agent \"{}\" for every project", specialist.name),
            choice,
            (door, DecisionCategory::Code, Impact::Low),
            DecisionStatus::Accepted,
            Some(UNSAVE.to_string()),
        );
        self.record_decision(&mut self.state(), record);
    }

    /// Remove `name` at `digest`, which the user saved, from `agent`'s
    /// page. One Leviath no longer has is gone already.
    fn remove_saved(&self, agent: &str, name: &str, digest: &str) -> Answer {
        if !self.still_saved(name, digest) {
            return Answer::Refused(NOT_SAVED.to_string());
        }
        let removed = self.runtime.block_on(
            self.backend
                .remove_blueprint(name.to_string(), digest.to_string()),
        );
        self.forget_leviath();
        match removed {
            Ok(()) | Err(BackendError::NotFound(_)) => {}
            Err(error) => {
                return Answer::Refused(format!(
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
            format!("Removed the agent \"{name}\" from Leviath"),
            "Remove it from every project".to_string(),
            (Door::TwoWay, DecisionCategory::Code, Impact::Low),
            DecisionStatus::Accepted,
            Some("Save it again from its project's agent page.".to_string()),
        );
        self.record_decision(&mut self.state(), record);
        match self.project_specialist(agent) {
            Some(_) => Answer::Page,
            None => Answer::Removed,
        }
    }

    /// The copy the project agent `id` was saved as, among `listed`, while
    /// Leviath has the revision saved.
    pub(crate) fn saved_as(
        &self,
        id: &str,
        listed: &[polywright_backend::BlueprintAgent],
    ) -> Option<polywright_core::saved_agents::LeviathCopy> {
        let root = self.project.root.display().to_string();
        let settings = self.user_settings();
        let mine = |name: &String| {
            settings
                .saved_agents
                .get(name)
                .is_some_and(|saved| saved.agent == id && saved.project == root)
        };
        let agent = listed.iter().find(|agent| mine(&agent.name))?;
        Some(self.copy_of(agent)).filter(|copy| copy.saved)
    }

    /// Whether PolyWright saved the revision `digest` installed as `name`.
    /// A record of another revision is stale (something else was
    /// installed there since), and is dropped now the user acts on it.
    fn still_saved(&self, name: &str, digest: &str) -> bool {
        let Some(saved) = self.user_settings().saved_agents.get(name).cloned() else {
            return false;
        };
        if saved.digest == digest {
            return true;
        }
        self.record_in_settings(&format!("that {name} changed"), &mut |settings| {
            settings.saved_agents.remove(name);
        });
        false
    }
}

/// Why `specialist` can't run outside its project, if it can't: it works
/// on the project's items, which reach it through tools only its own
/// project's runs get.
fn bound_to_project(specialist: &ProjectSpecialist) -> Option<String> {
    let mut kinds: Vec<String> = specialist
        .consumes
        .iter()
        .chain(&specialist.produces)
        .map(|kind| kind.kind.to_string())
        .collect();
    kinds.sort();
    kinds.dedup();
    (!kinds.is_empty()).then(|| {
        format!(
            "It works on this project's {} items, which reach it through tools only this              project's runs get, so it can't run in other projects.",
            kinds.join(", ")
        )
    })
}

/// Whether `graph` hands an answer back, which is when a launch checks its
/// output workflow.
pub(crate) fn expects_output(graph: &serde_json::Value) -> bool {
    let stages = graph["stages"].as_array().into_iter().flatten();
    stages.into_iter().any(|stage| {
        stage["mode"] == "output"
            || stage["require_output"] == true
            || stage["tools"]
                .as_array()
                .is_some_and(|tools| tools.iter().any(|tool| tool == "submit_output"))
    })
}

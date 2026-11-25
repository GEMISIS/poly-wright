//! Panels kept as arrangements ([`panel_spec::arrange`]): the small form a
//! person or an agent writes, compiled here into the panel the workspace
//! shows.
//!
//! An arrangement names kinds and pieces, never components or bindings, so
//! it is compiled against the project as it is: its kinds as lists of
//! pieces, the agents that make them and its commands
//! ([`Service::arrange_model`]). Its source is kept in
//! `.polywright/arrangements/<id>.yaml`, beside the panel compiled from it,
//! and compiled again whenever a kind it shows changes
//! ([`Service::rearrange`]): a piece added to a kind turns up in every
//! panel that shows the kind whole.
//!
//! A kind made here gets a panel at once ([`Service::automatic_panel`]): a
//! list of its items beside the selected one, with no agent run.
//!
//! A compiled panel says which revision of the compiler made it
//! ([`panel_spec::arrange::REVISION`]). When this build's is newer, the
//! panel is listed as one that can be updated, and a person's click
//! compiles it again ([`Service::update_panel`]): the panel before is kept
//! as a version, so the update can be undone. Opening, loading or
//! refreshing a project never does it.

use std::path::{Path, PathBuf};

use panel_spec::arrange::{self, Area, ArrangeAgent, ArrangeKind, ArrangeModel, Arrangement};
use panel_spec::{ErrorCode, PanelError, Where};
use polywright_backend::tools::SetPanelArgs;
use polywright_core::kind::{COMMAND, KindCatalog, KindId};
use polywright_core::panel::{PanelFile, PanelStorage};
use polywright_core::panel_versions::ChangedBy;
use polywright_core::project::MARKER_DIR;
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::store::StateStore;
use polywright_core::worker::Event;
use polywright_core::workspace::ViewSpec;

use crate::service::Service;

/// What the version an update leaves is summarized as.
pub(crate) const UPDATED: &str = "updated to how panels are made now";

/// Where the arrangement `id` of the project at `root` is kept.
pub(crate) fn arrangement_path(root: &Path, id: &str) -> PathBuf {
    root.join(MARKER_DIR)
        .join(ARRANGEMENTS_DIR)
        .join(format!("{id}.yaml"))
}

/// The folder, under `.polywright/`, arrangements are kept in.
pub(crate) const ARRANGEMENTS_DIR: &str = "arrangements";

/// The project in `store` as an arrangement is compiled against: its own
/// kinds, each a list of pieces, its agents with the pieces each makes
/// (`specialists`, saved with their graphs, then those hooked up to a
/// block, by what their hookups read and land), and its commands.
pub fn arrange_model(
    store: &dyn StateStore,
    specialists: Vec<ProjectSpecialist>,
) -> Result<ArrangeModel, String> {
    let kinds = store
        .load_kinds()
        .map_err(|error| format!("PolyWright couldn't read this project's kinds: {error}"))?;
    let (catalog, _) = KindCatalog::with_project(kinds);
    let kinds: Vec<ArrangeKind> = catalog
        .kinds()
        .into_iter()
        .filter(|kind| !KindCatalog::is_core(kind.id.as_str()))
        .map(|kind| ArrangeKind {
            id: kind.id.to_string(),
            name: kind.name.clone(),
            description: kind.description.clone(),
            // Nothing a panel compiles to depends on how many items
            // there are, so compiling doesn't pay to count them.
            items: None,
            pieces: kind.pieces(),
        })
        .collect();
    let hooked = store.load_hookups().unwrap_or_default();
    let hooked = hooked
        .iter()
        .map(|hookup| crate::run::as_specialist(hookup, &catalog));
    let agents = specialists
        .into_iter()
        .chain(hooked)
        .map(|agent| ArrangeAgent {
            makes: agent
                .produces
                .iter()
                .flat_map(|made| {
                    made.slots(&catalog)
                        .into_iter()
                        .map(|slot| (made.kind.to_string(), slot.name.clone()))
                })
                .collect(),
            reads: agent
                .consumes
                .iter()
                .map(|read| (read.kind.to_string(), read.slot.clone()))
                .collect(),
            id: agent.id,
            name: agent.name,
        })
        .collect();
    let commands = KindId::new(COMMAND)
        .ok()
        .and_then(|kind| store.load_items(&kind).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|item| item.id.0)
        .collect();
    Ok(ArrangeModel {
        kinds,
        agents,
        commands,
    })
}

/// The panel the arrangement `id` of the project at `root` compiles to
/// now, against the project as `store` has it: `None` when the project
/// keeps no arrangement of that id (a panel written by hand), else the
/// panel, or why its source doesn't read or compile. Nothing is saved: it
/// is what an audit draws to see a panel as this build would make it,
/// whatever the build that saved it made.
pub fn arranged_panel(
    root: &Path,
    store: &dyn StateStore,
    id: &str,
) -> Option<Result<panel_spec::PanelSpec, String>> {
    let text = std::fs::read_to_string(arrangement_path(root, id)).ok()?;
    let compiled = panel_spec::yaml::from_yaml::<Arrangement>(&text)
        .map_err(|error| error.to_string())
        .and_then(|arrangement| {
            let specialists = store.load_specialists().unwrap_or_default();
            let model = arrange_model(store, specialists)?;
            arrange::compile(&arrangement, &model).map_err(|problems| {
                let lines: Vec<String> = problems.iter().map(ToString::to_string).collect();
                lines.join("\n")
            })
        });
    Some(compiled)
}

impl Service {
    /// The project as an arrangement is compiled against
    /// ([`arrange_model`]), with its agents.
    pub(crate) fn arrange_model(&self) -> Result<ArrangeModel, String> {
        arrange_model(self.store.as_ref(), self.project_specialists())
    }

    /// Where the arrangement `id` is kept.
    fn arrangement_path(&self, id: &str) -> PathBuf {
        arrangement_path(&self.project.root, id)
    }

    /// Every arrangement the project keeps that reads, by id.
    pub(crate) fn arrangements(&self) -> Vec<Arrangement> {
        let dir = self.project.root.join(MARKER_DIR).join(ARRANGEMENTS_DIR);
        let mut found: Vec<Arrangement> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
            .filter_map(|text| panel_spec::yaml::from_yaml(&text).ok())
            .collect();
        found.sort_by(|a, b| a.id.cmp(&b.id));
        found
    }

    /// Compile `arrangement` against the project and keep it: its source,
    /// and the panel it makes as a new version of the panel of its id,
    /// listed in the workspace and accepted. What kept it, in the
    /// arrangement's own words, when it doesn't compile.
    pub(crate) fn save_arrangement(
        &self,
        arrangement: &Arrangement,
        by: ChangedBy,
        summary: &str,
    ) -> Result<(), String> {
        let model = self.arrange_model()?;
        let spec = arrange::compile(arrangement, &model).map_err(|problems| {
            problems
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n")
        })?;
        let id = &arrangement.id;
        let storage = self
            .panel_state(id)
            .map_or(PanelStorage::Committed, |state| state.storage);
        let doc = serde_json::to_value(&spec).unwrap_or_default();
        self.save_doc(id, storage, doc.clone(), by, summary)
            .map_err(|kept| kept.said(id))?;
        let path = self.arrangement_path(id);
        let written = std::fs::create_dir_all(path.parent().unwrap_or(&self.project.root))
            .and_then(|()| std::fs::write(&path, panel_spec::yaml::to_yaml(arrangement)));
        if let Err(error) = written {
            tracing::warn!(%error, panel = %id, "an arrangement's source could not be kept");
        }
        let file = PanelFile {
            id: id.clone(),
            title: arrangement.title.clone(),
            description: arrangement.description.clone().unwrap_or_default(),
            doc,
        };
        self.list_panel(ViewSpec::from_panel(file, storage, true))
    }

    /// Have the workspace list the panel `view`, in place of the one of
    /// its id, and tell the UI.
    fn list_panel(&self, view: ViewSpec) -> Result<(), String> {
        let mut workspace = self
            .store
            .load_workspace()
            .map_err(|error| format!("PolyWright couldn't read the workspace: {error}"))?;
        match workspace
            .views
            .iter_mut()
            .find(|listed| listed.id == view.id)
        {
            Some(listed) => *listed = view,
            None => workspace.views.push(view),
        }
        self.store
            .save_workspace(&workspace)
            .map_err(|error| format!("PolyWright couldn't save the workspace: {error}"))?;
        self.emit(Event::Workspace(workspace));
        self.say_undecided(false);
        Ok(())
    }

    /// Give the kind `kind` a panel of its own, unless a panel kept as an
    /// arrangement already shows it: its items in a list beside the
    /// selected one. The panel's id, when one was made.
    pub(crate) fn automatic_panel(&self, kind: &str) -> Result<Option<String>, String> {
        if self
            .arrangements()
            .iter()
            .any(|kept| shows(&kept.areas, kind))
        {
            return Ok(None);
        }
        let model = self.arrange_model()?;
        let Some(found) = model.kind(kind) else {
            return Ok(None);
        };
        let made = arrange::automatic(found, &model);
        if self.panel_state(&made.id).is_some() {
            return Ok(None);
        }
        self.save_arrangement(&made, ChangedBy::Agent, "made with its kind")?;
        Ok(Some(made.id))
    }

    /// Compile again every arrangement that shows the kind `kind`, so its
    /// panels follow a change to the kind's pieces. One that no longer
    /// compiles keeps the panel it had, and is named in what comes back.
    pub(crate) fn rearrange(&self, kind: &str) -> Vec<String> {
        self.arrangements()
            .into_iter()
            .filter(|kept| shows(&kept.areas, kind))
            .filter_map(|kept| {
                self.save_arrangement(&kept, ChangedBy::Agent, "its kind changed")
                    .err()
                    .map(|why| format!("The panel \"{}\" was left as it was: {why}", kept.id))
            })
            .collect()
    }
}

impl Service {
    /// The agent `agent` was saved or removed: compile again the panels that
    /// show a kind it makes, so its button is there, or gone.
    pub(crate) fn agent_panels(&self, agent: &polywright_core::specialist::ProjectSpecialist) {
        let left: Vec<String> = agent
            .produces
            .iter()
            .flat_map(|made| self.rearrange(made.kind.as_str()))
            .collect();
        tracing::debug!(agent = %agent.id, ?left, "the panels of an agent's kinds were compiled again");
    }

    /// The user asked for the panel `panel` to be updated: compile its
    /// arrangement again, as this build compiles one, and keep the result
    /// as a new version of the panel (the one before stays among its
    /// versions, so it can be put back). A panel the project keeps no
    /// arrangement for, or whose arrangement no longer compiles, is left as
    /// it was, and the panel is told why.
    pub(crate) fn update_panel(&self, panel: &str) {
        let kept = self
            .arrangements()
            .into_iter()
            .find(|kept| kept.id == panel);
        let done = match kept {
            Some(kept) => self.save_arrangement(&kept, ChangedBy::You, UPDATED),
            None => Err(format!(
                "the project keeps no arrangement for it under .polywright/{ARRANGEMENTS_DIR}, so \
                 there is nothing to make it from again"
            )),
        };
        match done {
            Ok(()) => tracing::info!(%panel, "a panel was compiled again from its arrangement"),
            Err(why) => {
                let message = format!("The panel \"{panel}\" was left as it was: {why}");
                let error = PanelError::new(ErrorCode::OutOfScope, message)
                    .at(Where::new().panel(panel))
                    .expected(
                        "an arrangement that compiles against the project's kinds as they are",
                    );
                self.refused(panel, vec![error]);
            }
        }
    }

    /// set_panel: compile the arrangement `args` gives and keep it as the
    /// panel of its id, and say what was made or changed, or what in it
    /// doesn't fit the project. With what is said: the arrangement kept,
    /// and whether it changed a panel that was there.
    pub(crate) fn set_panel(
        &self,
        args: &SetPanelArgs,
    ) -> Result<(String, Arrangement, bool), String> {
        // What the call left out is left out here too, so reading it says
        // which part of an arrangement is missing.
        let mut written = serde_json::json!({
            "id": args.id,
            "title": args.title,
            "description": args.description,
            "layout": args.layout,
            "areas": args.areas,
        });
        let fields = written.as_object_mut().into_iter();
        fields.for_each(|fields| fields.retain(|_, value| !value.is_null()));
        let arrangement: Arrangement = serde_json::from_value(written)
            .map_err(|error| format!("That doesn't read as an arrangement: {error}"))?;
        let id = arrangement.id.clone();
        let had = self.panel_state(&id).is_some();
        let summary = match args.summary.trim() {
            "" => "arranged by the Project Agent",
            summary => summary,
        };
        self.save_arrangement(&arrangement, ChangedBy::Agent, summary)
            .map_err(|why| {
                format!(
                    "Nothing was saved: the arrangement doesn't fit the project. Fix these and \
                     call set_panel again.\n{why}"
                )
            })?;
        let said = match had {
            true => format!(
                "Changed the panel \"{id}\". The version before is kept, so restore_panel puts \
                 it back."
            ),
            false => format!("Made the panel \"{id}\", \"{}\".", arrangement.title),
        };
        Ok((said, arrangement, had))
    }
}

/// Whether any of `areas`, or of the areas nested in them, shows `kind`.
pub(crate) fn shows(areas: &[Area], kind: &str) -> bool {
    areas.iter().any(|area| {
        area.list.as_deref() == Some(kind)
            || area.item.as_deref() == Some(kind)
            || shows(&area.areas, kind)
    })
}

#[cfg(test)]
mod tests;

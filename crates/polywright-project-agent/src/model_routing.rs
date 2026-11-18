//! Choosing each stage's model in the worker
//! ([`polywright_core::capability::routing`]), the models runs showed
//! unfit for a purpose, Settings' "Find a model for…", and the routing
//! tables PolyWright no longer keeps.
//!
//! Leviath holds every model and provider. PolyWright records no choice of
//! its own: a stage runs on what its blueprint declares, or on the
//! resolver's pick over Leviath's catalog. When nothing fits, the user is
//! offered a provider to connect in Leviath, or the provider scout.

use polywright_core::clock::Timestamp;
use std::sync::Arc;

use polywright_core::MARKER_DIR;
use polywright_core::capability::resolve::{Catalog, Scope, StageNeed};
use polywright_core::capability::routing::{self, RetiredRule, Routed, UnfitMarks};
use polywright_core::capability::tools_refused;
use polywright_core::capability::{CapabilityStatus, ContentNeed};
use polywright_core::worker::{Event, NoticeLevel, Subject};

use crate::capabilities::Snapshot;
use crate::service::Service;

/// What a request raised from Settings is for.
pub(crate) const FROM_SETTINGS: &str = "Settings";

/// What the one notice about the retired routing tables says before the
/// rules it dropped.
pub(crate) const RETIRED: &str = "PolyWright no longer keeps routing rules of its own: Leviath \
    holds your models and providers, and each agent's blueprint names the models its stages use. \
    These rules were dropped:";

/// What the notice says after the rules.
pub(crate) const RETIRED_NEXT: &str = "To use a model for some content, connect its provider in \
    Leviath, or use Find a model in Settings, Models & media.";

impl Service {
    /// The models runs showed cannot do a purpose: none without project
    /// state, or (with a warning) when they can't be read.
    pub(crate) fn unfit_marks(&self) -> UnfitMarks {
        if !self.store.exists() {
            return UnfitMarks::default();
        }
        routing::load(&self.project.root.join(MARKER_DIR)).unwrap_or_else(|problem| {
            self.warn(problem);
            UnfitMarks::default()
        })
    }

    /// What a dispatch orders the models of `needs`' stages by: the
    /// project's unfit marks, with each model whose provider refused the
    /// tools a media stage sends, on this machine, marked until that lapses
    /// ([`polywright_core::capability::tools_refused`]).
    pub(crate) fn dispatch_unfit(&self, needs: &[StageNeed]) -> UnfitMarks {
        let refused = self.user_settings().tools_refused;
        tools_refused::as_marks(&refused, needs, self.unfit_marks(), Timestamp::now())
    }

    /// Change the unfit marks with `change` and save them.
    pub(crate) fn change_unfit(
        &self,
        change: &mut dyn FnMut(&mut UnfitMarks),
    ) -> Result<(), String> {
        if !self.store.exists() {
            return Err(crate::calls::NO_STATE.to_string());
        }
        let marker = self.project.root.join(MARKER_DIR);
        let mut marks = routing::load(&marker)?;
        change(&mut marks);
        routing::save(&marker, &marks)
    }

    /// The model each of `needs` runs on in `scope`, as `snapshot` says,
    /// never one a run showed cannot do its purpose. Nothing is recorded.
    pub(crate) fn route_stages(
        &self,
        needs: &[StageNeed],
        scope: Scope,
        (models, providers, order): &Snapshot,
    ) -> Vec<Routed> {
        let unfit = self.unfit_marks();
        let catalog = Catalog {
            models,
            providers,
            order,
        };
        needs
            .iter()
            .map(|need| routing::resolve_routed(need, &catalog, scope, &unfit))
            .collect()
    }

    /// FindModel: open a capability request for `need`. A provider Leviath
    /// knows that has a model for it is offered; otherwise the request
    /// offers the provider scout, even when a model set up handles it, since
    /// the user asked for one.
    pub(crate) fn find_model(self: &Arc<Self>, need: ContentNeed) {
        let status = match self.capability_status(std::slice::from_ref(&need)) {
            Ok(status @ CapabilityStatus::NeedsProvider { .. }) => status,
            Ok(_) => CapabilityStatus::Unknown,
            Err(problem) => {
                return self.refuse_with(NoticeLevel::Warning, Subject::Settings, problem);
            }
        };
        let current = self.state().current.clone();
        let conversation = current.unwrap_or_else(|| self.open_conversation());
        // The user asks for it: a no they gave it before is over.
        self.forget_declined(std::slice::from_ref(&need));
        self.raise(
            &conversation,
            FROM_SETTINGS.to_string(),
            vec![need],
            status,
            None,
        );
    }

    /// Stop using the routing tables PolyWright once kept: the user's rules
    /// leave their settings, the project's `.polywright/models.toml` goes,
    /// its unfit marks moving to their own file, and one notice lists the
    /// rules dropped. Once they are gone there is nothing to say again.
    pub(crate) fn retire_routing(&self) {
        let mut dropped: Vec<(RetiredRule, &str)> = Vec::new();
        let mut unfit = Vec::new();
        if let Ok(mut settings) = self.settings.load()
            && !settings.routing.is_empty()
        {
            let retired = std::mem::take(&mut settings.routing);
            dropped.extend(retired.rules.into_iter().map(|rule| (rule, "yours")));
            unfit.extend(retired.unfit);
            if let Err(error) = self.settings.save(&settings) {
                self.warn(format!("Could not save your settings: {error}"));
            }
        }
        let marker = self.project.root.join(MARKER_DIR);
        let mut retire_file = false;
        match routing::load_retired(&marker) {
            Ok(Some(retired)) if self.store.exists() => {
                dropped.extend(
                    retired
                        .rules
                        .into_iter()
                        .map(|rule| (rule, "this project's")),
                );
                unfit.extend(retired.unfit);
                retire_file = true;
            }
            Ok(_) => {}
            Err(problem) => self.warn(problem),
        }
        // The marks move first: the old file goes only once they are safe.
        let moved = match unfit.is_empty() || !self.store.exists() {
            true => Ok(()),
            false => self.change_unfit(&mut |marks| {
                for mark in &unfit {
                    marks.mark_unfit(&mark.model, &mark.purpose, &mark.reason);
                }
            }),
        };
        let removed = moved.and_then(|()| match retire_file {
            true => std::fs::remove_file(marker.join(routing::RETIRED_FILE))
                .map_err(|error| format!("Couldn't remove {}: {error}", routing::RETIRED_FILE)),
            false => Ok(()),
        });
        if let Err(problem) = removed {
            self.warn(problem);
        }
        if dropped.is_empty() {
            return;
        }
        let listed: Vec<String> = dropped
            .iter()
            .map(|(rule, whose)| format!("{} ({whose})", rule.describe()))
            .collect();
        self.emit(Event::Notice {
            level: NoticeLevel::Info,
            text: format!("{RETIRED} {}. {RETIRED_NEXT}", listed.join("; ")),
        });
    }
}

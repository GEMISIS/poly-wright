//! The routing tables in the worker: reading and changing them for the
//! settings screens, and choosing each stage's model under them
//! ([`polywright_core::capability::routing`]).
//!
//! The user's own table is kept in their settings, the project's in
//! `.polywright/models.toml`. Every automatic choice made for an agent's
//! stage, or for PolyWright's own work, is recorded in the project's table,
//! so the user can see it and change it.

use chrono::Utc;
use polywright_core::MARKER_DIR;
use polywright_core::Secret;
use polywright_core::capability::resolve::{Catalog, Scope, StageNeed, pin_meta};
use polywright_core::capability::routing::{
    self, MediaRouting, RouteRule, Routed, RoutingLevel, RoutingView, RuleSource,
};
use polywright_core::capability::{ConnectHow, Direction, ModelInfo};
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door, Impact};
use polywright_core::worker::{Event, NoticeLevel, Subject};

use crate::capabilities::{Snapshot, plain};
use crate::service::Service;
use crate::specialists::user_decision;

/// Why the routing settings refuse to connect something: only a provider
/// Leviath already supports, by key or sign-in, is set up from there.
pub(crate) const ONLY_KNOWN: &str =
    "Only a provider the task runner already supports can be set up from Settings.";

impl Service {
    /// The project's table and the user's own. The project's is empty
    /// without project state, or (with a warning) when it can't be read.
    pub(crate) fn routing_tables(&self) -> (MediaRouting, MediaRouting) {
        let user = self.user_settings().routing;
        if !self.store.exists() {
            return (MediaRouting::default(), user);
        }
        let project =
            routing::load(&self.project.root.join(MARKER_DIR)).unwrap_or_else(|problem| {
                self.warn(problem);
                MediaRouting::default()
            });
        (project, user)
    }

    /// LoadRouting: both tables and what is in effect.
    pub(crate) fn load_routing(&self) {
        let (project, user) = self.routing_tables();
        self.emit(Event::Routing(Box::new(RoutingView::of(project, user))));
    }

    /// SetRouteRule: check `rule`, keep it as the user's own in `level`'s
    /// table, and show the tables.
    pub(crate) fn set_route_rule(&self, level: RoutingLevel, rule: RouteRule) {
        if let Err(problem) = routing::validate(&rule) {
            return self.refuse_with(NoticeLevel::Warning, Subject::Settings, problem);
        }
        let rule = RouteRule {
            mime: rule.mime.trim().to_string(),
            models: rule
                .models
                .iter()
                .map(|model| model.trim().to_string())
                .filter(|model| !model.is_empty())
                .collect(),
            source: RuleSource::User,
            decided_at: Utc::now(),
            ..rule
        };
        self.change_table(level, &mut |table| table.set(rule.clone()));
    }

    /// ClearRouteRule: take a rule out of `level`'s table.
    pub(crate) fn clear_route_rule(
        &self,
        level: RoutingLevel,
        (mime, direction, scope): (&str, Direction, Scope),
    ) {
        self.change_table(level, &mut |table| {
            table.clear(mime, direction, scope);
        });
    }

    /// Change `level`'s table with `change`, save it, and show the tables;
    /// a table that can't be saved is refused.
    fn change_table(&self, level: RoutingLevel, change: &mut dyn FnMut(&mut MediaRouting)) {
        let saved = match level {
            RoutingLevel::User => {
                let mut settings = self.user_settings();
                change(&mut settings.routing);
                self.settings
                    .save(&settings)
                    .map_err(|error| format!("Could not save your settings: {error}"))
            }
            RoutingLevel::Project => self.change_project_table(change),
        };
        match saved {
            Ok(()) => self.load_routing(),
            Err(problem) => self.refuse_with(NoticeLevel::Error, Subject::Settings, problem),
        }
    }

    /// Change the project's table with `change` and save it.
    pub(crate) fn change_project_table(
        &self,
        change: &mut dyn FnMut(&mut MediaRouting),
    ) -> Result<(), String> {
        if !self.store.exists() {
            return Err(crate::calls::NO_STATE.to_string());
        }
        let marker = self.project.root.join(MARKER_DIR);
        let mut table = routing::load(&marker)?;
        change(&mut table);
        routing::save(&marker, &table)
    }

    /// ListRouteCandidates: every model Leviath knows that could handle
    /// `mime` in `direction`, for `scope`.
    pub(crate) fn list_route_candidates(
        &self,
        (mime, direction, scope): (String, Direction, Scope),
    ) {
        let (models, providers) = match self.snapshot() {
            Ok((models, providers, order)) => {
                let catalog = Catalog {
                    models: &models,
                    providers: &providers,
                    order: &order,
                };
                let found: Vec<ModelInfo> = routing::candidates(&mime, direction, scope, &catalog);
                let used: Vec<_> = providers
                    .iter()
                    .filter(|provider| found.iter().any(|model| model.provider == provider.id))
                    .cloned()
                    .collect();
                (found, used)
            }
            Err(problem) => {
                return self.refuse_with(NoticeLevel::Warning, Subject::Settings, problem);
            }
        };
        self.emit(Event::RouteCandidates {
            mime,
            direction,
            scope,
            models,
            providers,
        });
    }

    /// ConnectRouteProvider: connect a provider Leviath supports, for the
    /// routing settings, and say so; connecting it is the user's one-way
    /// door, recorded as their decision.
    pub(crate) fn connect_route_provider(&self, how: ConnectHow, key: Option<Secret>) {
        let provider = match &how {
            ConnectHow::ApiKey { provider, .. } | ConnectHow::SignIn { provider } => {
                provider.clone()
            }
            ConnectHow::Endpoint { .. } | ConnectHow::Script { .. } => {
                let problem = ONLY_KNOWN.to_string();
                return self.refuse_with(NoticeLevel::Warning, Subject::Settings, problem);
            }
        };
        let outcome = match self.runtime.block_on(self.backend.connect(how, key)) {
            Ok(outcome) => outcome,
            Err(error) => {
                let problem = format!("Couldn't connect {provider}: {}", plain(&error));
                return self.refuse_with(NoticeLevel::Error, Subject::Settings, problem);
            }
        };
        let record = user_decision(
            None,
            format!("Connect {provider} for the models it offers"),
            format!("Connect {provider}"),
            (Door::OneWay, DecisionCategory::Environment, Impact::High),
            DecisionStatus::Accepted,
            None,
        );
        self.record_decision(&mut self.state(), record);
        self.emit(Event::ProviderConnected(outcome));
    }

    /// Put Meta's own API first for every Muse model `graph` names bare,
    /// when the user has Meta set up and it serves the model; the bare name
    /// stays behind it as the fallback. A graph is left as it is when what
    /// the task runner offers cannot be read.
    pub(crate) fn meta_first(&self, graph: &mut serde_json::Value) {
        if let Ok((models, providers, order)) = self.snapshot() {
            let catalog = Catalog {
                models: &models,
                providers: &providers,
                order: &order,
            };
            pin_meta(graph, &catalog);
        }
    }

    /// The model each of `needs` runs on in `scope`, under the routing
    /// tables, as `snapshot` says. A fresh automatic choice is recorded in
    /// the project's table.
    pub(crate) fn route_stages(
        &self,
        needs: &[StageNeed],
        scope: Scope,
        (models, providers, order): &Snapshot,
    ) -> Vec<Routed> {
        let (project, user) = self.routing_tables();
        let catalog = Catalog {
            models,
            providers,
            order,
        };
        let routed: Vec<Routed> = needs
            .iter()
            .map(|need| routing::resolve_routed(need, &catalog, scope, (&project, &user)))
            .collect();
        let fresh: Vec<RouteRule> = routed.iter().filter_map(|r| r.record.clone()).collect();
        if !fresh.is_empty() && self.store.exists() {
            let saved = self.change_project_table(&mut |table| {
                for rule in &fresh {
                    table.record(rule.clone());
                }
            });
            if let Err(problem) = saved {
                self.warn(problem);
            }
        }
        routed
    }
}

//! The routing table: which models handle which content, on the way in and
//! on the way out, for PolyWright itself and for its agents' stages.
//!
//! The table is visible and editable at two levels: the user's own (in
//! their settings, for every project) and the project's (committed in
//! `.polywright/models.toml`). A rule the user writes is
//! [`RuleSource::User`]; every choice the resolver makes on its own is
//! recorded in the project's table as [`RuleSource::Auto`], with why, so the
//! user can see it and change it. Precedence, per content type, direction
//! and use ([`effective`], [`resolve_routed`]):
//!
//! 1. the project's user rule;
//! 2. the user's own rule;
//! 3. the project's automatic rule, kept while it still routes;
//! 4. a fresh choice ([`super::resolve::resolve`]), which is then recorded.
//!
//! A rule made for a purpose (`music`) governs only needs with that purpose,
//! so a speech rule and a music rule for `audio/*` live side by side. A rule
//! the user writes names no purpose and governs every need of its type. A
//! kept automatic choice is checked again each time ([`resolve_routed`]): it
//! is replaced when its model is known not to serve the need's purpose, or
//! is unverified while a verified model is set up. A model a run showed
//! cannot do a purpose is recorded in [`MediaRouting::unfit`] and is no
//! longer chosen for it.
//!
//! A rule for PolyWright's own work ([`Scope::InApp`]) names only Meta's
//! Muse models ([`validate`]).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::purposes::{self, Fitness};
use super::resolve::{
    Catalog, Scope, StageNeed, StagePick, bare_id, is_muse, kept_reason, reason_in, resolve,
};
use super::{
    ContentNeed, Direction, ModelInfo, ModelRoute, ProviderOffer, connect_how, handles, matches,
    suits_all,
};

/// Who wrote a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleSource {
    /// The user chose it; nothing automatic overwrites it.
    User,
    /// The resolver chose it, and recorded why.
    Auto,
}

/// Which table a rule is kept in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoutingLevel {
    /// This project's, committed with it.
    Project,
    /// The user's own, for every project.
    User,
}

/// One rule: the models to use, best first, for one content type in one
/// direction and one use.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RouteRule {
    /// The mime pattern, such as `video/*` or `image/png`.
    pub mime: String,
    /// Whether the model reads it or writes it.
    pub direction: Direction,
    /// Whose work it is for.
    #[serde(rename = "use")]
    pub scope: Scope,
    /// The models, best first, each bare or `provider/model`, as Leviath
    /// names them.
    pub models: Vec<String>,
    /// Who chose it.
    pub source: RuleSource,
    /// Why, in a sentence.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
    /// When it was chosen.
    pub decided_at: DateTime<Utc>,
    /// What the media is for, when the rule was made for one purpose
    /// (`music`); `None` governs every need of its type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
}

/// A model a run showed cannot do a purpose, though its types fit.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct UnfitModel {
    /// The model id, as the provider names it.
    pub model: String,
    /// The purpose it failed.
    pub purpose: String,
    /// What the provider said, in a sentence.
    pub reason: String,
    /// When it was marked.
    pub decided_at: DateTime<Utc>,
}

impl RouteRule {
    /// Whether it is the rule for `mime`, `direction` and `scope`.
    pub fn is_for(&self, mime: &str, direction: Direction, scope: Scope) -> bool {
        self.mime.trim().eq_ignore_ascii_case(mime.trim())
            && self.direction == direction
            && self.scope == scope
    }

    /// Whether it is the rule for the same content, direction, use and
    /// purpose as `other`.
    fn same_slot(&self, other: &RouteRule) -> bool {
        self.is_for(&other.mime, other.direction, other.scope) && self.purpose == other.purpose
    }

    /// Whether it governs a need for `mime`: its pattern covers it, and it
    /// names the need's purpose, or names none and some model it names is
    /// not known unfit for the need's purpose.
    fn governs(
        &self,
        mime: &str,
        (direction, scope): (Direction, Scope),
        purpose: Option<&str>,
    ) -> bool {
        self.direction == direction
            && self.scope == scope
            && matches(&self.mime, mime)
            && (self.purpose.as_deref() == purpose || self.open_to(purpose))
    }

    /// Whether it names no purpose and so covers `purpose`, unless every
    /// model it names is known unfit to make it.
    fn open_to(&self, purpose: Option<&str>) -> bool {
        let unfit = |purpose: &str| {
            self.models
                .iter()
                .all(|model| purposes::fitness(model, purpose) == Fitness::Unfit)
        };
        self.purpose.is_none() && !purpose.is_some_and(unfit)
    }
}

/// A routing table: one level's rules.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaRouting {
    /// Its rules, at most one per content type, direction and use.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<RouteRule>,
    /// Models a run showed cannot do a purpose.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unfit: Vec<UnfitModel>,
}

impl MediaRouting {
    /// Whether it has no rules and no unfit models.
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty() && self.unfit.is_empty()
    }

    /// Record that `model` cannot do `purpose`, and why. Whether that was
    /// news: the model was not marked for it already.
    pub fn mark_unfit(&mut self, model: &str, purpose: &str, reason: &str) -> bool {
        let purpose = purposes::normalize(purpose);
        if self.is_unfit(model, &purpose) {
            return false;
        }
        self.unfit.push(UnfitModel {
            model: bare(model),
            purpose,
            reason: reason.to_string(),
            decided_at: Utc::now(),
        });
        true
    }

    /// Whether `model` was marked as unable to do `purpose`.
    pub fn is_unfit(&self, model: &str, purpose: &str) -> bool {
        let (model, purpose) = (bare(model), purposes::normalize(purpose));
        self.unfit
            .iter()
            .any(|mark| mark.model == model && mark.purpose == purpose)
    }

    /// The rule for `mime`, `direction` and `scope`, exactly.
    pub fn find(&self, mime: &str, direction: Direction, scope: Scope) -> Option<&RouteRule> {
        self.rules
            .iter()
            .find(|rule| rule.is_for(mime, direction, scope))
    }

    /// Put `rule` in, in place of the one for the same content, direction
    /// and use.
    pub fn set(&mut self, rule: RouteRule) {
        match self.rules.iter_mut().find(|known| known.same_slot(&rule)) {
            Some(known) => *known = rule,
            None => self.rules.push(rule),
        }
    }

    /// Take out the rules for `mime`, `direction` and `scope`, whatever their
    /// purpose; whether there was one.
    pub fn clear(&mut self, mime: &str, direction: Direction, scope: Scope) -> bool {
        let before = self.rules.len();
        self.rules
            .retain(|rule| !rule.is_for(mime, direction, scope));
        self.rules.len() != before
    }

    /// Record an automatic choice: never over a user's rule, and only when
    /// it changes something. Whether it did.
    ///
    /// A rule made for a purpose also takes out an automatic one for the
    /// same content that names no purpose and whose first model is known not
    /// to serve it: the stale choice it replaces.
    pub fn record(&mut self, rule: RouteRule) -> bool {
        let stale = |known: &RouteRule| {
            let unfit = |purpose: &String| {
                known.models.first().is_some_and(|model| {
                    purposes::fitness(model, purpose) == Fitness::Unfit
                        || self.is_unfit(model, purpose)
                })
            };
            known.source == RuleSource::Auto
                && known.purpose.is_none()
                && known.is_for(&rule.mime, rule.direction, rule.scope)
                && rule.purpose.as_ref().is_some_and(unfit)
        };
        let before = self.rules.len();
        let dropped: Vec<bool> = self.rules.iter().map(stale).collect();
        let mut flags = dropped.iter();
        self.rules
            .retain(|_| !flags.next().copied().unwrap_or(false));
        let removed = self.rules.len() != before;
        match self.rules.iter().find(|known| known.same_slot(&rule)) {
            Some(known) if known.source == RuleSource::User => removed,
            Some(known) if known.models == rule.models => removed,
            _ => {
                self.set(rule);
                true
            }
        }
    }

    /// The first rule from `source` whose pattern covers `mime`.
    fn governing(
        &self,
        mime: &str,
        (direction, scope): (Direction, Scope),
        purpose: Option<&str>,
        source: RuleSource,
    ) -> Option<&RouteRule> {
        self.rules.iter().find(|rule| {
            rule.source == source
                && rule.governs(mime, (direction, scope), purpose)
                && (source == RuleSource::User || rule.purpose.as_deref() == purpose)
        })
    }
}

/// Why `rule` can't be kept, if it can't: it names no model, its pattern is
/// not a mime pattern, or it is for PolyWright's own work and names a model
/// that is not one of Meta's Muse models.
pub fn validate(rule: &RouteRule) -> Result<(), String> {
    let mime = rule.mime.trim();
    let shaped = mime
        .split_once('/')
        .is_some_and(|(kind, sub)| !kind.is_empty() && !sub.is_empty());
    if !shaped {
        return Err(format!(
            "\"{mime}\" is not a content type: write it as type/subtype, such as video/mp4 or \
             image/*."
        ));
    }
    if rule.models.iter().all(|model| model.trim().is_empty()) {
        return Err("Name at least one model.".to_string());
    }
    if rule.scope == Scope::InApp {
        let others: Vec<&str> = rule
            .models
            .iter()
            .map(|model| model.trim())
            .filter(|model| !bare_id(model).starts_with("muse-"))
            .collect();
        if !others.is_empty() {
            return Err(format!(
                "PolyWright itself runs on Meta's Muse models only, so {} can't be used here. \
                 Set it for agents instead.",
                others.join(", ")
            ));
        }
    }
    Ok(())
}

/// One rule in effect, and the table it comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectiveRule {
    /// The rule.
    pub rule: RouteRule,
    /// Where it is kept.
    pub level: RoutingLevel,
}

/// Every rule in effect, by precedence: the project's user rules, then the
/// user's own, then the project's automatic ones, each content type,
/// direction and use once.
pub fn effective(project: &MediaRouting, user: &MediaRouting) -> Vec<EffectiveRule> {
    let ranked = [
        (project, RuleSource::User, RoutingLevel::Project),
        (user, RuleSource::User, RoutingLevel::User),
        (project, RuleSource::Auto, RoutingLevel::Project),
    ];
    let mut out: Vec<EffectiveRule> = Vec::new();
    for (table, source, level) in ranked {
        for rule in table.rules.iter().filter(|rule| rule.source == source) {
            let taken = out.iter().any(|known| {
                known.rule.same_slot(rule)
                    || (known.rule.source == RuleSource::User
                        && known.rule.purpose.is_none()
                        && known.rule.is_for(&rule.mime, rule.direction, rule.scope))
            });
            if !taken {
                out.push(EffectiveRule {
                    rule: rule.clone(),
                    level,
                });
            }
        }
    }
    out
}

/// The content a stage's model is chosen by: what it writes, else what it
/// reads, the first type of it.
pub fn governing(need: &StageNeed) -> Option<(String, Direction)> {
    let written = need
        .writes
        .first()
        .map(|mime| (mime.clone(), Direction::Write));
    written.or_else(|| {
        need.reads
            .first()
            .map(|mime| (mime.clone(), Direction::Read))
    })
}

/// A stage's pick under the routing tables, and the automatic choice to
/// record in the project's table when one was made fresh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Routed {
    /// The pick.
    pub pick: StagePick,
    /// Why, in a sentence.
    pub reason: String,
    /// The rule that decided it, and its table, when one did.
    pub from: Option<RoutingLevel>,
    /// A fresh automatic choice, for the project's table.
    pub record: Option<RouteRule>,
}

/// The model `need` runs on in `scope`, under `project`'s and `user`'s
/// rules (see the module docs for the precedence), as `catalog` says.
pub fn resolve_routed(
    need: &StageNeed,
    catalog: &Catalog<'_>,
    scope: Scope,
    (project, user): (&MediaRouting, &MediaRouting),
) -> Routed {
    let purpose = need.purpose.as_deref();
    let Some((mime, direction)) = governing(need) else {
        let pick = resolve(need, catalog, scope);
        let reason = reason_in(need, &pick, catalog);
        return Routed {
            pick,
            reason,
            from: None,
            record: None,
        };
    };
    let chosen = [
        (project, RuleSource::User, RoutingLevel::Project),
        (user, RuleSource::User, RoutingLevel::User),
    ];
    for (table, source, level) in chosen {
        let rule = table.governing(&mime, (direction, scope), purpose, source);
        if let Some(pick) = rule.and_then(|rule| by_rule(rule, catalog, need)) {
            return Routed {
                pick,
                reason: format!("{} runs on what your rules name for {mime}.", need.stage),
                from: Some(level),
                record: None,
            };
        }
    }
    // A choice made before is kept while it still routes and fits. Its
    // recorded reason was written for the stage it was first made for, so
    // the reason is said again for this one.
    // A model a run showed cannot do the purpose is no longer a choice.
    let kept: Vec<ModelInfo> = catalog
        .models
        .iter()
        .filter(|model| {
            !purpose.is_some_and(|purpose| {
                project.is_unfit(&model.model, purpose) || user.is_unfit(&model.model, purpose)
            })
        })
        .cloned()
        .collect();
    let catalog = &Catalog {
        models: &kept,
        providers: catalog.providers,
        order: catalog.order,
    };
    let sticky = project.governing(&mime, (direction, scope), purpose, RuleSource::Auto);
    if let Some(pick) = sticky.and_then(|rule| still_fits(rule, need, catalog)) {
        return Routed {
            reason: kept_reason(need, &pick, catalog),
            pick,
            from: Some(RoutingLevel::Project),
            record: None,
        };
    }
    let pick = resolve(need, catalog, scope);
    let reason = reason_in(need, &pick, catalog);
    let record = Some(pick.names())
        .filter(|names| !names.is_empty() && pick.route().is_some())
        .map(|models| RouteRule {
            mime,
            direction,
            scope,
            models,
            source: RuleSource::Auto,
            reason: reason.clone(),
            decided_at: Utc::now(),
            purpose: need.purpose.as_deref().map(purposes::normalize),
        });
    Routed {
        pick,
        reason,
        from: None,
        record,
    }
}

/// The pick a user's `rule` makes: its first model the user has set up, or
/// an offer to connect the provider of its first model Leviath knows but
/// has not set up; `None` when Leviath knows none of them. A model known
/// unfit for the need's purpose is never picked, whatever the rule says.
fn by_rule(rule: &RouteRule, catalog: &Catalog<'_>, need: &StageNeed) -> Option<StagePick> {
    let content = need.content();
    let known: Vec<(&str, &ModelInfo)> = rule
        .models
        .iter()
        .flat_map(|name| {
            named(name, catalog)
                .into_iter()
                .map(move |model| (name.as_str(), model))
        })
        .filter(|(_, model)| suits_all(model, &content) != Fitness::Unfit)
        .collect();
    if let Some((name, model)) = known.iter().find(|(_, model)| model.configured) {
        return Some(StagePick::Model {
            route: ModelRoute {
                provider: model.provider.clone(),
                model: model.model.clone(),
            },
            bare: !name.contains('/'),
        });
    }
    known.iter().find_map(|(_, model)| {
        let provider = catalog.providers.iter().find(|p| p.id == model.provider)?;
        Some(StagePick::Connect {
            offer: ProviderOffer {
                provider: provider.clone(),
                models: vec![(*model).clone()],
                how: connect_how(provider)?,
            },
        })
    })
}

/// A model id without a gateway's `vendor/` prefix.
fn bare(model: &str) -> String {
    bare_id(model).to_string()
}

/// The models of `catalog` that `name` names: `provider/model` exactly, or
/// a bare id on any provider, the user's order first.
fn named<'a>(name: &str, catalog: &Catalog<'a>) -> Vec<&'a ModelInfo> {
    let name = name.trim();
    let mut found: Vec<&ModelInfo> = catalog
        .models
        .iter()
        .filter(|model| match name.split_once('/') {
            Some((provider, id)) if model.provider == provider => model.model == id,
            _ => model.model == name || bare_id(&model.model) == name,
        })
        .collect();
    found.sort_by_key(|model| {
        catalog
            .order
            .iter()
            .position(|provider| *provider == model.provider)
            .unwrap_or(catalog.order.len())
    });
    found
}

/// The pick an automatic `rule` still makes for `need`: its model, when it
/// is set up and handles everything `need` does.
fn still_fits(rule: &RouteRule, need: &StageNeed, catalog: &Catalog<'_>) -> Option<StagePick> {
    let name = rule.models.first()?;
    let content = need.content();
    let model = named(name, catalog)
        .into_iter()
        .find(|model| model.configured && handles(model, &content))?;
    // A model its family is known not to fit never gets here: `handles`
    // refuses it, so an old automatic rule never keeps one pinned.
    // A model nothing is known to make the purpose is kept only while no
    // model made for it is set up.
    if need.purpose.is_some() && suits_all(model, &content) != Fitness::Verified {
        let better = catalog.models.iter().any(|known| {
            known.configured
                && handles(known, &content)
                && suits_all(known, &content) == Fitness::Verified
        });
        if better {
            return None;
        }
    }
    Some(StagePick::Model {
        route: ModelRoute {
            provider: model.provider.clone(),
            model: model.model.clone(),
        },
        bare: !name.contains('/'),
    })
}

/// Every model Leviath knows that can handle `mime` in `direction`, for a
/// rule in `scope`: Meta's Muse models alone for PolyWright's own work.
/// Set-up models first, then the user's order, as the catalog lists them
/// otherwise.
pub fn candidates(
    mime: &str,
    direction: Direction,
    scope: Scope,
    catalog: &Catalog<'_>,
) -> Vec<ModelInfo> {
    let need = ContentNeed {
        mime: mime.to_string(),
        direction,
        why: String::new(),
        purpose: None,
    };
    let mut fitting: Vec<&ModelInfo> = catalog
        .models
        .iter()
        .filter(|model| scope == Scope::Agent || is_muse(model))
        .filter(|model| handles(model, std::slice::from_ref(&need)))
        .collect();
    fitting.sort_by_key(|model| {
        let place = catalog
            .order
            .iter()
            .position(|provider| *provider == model.provider)
            .unwrap_or(catalog.order.len());
        (!model.configured, place)
    });
    fitting.into_iter().cloned().collect()
}

/// Both tables and what is in effect, for the settings screens.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutingView {
    /// Every rule in effect, with its table ([`effective`]).
    pub effective: Vec<EffectiveRule>,
    /// The project's table.
    pub project: MediaRouting,
    /// The user's own.
    pub user: MediaRouting,
}

impl RoutingView {
    /// The view of `project` and `user`.
    pub fn of(project: MediaRouting, user: MediaRouting) -> Self {
        Self {
            effective: effective(&project, &user),
            project,
            user,
        }
    }
}

/// The project's table, in its `.polywright/` folder.
pub const ROUTING_FILE: &str = "models.toml";

/// The project table kept in `marker` (a project's `.polywright/` folder):
/// empty when there is none yet.
pub fn load(marker: &std::path::Path) -> Result<MediaRouting, String> {
    let path = marker.join(ROUTING_FILE);
    let text = crate::files::read_if_exists(&path)
        .map_err(|error| format!("Couldn't read {}: {error}", path.display()))?;
    match text {
        Some(text) => toml::from_str(&text)
            .map_err(|error| format!("{} is not a routing table: {error}", path.display())),
        None => Ok(MediaRouting::default()),
    }
}

/// Write `table` as the project table in `marker`.
pub fn save(marker: &std::path::Path, table: &MediaRouting) -> Result<(), String> {
    let path = marker.join(ROUTING_FILE);
    // Strings, enums and a timestamp: nothing in it can fail to serialize.
    let text = toml::to_string_pretty(table).expect("a routing table serializes");
    crate::files::write_atomic(&path, text.as_bytes())
        .map_err(|error| format!("Couldn't write {}: {error}", path.display()))
}

#[cfg(test)]
mod tests;

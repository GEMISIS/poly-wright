//! Choosing a model for a stage whose blueprint names none, and what runs
//! showed a model cannot do.
//!
//! Leviath holds every model and provider: PolyWright keeps no routing
//! table of its own. A stage's model is the resolver's pick over Leviath's
//! catalog ([`super::resolve::resolve`]), less the models a run showed
//! cannot do the stage's purpose ([`UnfitMarks`], kept in the project's
//! `.polywright/unfit.toml`). When nothing set up fits, the pick is a
//! provider to connect, or nothing, and the provider scout finds one.
//!
//! PolyWright once kept two tables of its own, the user's
//! (`[[routing.rules]]` in their settings) and the project's
//! (`.polywright/models.toml`). They are no longer applied: [`Retired`]
//! reads them only to say which rules were dropped, once.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::purposes;
use super::resolve::{Catalog, Scope, StageNeed, StagePick, bare_id, is_muse, reason_in, resolve};
use super::{ContentNeed, Direction, ModelInfo, handles};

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
    /// When the mark lapses: a model its provider couldn't serve for a
    /// while may be back. A mark without one (a refusal, a retired model,
    /// or any mark written before marks could lapse) holds for good.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<DateTime<Utc>>,
}

impl UnfitModel {
    /// Whether the mark still holds at `now`.
    pub fn holds_at(&self, now: DateTime<Utc>) -> bool {
        self.until.is_none_or(|until| now < until)
    }

    /// Whether it marks `model` (bare) for `purpose` (normalized) at `now`.
    pub fn marks(&self, model: &str, purpose: &str, now: DateTime<Utc>) -> bool {
        self.model == model && self.purpose == purpose && self.holds_at(now)
    }
}

/// The models runs showed cannot do a purpose.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnfitMarks {
    /// One mark per model and purpose.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unfit: Vec<UnfitModel>,
}

impl UnfitMarks {
    /// Record that `model` cannot do `purpose`, and why, for good. Whether
    /// that was news: the model was not marked for good already.
    pub fn mark_unfit(&mut self, model: &str, purpose: &str, reason: &str) -> bool {
        self.mark_unfit_until(model, purpose, reason, None)
    }

    /// Record that `model` cannot do `purpose`, and why, until `until`
    /// (for good when `None`). A mark that still holds as long is kept, and
    /// that is no news; a lapsed or shorter one is replaced.
    pub fn mark_unfit_until(
        &mut self,
        model: &str,
        purpose: &str,
        reason: &str,
        until: Option<DateTime<Utc>>,
    ) -> bool {
        let (model, purpose) = (bare_id(model).to_string(), purposes::normalize(purpose));
        let now = Utc::now();
        let same = |mark: &UnfitModel| mark.model == model && mark.purpose == purpose;
        let lasts = |mark: &UnfitModel| match (mark.until, until) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(held), Some(wanted)) => held >= wanted,
        };
        if self
            .unfit
            .iter()
            .any(|mark| same(mark) && mark.holds_at(now) && lasts(mark))
        {
            return false;
        }
        self.unfit.retain(|mark| !same(mark));
        self.unfit.push(UnfitModel {
            model,
            purpose,
            reason: reason.to_string(),
            decided_at: now,
            until,
        });
        true
    }

    /// Whether `model` is marked as unable to do `purpose` now: a lapsed
    /// mark counts as none.
    pub fn is_unfit(&self, model: &str, purpose: &str) -> bool {
        let (model, purpose) = (bare_id(model), purposes::normalize(purpose));
        let now = Utc::now();
        self.unfit
            .iter()
            .any(|mark| mark.marks(model, &purpose, now))
    }
}

/// The unfit marks' file, in a project's `.polywright/` folder.
pub const UNFIT_FILE: &str = "unfit.toml";

/// The unfit marks kept in `marker` (a project's `.polywright/` folder):
/// none when there is no file yet.
pub fn load(marker: &std::path::Path) -> Result<UnfitMarks, String> {
    let path = marker.join(UNFIT_FILE);
    let text = crate::files::read_if_exists(&path)
        .map_err(|error| format!("Couldn't read {}: {error}", path.display()))?;
    match text {
        Some(text) => toml::from_str(&text)
            .map_err(|error| format!("{} is not a list of unfit models: {error}", path.display())),
        None => Ok(UnfitMarks::default()),
    }
}

/// Write `marks` as the unfit marks in `marker`.
pub fn save(marker: &std::path::Path, marks: &UnfitMarks) -> Result<(), String> {
    let path = marker.join(UNFIT_FILE);
    // Strings and a timestamp: nothing in it can fail to serialize.
    let text = toml::to_string_pretty(marks).expect("unfit marks serialize");
    crate::files::write_atomic(&path, text.as_bytes())
        .map_err(|error| format!("Couldn't write {}: {error}", path.display()))
}

/// A stage's pick, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Routed {
    /// The pick.
    pub pick: StagePick,
    /// Why, in a sentence.
    pub reason: String,
}

/// The model `need` runs on in `scope`, as `catalog` says, never one
/// `unfit` marks unable to do its purpose.
pub fn resolve_routed(
    need: &StageNeed,
    catalog: &Catalog<'_>,
    scope: Scope,
    unfit: &UnfitMarks,
) -> Routed {
    let purpose = need.purpose.as_deref();
    let kept: Vec<ModelInfo> = catalog
        .models
        .iter()
        .filter(|model| !purpose.is_some_and(|purpose| unfit.is_unfit(&model.model, purpose)))
        .cloned()
        .collect();
    let catalog = &Catalog {
        models: &kept,
        providers: catalog.providers,
        order: catalog.order,
    };
    let pick = resolve(need, catalog, scope);
    let reason = reason_in(need, &pick, catalog);
    Routed { pick, reason }
}

/// Every model set up that an agent's stage making what `need` writes
/// could run on, as `catalog` says: one that puts out each type for the
/// stage's purpose and that `unfit` doesn't mark unable to, in the
/// catalog's order. Empty for a stage that writes nothing. What
/// [`resolve_routed`] picks from, for a stage that makes media.
pub fn makers_of(need: &StageNeed, catalog: &Catalog<'_>, unfit: &UnfitMarks) -> Vec<ModelInfo> {
    let makes: Vec<ContentNeed> = need
        .content()
        .into_iter()
        .filter(|want| want.direction == Direction::Write)
        .collect();
    if makes.is_empty() {
        return Vec::new();
    }
    let purpose = need.purpose.as_deref();
    catalog
        .models
        .iter()
        .filter(|model| model.configured && handles(model, &makes))
        .filter(|model| !purpose.is_some_and(|purpose| unfit.is_unfit(&model.model, purpose)))
        .cloned()
        .collect()
}

/// Every model Leviath knows that can handle `mime` in `direction`, in
/// `scope`: Meta's Muse models alone for PolyWright's own work. Set-up
/// models first, then the user's order, as the catalog lists them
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

/// One rule of a retired routing table, as much of it as the notice that
/// it was dropped needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetiredRule {
    /// The mime pattern, such as `audio/*`.
    #[serde(default)]
    pub mime: String,
    /// The models it named, best first.
    #[serde(default)]
    pub models: Vec<String>,
    /// What the media was for, when it was made for one purpose.
    #[serde(default)]
    pub purpose: Option<String>,
}

impl RetiredRule {
    /// The rule in words, such as `audio/* (music) -> lyria-002`.
    pub fn describe(&self) -> String {
        let purpose = self
            .purpose
            .as_ref()
            .map(|purpose| format!(" ({purpose})"))
            .unwrap_or_default();
        format!(
            "{}{purpose} -> {}",
            self.mime.trim(),
            self.models.join(", ")
        )
    }
}

/// A retired routing table: its rules, which are no longer applied, and
/// the unfit marks it kept, which move to [`UNFIT_FILE`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Retired {
    /// Its rules.
    #[serde(default)]
    pub rules: Vec<RetiredRule>,
    /// Its unfit marks.
    #[serde(default)]
    pub unfit: Vec<UnfitModel>,
}

impl Retired {
    /// Whether it holds nothing.
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty() && self.unfit.is_empty()
    }
}

/// The project's retired routing table, in its `.polywright/` folder.
pub const RETIRED_FILE: &str = "models.toml";

/// The retired project table in `marker`, if there is one.
pub fn load_retired(marker: &std::path::Path) -> Result<Option<Retired>, String> {
    let path = marker.join(RETIRED_FILE);
    let text = crate::files::read_if_exists(&path)
        .map_err(|error| format!("Couldn't read {}: {error}", path.display()))?;
    text.map(|text| {
        toml::from_str(&text)
            .map_err(|error| format!("{} is not a routing table: {error}", path.display()))
    })
    .transpose()
}

#[cfg(test)]
mod tests;

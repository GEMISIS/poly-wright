//! What the Models & media settings show, worked out from the routing
//! tables alone: each rule's row, grouped by kind of content; where the rule
//! in effect comes from; what clearing one falls back to; which agents use
//! it; and the words for directions, uses, prices and sign-ins.
//!
//! ```ignore
//! Family::of("video/mp4")                // Family::Video
//! source_text(&effective)                // "Project · you", "Editor · you", "Automatic"
//! price_text(&pricing)                   // "$3 in · $15 out per 1M tokens", "$0.04/img"
//! model_name(&candidates, &veo)          // "veo-3.1-fast", or "google/veo-3.1-fast"
//! ```

use polywright_core::capability::resolve::{Scope, bare_id};
use polywright_core::capability::routing::{
    EffectiveRule, MediaRouting, RouteRule, RoutingLevel, RoutingView, RuleSource, effective,
};
use polywright_core::capability::{Direction, ModelInfo, ModelPricing, ProviderAuth, matches};
use polywright_core::specialist::AgentSummary;

use crate::model::routing::RouteKey;

/// A kind of content, which groups the rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Family {
    /// `text/*`.
    Text,
    /// `image/*`.
    Image,
    /// `video/*`.
    Video,
    /// `audio/*`.
    Audio,
    /// `model/*`: 3D models.
    ThreeD,
    /// Everything else, such as `application/pdf` or `*/*`.
    Other,
}

impl Family {
    /// Every family, in the order the settings show them.
    pub(crate) const ALL: [Self; 6] = [
        Self::Text,
        Self::Image,
        Self::Video,
        Self::Audio,
        Self::ThreeD,
        Self::Other,
    ];

    /// The family `mime` is in.
    pub(crate) fn of(mime: &str) -> Self {
        let kind = mime.trim().split('/').next().unwrap_or_default();
        match kind.to_ascii_lowercase().as_str() {
            "text" => Self::Text,
            "image" => Self::Image,
            "video" => Self::Video,
            "audio" => Self::Audio,
            "model" => Self::ThreeD,
            _ => Self::Other,
        }
    }

    /// Its heading.
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Image => "Images",
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::ThreeD => "3D",
            Self::Other => "Other",
        }
    }
}

/// One row of the settings: a content type, direction and use, the rule in
/// effect for it and the one this level keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row<'a> {
    /// What it is for.
    pub(crate) key: RouteKey,
    /// The rule in effect, by precedence across both tables.
    pub(crate) effective: Option<&'a EffectiveRule>,
    /// This level's own rule, the user's or (in the project's table) an
    /// automatic one.
    pub(crate) own: Option<&'a RouteRule>,
}

impl Row<'_> {
    /// Whether this level keeps the user's own rule for it.
    pub(crate) fn pinned(&self) -> bool {
        self.own.is_some_and(|rule| rule.source == RuleSource::User)
    }

    /// The models the row edits, best first: this level's own rule's, else
    /// the ones in effect.
    pub(crate) fn models(&self) -> Vec<String> {
        let rule = self
            .own
            .or_else(|| self.effective.map(|effective| &effective.rule));
        rule.map(|rule| rule.models.clone()).unwrap_or_default()
    }

    /// Whether `level`'s own rule is not the one in effect: a project's
    /// rule comes before the user's own.
    pub(crate) fn overridden(&self, level: RoutingLevel) -> bool {
        self.pinned()
            && self
                .effective
                .is_some_and(|effective| effective.level != level)
    }
}

/// `level`'s table in `view`.
pub(crate) fn table(view: &RoutingView, level: RoutingLevel) -> &MediaRouting {
    match level {
        RoutingLevel::Project => &view.project,
        RoutingLevel::User => &view.user,
    }
}

/// Whether `rule` is the one for `key`.
fn is_for(rule: &RouteRule, key: &RouteKey) -> bool {
    rule.is_for(&key.0, key.1, key.2)
}

/// Every row `level`'s settings show, with `draft` (a rule being added) as
/// one more: the rules in effect and the level's own, each content type,
/// direction and use once, by family, then type, reads before makes and
/// PolyWright's own use before agents'.
pub(crate) fn rows<'a>(
    view: &'a RoutingView,
    level: RoutingLevel,
    draft: Option<&RouteKey>,
) -> Vec<Row<'a>> {
    let own = table(view, level);
    let mut keys: Vec<RouteKey> = Vec::new();
    let rules = view
        .effective
        .iter()
        .map(|effective| &effective.rule)
        .chain(own.rules.iter());
    let found = rules.map(|rule| (rule.mime.clone(), rule.direction, rule.scope));
    for key in found.chain(draft.cloned()) {
        let known = keys.iter().any(|known| {
            known.0.trim().eq_ignore_ascii_case(key.0.trim())
                && (known.1, known.2) == (key.1, key.2)
        });
        if !known {
            keys.push(key);
        }
    }
    keys.sort_by_key(|(mime, direction, scope)| {
        let read = *direction == Direction::Write;
        let agent = *scope == Scope::Agent;
        (
            Family::of(mime),
            mime.trim().to_ascii_lowercase(),
            read,
            agent,
        )
    });
    keys.into_iter()
        .map(|key| Row {
            effective: view.effective.iter().find(|e| is_for(&e.rule, &key)),
            own: own.rules.iter().find(|rule| is_for(rule, &key)),
            key,
        })
        .collect()
}

/// Where the rule in effect comes from.
pub(crate) fn source_text(effective: &EffectiveRule) -> &'static str {
    match (effective.rule.source, effective.level) {
        (RuleSource::User, RoutingLevel::Project) => "Project · you",
        (RuleSource::User, RoutingLevel::User) => "Editor · you",
        (RuleSource::Auto, _) => "Automatic",
    }
}

/// Why an automatic rule was chosen, and when, for its tooltip; who chose
/// a rule the user wrote.
pub(crate) fn source_detail(effective: &EffectiveRule) -> String {
    let when = effective.rule.decided_at.format("%b %-d, %Y");
    match effective.rule.source {
        RuleSource::Auto if !effective.rule.reason.is_empty() => {
            format!("{} Chosen {when}.", effective.rule.reason)
        }
        RuleSource::Auto => format!("PolyWright chose it {when}."),
        RuleSource::User => format!("You chose it {when}."),
    }
}

/// What a direction is called on a row.
pub(crate) fn direction_text(direction: Direction) -> &'static str {
    match direction {
        Direction::Read => "Reads",
        Direction::Write => "Makes",
    }
}

/// What a use is called on a row.
pub(crate) fn scope_text(scope: Scope) -> &'static str {
    match scope {
        Scope::InApp => "In PolyWright",
        Scope::Agent => "In agents",
    }
}

/// What a row is for, in a few words for its controls' names:
/// `image/png, makes, in agents`.
pub(crate) fn key_text(key: &RouteKey) -> String {
    format!(
        "{}, {}, {}",
        key.0.trim(),
        direction_text(key.1).to_lowercase(),
        scope_text(key.2).to_lowercase()
    )
}

/// The rule in effect for `key` once `level`'s own rule for it is cleared.
pub(crate) fn fallback(
    view: &RoutingView,
    level: RoutingLevel,
    key: &RouteKey,
) -> Option<EffectiveRule> {
    let mut project = view.project.clone();
    let mut user = view.user.clone();
    let cleared = match level {
        RoutingLevel::Project => &mut project,
        RoutingLevel::User => &mut user,
    };
    cleared.clear(&key.0, key.1, key.2);
    effective(&project, &user)
        .into_iter()
        .find(|effective| is_for(&effective.rule, key))
}

/// What clearing a rule falls back to, in a sentence.
pub(crate) fn fallback_text(fallback: Option<&EffectiveRule>) -> String {
    match fallback {
        Some(rule) => format!(
            "Clearing it falls back to {}: {}.",
            source_text(rule),
            rule.rule.models.join(", ")
        ),
        None => "Clearing it lets PolyWright choose again, and say why.".to_string(),
    }
}

/// The names of the agents whose needs `key` governs: the same direction,
/// a type its pattern covers. Only agents' rules are used by agents.
pub(crate) fn used_by<'a>(agents: &'a [AgentSummary], key: &RouteKey) -> Vec<&'a str> {
    if key.2 != Scope::Agent {
        return Vec::new();
    }
    agents
        .iter()
        .filter(|agent| {
            agent
                .needs
                .iter()
                .any(|need| need.direction == key.1 && matches(&key.0, &need.mime))
        })
        .map(|agent| agent.name.as_str())
        .collect()
}

/// A price: per million tokens (`$3 in · $15 out per 1M tokens`), per unit
/// for a media model billed by the unit alone (`$0.04/img`), or both for
/// one billed both ways.
pub(crate) fn price_text(pricing: &ModelPricing) -> String {
    let tokens = format!(
        "${} in · ${} out per 1M tokens",
        pricing.input_per_mtok.trim(),
        pricing.output_per_mtok.trim()
    );
    let Some(unit) = &pricing.unit else {
        return tokens;
    };
    let per_unit = format!("${}/{}", unit.usd.trim(), unit.label.trim());
    let free = |text: &str| text.trim().parse::<f64>().is_ok_and(|v| v == 0.0);
    match free(&pricing.input_per_mtok) && free(&pricing.output_per_mtok) {
        true => per_unit,
        false => format!("{per_unit} · {tokens}"),
    }
}

/// How a provider signs the user in.
pub(crate) fn auth_text(auth: ProviderAuth) -> &'static str {
    match auth {
        ProviderAuth::ApiKey => "API key",
        ProviderAuth::SignIn => "Sign-in",
        ProviderAuth::None => "No sign-in",
        ProviderAuth::Other => "Set up in Leviath",
    }
}

/// The name a rule gives `model`: its bare id when naming it bare routes
/// to it (no listed model with the same id comes first, as Leviath's
/// provider order would pick), else `provider/model`.
pub(crate) fn model_name(candidates: &[ModelInfo], model: &ModelInfo) -> String {
    let bare = bare_id(&model.model);
    let first = candidates
        .iter()
        .find(|known| bare_id(&known.model) == bare);
    if first == Some(model) {
        bare.to_string()
    } else {
        format!("{}/{}", model.provider, model.model)
    }
}

/// Whether `model` is already in `models`, by either of its names.
pub(crate) fn listed(models: &[String], candidates: &[ModelInfo], model: &ModelInfo) -> bool {
    let named = model_name(candidates, model);
    let pinned = format!("{}/{}", model.provider, model.model);
    models
        .iter()
        .any(|name| name.trim() == named || name.trim() == pinned)
}

/// Whether `text` reads as a content type pattern: `type/subtype`.
pub(crate) fn mime_ok(text: &str) -> bool {
    text.trim()
        .split_once('/')
        .is_some_and(|(kind, sub)| !kind.is_empty() && !sub.is_empty() && !sub.contains('/'))
}

#[cfg(test)]
mod tests;

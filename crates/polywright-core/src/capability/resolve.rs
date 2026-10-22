//! Which model each stage of an agent runs on, decided in code from what
//! Leviath reports, never by a model reading a list.
//!
//! A stage's [`StageNeed`] says what its model must read (the types of the
//! regions it sees), what it must write (what its output routes) and whether
//! it calls tools. [`resolve`] answers with a [`StagePick`]:
//!
//! - **Text, or reads Muse covers**: Meta's Muse Spark ([`MUSE_SPARK`]), on
//!   the route the user's provider order gives it.
//! - **Anything else**: the configured model that covers every type, Meta's
//!   own first (such as `muse-image-1.0` for pictures), then the user's
//!   provider order, then the lowest price.
//! - **Nothing configured covers it**: a provider the user could connect
//!   ([`StagePick::Connect`]), or nothing known at all ([`StagePick::Unknown`]).
//!
//! PolyWright's own work in the app ([`Scope::InApp`]) runs on Meta's Muse
//! models alone: what they can't do goes to a Leviath agent
//! ([`StagePick::Offload`]).
//!
//! A pick is named bare (`muse-image-1.0`) only when Leviath's bare-name
//! routing would land on the chosen provider: it is the first provider in
//! the user's order that serves the model. Otherwise it is pinned as
//! `provider/model`.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{
    ContentNeed, Direction, ModelInfo, ModelRoute, ProviderInfo, ProviderOffer, connect_how,
    handles,
};

/// Meta's text model, which every stage that reads and writes text runs on.
pub const MUSE_SPARK: &str = "muse-spark-1.3";

/// Meta's provider id in Leviath.
pub const META: &str = "meta";

/// What one stage needs its model to handle.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StageNeed {
    /// The stage's name.
    pub stage: String,
    /// The mime patterns it reads beyond text, such as `image/*`.
    #[serde(default)]
    pub reads: Vec<String>,
    /// The mime patterns it writes beyond text.
    #[serde(default)]
    pub writes: Vec<String>,
    /// Whether it calls tools beyond handing its output back.
    #[serde(default)]
    pub tools: bool,
}

impl StageNeed {
    /// Its needs as [`ContentNeed`]s, reads first.
    pub fn content(&self) -> Vec<ContentNeed> {
        let side = |mimes: &[String], direction: Direction, verb: &str| {
            mimes
                .iter()
                .map(|mime| ContentNeed {
                    mime: mime.clone(),
                    direction,
                    why: format!("its {} stage {verb} it", self.stage),
                })
                .collect::<Vec<_>>()
        };
        let mut needs = side(&self.reads, Direction::Read, "reads");
        needs.extend(side(&self.writes, Direction::Write, "makes"));
        needs
    }

    /// Whether it handles nothing beyond text.
    pub fn text_only(&self) -> bool {
        self.reads.is_empty() && self.writes.is_empty()
    }
}

/// Who runs the work a pick is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// PolyWright itself, in the app: Meta's Muse models alone.
    InApp,
    /// A Leviath agent's stage: any provider Leviath can route to.
    Agent,
}

/// What Leviath reports, as the resolver reads it.
#[derive(Debug, Clone, Copy)]
pub struct Catalog<'a> {
    /// Every model it knows; [`ModelInfo::configured`] says which it can
    /// route to now.
    pub models: &'a [ModelInfo],
    /// Every provider it knows.
    pub providers: &'a [ProviderInfo],
    /// The user's provider order for bare names, best first.
    pub order: &'a [String],
}

/// The model a stage runs on, or what it takes to get one.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "pick")]
pub enum StagePick {
    /// A model the user has set up.
    Model {
        /// The provider and model chosen.
        route: ModelRoute,
        /// Whether naming the model alone routes there.
        bare: bool,
    },
    /// No configured model fits, but connecting this provider brings one.
    Connect {
        /// What to offer the user.
        offer: ProviderOffer,
    },
    /// PolyWright's own Muse models can't handle `mime`: a Leviath agent
    /// does that work.
    Offload {
        /// The first type they can't handle.
        mime: String,
    },
    /// Nothing PolyWright knows of handles `mime`.
    Unknown {
        /// The first type nothing handles.
        mime: String,
    },
}

impl StagePick {
    /// The name a stage's model list gives it: the bare model, or
    /// `provider/model`. For a provider to connect, its best model, pinned.
    pub fn name(&self) -> Option<String> {
        match self {
            Self::Model { route, bare: true } => Some(bare_id(&route.model).to_string()),
            Self::Model { route, bare: false } => {
                Some(format!("{}/{}", route.provider, route.model))
            }
            Self::Connect { offer } => offer
                .models
                .first()
                .map(|model| format!("{}/{}", model.provider, model.model)),
            Self::Offload { .. } | Self::Unknown { .. } => None,
        }
    }

    /// The entry of a stage's `model.models` list for it, as Leviath reads
    /// one: `{"model"}` when bare, else `{"provider", "model"}`.
    pub fn entry(&self) -> Option<Value> {
        match self {
            Self::Model { route, bare: true } => Some(json!({"model": bare_id(&route.model)})),
            Self::Model { route, .. } => {
                Some(json!({"provider": route.provider, "model": route.model}))
            }
            Self::Connect { offer } => offer
                .models
                .first()
                .map(|model| json!({"provider": model.provider, "model": model.model})),
            Self::Offload { .. } | Self::Unknown { .. } => None,
        }
    }

    /// The route, when a configured model was chosen.
    pub fn route(&self) -> Option<&ModelRoute> {
        match self {
            Self::Model { route, .. } => Some(route),
            _ => None,
        }
    }
}

/// The model id a bare name gives: a gateway's `vendor/model` id answers to
/// its last part, as Leviath matches it.
pub fn bare_id(model: &str) -> &str {
    model.rsplit('/').next().unwrap_or(model)
}

/// Whether `model` is one of Meta's Muse models, on Meta or a gateway.
pub fn is_muse(model: &ModelInfo) -> bool {
    bare_id(&model.model).starts_with("muse-")
}

/// Whether `model` is Meta's own: on Meta, or a Muse model on a gateway.
fn is_meta(model: &ModelInfo) -> bool {
    model.provider == META || is_muse(model)
}

/// Where `provider` stands in the user's order; one it leaves out comes
/// after every one it names.
fn place(order: &[String], provider: &str) -> usize {
    order
        .iter()
        .position(|named| named == provider)
        .unwrap_or(order.len())
}

/// The model `need` runs on, as `catalog` says, for work in `scope`.
pub fn resolve(need: &StageNeed, catalog: &Catalog<'_>, scope: Scope) -> StagePick {
    let needs = need.content();
    let pool = |model: &&ModelInfo| scope == Scope::Agent || is_muse(model);
    let configured: Vec<&ModelInfo> = catalog
        .models
        .iter()
        .filter(|model| model.configured)
        .filter(pool)
        .collect();
    // Text, and reads Muse Spark covers, stay on Muse Spark, on the route
    // the user's order gives it.
    if need.writes.is_empty() {
        let mut spark: Vec<&ModelInfo> = configured
            .iter()
            .copied()
            .filter(|model| bare_id(&model.model) == MUSE_SPARK && handles(model, &needs))
            .collect();
        spark.sort_by_key(|model| place(catalog.order, &model.provider));
        if let Some(best) = spark.first() {
            return chosen(best, catalog);
        }
    }
    let mut fitting: Vec<&ModelInfo> = configured
        .iter()
        .copied()
        .filter(|model| handles(model, &needs))
        .collect();
    fitting.sort_by_key(|model| key(model, catalog.order, need.tools));
    if let Some(best) = fitting.first() {
        return chosen(best, catalog);
    }
    // An agent's stage that makes media runs on a model that makes it: what
    // it reads that no such model takes (a clip beside the pictures it draws
    // from) reaches it as text standing in, as Leviath delivers it. Of
    // those that make it, the one that reads the most.
    if scope == Scope::Agent && !need.writes.is_empty() {
        let makes: Vec<ContentNeed> = needs
            .iter()
            .filter(|want| want.direction == Direction::Write)
            .cloned()
            .collect();
        let mut makers: Vec<&ModelInfo> = configured
            .into_iter()
            .filter(|model| handles(model, &makes))
            .collect();
        makers.sort_by_key(|model| {
            let missed = needs.len() - read_count(model, &needs);
            (missed, key(model, catalog.order, need.tools))
        });
        if let Some(best) = makers.first() {
            return chosen(best, catalog);
        }
    }
    if let Some(offer) = offer(&needs, catalog, scope, need.tools) {
        return StagePick::Connect { offer };
    }
    let mime = first_unhandled(&needs, catalog.models);
    match scope {
        Scope::InApp => StagePick::Offload { mime },
        Scope::Agent => StagePick::Unknown { mime },
    }
}

/// How many of `needs` `model` handles one by one.
fn read_count(model: &ModelInfo, needs: &[ContentNeed]) -> usize {
    needs
        .iter()
        .filter(|want| handles(model, std::slice::from_ref(*want)))
        .count()
}

/// What `need` reads that the model `pick` names, as `catalog` describes
/// it, doesn't take: what reaches that stage as text standing in. None for
/// a pick that is no model set up.
pub fn stand_ins(need: &StageNeed, pick: &StagePick, catalog: &Catalog<'_>) -> Vec<String> {
    let Some(route) = pick.route() else {
        return Vec::new();
    };
    let model = catalog
        .models
        .iter()
        .find(|known| known.provider == route.provider && known.model == route.model);
    let Some(model) = model else {
        return Vec::new();
    };
    need.content()
        .into_iter()
        .filter(|want| want.direction == Direction::Read)
        .filter(|want| !handles(model, std::slice::from_ref(want)))
        .map(|want| want.mime)
        .collect()
}

/// How good a fitting model is: lower is better. One without tools comes
/// after every one with them when the stage calls tools, then Meta's own,
/// then the user's order, then the lowest price, with an unpriced model
/// last. Prices compare within one basis (per million tokens, per image,
/// per second of video): models charged on different bases, which cannot
/// be converted into one another, keep a fixed order by basis.
fn key<'a>(
    model: &'a ModelInfo,
    order: &[String],
    tools: bool,
) -> (bool, bool, usize, bool, &'a str, u64) {
    let rate = model.pricing.as_ref().and_then(super::ModelPricing::rate);
    let (basis, amount) = rate.unwrap_or(("", u64::MAX));
    (
        tools && !model.supports_tools,
        !is_meta(model),
        place(order, &model.provider),
        rate.is_none(),
        basis,
        amount,
    )
}

/// `model` as a pick, named bare when Leviath's bare-name routing lands on
/// its provider: the first provider in the user's order that has a
/// configured model of that id.
fn chosen(model: &ModelInfo, catalog: &Catalog<'_>) -> StagePick {
    let id = bare_id(&model.model);
    let first = catalog.order.iter().find(|provider| {
        catalog.models.iter().any(|known| {
            known.configured && known.provider == **provider && bare_id(&known.model) == id
        })
    });
    StagePick::Model {
        route: ModelRoute {
            provider: model.provider.clone(),
            model: model.model.clone(),
        },
        bare: first.is_some_and(|provider| *provider == model.provider),
    }
}

/// The best provider to connect for `needs`, with every one of its models
/// that fits, best first; `None` when no provider the user could connect
/// has one.
fn offer(
    needs: &[ContentNeed],
    catalog: &Catalog<'_>,
    scope: Scope,
    tools: bool,
) -> Option<ProviderOffer> {
    let mut fitting: Vec<&ModelInfo> = catalog
        .models
        .iter()
        .filter(|model| !model.configured && handles(model, needs))
        .filter(|model| scope == Scope::Agent || is_muse(model))
        .collect();
    fitting.sort_by_key(|model| key(model, catalog.order, tools));
    fitting.iter().find_map(|candidate| {
        let provider = catalog
            .providers
            .iter()
            .find(|provider| provider.id == candidate.provider)?;
        let how = connect_how(provider)?;
        let models = fitting
            .iter()
            .filter(|model| model.provider == provider.id)
            .map(|model| (*model).clone())
            .collect();
        Some(ProviderOffer {
            provider: provider.clone(),
            models,
            how,
        })
    })
}

/// The first of `needs` no model in `models` handles, or the first need
/// when each is handled by some model but none handles them all.
fn first_unhandled(needs: &[ContentNeed], models: &[ModelInfo]) -> String {
    let alone = needs.iter().find(|need| {
        !models
            .iter()
            .any(|model| handles(model, std::slice::from_ref(need)))
    });
    alone
        .or(needs.first())
        .map(|need| need.mime.clone())
        .unwrap_or_default()
}

/// Why a stage runs on `pick`, in a sentence for the user and the design's
/// `model_reason`.
pub fn reason(need: &StageNeed, pick: &StagePick) -> String {
    let stage = &need.stage;
    let what = what(need);
    match pick {
        StagePick::Model { .. } if need.writes.is_empty() && pick_is_spark(pick) => {
            format!("{stage} runs on Meta's Muse Spark: it {what}.")
        }
        StagePick::Model { .. } => format!(
            "{stage} runs on {}: it {what}, and that is the best model set up that can.",
            pick.name().unwrap_or_default()
        ),
        StagePick::Connect { offer } => format!(
            "{stage} needs {} connected: it {what}, and no model set up can.",
            offer.provider.name
        ),
        StagePick::Offload { mime } => {
            format!("{stage} goes to an agent: Meta's Muse models can't handle {mime}.")
        }
        StagePick::Unknown { mime } => {
            format!("{stage} can't run yet: nothing PolyWright knows of handles {mime}.")
        }
    }
}

/// [`reason`], saying too what the stage reads that its model doesn't take
/// ([`stand_ins`]), as `catalog` describes the model.
pub fn reason_in(need: &StageNeed, pick: &StagePick, catalog: &Catalog<'_>) -> String {
    let said = reason(need, pick);
    let missed = stand_ins(need, pick, catalog);
    match missed.is_empty() {
        true => said,
        false => format!(
            "{said} It reads {} as text standing in: no model set up both reads that and makes \
             what it makes.",
            missed.join(", ")
        ),
    }
}

/// Whether `pick` is Muse Spark.
fn pick_is_spark(pick: &StagePick) -> bool {
    pick.route()
        .is_some_and(|route| bare_id(&route.model) == MUSE_SPARK)
}

/// What `need` handles, in words: "reads image/* and makes video/*", or
/// "works in text".
fn what(need: &StageNeed) -> String {
    let mut parts = Vec::new();
    if !need.reads.is_empty() {
        parts.push(format!("reads {}", need.reads.join(", ")));
    }
    if !need.writes.is_empty() {
        parts.push(format!("makes {}", need.writes.join(", ")));
    }
    match parts.is_empty() {
        true => "works in text".to_string(),
        false => parts.join(" and "),
    }
}

#[cfg(test)]
mod tests;

//! Which model each stage of an agent runs on, decided in code from what
//! Leviath reports, never by a model reading a list.
//!
//! A stage's [`StageNeed`] says what its model must read (the types of the
//! regions it sees), what it must write (what its output routes) and whether
//! it calls tools. [`resolve`] answers with a [`StagePick`]:
//!
//! - **Text, and what text models read**: the first model of the role list
//!   of the stage's clarity ([`Role::Defined`], or [`Role::Open`] for open
//!   work) that a configured provider serves and that runs the stage, on
//!   the route the user's provider order gives it.
//! - **Anything else**: the configured model that covers every type, ranked
//!   by how well it suits the purpose, its place in the stage's role list
//!   ([`roles`]), then the user's provider order, then the lowest price.
//! - **Only some of what it reads**: an agent's stage still runs on the
//!   model that makes what it makes, or, when it makes nothing, the text
//!   model that reads the most. What it doesn't take reaches it as text
//!   standing in ([`stand_ins`]), as Leviath delivers it.
//! - **Nothing configured covers it**: a provider the user could connect
//!   ([`StagePick::Connect`]), or nothing known at all ([`StagePick::Unknown`]).
//!
//! PolyWright's own work in the app ([`Scope::InApp`]) sees every configured
//! model too: what none of them can do goes to a Leviath agent
//! ([`StagePick::Offload`]).
//!
//! A pick is always named bare (`muse-image-1.0`, `gpt-audio`): PolyWright
//! picks models, and Leviath picks the provider that serves one, in the
//! user's order. A pick's route says which provider's catalog entry the
//! choice was made on (its types and price), never where it runs.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::clarity::Clarity;
use super::roles::{self, Role};
use super::{
    ContentNeed, Direction, Fitness, ModelInfo, ModelRoute, ProviderInfo, ProviderOffer,
    can_browse, connect_how, handles, make_purpose, purposes, suits_all,
};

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
    /// What the stage's output is for: for media it makes, such as `music`,
    /// the model must serve it, not only put out the type; for text, `code`
    /// or `prose`, which orders models made for it first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    /// Whether its work is defined or open. [`resolve`] runs a text stage
    /// on the role list its clarity names ([`Role::for_clarity`]); the
    /// caller settles [`Clarity::ByTask`] by the task first.
    #[serde(default, skip_serializing_if = "is_defined")]
    pub clarity: Clarity,
}

/// Whether `clarity` is the default, defined.
fn is_defined(clarity: &Clarity) -> bool {
    *clarity == Clarity::Defined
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
                    purpose: self
                        .purpose
                        .clone()
                        .filter(|_| direction == Direction::Write),
                })
                .collect::<Vec<_>>()
        };
        let mut needs = side(&self.reads, Direction::Read, "reads");
        needs.extend(side(&self.writes, Direction::Write, "makes"));
        needs
    }

    /// Whether it browses: it calls tools and makes no media. Only a model
    /// that [`can_browse`] runs it (takes tools, and a context window of at
    /// least [`super::BROWSING_CONTEXT`] when that is known). A stage that
    /// makes media runs on the model that makes it, whatever its tools.
    pub fn browses(&self) -> bool {
        self.tools && self.writes.is_empty()
    }

    /// Whether `model` can run it: it handles every type it reads and
    /// writes, and, for a browsing stage, can browse.
    pub fn runs_on(&self, model: &ModelInfo, needs: &[ContentNeed]) -> bool {
        handles(model, needs) && (!self.browses() || can_browse(model))
    }

    /// The purpose of the text it writes (`code`, `prose`), when it writes
    /// no media and has one.
    fn text_purpose(&self) -> Option<&str> {
        self.purpose.as_deref().filter(|_| self.writes.is_empty())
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
    /// PolyWright itself, in the app: what no configured model can do is
    /// offloaded to an agent.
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
        /// The catalog entry chosen: what it takes, makes and costs. Only
        /// its model is named; Leviath picks the provider.
        route: ModelRoute,
    },
    /// No configured model fits, but connecting this provider brings one.
    Connect {
        /// What to offer the user.
        offer: ProviderOffer,
    },
    /// No configured model can handle `mime` in the app: a Leviath agent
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
    /// The name a stage's model list gives it: the model's bare name
    /// ([`bare_id`]), never a provider's. For a provider to connect, its
    /// best model's.
    pub fn name(&self) -> Option<String> {
        let model = match self {
            Self::Model { route } => &route.model,
            Self::Connect { offer } => &offer.models.first()?.model,
            Self::Offload { .. } | Self::Unknown { .. } => return None,
        };
        Some(bare_id(model).to_string())
    }

    /// Every name a rule or a model list gives it, best first:
    /// [`StagePick::name`] alone.
    pub fn names(&self) -> Vec<String> {
        self.name().into_iter().collect()
    }

    /// The entries of a stage's `model.models` list for it, as Leviath reads
    /// them, best first: `{"model"}`, by its bare name, never with a
    /// `provider`.
    pub fn entries(&self) -> Vec<Value> {
        self.names()
            .into_iter()
            .map(|model| json!({ "model": model }))
            .collect()
    }

    /// The route, when a configured model was chosen.
    pub fn route(&self) -> Option<&ModelRoute> {
        match self {
            Self::Model { route } => Some(route),
            _ => None,
        }
    }
}

/// The model id a bare name gives: a gateway's `vendor/model` id answers to
/// its last part, as Leviath matches it. Every spelling of a model the role
/// table knows (`muse-wonder`, `meta/muse-wonder`, `Muse-Wonder-1.0`) gives
/// its one name ([`roles::Roles::canonical`]).
pub fn bare_id(model: &str) -> &str {
    roles::table().canonical(model.rsplit('/').next().unwrap_or(model))
}

/// Where `provider` stands in the user's order; one it leaves out comes
/// after every one it names.
pub fn place(order: &[String], provider: &str) -> usize {
    order
        .iter()
        .position(|named| named == provider)
        .unwrap_or(order.len())
}

/// The model `need` runs on, as `catalog` says, for work in `scope`.
pub fn resolve(need: &StageNeed, catalog: &Catalog<'_>, scope: Scope) -> StagePick {
    let needs = need.content();
    let configured: Vec<&ModelInfo> = catalog
        .models
        .iter()
        .filter(|model| model.configured)
        .collect();
    // A stage that makes nothing runs on its role's list, best first: the
    // first model of it a configured provider serves that runs the stage,
    // on the route the user's order gives it.
    if need.writes.is_empty()
        && let Some(best) = role_pick(need, &needs, &configured, catalog.order)
    {
        return chosen(best);
    }
    let mut fitting: Vec<&ModelInfo> = configured
        .iter()
        .copied()
        .filter(|model| {
            need.runs_on(model, &needs)
                && (need.writes.is_empty() || suits_all(model, &needs) != Fitness::Unfit)
        })
        .collect();
    fitting.sort_by_key(|model| key(model, &needs, catalog.order, need));
    if let Some(best) = fitting.first() {
        return chosen(best);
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
            .iter()
            .copied()
            .filter(|model| handles(model, &makes) && suits_all(model, &makes) != Fitness::Unfit)
            .collect();
        makers.sort_by_key(|model| {
            let missed = needs.len() - read_count(model, &needs);
            (missed, key(model, &makes, catalog.order, need))
        });
        if let Some(best) = makers.first() {
            return chosen(best);
        }
    }
    // Likewise an agent's stage that only reads runs on a text model: what
    // it reads that no model set up takes reaches it as text standing in.
    // Of the models that run it, the one that reads the most.
    if scope == Scope::Agent && need.writes.is_empty() {
        let mut readers: Vec<&ModelInfo> = configured
            .into_iter()
            .filter(|model| need.runs_on(model, &[]))
            .collect();
        readers.sort_by_key(|model| {
            let missed = needs.len() - read_count(model, &needs);
            (missed, key(model, &needs, catalog.order, need))
        });
        if let Some(best) = readers.first() {
            return chosen(best);
        }
    }
    // PolyWright's own work runs only on its own lists: what they can't do
    // goes to an agent, never to a provider to connect.
    if scope == Scope::InApp {
        let mime = first_unhandled(&needs, catalog.models);
        return StagePick::Offload { mime };
    }
    if let Some(offer) = offer(need, &needs, catalog) {
        return StagePick::Connect { offer };
    }
    StagePick::Unknown {
        mime: first_unhandled(&needs, catalog.models),
    }
}

/// The models PolyWright's own work in the app ([`Scope::InApp`]) may run
/// on: the configured models of `models` whose bare name is on the Project
/// Agent's own lists (the open, chat and vision roles') or is `asked`, the model
/// the user picked. A caller resolving in the app passes these alone, so
/// what none of them handles goes to an agent.
pub fn in_app_pool(models: &[ModelInfo], asked: Option<&str>) -> Vec<ModelInfo> {
    let table = roles::table();
    let mut own = table.names(Role::Open);
    own.extend(table.names(Role::Chat));
    own.extend(table.names(Role::Vision));
    let asked = asked.map(bare_id);
    models
        .iter()
        .filter(|model| {
            let id = bare_id(&model.model);
            model.configured && (own.iter().any(|named| named == id) || asked == Some(id))
        })
        .cloned()
        .collect()
}

/// The first model of the role list of `need`'s clarity that one of
/// `configured` serves and that runs `need`, on the provider the user's
/// `order` puts first.
fn role_pick<'a>(
    need: &StageNeed,
    needs: &[ContentNeed],
    configured: &[&'a ModelInfo],
    order: &[String],
) -> Option<&'a ModelInfo> {
    let role = Role::for_clarity(need.clarity, false);
    roles::table().names(role).iter().find_map(|id| {
        configured
            .iter()
            .copied()
            .filter(|model| bare_id(&model.model) == id && need.runs_on(model, needs))
            .min_by_key(|model| place(order, &model.provider))
    })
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

/// How good a fitting model is: lower is better. One made for the purpose
/// of what the stage writes (media, or text for `code` or `prose`) comes
/// before one nothing is known of, then its place in the role list of the
/// stage's clarity ([`roles::Roles::rank_canonical`]; a model in no list comes
/// after every one in it), then the user's order,
/// then the lowest price, with an unpriced model last. Prices compare within
/// one basis (per million tokens, per image, per second of video): models
/// charged on different bases, which cannot be converted into one another,
/// keep a fixed order by basis.
pub(crate) fn key<'a>(
    model: &'a ModelInfo,
    needs: &[ContentNeed],
    order: &[String],
    stage: &StageNeed,
) -> (Fitness, usize, usize, bool, &'a str, u64) {
    let role = Role::for_clarity(stage.clarity, false);
    let rate = model.pricing.as_ref().and_then(super::ModelPricing::rate);
    let (basis, amount) = rate.unwrap_or(("", u64::MAX));
    let text = stage.text_purpose().map_or(Fitness::Verified, |purpose| {
        purposes::fitness(&model.model, purpose)
    });
    (
        suits_all(model, needs).max(text),
        roles::table().rank_canonical(role, bare_id(&model.model)),
        place(order, &model.provider),
        rate.is_none(),
        basis,
        amount,
    )
}

/// `model` as a pick: the catalog entry it was chosen on, named by its
/// bare name ([`StagePick::name`]).
fn chosen(model: &ModelInfo) -> StagePick {
    StagePick::Model {
        route: ModelRoute {
            provider: model.provider.clone(),
            model: model.model.clone(),
        },
    }
}

/// The best provider to connect for `needs`, with every one of its models
/// that fits, best first; `None` when no provider the user could connect
/// has one.
fn offer(stage: &StageNeed, needs: &[ContentNeed], catalog: &Catalog<'_>) -> Option<ProviderOffer> {
    let fits = |needs: &[ContentNeed]| -> Vec<&ModelInfo> {
        let mut fitting: Vec<&ModelInfo> = catalog
            .models
            .iter()
            .filter(|model| {
                !model.configured
                    && stage.runs_on(model, needs)
                    && (stage.writes.is_empty() || suits_all(model, needs) != Fitness::Unfit)
            })
            .collect();
        fitting.sort_by_key(|model| key(model, needs, catalog.order, stage));
        fitting
    };
    // As with set up models, an agent's stage that makes media runs on a
    // model that makes it, what it reads that the model doesn't take
    // standing in as text.
    let makes: Vec<ContentNeed> = needs
        .iter()
        .filter(|want| want.direction == Direction::Write)
        .cloned()
        .collect();
    let mut fitting = fits(needs);
    let needs = match fitting.is_empty() && !makes.is_empty() {
        true => {
            fitting = fits(&makes);
            &makes[..]
        }
        false => needs,
    };
    // A provider the purposes table says makes the purpose's models comes
    // before a model nothing is known of.
    let verified = fitting
        .first()
        .is_some_and(|model| suits_all(model, needs) == Fitness::Verified);
    let table = make_purpose(needs)
        .filter(|_| !verified)
        .and_then(|purpose| purposes::offer_for(purpose, catalog.providers));
    if let Some((mut offer, _)) = table {
        offer.models = fitting
            .iter()
            .filter(|model| model.provider == offer.provider.id)
            .map(|model| (*model).clone())
            .collect();
        return Some(offer);
    }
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
        StagePick::Model { route } if need.writes.is_empty() && in_role(need, route) => {
            let role = Role::for_clarity(need.clarity, false);
            let why = match role {
                Role::Open => "its work is open, needing investigation and clarity before it \
                               can be done"
                    .to_string(),
                _ => format!("it {what}"),
            };
            format!(
                "{stage} runs on the {} role's models, {} first: {why}.",
                role.word(),
                bare_id(&route.model)
            )
        }
        StagePick::Model { .. } => format!(
            "{stage} runs on {}: it {what}, and that is the best model set up that can.",
            pick.name().unwrap_or_default()
        ),
        StagePick::Connect { offer } => {
            match need.purpose.as_deref().filter(|_| !need.writes.is_empty()) {
                Some(purpose) => {
                    let family = purposes::makers(purpose)
                        .into_iter()
                        .find(|maker| maker.provider == offer.provider.id)
                        .map(|maker| format!(" ({})", maker.family))
                        .unwrap_or_default();
                    format!(
                        "{stage} needs a provider for {purpose}: connect {}{family}. It {what}, \
                         and no model set up is made for that.",
                        offer.provider.name
                    )
                }
                None if need.browses() => format!(
                    "{stage} needs {} connected: it {what}, and no model set up takes tools \
                     with room to browse.",
                    offer.provider.name
                ),
                None => format!(
                    "{stage} needs {} connected: it {what}, and no model set up can.",
                    offer.provider.name
                ),
            }
        }
        StagePick::Offload { mime } if mime.is_empty() => {
            format!("{stage} goes to an agent: no model set up can browse with tools here.")
        }
        StagePick::Offload { mime } => {
            format!("{stage} goes to an agent: no model set up can handle {mime} here.")
        }
        StagePick::Unknown { mime } if mime.is_empty() => format!(
            "{stage} can't run yet: no model PolyWright knows of takes tools with room to browse."
        ),
        StagePick::Unknown { mime } => {
            format!("{stage} can't run yet: nothing PolyWright knows of handles {mime}.")
        }
    }
}

/// [`reason`], saying too what the stage reads that its model doesn't take
/// ([`stand_ins`]), as `catalog` describes the model.
pub fn reason_in(need: &StageNeed, pick: &StagePick, catalog: &Catalog<'_>) -> String {
    let said = with_stand_ins(reason(need, pick), need, pick, catalog);
    with_unverified(said, need, pick, catalog)
}

/// `said`, then that the model `pick` names is not known to be made for the
/// purpose of what `need` makes, when it is not: nothing set up is.
fn with_unverified(
    said: String,
    need: &StageNeed,
    pick: &StagePick,
    catalog: &Catalog<'_>,
) -> String {
    let model = pick.route().and_then(|route| {
        catalog
            .models
            .iter()
            .find(|known| known.provider == route.provider && known.model == route.model)
    });
    let content = need.content();
    match (model, need.purpose.as_deref()) {
        (Some(model), Some(purpose)) if suits_all(model, &content) == Fitness::Unverified => {
            format!(
                "{said} PolyWright can't confirm {} is made for {purpose}; it is the only model \
                 set up that might do it.",
                model.model
            )
        }
        _ => said,
    }
}

/// `said`, then what `need` reads that `pick` doesn't take, when it reads
/// any ([`stand_ins`]).
fn with_stand_ins(
    said: String,
    need: &StageNeed,
    pick: &StagePick,
    catalog: &Catalog<'_>,
) -> String {
    let missed = stand_ins(need, pick, catalog);
    let why = match need.writes.is_empty() {
        true => "no model set up that runs it reads that",
        false => "no model set up both reads that and makes what it makes",
    };
    match missed.is_empty() {
        true => said,
        false => format!(
            "{said} It reads {} as text standing in: {why}.",
            missed.join(", ")
        ),
    }
}

/// Whether the model `route` names is in the role list of `need`'s clarity.
fn in_role(need: &StageNeed, route: &ModelRoute) -> bool {
    let role = Role::for_clarity(need.clarity, false);
    let roles = roles::table();
    roles.rank(role, bare_id(&route.model)) < roles.names(role).len()
}

/// What `need` handles, in words: "reads image/* and makes video/*", or
/// "works in text".
fn what(need: &StageNeed) -> String {
    let mut parts = Vec::new();
    if !need.reads.is_empty() {
        parts.push(format!("reads {}", need.reads.join(", ")));
    }
    if !need.writes.is_empty() {
        let purpose = need
            .purpose
            .as_deref()
            .map(|purpose| format!(" for {purpose}"))
            .unwrap_or_default();
        parts.push(format!("makes {}{purpose}", need.writes.join(", ")));
    }
    match parts.is_empty() {
        true => "works in text".to_string(),
        false => parts.join(" and "),
    }
}

#[cfg(test)]
mod tests;

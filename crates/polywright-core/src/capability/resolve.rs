//! Which model each stage of an agent runs on, decided in code from what
//! Leviath reports, never by a model reading a list.
//!
//! A stage's [`StageNeed`] says what its model must read (the types of the
//! regions it sees), what it must write (what its output routes) and whether
//! it calls tools. [`resolve`] answers with a [`StagePick`]:
//!
//! - **Text, or reads Muse covers**: Meta's Muse Spark ([`MUSE_SPARK`]), on
//!   the route the user's provider order gives it. A stage whose work is
//!   open ([`Clarity::Open`]) runs on Muse Wonder ([`MUSE_WONDER`]) instead
//!   when it is set up and fits, Muse Spark when it isn't.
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
//!
//! A Muse model is the exception: when the user has Meta set up and it
//! serves the model, Meta's own API comes first (a gateway's relay can fail
//! in ways Leviath does not fail over on), and the bare name follows as the
//! fallback, so Leviath still follows the user's provider order if Meta
//! cannot be reached ([`StagePick::entries`], [`pin_meta`]).

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::clarity::Clarity;
use super::{
    ContentNeed, Direction, Fitness, ModelInfo, ModelRoute, ProviderInfo, ProviderOffer,
    can_browse, connect_how, handles, make_purpose, purposes, suits_all,
};

/// Meta's text model, which every stage that reads and writes text runs on.
pub const MUSE_SPARK: &str = "muse-spark-1.3";

/// Meta's deeper text model, for a stage whose work is open: investigating
/// unknowns, clarifying requirements, designing for an open ask. It costs
/// several times what Muse Spark does, so only open work runs on it, and
/// only when the user allows it.
pub const MUSE_WONDER: &str = "muse-wonder-1.0";

/// The spellings of Muse's text models that name the same model, each with
/// the one name PolyWright uses for it.
const MUSE_NAMES: [(&str, &str); 4] = [
    ("muse-spark", MUSE_SPARK),
    (MUSE_SPARK, MUSE_SPARK),
    ("muse-wonder", MUSE_WONDER),
    (MUSE_WONDER, MUSE_WONDER),
];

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
    /// What the stage's output is for: for media it makes, such as `music`,
    /// the model must serve it, not only put out the type; for text, `code`
    /// or `prose`, which orders models made for it first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    /// Whether its work is defined or open. [`resolve`] runs an
    /// [`Clarity::Open`] stage on Muse Wonder when it fits; the caller
    /// settles [`Clarity::ByTask`] by the task first, and leaves a stage
    /// [`Clarity::Defined`] when the user keeps everything on Muse Spark.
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

    /// Every name a rule or a model list gives it, best first: a Muse model
    /// on Meta is Meta's `meta/muse-…` and then the bare name; any other
    /// pick is [`StagePick::name`] alone.
    pub fn names(&self) -> Vec<String> {
        match self {
            Self::Model { route, .. } if on_meta(route) => vec![
                format!("{}/{}", route.provider, route.model),
                bare_id(&route.model).to_string(),
            ],
            other => other.name().into_iter().collect(),
        }
    }

    /// The entries of a stage's `model.models` list for it, as Leviath reads
    /// them, best first: `{"model"}` when bare, else `{"provider", "model"}`.
    /// A Muse model on Meta is Meta pinned, then the bare name as the
    /// fallback.
    pub fn entries(&self) -> Vec<Value> {
        match self {
            Self::Model { route, .. } if on_meta(route) => vec![
                json!({"provider": route.provider, "model": route.model}),
                json!({"model": bare_id(&route.model)}),
            ],
            Self::Model { route, bare: true } => vec![json!({"model": bare_id(&route.model)})],
            Self::Model { route, .. } => {
                vec![json!({"provider": route.provider, "model": route.model})]
            }
            Self::Connect { offer } => offer
                .models
                .first()
                .map(|model| json!({"provider": model.provider, "model": model.model}))
                .into_iter()
                .collect(),
            Self::Offload { .. } | Self::Unknown { .. } => Vec::new(),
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

/// Whether `route` is a Muse model on Meta's own API.
fn on_meta(route: &ModelRoute) -> bool {
    route.provider == META && bare_id(&route.model).starts_with("muse-")
}

/// `graph` with Meta's own API first for every Muse model a stage names
/// bare, when the user has Meta set up and it serves that model: the
/// pinned `{provider = "meta", model}` entry goes in front of the bare one,
/// which stays as the fallback. A stage that already pins a provider for it,
/// names another model, or has no model list is left as it is. Whether
/// anything changed.
pub fn pin_meta(graph: &mut Value, catalog: &Catalog<'_>) -> bool {
    let served = |id: &str| {
        catalog
            .models
            .iter()
            .any(|model| model.configured && model.provider == META && bare_id(&model.model) == id)
    };
    let mut changed = false;
    let stages = graph
        .get_mut("stages")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten();
    for stage in stages {
        let models = stage
            .get_mut("model")
            .and_then(|model| model.get_mut("models"))
            .and_then(Value::as_array_mut);
        let Some(models) = models else {
            continue;
        };
        let mut pinned = Vec::with_capacity(models.len());
        for entry in models.drain(..) {
            let id = bare_id(entry["model"].as_str().unwrap_or_default());
            let bare = entry.get("provider").is_none() && id.starts_with("muse-");
            if bare && served(id) {
                let pin = json!({"provider": META, "model": id});
                if !pinned.contains(&pin) {
                    pinned.push(pin);
                    changed = true;
                }
            }
            pinned.push(entry);
        }
        *models = pinned;
    }
    changed
}

/// The model id a bare name gives: a gateway's `vendor/model` id answers to
/// its last part, as Leviath matches it. Every spelling of a Muse text
/// model (`muse-wonder`, `meta/muse-wonder`, `Muse-Wonder-1.0`) gives its
/// one name ([`MUSE_WONDER`], [`MUSE_SPARK`]).
pub fn bare_id(model: &str) -> &str {
    let id = model.rsplit('/').next().unwrap_or(model);
    MUSE_NAMES
        .iter()
        .find(|(spelling, _)| id.eq_ignore_ascii_case(spelling))
        .map_or(id, |(_, name)| name)
}

/// Whether `model` is one of Meta's Muse models, on Meta or a gateway.
pub fn is_muse(model: &ModelInfo) -> bool {
    bare_id(&model.model).starts_with("muse-")
}

/// How much Meta's own `model` is: 0 on Meta's own API, 1 a Muse model on
/// a gateway, 2 anyone else's.
fn meta_rank(model: &ModelInfo) -> u8 {
    match (model.provider == META, is_muse(model)) {
        (true, _) => 0,
        (false, true) => 1,
        (false, false) => 2,
    }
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
    // the user's order gives it; open work goes to Muse Wonder first, when
    // Meta serves it and it fits (its price is Meta's, which the setting
    // states).
    let texts: &[&str] = match need.clarity {
        Clarity::Open => &[MUSE_WONDER, MUSE_SPARK],
        Clarity::Defined | Clarity::ByTask => &[MUSE_SPARK],
    };
    for text in texts.iter().filter(|_| need.writes.is_empty()) {
        let mut muse: Vec<&ModelInfo> = configured
            .iter()
            .copied()
            .filter(|model| bare_id(&model.model) == *text && need.runs_on(model, &needs))
            .filter(|model| *text != MUSE_WONDER || model.provider == META)
            .collect();
        muse.sort_by_key(|model| {
            (
                model.provider != META,
                place(catalog.order, &model.provider),
            )
        });
        if let Some(best) = muse.first() {
            return chosen(best, catalog);
        }
    }
    let mut fitting: Vec<&ModelInfo> = configured
        .iter()
        .copied()
        .filter(|model| need.runs_on(model, &needs))
        .collect();
    fitting.sort_by_key(|model| key(model, &needs, catalog.order, need));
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
            (missed, key(model, &makes, catalog.order, need))
        });
        if let Some(best) = makers.first() {
            return chosen(best, catalog);
        }
    }
    if let Some(offer) = offer(need, &needs, catalog, scope) {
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

/// How good a fitting model is: lower is better. One made for the purpose
/// of what the stage writes (media, or text for `code` or `prose`) comes
/// before one nothing is known of, then Meta's own, then the user's order,
/// then the lowest price, with an unpriced model last. Prices compare within
/// one basis (per million tokens, per image, per second of video): models
/// charged on different bases, which cannot be converted into one another,
/// keep a fixed order by basis.
fn key<'a>(
    model: &'a ModelInfo,
    needs: &[ContentNeed],
    order: &[String],
    stage: &StageNeed,
) -> (Fitness, u8, usize, bool, &'a str, u64) {
    let rate = model.pricing.as_ref().and_then(super::ModelPricing::rate);
    let (basis, amount) = rate.unwrap_or(("", u64::MAX));
    let text = stage.text_purpose().map_or(Fitness::Verified, |purpose| {
        purposes::fitness(&model.model, purpose)
    });
    (
        suits_all(model, needs).max(text),
        meta_rank(model),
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
    stage: &StageNeed,
    needs: &[ContentNeed],
    catalog: &Catalog<'_>,
    scope: Scope,
) -> Option<ProviderOffer> {
    let fits = |needs: &[ContentNeed]| -> Vec<&ModelInfo> {
        let mut fitting: Vec<&ModelInfo> = catalog
            .models
            .iter()
            .filter(|model| !model.configured && stage.runs_on(model, needs))
            .filter(|model| scope == Scope::Agent || is_muse(model))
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
    let needs = match fitting.is_empty() && scope == Scope::Agent && !makes.is_empty() {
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
        .filter(|_| scope == Scope::Agent && !verified)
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
        StagePick::Model { route, .. } if bare_id(&route.model) == MUSE_WONDER => format!(
            "{stage} runs on Meta's Muse Wonder, with Muse Spark behind it: its work is open, \
             needing investigation and clarity before it can be done, and you allow the deeper \
             model for ambiguous work."
        ),
        StagePick::Model { route, .. } if on_meta(route) => format!(
            "{stage} runs on Meta's {}, through Meta's own API first and then your provider \
             order if Meta is unavailable: it {what}.",
            if pick_is_spark(pick) {
                "Muse Spark"
            } else {
                &route.model
            }
        ),
        StagePick::Model { .. } if need.writes.is_empty() && pick_is_spark(pick) => {
            format!("{stage} runs on Meta's Muse Spark, on your provider order: it {what}.")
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
            format!("{stage} goes to an agent: Meta's Muse models can't browse with tools here.")
        }
        StagePick::Offload { mime } => {
            format!("{stage} goes to an agent: Meta's Muse models can't handle {mime}.")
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

/// Why a stage runs on `pick`, a model the project chose before for what
/// it handles and kept: [`reason_in`] for Meta's own Muse models, whose
/// reason holds whenever they are picked; for any other, that the project
/// chose it before, since a fresh choice may differ.
pub fn kept_reason(need: &StageNeed, pick: &StagePick, catalog: &Catalog<'_>) -> String {
    let said = match pick {
        StagePick::Model { route, .. } if !on_meta(route) => format!(
            "{} runs on {}, as this project chose before: it {}.",
            need.stage,
            pick.name().unwrap_or_default(),
            what(need)
        ),
        _ => reason(need, pick),
    };
    let said = with_stand_ins(said, need, pick, catalog);
    with_unverified(said, need, pick, catalog)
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

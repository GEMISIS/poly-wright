//! The models PolyWright runs stages on, by role.
//!
//! A role (defined work, open work, review, design, vision, fast steps, one
//! narrow choice) is a ranked list of bare model names in `roles.toml`, best first. Leviath
//! routes a bare name by the user's provider order, so the list never names
//! a provider; a model that is unavailable falls through to the next.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::clarity::Clarity;

mod expand;
pub use expand::{ExpandError, Inferred, expand, expand_noting, reviewed_by_graph};

mod dispatch;
pub use dispatch::{SameFamily, effective_head, repartition};

/// The bundled table.
const TABLE: &str = include_str!("roles.toml");

/// What a stage's model is chosen for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Specified work: implementing, building, verifying against a spec.
    Defined,
    /// Work that needs investigating and clarifying before it can be done.
    Open,
    /// Judging someone else's work.
    Review,
    /// Designing: structure, interfaces, look and feel.
    Design,
    /// Reading images and other visual input.
    Vision,
    /// Small, quick steps.
    Fast,
    /// The Project Agent's own conversation turns. Not for agent stages.
    Chat,
    /// One narrow choice PolyWright asks in its own code, such as which
    /// component shows a piece of a kind. Not for agent stages.
    Decide,
}

impl Role {
    /// Every role, in the table's order.
    pub const ALL: [Role; 8] = [
        Role::Defined,
        Role::Open,
        Role::Review,
        Role::Design,
        Role::Vision,
        Role::Fast,
        Role::Chat,
        Role::Decide,
    ];

    /// Every role an agent stage may use: all but [`Role::Chat`] and
    /// [`Role::Decide`], which PolyWright's own code runs.
    pub const STAGE: [Role; 6] = [
        Role::Defined,
        Role::Open,
        Role::Review,
        Role::Design,
        Role::Vision,
        Role::Fast,
    ];

    /// The role a word names (`review`, case and spaces aside).
    pub fn parse(word: &str) -> Option<Self> {
        let word = word.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|role| role.word() == word)
    }

    /// The word that names the role.
    pub fn word(self) -> &'static str {
        match self {
            Self::Defined => "defined",
            Self::Open => "open",
            Self::Review => "review",
            Self::Design => "design",
            Self::Vision => "vision",
            Self::Fast => "fast",
            Self::Chat => "chat",
            Self::Decide => "decide",
        }
    }

    /// What the role is for, in a phrase.
    pub fn purpose(self) -> &'static str {
        match self {
            Self::Defined => "specified work: implementing, building, verifying against a spec",
            Self::Open => "open work: investigating unknowns, clarifying requirements, planning",
            Self::Review => "judging someone else's work",
            Self::Design => "designing structure, interfaces, look and feel",
            Self::Vision => "reading images and other visual input",
            Self::Fast => "small, quick steps",
            Self::Chat => {
                "the Project Agent's own conversation turns: tool calling, short planning, \
                 answering about the project"
            }
            Self::Decide => {
                "one narrow choice with a small answer, such as which component shows a piece"
            }
        }
    }

    /// The role a stage of `clarity` runs as, for a task that is `ambiguous`
    /// or not.
    pub fn for_clarity(clarity: Clarity, ambiguous: bool) -> Self {
        match clarity.open(ambiguous) {
            true => Self::Open,
            false => Self::Defined,
        }
    }
}

/// How a model can be served.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// Through OpenRouter.
    Openrouter,
    /// Through an OpenAI subscription (Codex).
    Codex,
    /// Through Meta's own API.
    Meta,
}

/// A model of a role's list.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RoleModel {
    /// The bare model id, as OpenRouter's id ends.
    pub id: String,
    /// The maker (`anthropic`, `openai`).
    pub family: String,
    /// How it can be served.
    pub reach: Vec<Tier>,
    /// What it is good for.
    pub notes: String,
}

/// The role a stage runs as, and the stage it reviews, when it reviews one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageRole {
    /// The stage's name. A graph names its role under `model_role`.
    pub stage: String,
    /// The role its model is chosen for.
    pub role: Role,
    /// The stage whose work it reviews, so its model is of another maker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviews: Option<String>,
}

/// One other spelling of a model.
#[derive(Debug, Deserialize)]
struct Alias {
    /// The spelling.
    spelling: String,
    /// The id PolyWright uses for it.
    id: String,
}

/// The table's file.
#[derive(Debug, Deserialize)]
struct File {
    model: Vec<RoleModel>,
    alias: Vec<Alias>,
    roles: BTreeMap<Role, Vec<String>>,
}

/// The role lists, the models in them, and what is known of makers.
#[derive(Debug)]
pub struct Roles {
    file: File,
}

/// The table, parsed once. It is bundled and tested, so it always parses.
static ROLES: LazyLock<Roles> = LazyLock::new(|| Roles::parse(TABLE).expect("roles.toml parses"));

/// The bundled role table.
pub fn table() -> &'static Roles {
    &ROLES
}

/// The makers of models by the start of their names.
const PREFIXES: [(&str, &str); 16] = [
    ("claude", "anthropic"),
    ("gpt", "openai"),
    ("o1", "openai"),
    ("o3", "openai"),
    ("o4", "openai"),
    ("gemini", "google"),
    ("imagen", "google"),
    ("veo", "google"),
    ("lyria", "google"),
    ("kimi", "moonshot"),
    ("grok", "xai"),
    ("deepseek", "deepseek"),
    ("glm", "zhipu"),
    ("qwen", "qwen"),
    ("muse", "meta"),
    ("llama", "meta"),
];

/// A provider's id (Leviath's: `grok` is xAI's sign-in, `xai` its keyed
/// provider) and the maker it is, where it is a maker's own.
const PROVIDERS: [(&str, &str); 6] = [
    ("grok", "xai"),
    ("xai", "xai"),
    ("meta", "meta"),
    ("anthropic", "anthropic"),
    ("openai", "openai"),
    ("google", "google"),
];

/// A gateway's vendor prefix and the maker it names, where they differ.
const VENDORS: [(&str, &str); 4] = [
    ("moonshotai", "moonshot"),
    ("x-ai", "xai"),
    ("z-ai", "zhipu"),
    ("meta-llama", "meta"),
];

/// `models` with the ones of `family` after the others, the order kept in
/// each half.
fn author_last<'a>(models: &[&'a RoleModel], family: Option<&str>) -> Vec<&'a RoleModel> {
    let (author, others): (Vec<&RoleModel>, Vec<&RoleModel>) = models
        .iter()
        .partition(|model| Some(model.family.as_str()) == family);
    others.into_iter().chain(author).collect()
}

/// The ids of `models`.
fn ids(models: &[&RoleModel]) -> Vec<String> {
    models.iter().map(|model| model.id.clone()).collect()
}

impl Roles {
    /// The table `text` (the format of `roles.toml`) describes.
    pub fn parse(text: &str) -> Result<Self, toml::de::Error> {
        Ok(Self {
            file: toml::from_str(text)?,
        })
    }

    /// The models of `role`, best first.
    pub fn list(&self, role: Role) -> Vec<&RoleModel> {
        self.file.roles[&role]
            .iter()
            .filter_map(|id| self.file.model.iter().find(|model| &model.id == id))
            .collect()
    }

    /// The ids of the models of `role`, best first.
    pub fn names(&self, role: Role) -> Vec<String> {
        ids(&self.list(role))
    }

    /// The models of `role` as a graph's `models` entries: a bare name,
    /// never a provider.
    pub fn entries(&self, role: Role) -> Vec<Value> {
        self.list(role)
            .iter()
            .map(|model| json!({"model": model.id}))
            .collect()
    }

    /// The maker of the model `bare`: the table's word, else the one its
    /// name starts with.
    pub fn family_of(&self, bare: &str) -> Option<&str> {
        let id = self.canonical(bare);
        if let Some(model) = self.file.model.iter().find(|model| model.id == id) {
            return Some(&model.family);
        }
        let lower = id.to_ascii_lowercase();
        PREFIXES
            .iter()
            .find(|(prefix, _)| lower.starts_with(prefix))
            .map(|(_, family)| *family)
    }

    /// The maker of a route: a gateway's `vendor/` prefix wins, then the
    /// maker the model's name says, then the maker the provider is
    /// (`grok` and `xai` are both xAI). A gateway route with no vendor prefix
    /// and a name no maker is known by yields the provider's id.
    pub fn maker_of_route(&self, provider: &str, model: &str) -> String {
        if let Some((vendor, _)) = model.split_once('/') {
            let vendor = vendor.to_ascii_lowercase();
            return VENDORS
                .iter()
                .find(|(spelling, _)| *spelling == vendor)
                .map_or(vendor, |(_, family)| (*family).to_string());
        }
        let own = PROVIDERS
            .iter()
            .find(|(id, _)| *id == provider)
            .map_or(provider, |(_, family)| *family);
        self.family_of(model).unwrap_or(own).to_string()
    }

    /// Where `bare` stands in `role`'s list; the list's length when absent.
    pub fn rank(&self, role: Role, bare: &str) -> usize {
        self.rank_canonical(role, self.canonical(bare))
    }

    /// [`Roles::rank`] for an id already folded by [`Roles::canonical`].
    pub fn rank_canonical(&self, role: Role, id: &str) -> usize {
        let list = &self.file.roles[&role];
        list.iter()
            .position(|named| named == id)
            .unwrap_or(list.len())
    }

    /// The one name PolyWright uses for `bare`: every spelling of a model
    /// (`muse-wonder`, `Muse-Wonder-1.0`) gives its id; any other name is
    /// returned as it is.
    pub fn canonical<'a>(&'a self, bare: &'a str) -> &'a str {
        let alias = self
            .file
            .alias
            .iter()
            .find(|alias| alias.spelling.eq_ignore_ascii_case(bare))
            .map(|alias| alias.id.as_str());
        let model = self
            .file
            .model
            .iter()
            .find(|model| model.id.eq_ignore_ascii_case(bare))
            .map(|model| model.id.as_str());
        alias.or(model).unwrap_or(bare)
    }

    /// The review list for work by `author_family`: every model of the
    /// author's maker after every other, the order kept in each half.
    pub fn reviewer_list(&self, author_family: Option<&str>) -> Vec<&RoleModel> {
        author_last(&self.list(Role::Review), author_family)
    }

    /// The role whose list `names` is, as it stands or as a reviewer
    /// partition of it. Never chat or decide, whose lists an agent stage
    /// does not use.
    pub fn is_role_list(&self, names: &[String]) -> Option<Role> {
        Role::STAGE.into_iter().find(|role| {
            let list = self.list(*role);
            names == ids(&list).as_slice()
                || list.iter().any(|model| {
                    let moved = author_last(&list, Some(&model.family));
                    names == ids(&moved).as_slice()
                })
        })
    }

    /// Each role an agent stage may use (every one but chat and decide), what it is
    /// for and its models, as text for a prompt.
    pub fn words(&self) -> String {
        Role::STAGE
            .iter()
            .map(|role| {
                format!(
                    "- {} ({}): {}",
                    role.word(),
                    role.purpose(),
                    self.names(*role).join(", ")
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[cfg(test)]
mod tests;

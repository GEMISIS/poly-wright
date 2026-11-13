//! The registry: what the model holds, described for agents
//! ([`Store::describe_registry`]); items found by kind, identity, name or
//! fingerprint ([`Store::find_items`]); and the duplicate protocol that
//! keeps a second copy of something out ([`duplicates`]).
//!
//! **Exact** duplicates are items of the same kind with the same identity
//! values, or with a file of the same SHA-256. **Near** ones have names
//! whose normalized trigram similarity is at least [`NEAR_NAME`], or agree
//! on at least [`NEAR_FIELDS`] of the (at least [`MIN_SHARED_FIELDS`])
//! fields both have. Each candidate says why, and which fields agree and
//! differ, so whoever decides (the user for a kind people see, the agent
//! for an internal one) can choose to reuse it, link to it, or create
//! anyway.

use std::collections::{BTreeMap, BTreeSet};

use panel_spec::model::{EditPolicy, KindInfo, LinkInfo, ModelInfo};
use panel_spec::shape::Shape;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::backend::StoreError;
use crate::item::ItemRecord;
use crate::kind::{ItemFilter, KindCatalog, KindDef};
use crate::store::Store;

/// The name similarity at which two items are near duplicates.
pub const NEAR_NAME: f64 = 0.8;
/// The share of shared fields that must agree for two items to be near
/// duplicates.
pub const NEAR_FIELDS: f64 = 0.8;
/// The fewest fields two items must both have for their agreement to say
/// anything.
pub const MIN_SHARED_FIELDS: usize = 3;
/// The most items [`Store::find_items`] returns when the query says no
/// limit.
pub const DEFAULT_FIND_LIMIT: usize = 20;
/// The lowest name similarity [`Store::find_items`] counts as a match.
pub const FIND_NAME: f64 = 0.3;

/// The fields an item's name is read from, first found first.
const NAME_FIELDS: [&str; 3] = ["name", "title", "label"];

/// Why an item may be a duplicate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum Evidence {
    /// It has the very key the new item would have.
    Key,
    /// The same values in the kind's identity fields.
    Identity {
        /// The identity fields.
        fields: Vec<String>,
    },
    /// A file with the same content.
    Sha256 {
        /// The slot it is in.
        slot: String,
        /// Its fingerprint.
        sha256: String,
    },
    /// A name this similar (0 to 1).
    Name {
        /// The similarity.
        similarity: f64,
    },
    /// This share of the fields both have agree (0 to 1).
    Fields {
        /// The share.
        overlap: f64,
    },
}

/// An item that may be the one being created.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    /// The existing item, `kind/id`.
    pub existing: String,
    /// Whether it is an exact duplicate (key, identity or fingerprint).
    pub exact: bool,
    /// Why it may be one.
    pub evidence: Vec<Evidence>,
    /// The fields both have with the same value.
    pub agree: Vec<String>,
    /// The fields both have with different values.
    pub differ: Vec<String>,
}

impl Candidate {
    /// The item that already has the key a new one would take.
    pub fn same_key(existing: &ItemRecord) -> Self {
        Self {
            existing: existing.key().to_string(),
            exact: true,
            evidence: vec![Evidence::Key],
            agree: Vec::new(),
            differ: Vec::new(),
        }
    }

    /// How strongly it matches, for ordering: exact first, then by its
    /// best similarity.
    fn strength(&self) -> f64 {
        let best = self.evidence.iter().fold(0.0_f64, |best, evidence| {
            best.max(match evidence {
                Evidence::Name { similarity } => *similarity,
                Evidence::Fields { overlap } => *overlap,
                Evidence::Key | Evidence::Identity { .. } | Evidence::Sha256 { .. } => 1.0,
            })
        });
        best + if self.exact { 1.0 } else { 0.0 }
    }
}

/// The items among `existing` that `record` may duplicate, exact ones
/// first, then the nearest. Only items of its kind (or one it extends, or
/// that extends it) count, and never a tombstone or the item itself.
pub fn duplicates(
    record: &ItemRecord,
    catalog: &KindCatalog,
    existing: &[ItemRecord],
) -> Vec<Candidate> {
    duplicates_among(record, catalog, existing)
        .into_iter()
        .map(|(_, candidate)| candidate)
        .collect()
}

/// [`duplicates`], each with the existing record it names.
pub(crate) fn duplicates_among<'a>(
    record: &ItemRecord,
    catalog: &KindCatalog,
    existing: &'a [ItemRecord],
) -> Vec<(&'a ItemRecord, Candidate)> {
    let key = record.key();
    let kind = record.kind.as_str();
    let def = catalog.get(kind);
    let identity = def.and_then(|def| def.identity_of(&record.fields));
    let name = name_of(record);
    let mut out: Vec<(&ItemRecord, Candidate)> = Vec::new();
    for other in existing {
        let other_kind = other.kind.as_str();
        let related = catalog.is_a(kind, other_kind) || catalog.is_a(other_kind, kind);
        if other.key() == key || other.tombstone.is_some() || !related {
            continue;
        }
        let mut evidence = Vec::new();
        if let (Some(mine), Some(def)) = (&identity, def)
            && def.identity_of(&other.fields).as_ref() == Some(mine)
        {
            evidence.push(Evidence::Identity {
                fields: def.identity.clone(),
            });
        }
        for part in &record.parts {
            let same = other
                .parts
                .iter()
                .any(|p| p.blob.sha256 == part.blob.sha256);
            if same {
                evidence.push(Evidence::Sha256 {
                    slot: part.slot.clone(),
                    sha256: part.blob.sha256.clone(),
                });
            }
        }
        let exact = !evidence.is_empty();
        if let (Some(mine), Some(theirs)) = (&name, name_of(other)) {
            let score = similarity(mine, &theirs);
            if score >= NEAR_NAME {
                evidence.push(Evidence::Name { similarity: score });
            }
        }
        let (agree, differ) = compare(&record.fields, &other.fields);
        let shared = agree.len() + differ.len();
        if shared >= MIN_SHARED_FIELDS {
            let overlap = agree.len() as f64 / shared as f64;
            if overlap >= NEAR_FIELDS {
                evidence.push(Evidence::Fields { overlap });
            }
        }
        if !evidence.is_empty() {
            let candidate = Candidate {
                existing: other.key().to_string(),
                exact,
                evidence,
                agree,
                differ,
            };
            out.push((other, candidate));
        }
    }
    out.sort_by(|(_, a), (_, b)| b.strength().total_cmp(&a.strength()));
    out
}

/// The fields `a` and `b` both have (and not null), split into those that
/// agree and those that differ.
fn compare(a: &Map<String, Value>, b: &Map<String, Value>) -> (Vec<String>, Vec<String>) {
    let mut agree = Vec::new();
    let mut differ = Vec::new();
    for (name, value) in a {
        match b.get(name) {
            Some(other) if value.is_null() || other.is_null() => {}
            Some(other) if other == value => agree.push(name.clone()),
            Some(_) => differ.push(name.clone()),
            None => {}
        }
    }
    (agree, differ)
}

/// An item's name: its first non-empty `name`, `title` or `label` field.
pub fn name_of(record: &ItemRecord) -> Option<String> {
    NAME_FIELDS
        .iter()
        .filter_map(|field| record.fields.get(*field).and_then(Value::as_str))
        .map(str::trim)
        .find(|name| !name.is_empty())
        .map(str::to_owned)
}

/// `text` normalized for comparing names: lowercase letters and digits,
/// with single spaces between words.
pub fn normalize(text: &str) -> String {
    let lower: String = text
        .chars()
        .map(|c| match c.is_alphanumeric() {
            true => c.to_lowercase().next().unwrap_or(c),
            false => ' ',
        })
        .collect();
    lower.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The trigrams of `text` normalized, padded so short words have some.
fn trigrams(text: &str) -> BTreeSet<[char; 3]> {
    let padded: Vec<char> = format!("  {} ", normalize(text)).chars().collect();
    padded.windows(3).map(|w| [w[0], w[1], w[2]]).collect()
}

/// How similar two names are, 0 to 1: the Dice coefficient of their
/// normalized trigrams (1 for the same name however it is written).
pub fn similarity(a: &str, b: &str) -> f64 {
    // Padded, even an empty name has a trigram, so neither side is empty.
    let (a, b) = (trigrams(a), trigrams(b));
    let shared = a.intersection(&b).count();
    (2 * shared) as f64 / (a.len() + b.len()) as f64
}

/// What a search for items wants. Every part narrows.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FindQuery {
    /// Only items of this kind (or one that extends it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Only items with these field values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<Map<String, Value>>,
    /// Only items whose name (or id) is like this, best first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_like: Option<String>,
    /// Only items with a file of this SHA-256.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// At most this many; [`DEFAULT_FIND_LIMIT`] when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

/// An item a search found.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Found {
    /// The item, `kind/id`.
    pub key: String,
    /// Its kind.
    pub kind: String,
    /// Its name, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Its version.
    pub version: u64,
    /// How well it matched the name asked for (1 when no name was).
    pub score: f64,
}

/// One file slot of a kind, described.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotSummary {
    /// The slot.
    pub name: String,
    /// The mime patterns it takes.
    pub accepts: Vec<String>,
    /// Whether it holds many files.
    pub many: bool,
}

/// One link of a kind, described.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefSummary {
    /// The link.
    pub name: String,
    /// The kind it links to, when it is held to one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Whether it links many items.
    pub many: bool,
    /// Which of the kind's items it takes, written `where`: field name
    /// to a value, or to a list of values; empty takes every one.
    #[serde(
        default,
        rename = "where",
        skip_serializing_if = "ItemFilter::is_empty"
    )]
    pub filter: ItemFilter,
}

/// One kind, described for an agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KindSummary {
    /// Its id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// What it is.
    pub description: String,
    /// Whether it is a core kind, which every project has.
    pub core: bool,
    /// The core kind it extends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extends: Option<String>,
    /// Its fields' JSON Schema.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Value>,
    /// Its identity fields.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub identity: Vec<String>,
    /// What edits its items take.
    pub policy: EditPolicy,
    /// Whether it is an agent's own working kind.
    pub internal: bool,
    /// Its file slots.
    pub parts: Vec<SlotSummary>,
    /// Its links.
    pub refs: Vec<RefSummary>,
    /// How many items it has (tombstones left out).
    pub count: usize,
}

/// One edge of the link graph: items of `from` linking items of `to`
/// through `link`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkSummary {
    /// The linking kind.
    pub from: String,
    /// The link.
    pub link: String,
    /// The linked kind (`*` when the link takes any kind and none is
    /// linked yet).
    pub to: String,
    /// How many links there are.
    pub count: usize,
}

/// What the model holds: every kind, and the shape of the link graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Registry {
    /// Every kind, core ones first.
    pub kinds: Vec<KindSummary>,
    /// The link graph's edges: every declared link, and every link items
    /// have.
    pub links: Vec<LinkSummary>,
    /// Every ref whose `where` no longer fits the kind it links to, and
    /// every link that holds an item its ref's `where` doesn't take (the
    /// item changed since it was linked), in words: kept, and reported.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<String>,
}

/// `def` described, with `count` items.
fn summary(def: &KindDef, count: usize) -> KindSummary {
    KindSummary {
        id: def.id.to_string(),
        name: def.name.clone(),
        description: def.description.clone(),
        core: KindCatalog::is_core(def.id.as_str()),
        extends: def.extends.as_ref().map(ToString::to_string),
        fields: def.fields.clone(),
        identity: def.identity.clone(),
        policy: def.policy,
        internal: def.internal,
        parts: def
            .parts
            .iter()
            .map(|slot| SlotSummary {
                name: slot.name.clone(),
                accepts: slot.accepts.clone(),
                many: slot.many,
            })
            .collect(),
        refs: def
            .refs
            .iter()
            .map(|link| RefSummary {
                name: link.name.clone(),
                kind: link.kind.as_ref().map(ToString::to_string),
                many: link.many,
                filter: link.filter.clone(),
            })
            .collect(),
        count,
    }
}

/// A JSON Schema's shape: a record of its properties' shapes, each from
/// its `type`, `enum` and `format` (`ref:<kind>` is a link,
/// `textarea`/`markdown` prose).
pub fn shape_of(schema: Option<&Value>) -> Shape {
    let Some(schema) = schema else {
        return Shape::any_record();
    };
    if let Some(values) = schema.get("enum").and_then(Value::as_array) {
        let names: Vec<String> = values
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        return Shape::Enum(names);
    }
    let format = schema.get("format").and_then(Value::as_str).unwrap_or("");
    match schema.get("type").and_then(Value::as_str) {
        Some("string") => match format {
            "textarea" | "markdown" => Shape::Document,
            _ => match format.strip_prefix("ref:") {
                Some(kind) => Shape::ItemRef(Some(kind.to_owned())),
                None => Shape::Text,
            },
        },
        Some("number" | "integer") => Shape::Number,
        Some("boolean") => Shape::Bool,
        Some("array") => Shape::collection(match schema.get("items") {
            Some(items) => shape_of(Some(items)),
            None => Shape::Any,
        }),
        Some("object") | None if schema.get("properties").is_some() => {
            let fields = schema
                .get("properties")
                .and_then(Value::as_object)
                .map(|props| {
                    props
                        .iter()
                        .map(|(name, inner)| (name.clone(), shape_of(Some(inner))))
                        .collect::<BTreeMap<String, Shape>>()
                })
                .unwrap_or_default();
            Shape::Record(fields)
        }
        Some("object") => Shape::any_record(),
        _ => Shape::Any,
    }
}

impl Store {
    /// The kinds, resolved, with the project's own checked against them.
    pub fn catalog(&self) -> Result<KindCatalog, StoreError> {
        Ok(KindCatalog::with_project(self.backend().load_kinds()?).0)
    }

    /// What the model holds: every kind with its schema and item count,
    /// and the link graph's shape.
    pub fn describe_registry(&self) -> Result<Registry, StoreError> {
        let catalog = self.catalog()?;
        let items = self.backend().load_all_items()?;
        let live: Vec<&ItemRecord> = items.iter().filter(|i| i.tombstone.is_none()).collect();
        let kinds = catalog
            .kinds()
            .into_iter()
            .map(|def| {
                let count = live.iter().filter(|i| i.kind == def.id).count();
                summary(def, count)
            })
            .collect();
        let mut edges: BTreeMap<(String, String, String), usize> = BTreeMap::new();
        for def in catalog.kinds() {
            for link in &def.refs {
                let to = link
                    .kind
                    .as_ref()
                    .map_or("*".to_owned(), ToString::to_string);
                edges
                    .entry((def.id.to_string(), link.name.clone(), to))
                    .or_default();
            }
        }
        for item in &live {
            for link in &item.refs {
                let declared = catalog
                    .reference(item.kind.as_str(), &link.name)
                    .and_then(|def| def.kind.as_ref())
                    .map(ToString::to_string);
                let to = declared.unwrap_or_else(|| link.kind.to_string());
                *edges
                    .entry((item.kind.to_string(), link.name.clone(), to))
                    .or_default() += 1;
            }
        }
        let wild: BTreeSet<(String, String)> = edges
            .keys()
            .filter(|(_, _, to)| to != "*")
            .map(|(from, link, _)| (from.clone(), link.clone()))
            .collect();
        let links = edges
            .into_iter()
            .filter(|((from, link, to), _)| {
                to != "*" || !wild.contains(&(from.clone(), link.clone()))
            })
            .map(|((from, link, to), count)| LinkSummary {
                from,
                link,
                to,
                count,
            })
            .collect();
        let mut problems = catalog.where_problems();
        problems.extend(catalog.link_misfits(&items));
        Ok(Registry {
            kinds,
            links,
            problems,
        })
    }

    /// The items `query` finds, best first.
    pub fn find_items(&self, query: &FindQuery) -> Result<Vec<Found>, StoreError> {
        let catalog = self.catalog()?;
        let mut found: Vec<Found> = Vec::new();
        for item in self.backend().load_all_items()? {
            if item.tombstone.is_some() {
                continue;
            }
            let kind_fits = query
                .kind
                .as_ref()
                .is_none_or(|kind| catalog.is_a(item.kind.as_str(), kind));
            let identity_fits = query.identity.as_ref().is_none_or(|values| {
                values
                    .iter()
                    .all(|(field, value)| item.fields.get(field) == Some(value))
            });
            let sha_fits = query
                .sha256
                .as_ref()
                .is_none_or(|sha| item.parts.iter().any(|part| part.blob.sha256 == *sha));
            if !(kind_fits && identity_fits && sha_fits) {
                continue;
            }
            let name = name_of(&item);
            let score = match &query.name_like {
                None => 1.0,
                Some(like) => {
                    let named = name.clone().unwrap_or_else(|| item.id.0.clone());
                    let contains = normalize(&named).contains(&normalize(like));
                    let score = similarity(&named, like);
                    match contains {
                        true => score.max(FIND_NAME),
                        false => score,
                    }
                }
            };
            if score < FIND_NAME {
                continue;
            }
            found.push(Found {
                key: item.key().to_string(),
                kind: item.kind.to_string(),
                name,
                version: item.version,
                score,
            });
        }
        found.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.key.cmp(&b.key)));
        found.truncate(query.limit.unwrap_or(DEFAULT_FIND_LIMIT));
        Ok(found)
    }

    /// The items `record` may duplicate (see [`duplicates`]), for a
    /// record staged elsewhere, such as an agent's output with its files.
    pub fn duplicates(&self, record: &ItemRecord) -> Result<Vec<Candidate>, StoreError> {
        let catalog = self.catalog()?;
        Ok(duplicates(
            record,
            &catalog,
            &self.backend().load_all_items()?,
        ))
    }
}

/// What a store tells a panel spec's validator about the model. A store
/// that can't be read knows of no kinds and no items.
impl ModelInfo for Store {
    fn kind(&self, id: &str) -> Option<KindInfo> {
        let catalog = self.catalog().ok()?;
        let def = catalog.get(id)?;
        let mut info = KindInfo::new(shape_of(def.fields.as_ref())).policy(def.policy);
        for slot in &def.parts {
            let mime = slot.accepts.first().map_or("*/*", String::as_str);
            info = info.part(&slot.name, mime);
        }
        for link in &def.refs {
            info.links.insert(
                link.name.clone(),
                LinkInfo {
                    target: link.kind.as_ref().map(ToString::to_string),
                },
            );
        }
        Some(info)
    }

    fn kind_ids(&self) -> Vec<String> {
        self.catalog()
            .map(|catalog| catalog.kinds().iter().map(|k| k.id.to_string()).collect())
            .unwrap_or_default()
    }

    fn item_kind(&self, key: &str) -> Option<String> {
        let key = crate::item::ItemKey::parse(key).ok()?;
        let item = self.backend().load_item(&key).ok()??;
        Some(item.kind.to_string())
    }

    fn item_keys(&self) -> Vec<String> {
        self.backend()
            .load_all_items()
            .map(|items| items.iter().map(|i| i.key().to_string()).collect())
            .unwrap_or_default()
    }

    fn item_part_mime(&self, key: &str, slot: &str) -> Option<String> {
        let key = crate::item::ItemKey::parse(key).ok()?;
        let item = self.backend().load_item(&key).ok().flatten()?;
        let mut mimes = item
            .parts
            .iter()
            .filter(|part| part.slot == slot)
            .map(|part| part.blob.mime_type.to_string());
        // A slot whose files are of several types (a sprite's sheet and its
        // JSON index) is no one type: a view takes the file of its own.
        let mime = mimes.next()?;
        mimes.all(|other| other == mime).then_some(mime)
    }

    fn file_part(&self, path: &str) -> Option<(String, String)> {
        // A store that can't be read holds no item's part.
        let items = self.backend().load_all_items().unwrap_or_default();
        items.iter().find_map(|item| {
            let part = item.parts.iter().find(|part| part.path.as_str() == path)?;
            Some((item.key().to_string(), part.slot.clone()))
        })
    }

    fn agent_kinds(&self, id: &str) -> Option<panel_spec::AgentKinds> {
        let key = crate::item::ItemKey::parse(&format!("{}/{id}", crate::kind::AGENT)).ok()?;
        let agent = self.backend().load_item(&key).ok().flatten()?;
        let kinds = |field: &str| -> Vec<String> {
            let list = agent
                .fields
                .get(field)
                .and_then(serde_json::Value::as_array);
            list.into_iter()
                .flatten()
                .filter_map(|kind| {
                    let kind = kind.get("kind").unwrap_or(kind);
                    kind.as_str().map(str::to_owned)
                })
                .collect()
        };
        Some(panel_spec::AgentKinds {
            consumes: kinds("consumes"),
            produces: kinds("produces"),
        })
    }
}

#[cfg(test)]
mod tests;

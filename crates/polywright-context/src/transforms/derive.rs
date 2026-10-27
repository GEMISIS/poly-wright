//! Derived items: what a transform's output becomes in the store, and how
//! fresh it is.

use std::sync::Arc;

use leviath_core::mime::{MimeRegistry, sha256_hex};
use panel_spec::model::EditPolicy;
use panel_spec::slice::Mutation;
use serde_json::{Map, Value};

use super::{Context, Output, Transform, TransformError, Transforms};
use crate::ids::ItemId;
use crate::item::{Derivation, DerivationInput, ItemKey, ItemRecord, ItemRef, PartRef};
use crate::kind::{KindCatalog, KindDef, KindId, project_registry};
use crate::store::{Envelope, Store};

/// How fresh a transform step's derived item is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Freshness {
    /// It has not been computed.
    Absent,
    /// Its inputs and params are the ones it was computed from.
    Fresh,
    /// Its inputs or params changed since.
    Stale,
    /// A background job is computing it.
    Running,
    /// The last background job failed, with this message.
    Failed(String),
}

/// The kinds the project has now.
pub(super) fn kinds(store: &Store) -> Result<KindCatalog, TransformError> {
    let (catalog, _) = KindCatalog::with_project(store.backend().load_kinds()?);
    Ok(catalog)
}

/// One step's derived item(s): where they live and what they derive from.
#[derive(Clone)]
pub(super) struct Target {
    /// The store they are written to.
    pub store: Store,
    /// The transform that computes them.
    pub transform: Arc<dyn Transform>,
    /// Their kind.
    pub kind: KindId,
    /// What names them: the item's id, or a gallery's id prefix.
    pub group: String,
    /// What they are computed from.
    pub derivation: Derivation,
}

impl Target {
    /// The target of `transform` over `inputs` with `config`, standing for
    /// `anchor` (what the binding asked about, so one question keeps one
    /// derived item as its inputs change).
    pub fn new(
        store: &Store,
        transform: &Arc<dyn Transform>,
        anchor: &str,
        inputs: &[ItemRecord],
        config: &Map<String, Value>,
    ) -> Result<Self, TransformError> {
        let name: String = transform
            .id()
            .trim_start_matches("tf.")
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect::<String>()
            .to_ascii_lowercase();
        let kind = KindId::new(&format!("derived_{name}")).map_err(TransformError::Config)?;
        let hash = sha256_hex(format!("{}\n{anchor}", transform.id()).as_bytes());
        let mut sources: Vec<DerivationInput> = inputs
            .iter()
            .map(|i| DerivationInput {
                item: i.key(),
                version: i.version,
            })
            .collect();
        sources.sort_by(|a, b| a.item.cmp(&b.item));
        Ok(Self {
            store: store.clone(),
            transform: Arc::clone(transform),
            kind,
            group: format!("{name}-{}", hash.get(..12).unwrap_or(&hash)),
            derivation: Derivation {
                transform: transform.id().to_owned(),
                inputs: sources,
                config: config.clone(),
            },
        })
    }

    /// The derived items now, in order.
    pub fn existing(&self) -> Result<Vec<ItemRecord>, TransformError> {
        let backend = self.store.backend();
        if !self.transform.many() {
            let key = ItemKey {
                kind: self.kind.clone(),
                id: ItemId(self.group.clone()),
            };
            return Ok(backend
                .load_item(&key)?
                .filter(|item| item.tombstone.is_none())
                .into_iter()
                .collect());
        }
        let prefix = format!("{}-", self.group);
        let mut items = backend.load_items(&self.kind)?;
        items.retain(|item| item.id.0.starts_with(&prefix));
        items.sort_by(|a, b| a.id.0.cmp(&b.id.0));
        Ok(items)
    }

    /// Whether `existing` was computed from the current inputs and params.
    pub fn is_fresh(&self, existing: &[ItemRecord]) -> bool {
        !existing.is_empty()
            && existing
                .iter()
                .all(|item| item.derivation.as_ref() == Some(&self.derivation))
    }

    /// The derived items, computed first when they are missing or stale.
    pub fn ensure(&self, cx: &Context<'_>) -> Result<Vec<ItemRecord>, TransformError> {
        let existing = self.existing()?;
        if self.is_fresh(&existing) {
            return Ok(existing);
        }
        let output = self.transform.run(cx)?;
        self.write(&output, cx.items)
    }

    /// Save `output` as the derived items, replacing what was there:
    /// kind registered on first use, each item linked `derived_from` its
    /// sources, written as PolyWright itself.
    pub fn write(
        &self,
        output: &Output,
        sources: &[ItemRecord],
    ) -> Result<Vec<ItemRecord>, TransformError> {
        self.ensure_kind()?;
        let backend = self.store.backend();
        let rows = backend.load_mime_rows()?;
        let builtin = MimeRegistry::builtin();
        let registry = project_registry(&builtin, &rows).unwrap_or(builtin);
        let many = self.transform.many();
        for (n, out) in output.items.iter().enumerate() {
            let id = match many {
                true => format!("{}-{:04}", self.group, n + 1),
                false => self.group.clone(),
            };
            let mut record = ItemRecord::new(self.kind.clone(), ItemId(id));
            record.fields = out.fields.clone();
            record.derivation = Some(self.derivation.clone());
            record.refs = sources
                .iter()
                .map(|source| ItemRef {
                    name: "derived_from".to_owned(),
                    kind: source.kind.clone(),
                    id: source.id.clone(),
                })
                .collect();
            for file in &out.files {
                let sha = sha256_hex(&file.bytes);
                let path = backend.put_blob(&sha, &file.bytes)?;
                record.parts.push(PartRef::detect(
                    &file.slot,
                    path,
                    file.bytes.clone(),
                    &registry,
                ));
            }
            let (actor, origin) = Transforms::writer();
            self.store.apply_record(record, actor, origin, None)?;
        }
        // A gallery that shrank leaves frames behind: remove them.
        let kept = output.items.len();
        for old in self.existing()?.into_iter().skip(kept) {
            let (actor, origin) = Transforms::writer();
            let delete = Mutation::DeleteItem {
                item: old.key().to_string(),
            };
            let _ = self.store.apply(Envelope::new(delete, actor, origin));
        }
        self.existing()
    }

    /// Register the output kind, a derived one, when the project has not.
    fn ensure_kind(&self) -> Result<(), TransformError> {
        if kinds(&self.store)?.get(self.kind.as_str()).is_some() {
            return Ok(());
        }
        let id = self.transform.id();
        let mut def = KindDef::new(self.kind.clone(), &format!("Derived {id}"));
        def.description = format!("Computed by {id}; recomputed when its inputs change.");
        def.policy = EditPolicy::Derived;
        def.parts = self.transform.slots();
        let (actor, origin) = Transforms::writer();
        self.store.register_kinds(vec![def], actor, origin)?;
        Ok(())
    }
}

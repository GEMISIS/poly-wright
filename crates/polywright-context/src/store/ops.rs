//! Judging a change: what it reads, the checks it must pass, and the
//! [`Plan`] of records it writes, which [`super::commit`] applies.

use crate::clock::Timestamp;
use leviath_core::mime::MimeRegistry;
use panel_spec::error::ErrorCode;
use panel_spec::model::EditPolicy;
use panel_spec::slice::{Actor, Mutation, MutationKind, Origin};
use panel_spec::suggest;

use super::commit::{Plan, Write, commit};
use super::{Applied, Envelope, Refusal};
use crate::backend::ItemStore;
use crate::bus::Changed;
use crate::item::{ItemKey, ItemRecord};
use crate::kind::contracts::held;
use crate::kind::{KindCatalog, KindDef, project_registry};
use crate::log::Log;

mod copy;
mod external;
pub(super) mod items;
mod kinds;
mod merge;
mod part;
mod rebind;
pub(super) mod record;
pub(crate) mod text;
mod values;
pub(super) mod working;

/// What judging one change reads.
pub(super) struct Ctx<'a> {
    /// Where kinds and items are kept.
    pub backend: &'a dyn ItemStore,
    /// The kinds, checked and resolved.
    pub catalog: KindCatalog,
    /// Who makes it.
    pub actor: &'a Actor,
    /// The change and how to judge it, when it came in an envelope.
    pub envelope: Option<&'a Envelope>,
    /// The time now, for what it stamps.
    pub now: Timestamp,
}

/// Check `envelope`'s change against `backend` and apply it, logged in
/// `log`; what it did and what to announce.
pub(super) fn apply(
    backend: &dyn ItemStore,
    log: &Log,
    envelope: &Envelope,
) -> Result<(Applied, Changed), Refusal> {
    let ctx = Ctx::new(backend, &envelope.actor, Some(envelope))?;
    let plan = ctx.plan(&envelope.mutation)?;
    ctx.keeps_all(&plan)?;
    commit(
        backend,
        log,
        plan,
        &envelope.mutation,
        &envelope.actor,
        &envelope.origin,
    )
}

/// Check `defs` against `backend` and register them together (see
/// [`super::Store::register_kinds`]).
pub(super) fn register_kinds(
    backend: &dyn ItemStore,
    log: &Log,
    defs: Vec<KindDef>,
    actor: &Actor,
    origin: &Origin,
) -> Result<(Applied, Changed), Refusal> {
    let Some(first) = defs.first() else {
        return Ok((Applied::default(), Changed::default()));
    };
    let mutation = kinds::registration(first);
    let ctx = Ctx::new(backend, actor, None)?;
    let plan = kinds::register_all(&ctx, defs)?;
    commit(backend, log, plan, &mutation, actor, origin)
}

/// Check `record` against `backend` and save it whole (see
/// [`super::Store::apply_record`]).
pub(super) fn apply_record(
    backend: &dyn ItemStore,
    log: &Log,
    record: ItemRecord,
    actor: &Actor,
    origin: &Origin,
    base_version: Option<u64>,
) -> Result<(Applied, Changed), Refusal> {
    let ctx = Ctx::new(backend, actor, None)?;
    let (mutation, plan) = record::plan(&ctx, record, base_version)?;
    commit(backend, log, plan, &mutation, actor, origin)
}

impl<'a> Ctx<'a> {
    /// What judging a change by `actor` on `backend` reads.
    pub fn new(
        backend: &'a dyn ItemStore,
        actor: &'a Actor,
        envelope: Option<&'a Envelope>,
    ) -> Result<Self, Refusal> {
        let (catalog, _) = KindCatalog::with_project(backend.load_kinds()?);
        Ok(Self {
            backend,
            catalog,
            actor,
            envelope,
            now: Timestamp::now(),
        })
    }

    /// The records `mutation` writes, once it passes every check.
    fn plan(&self, mutation: &Mutation) -> Result<Plan, Refusal> {
        match mutation {
            Mutation::CreateItem { kind, id, fields } => {
                items::create(self, kind, id.as_deref(), fields)
            }
            Mutation::SetField { item, path, value } => items::set_field(self, item, path, value),
            Mutation::SetAsset { item, slot, path } => items::set_asset(self, item, slot, path),
            Mutation::SetPartValue {
                item,
                slot,
                path,
                value,
            } => part::set_part_value(self, item, slot, path, value),
            Mutation::StartPart { item, slot, value } => part::start_part(self, item, slot, value),
            Mutation::SetFileText {
                item,
                text,
                base_sha256,
            } => text::set_file_text(self, item, text, base_sha256),
            Mutation::AddLink { from, link, to } => items::add_link(self, from, link, to),
            Mutation::RemoveLink { from, link, to } => items::remove_link(self, from, link, to),
            Mutation::DeleteItem { item } => items::delete(self, item),
            Mutation::Annotate { item, note, region } => {
                items::annotate(self, item, note, region.as_ref())
            }
            Mutation::RegisterType { kind, definition } => kinds::register(self, kind, definition),
            Mutation::MergeItems {
                survivor,
                duplicate,
            } => merge::merge(self, survivor, duplicate),
            Mutation::MarkDuplicate { item, of } => items::mark_duplicate(self, item, of),
            Mutation::AddEditLayer { item, slot, layer } => {
                working::add_layer(self, item, slot, layer)
            }
            Mutation::UpdateLayer {
                item,
                slot,
                layer,
                payload,
            } => working::update_layer(self, item, slot, layer, payload),
            Mutation::RemoveLayer { item, slot, layer } => {
                working::remove_layer(self, item, slot, layer)
            }
            Mutation::SetLayerVisibility {
                item,
                slot,
                layer,
                visible,
            } => working::set_visibility(self, item, slot, layer, *visible),
            Mutation::CommitAsset { item, slot } => working::commit_asset(self, item, slot),
            Mutation::DiscardWorkingCopy { item, slot } => working::discard(self, item, slot),
            Mutation::ExternalEdit { item, path, sha256 } => {
                external::external_edit(self, item, path, sha256)
            }
            Mutation::RebaseWorkingCopy { item, slot } => external::rebase(self, item, slot),
            Mutation::ForkWorkingCopy { item, slot, id } => {
                external::fork(self, item, slot, id.as_deref())
            }
            Mutation::Rebind {
                item,
                field,
                name,
                path,
            } => rebind::rebind(self, item, field, name, path.as_deref()),
            Mutation::CopyItem {
                from,
                onto,
                kind,
                id,
                fields,
                parts,
                links,
                map,
                set,
            } => copy::copy(
                self,
                &copy::Ask {
                    from,
                    onto: onto.as_deref(),
                    kind: kind.as_deref(),
                    id: id.as_deref(),
                    fields: fields.as_deref(),
                    parts: parts.as_deref(),
                    links: links.as_deref(),
                    map,
                    set,
                },
            ),
        }
    }

    /// The item `key` names, which must parse.
    pub fn key(&self, key: &str) -> Result<ItemKey, Refusal> {
        ItemKey::parse(key)
            .map_err(|message| Refusal::rejected(ErrorCode::BindingUnresolvable, message))
    }

    /// The item `key` names, which must exist.
    pub fn existing(&self, key: &str) -> Result<ItemRecord, Refusal> {
        let parsed = self.key(key)?;
        match self.backend.load_item(&parsed)? {
            Some(record) => Ok(record),
            None => {
                let keys: Vec<String> = self
                    .backend
                    .load_all_items()?
                    .iter()
                    .map(|item| item.key().to_string())
                    .collect();
                Err(Refusal::Rejected(
                    panel_spec::error::PanelError::new(
                        ErrorCode::BindingUnresolvable,
                        format!("there is no item {key}"),
                    )
                    .suggest(suggest::near_owned(key, &keys)),
                ))
            }
        }
    }

    /// The live item `key` names: the item itself, or the survivor its
    /// tombstones lead to. Refused when they lead in a loop.
    pub fn live(&self, key: &str) -> Result<ItemRecord, Refusal> {
        let mut record = self.existing(key)?;
        let mut seen = vec![record.key()];
        while let Some(next) = record.tombstone.clone() {
            if seen.contains(&next) {
                return Err(Refusal::rejected(
                    ErrorCode::BindingUnresolvable,
                    format!("{key} was merged in a loop, so no item lives on for it"),
                ));
            }
            record = self.existing(&next.to_string())?;
            seen.push(next);
        }
        Ok(record)
    }

    /// Held unless `record` is at the version the writer last saw.
    pub fn guard(&self, record: &ItemRecord) -> Result<(), Refusal> {
        match self.envelope.and_then(|envelope| envelope.base_version) {
            Some(base) if base != record.version => Err(Refusal::Held {
                item: record.key().to_string(),
                base,
                current: record.version,
            }),
            _ => Ok(()),
        }
    }

    /// Refused when the run's scope does not reach `record`: an item it
    /// may change, one of a kind it may change, or one it made itself.
    pub fn in_scope(&self, record: &ItemRecord) -> Result<(), Refusal> {
        let Some(scope) = self.envelope.and_then(|envelope| envelope.scope.as_ref()) else {
            return Ok(());
        };
        let key = record.key().to_string();
        if scope.mutate_items.contains(&key)
            || scope.mutate_kinds.contains(record.kind.as_str())
            || self.made_it(record)
        {
            return Ok(());
        }
        Err(Refusal::Rejected(
            panel_spec::error::PanelError::new(
                ErrorCode::OutOfScope,
                format!("this run may not change {key}"),
            )
            .expected(format!(
                "one of the items {:?} or the kinds {:?}",
                scope.mutate_items, scope.mutate_kinds
            ))
            .actual(key),
        ))
    }

    /// Whether the agent making this change made `record`: its provenance's
    /// `created_by` is this very actor, run and all. An item a run created
    /// earlier, placed or still only staged (rehearsed in order, so made
    /// by it there too), is its own.
    fn made_it(&self, record: &ItemRecord) -> bool {
        matches!(self.actor, Actor::Agent { .. })
            && record
                .provenance
                .as_ref()
                .and_then(|p| p.created_by.as_ref())
                == Some(self.actor)
    }

    /// Refused when a run's change leaves an item it did not make held to
    /// other spec values, or read through another link, than before
    /// ([`held::moved`]): those are the asker's to change, never a run's,
    /// so a run can't lower the bar its own file is judged by (issue #331).
    ///
    /// It is asked of every item record a change's plan writes, once the
    /// plan is made ([`apply`]), so no route that writes an item's fields
    /// or links is left out, whichever operation it is. The routes, and
    /// whose they are:
    ///
    /// - A run's: `SetField` (`propose_set_field`, a selection's
    ///   replacement, a spec-first plan's save), `AddLink` and `RemoveLink`
    ///   (`propose_link`, `propose_unlink`), and `CreateItem` (which makes
    ///   a new item, or with `reuse` writes nothing). Each comes in an
    ///   envelope with the run's scope.
    /// - Never a run's: `SetPartValue`, `SetFileText`, `MergeItems`,
    ///   `DeleteItem` and the working-copy operations. No tool of a run's
    ///   context server proposes them; the person's panels and PolyWright
    ///   do, with no scope. A values file's fields taken back from its
    ///   content (`take_values`) are reached only through those.
    /// - `ExternalEdit`, the watcher's landing of a file a run wrote in its
    ///   copy of the project, has no run scope and stays as it is: the
    ///   project's file is the source of truth there, and a media part
    ///   beside it is checked at landing against the item as the project
    ///   has it.
    ///
    /// Only a value the part already had counts (the item's field, else
    /// the kind's value, else the contract's default, layered as the
    /// part's spec is): giving one nothing gave yet, or only empty
    /// ([`held::empty`]), as a plan run fills a spec's gap, is not refused,
    /// nor is the same value again, nor linking where nothing was linked.
    /// The person, PolyWright and the Project Agent carry no run scope, so
    /// they are never held to it, and neither is the person accepting a
    /// run's proposal (see [`Envelope::accepted`]).
    pub fn keeps_specs(&self, before: &ItemRecord, after: &ItemRecord) -> Result<(), Refusal> {
        let moved = self.moves(before, after);
        match moved.is_empty() {
            true => Ok(()),
            false => Err(Refusal::Rejected(held::refusal(&before.key(), &moved))),
        }
    }

    /// What a run's change of `before` to `after` moves that is the
    /// asker's to change ([`held::moved`]); nothing for an item the run
    /// made, and for a change that is no run's.
    pub fn moves(&self, before: &ItemRecord, after: &ItemRecord) -> Vec<held::Moved> {
        let run = self
            .envelope
            .is_some_and(|envelope| envelope.scope.is_some());
        let def = self.catalog.get(before.kind.as_str());
        match (run && !self.made_it(before), def) {
            (true, Some(def)) => held::moved(def, before, after),
            _ => Vec::new(),
        }
    }

    /// [`Self::keeps_specs`] for each item record `plan` writes, against
    /// the record it replaces; a new item is the run's own.
    fn keeps_all(&self, plan: &Plan) -> Result<(), Refusal> {
        for write in &plan.writes {
            let Write::Item(after) = write else {
                continue;
            };
            if let Some(before) = self.backend.load_item(&after.key())? {
                self.keeps_specs(&before, after)?;
            }
        }
        Ok(())
    }

    /// Refused when `record`'s kind (or its being derived, or merged away)
    /// does not take a change of kind `op`. PolyWright itself may write a
    /// derived item, to compute it again.
    pub fn permits(&self, record: &ItemRecord, op: MutationKind) -> Result<(), Refusal> {
        let key = record.key();
        if let Some(survivor) = &record.tombstone {
            return Err(Refusal::Rejected(
                panel_spec::error::PanelError::new(
                    ErrorCode::MutationNotPermitted,
                    format!("{key} was merged into {survivor}; change that instead"),
                )
                .suggest([survivor.to_string()]),
            ));
        }
        if record.file_text().is_some() && op != MutationKind::SetFileText {
            return Err(Refusal::Rejected(
                panel_spec::error::PanelError::new(
                    ErrorCode::MutationNotPermitted,
                    format!(
                        "{key} is the project file {}: a panel changes its text, nothing else",
                        record.id.0
                    ),
                )
                .expected("SetFileText".to_owned())
                .actual(format!("{op:?}")),
            ));
        }
        let policy = self.policy(record);
        let system = *self.actor == Actor::System && policy == EditPolicy::Derived;
        match policy.permits(op) || system {
            true => Ok(()),
            false => Err(Refusal::Rejected(
                panel_spec::error::PanelError::new(
                    ErrorCode::MutationNotPermitted,
                    format!("{key} is {}, so it takes no {op:?}", policy.name()),
                )
                .expected(format!("a change a {} item takes", policy.name()))
                .actual(format!("{op:?}")),
            )),
        }
    }

    /// What edits `record` takes: its kind's policy, and derived when it
    /// was computed by a transform.
    pub fn policy(&self, record: &ItemRecord) -> EditPolicy {
        let kind = self
            .catalog
            .get(record.kind.as_str())
            .map_or(EditPolicy::Authored, |kind| kind.policy);
        match (kind, &record.derivation) {
            (EditPolicy::Authored, Some(_)) => EditPolicy::Derived,
            (policy, _) => policy,
        }
    }

    /// Refused as a schema violation unless `record` fits its kind.
    pub fn fits(&self, record: &ItemRecord) -> Result<(), Refusal> {
        self.refuse(record, record.problems(&self.catalog))
    }

    /// [`Self::fits`], and for a change by an agent also refused for a field
    /// the kind does not name that `record` adds or changes over `before`
    /// ([`KindCatalog::unknown_fields`]): a field already held stays, so an
    /// older record can still be saved. A change by the person, or by
    /// PolyWright itself, is not judged so: a built-in control writes
    /// fields (an order, a start time) a kind need not declare.
    pub fn fits_written(
        &self,
        before: Option<&ItemRecord>,
        record: &ItemRecord,
    ) -> Result<(), Refusal> {
        if !matches!(self.actor, Actor::Agent { .. }) {
            return self.fits(record);
        }
        let problems = record.problems_written(&self.catalog, before);
        self.refuse(record, problems)
    }

    /// Refused as a schema violation naming `problems`, unless there are
    /// none. An agent, another program and PolyWright itself are told
    /// them by the kind's own terms (a pointer, the rule broken), which
    /// they fix a value by. The person is told what wasn't saved and
    /// what to do in a form's words ([`ItemRecord::plain_problems`]), with
    /// the kind's terms kept behind, as what was found.
    fn refuse(&self, record: &ItemRecord, problems: Vec<String>) -> Result<(), Refusal> {
        if problems.is_empty() {
            return Ok(());
        }
        let found = problems.join("; ");
        let message = match self.actor {
            Actor::User => format!(
                "{} wasn't saved. {}",
                record.label(),
                record.plain_problems(&self.catalog).join(" ")
            ),
            _ => format!("{} doesn't fit its kind: {found}", record.key()),
        };
        Err(Refusal::Rejected(
            panel_spec::error::PanelError::new(ErrorCode::SchemaViolation, message).actual(found),
        ))
    }

    /// Refused as a schema violation, with why in words, unless `kind`'s
    /// link `link` takes `target` by its `where` ([`KindCatalog::misfit`]).
    pub fn takes(&self, kind: &str, link: &str, target: &ItemRecord) -> Result<(), Refusal> {
        match self.catalog.misfit(kind, link, target) {
            None => Ok(()),
            Some(why) => Err(Refusal::Rejected(
                panel_spec::error::PanelError::new(ErrorCode::SchemaViolation, why.clone())
                    .actual(why),
            )),
        }
    }

    /// `record` one version on, changed now by the actor.
    pub fn touched(&self, record: &ItemRecord) -> ItemRecord {
        let mut record = record.clone();
        record.version += 1;
        record.updated = Some(self.now);
        record.provenance_mut().modified_by = Some(self.actor.clone());
        record
    }

    /// The checks every change to an existing item passes: the guard, the
    /// scope, and its policy for `op`.
    pub fn changeable(&self, key: &str, op: MutationKind) -> Result<ItemRecord, Refusal> {
        let record = self.existing(key)?;
        self.guard(&record)?;
        self.in_scope(&record)?;
        self.permits(&record, op)?;
        Ok(record)
    }

    /// The project's mime types: the built-in ones with its own rows on
    /// top (the built-in ones alone when its rows do not load).
    pub fn registry(&self) -> Result<MimeRegistry, Refusal> {
        let rows = self.backend.load_mime_rows()?;
        let builtin = MimeRegistry::builtin();
        Ok(project_registry(&builtin, &rows).unwrap_or(builtin))
    }
}

/// A plan that writes `record`.
pub(super) fn writes(record: ItemRecord) -> Plan {
    Plan::new(vec![Write::Item(Box::new(record))])
}

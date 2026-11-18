//! Which animated part a dispatch's job is for, resolved once, and the
//! job planned for it: what runs ([`super::prepare`]) and what the question
//! before it says it costs ([`super::cost`]) come from the same answer, so
//! the count asked about is the count of the pictures the run draws.

use std::path::Path;

use polywright_backend::tools::DispatchArgs;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::animation::files::{self, Index};
use polywright_core::kind::animation::job::AnimationJob;
use polywright_core::kind::{AnimationSpec, Contract, KindCatalog, KindId};
use polywright_core::specialist::ProjectSpecialist;

use super::change;
use crate::outputs::aimed;
use crate::service::Service;
use crate::spec_first::Unplanned;

/// The animated part a dispatch's job is for.
#[derive(Debug)]
pub(crate) struct Part<'a> {
    /// The kind whose part it is.
    pub(crate) kind: KindId,
    /// The part's slot.
    pub(crate) slot: String,
    /// The part's spec: the item's own states and frame size over the
    /// kind's.
    pub(crate) spec: AnimationSpec,
    /// What its pictures must look like, in words; empty when nothing.
    pub(crate) rules: String,
    /// The item it is a part of, when the dispatch's target is of that
    /// kind and has a record.
    pub(crate) target: Option<&'a ItemRecord>,
    /// Its index, when it has one that reads.
    pub(crate) index: Option<Index>,
}

/// The animated part `specialist`'s task on `args` fills: the first
/// animated slot in `catalog` of the kinds it fills ([`aimed`] at `aim`,
/// the item the dispatch named; only `args.slot` of it, when the dispatch
/// names one), with `target`'s part there (that item's record) as the
/// project at `root` holds it. `None` when the task fills no animated
/// slot. A spec the item hasn't completed is an [`Unplanned::Gap`], which
/// [`crate::spec_first`] may plan.
pub(crate) fn resolve<'a>(
    specialist: &ProjectSpecialist,
    args: &DispatchArgs,
    (catalog, aim, target): (&KindCatalog, Option<&ItemKey>, Option<&'a ItemRecord>),
    root: &Path,
) -> Result<Option<Part<'a>>, Unplanned> {
    let fills = aimed(&specialist.produces, aim.map(|key| &key.kind));
    // A task that fills one slot of its target animates that slot or none.
    let only = args.slot.as_deref().filter(|_| aim.is_some());
    let found = fills.into_iter().find_map(|named| {
        named
            .slots(catalog)
            .into_iter()
            .filter(|slot| only.is_none_or(|only| only == slot.name))
            .find(|slot| slot.holds(Contract::SpriteAnimation))
            .map(|slot| (named, slot))
    });
    let Some((named, slot)) = found else {
        return Ok(None);
    };
    // The target's part, when the target is of the animated kind.
    let target = target.filter(|record| record.kind == named.kind);
    let fields = target
        .map(|record| record.fields.clone())
        .unwrap_or_default();
    let (spec, rules) = catalog
        .animation_spec(named.kind.as_str(), &slot.name, &fields)
        .map_err(|errors| {
            let aim = aim.filter(|key| key.kind == named.kind);
            Unplanned::gap_of(catalog, (named.kind.as_str(), aim), &slot.name, errors)
        })?;
    let index = target
        .and_then(|record| files::load_index(root, record, &slot.name))
        .map(|(_, index)| index);
    Ok(Some(Part {
        kind: named.kind.clone(),
        slot: slot.name.clone(),
        spec,
        rules: rules.map(|rules| rules.describe()).unwrap_or_default(),
        target,
        index,
    }))
}

/// The job `specialist`'s task on `args` runs, with the part it is for
/// ([`resolve`]), planned but not yet staged; `None` when it fills no
/// animated part. A change of what the part has (`animation.change`) is
/// refused here, before anything runs, when there is no such part to
/// change as it stands ([`change::check`]).
pub(crate) fn job<'a>(
    specialist: &ProjectSpecialist,
    args: &DispatchArgs,
    (catalog, aim, target): (&KindCatalog, Option<&ItemKey>, Option<&'a ItemRecord>),
    root: &Path,
) -> Result<Option<(AnimationJob, Part<'a>)>, Unplanned> {
    let ask = args.animation.clone().unwrap_or_default();
    let resolved = resolve(specialist, args, (catalog, aim, target), root)?;
    let Some(part) = resolved else {
        return match ask.change {
            true => Err(change::not_animated(&specialist.id, aim, args.slot.as_deref()).into()),
            false => Ok(None),
        };
    };
    if ask.change {
        change::check(&part, (&specialist.id, aim))?;
    }
    let mut job = AnimationJob::plan(
        (&part.kind, &part.slot),
        &part.spec,
        &ask,
        part.index.as_ref(),
    )?;
    job.rules.clone_from(&part.rules);
    if job.change {
        // A key pose its index names whose file is gone is none.
        if part
            .target
            .is_some_and(|record| !key_held(root, record, &part))
        {
            job.lost_key();
        }
        change::held(&job, &part, root)?;
        change::holds(&part, (catalog, root))?;
    }
    Ok(Some((job, part)))
}

/// Whether `record`'s `part` has a key pose the project at `root` holds.
fn key_held(root: &Path, record: &ItemRecord, part: &Part<'_>) -> bool {
    files::read(root, record, &part.slot, &part.spec)
        .key
        .is_some()
}

impl Service {
    /// The job the dispatch `args` would run, resolved and planned as
    /// [`super::prepare`] does it, staging nothing; `None` when its agent
    /// is no project agent or fills no animated part.
    pub(crate) fn dispatched_job(
        &self,
        args: &DispatchArgs,
    ) -> Result<Option<AnimationJob>, Unplanned> {
        let Some(specialist) = self.project_specialist(&args.specialist) else {
            return Ok(None);
        };
        let (catalog, _) = self.kinds()?;
        let aim = args.target.as_deref().map(ItemKey::parse).transpose();
        let aim = aim.map_err(|error| error.to_string())?;
        let target = match &aim {
            Some(key) => self.item(key)?,
            None => None,
        };
        let root = self.project.root.as_path();
        let aimed = (&catalog, aim.as_ref(), target.as_ref());
        Ok(job(&specialist, args, aimed, root)?.map(|(job, _)| job))
    }

    /// Why the dispatch `args`, a change of what an animated part has
    /// (`animation.change`), can't run, said before anything is asked or
    /// spent; `None` for any other dispatch, or one that can.
    pub(crate) fn change_refusal(&self, args: &DispatchArgs) -> Option<String> {
        args.animation.as_ref().filter(|ask| ask.change)?;
        match self.dispatched_job(args) {
            Err(Unplanned::Said(why)) => Some(why),
            _ => None,
        }
    }
}

//! What the project's items hold of their parts, for the gaps: parts
//! with no file, animated parts short of frames, and stub data parts.

use polywright_core::kind::KindCatalog;

use crate::service::Service;

impl Service {
    /// Each part of the project's own items that holds no file, as
    /// `shot/opening's frame`: what a panel's look is told is not made
    /// yet, so a view bound to one shows the runtime's placeholder and is
    /// no binding to change. None when the kinds can't be read.
    pub(crate) fn unmade_parts(&self) -> Vec<String> {
        let own = self.seen().kinds;
        let Ok((catalog, _)) = self.kinds() else {
            return Vec::new();
        };
        let kinds = catalog.kinds().into_iter();
        let kinds = kinds.filter(|kind| own.contains(&kind.id.to_string()));
        let empty = kinds.flat_map(|kind| self.empty_parts_of(kind));
        empty
            .map(|(item, part)| format!("{item}'s {part}"))
            .collect()
    }

    /// Each of the items of `kind` with a part of `kind` that holds no
    /// file, by key and part, in the order the store lists them; none when
    /// they can't be read.
    pub(super) fn empty_parts_of(
        &self,
        kind: &polywright_core::kind::KindDef,
    ) -> Vec<(String, String)> {
        let items = self.model().backend().load_items(&kind.id);
        let items = items.unwrap_or_default().into_iter();
        let live = items.filter(|item| item.tombstone.is_none());
        let mut empty = Vec::new();
        for item in live {
            for part in &kind.parts {
                if !item.parts.iter().any(|held| held.slot == part.name) {
                    empty.push((item.key().to_string(), part.name.clone()));
                }
            }
        }
        empty
    }

    /// Each of the items of `kind` with an animated part whose index lists
    /// a state with fewer frames than even a first, cheap version draws of
    /// it ([`Budget::Cheap`]): by key and part, with what it has. A state
    /// the index leaves out is not counted: an item may have only some of
    /// its kind's states (a beetle that only walks).
    ///
    /// [`Budget::Cheap`]: polywright_core::kind::animation::job::Budget::Cheap
    pub(crate) fn short_frames_of(
        &self,
        kind: &polywright_core::kind::KindDef,
    ) -> Vec<(String, String, String)> {
        use polywright_core::kind::animation::{files, job::Budget};
        let items = self.model().backend().load_items(&kind.id);
        let items = items.unwrap_or_default().into_iter();
        let live = items.filter(|item| item.tombstone.is_none());
        let mut short = Vec::new();
        for item in live {
            for part in &kind.parts {
                let spec = self.model().catalog().ok().and_then(|catalog| {
                    catalog
                        .part_spec(kind.id.as_str(), &part.name, &item.fields)
                        .and_then(Result::ok)
                        .and_then(|spec| spec.animation())
                });
                let Some(spec) = spec else {
                    continue;
                };
                let index = files::load_index(&self.project.root, &item, &part.name);
                let states = index.into_iter().flat_map(|(_, index)| index.states);
                for state in states {
                    let Some(declared) = spec.state(&state.name) else {
                        continue;
                    };
                    let (has, wants) = (state.frames.len(), Budget::Cheap.frames(declared.frames));
                    if has < wants as usize {
                        let what = format!("has {has} of {wants} {} frames", state.name);
                        short.push((item.key().to_string(), part.name.clone(), what));
                    }
                }
            }
        }
        short
    }

    /// The data parts of the items of `kind` that break their contracts, a
    /// line each ([`Self::part_problems`]).
    pub(super) fn stub_parts_of(
        &self,
        catalog: &KindCatalog,
        kind: &polywright_core::kind::KindDef,
    ) -> Vec<String> {
        let items = self.model().backend().load_items(&kind.id);
        let items = items.unwrap_or_default().into_iter();
        let live = items.filter(|item| item.tombstone.is_none());
        live.flat_map(|item| self.part_problems(catalog, &item))
            .collect()
    }
}

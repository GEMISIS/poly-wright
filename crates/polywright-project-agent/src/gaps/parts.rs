//! What the project's items hold of their parts, for the gaps: parts
//! with no file, and parts whose file breaks its contract.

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

    /// The parts of the items of `kind` that break their contracts, a line
    /// each ([`Self::part_problems`]).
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

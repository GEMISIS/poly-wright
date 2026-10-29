//! A panel's New button's item, made its own among its kind's items
//! before it is created ([`polywright_context::fresh`]): live run 8's New
//! level made a second `Level 1`, level number 1.

use polywright_context::Mutation;
use polywright_context::fresh::fresh_fields;
use polywright_core::kind::KindId;

use crate::service::Service;

/// The pack of a New button.
pub(super) const CREATE: &str = "ctl.create";

impl Service {
    /// `mutation`, from the pack `pack`: a New button's item, with no id of
    /// its own, gets a numbered name and ordinals no other item of its
    /// kind has ([`fresh_fields`]); anything else is as it was.
    pub(super) fn fresh_create(&self, pack: &str, mutation: Mutation) -> Mutation {
        if pack != CREATE {
            return mutation;
        }
        let Mutation::CreateItem {
            kind,
            id: None,
            mut fields,
        } = mutation
        else {
            return mutation;
        };
        let model = self.model();
        let schema = model
            .catalog()
            .ok()
            .and_then(|catalog| catalog.get(&kind).and_then(|def| def.fields.clone()));
        if let Some(schema) = schema {
            let others = KindId::new(&kind)
                .ok()
                .and_then(|id| model.backend().load_items(&id).ok())
                .unwrap_or_default();
            let live: Vec<_> = others
                .iter()
                .filter(|item| item.tombstone.is_none())
                .map(|item| &item.fields)
                .collect();
            fresh_fields(&schema, &mut fields, &live);
        }
        Mutation::CreateItem {
            kind,
            id: None,
            fields,
        }
    }
}

#[cfg(test)]
mod tests;

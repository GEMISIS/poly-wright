//! Each review stage re-partitioned at dispatch, by the maker its author
//! effectively runs on ([`roles::repartition`]).
//!
//! A graph's review list is ordered when it is expanded, by the maker of
//! the reviewed stage's declared head. What runs is the first model of the
//! author's list a connected provider serves, so a task re-orders each
//! review by that model's maker before it starts, and tells the user once
//! when only the author's family is connected.

use std::sync::Arc;

use leviath_core::mime::MimeRegistry;
use polywright_core::capability::resolve::Catalog;
use polywright_core::capability::roles::{self, Role, StageRole};
use polywright_core::worker::{Event, NoticeLevel};
use serde_json::Value;

use crate::service::Service;

impl Service {
    /// Re-partition each review stage of `graph` that `stage_roles` names
    /// by what Leviath (as last read, or read now) has connected, and say
    /// once when a review still runs on its author's family. A graph with
    /// no review stage, or a catalog that can't be read, is left as it is.
    pub(crate) fn partition_reviews(&self, stage_roles: &[StageRole], graph: &mut Value) {
        let reviews = stage_roles
            .iter()
            .any(|role| role.role == Role::Review && role.reviews.is_some());
        if !reviews {
            return;
        }
        let snapshot = self
            .cached_snapshot()
            .or_else(|| self.snapshot().ok().map(Arc::new));
        let Some(snapshot) = snapshot else {
            return;
        };
        let needs = crate::repair::stage_needs(graph, &MimeRegistry::builtin());
        let catalog = Catalog {
            models: &snapshot.0,
            providers: &snapshot.1,
            order: &snapshot.2,
        };
        let same = roles::repartition(graph, stage_roles, &needs, &catalog);
        if same.is_empty() {
            return;
        }
        let text: Vec<String> = same.iter().map(roles::SameFamily::notice).collect();
        self.emit(Event::Notice {
            level: NoticeLevel::Info,
            text: text.join(" "),
        });
    }
}

#[cfg(test)]
mod tests;

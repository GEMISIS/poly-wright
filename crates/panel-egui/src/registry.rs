//! The views and packs a panel can use: what is drawn for each catalog id.
//!
//! [`Registry::builtin`] has this crate's, the media ones included. A host
//! adds what only it can draw or run (the web bridge) with
//! [`Registry::add_view`] and [`Registry::add_pack`], so the catalog and
//! the renderers stay in step without this crate knowing them.

use std::collections::BTreeMap;

use crate::pack::{ControllerPack, NoPack};
use crate::packs;
use crate::view::{NoView, ViewComponent};
use crate::views;

/// The renderers, by catalog id.
#[derive(Default)]
pub struct Registry {
    views: BTreeMap<String, Box<dyn ViewComponent>>,
    packs: BTreeMap<String, Box<dyn ControllerPack>>,
}

impl Registry {
    /// A registry with nothing in it.
    pub fn new() -> Self {
        Self::default()
    }

    /// The views and packs this crate draws.
    pub fn builtin() -> Self {
        let mut registry = Self::new();
        for view in views::builtin() {
            registry.add_view(view);
        }
        for pack in packs::builtin() {
            registry.add_pack(pack);
        }
        registry
    }

    /// Add (or replace) the renderer for `view.id()`.
    pub fn add_view(&mut self, view: Box<dyn ViewComponent>) {
        self.views.insert(view.id().to_owned(), view);
    }

    /// Add (or replace) the pack for `pack.id()`.
    pub fn add_pack(&mut self, pack: Box<dyn ControllerPack>) {
        self.packs.insert(pack.id().to_owned(), pack);
    }

    /// The renderer for the catalog component `id`.
    pub fn view(&self, id: &str) -> Option<&dyn ViewComponent> {
        self.views.get(id).map(Box::as_ref)
    }

    /// The pack for the catalog pack `id`.
    pub fn pack(&self, id: &str) -> Option<&dyn ControllerPack> {
        self.packs.get(id).map(Box::as_ref)
    }

    /// The renderer for `id`, or one that draws nothing.
    pub fn view_or_none(&self, id: &str) -> &dyn ViewComponent {
        self.view(id).unwrap_or(&NoView)
    }

    /// The pack for `id`, or one that does nothing.
    pub fn pack_or_none(&self, id: &str) -> &dyn ControllerPack {
        self.pack(id).unwrap_or(&NoPack)
    }

    /// The ids of the views drawn.
    pub fn view_ids(&self) -> Vec<&str> {
        self.views.keys().map(String::as_str).collect()
    }

    /// The ids of the packs drawn.
    pub fn pack_ids(&self) -> Vec<&str> {
        self.packs.keys().map(String::as_str).collect()
    }
}

#[cfg(test)]
mod tests;

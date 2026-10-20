//! The instance registry: each web view's declared ports, the latest value
//! on each accepted value port, and whether its page is listening.
//!
//! A value may be delivered before the page exists or is ready: the
//! registry keeps the latest one per port, and `pipeui.ready()` replays
//! them all. Events and stream chunks reach only a ready page; nothing
//! replays them.

use std::collections::BTreeMap;

use pipeui_core::payload::{PortMode, Signal};

use crate::WebPage;
use crate::page::Ports;

/// One web view's entry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Instance {
    /// What it accepts and emits.
    pub ports: Ports,
    /// The latest value on each accepted value port.
    latest: BTreeMap<String, Signal>,
    /// Whether its page called `pipeui.ready()` since it last loaded.
    ready: bool,
}

impl Instance {
    /// Whether its page is listening.
    pub fn is_ready(&self) -> bool {
        self.ready
    }
}

/// Every web view's entry, by key.
#[derive(Debug, Clone, Default)]
pub struct Registry {
    /// The entries.
    instances: BTreeMap<String, Instance>,
    /// The last delivery's number.
    seq: u64,
}

impl Registry {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Keep an entry for each of `pages` (and only those), with each page's
    /// ports. A new entry starts with the page's seeds as its values; an
    /// entry whose ports changed keeps the values of the ports it still
    /// accepts.
    pub fn sync(&mut self, pages: &[&WebPage]) {
        self.instances
            .retain(|key, _| pages.iter().any(|page| &page.key == key));
        for page in pages {
            let entry = self.instances.entry(page.key.clone()).or_default();
            if entry.ports != page.ports {
                entry.ports = page.ports.clone();
                let ports = &entry.ports;
                entry.latest.retain(|port, _| ports.accept(port).is_some());
            }
            for (port, payload) in &page.seeds {
                entry
                    .latest
                    .entry(port.clone())
                    .or_insert_with(|| Signal::Value(payload.clone()));
            }
        }
    }

    /// The entry `key`.
    pub fn get(&self, key: &str) -> Option<&Instance> {
        self.instances.get(key)
    }

    /// Check `signal` for the view `key`'s `port`, keeping it as the
    /// port's latest value when it is one. Returns whether the page is
    /// listening, so it should be sent now.
    ///
    /// # Errors
    ///
    /// Why it can't be delivered: no such view, a port it doesn't accept,
    /// or a media type that doesn't fit the port.
    pub fn offer(&mut self, key: &str, port: &str, signal: &Signal) -> Result<bool, String> {
        let entry = self
            .instances
            .get_mut(key)
            .ok_or_else(|| format!("there is no web view {key:?}"))?;
        let declared = entry
            .ports
            .accept(port)
            .ok_or_else(|| format!("{key} accepts no port {port:?}"))?;
        if let Some(payload) = signal.payload()
            && !declared.fits(&payload.mime)
        {
            return Err(format!("{key}.{port} doesn't take {}", payload.mime));
        }
        if declared.mode == PortMode::Value
            && let Signal::Value(_) = signal
        {
            entry.latest.insert(port.to_owned(), signal.clone());
        }
        Ok(entry.ready)
    }

    /// The next delivery's number.
    pub fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    /// The view `key`'s page is listening, or not (it loaded again, or its
    /// webview was made or closed).
    pub fn set_ready(&mut self, key: &str, ready: bool) {
        if let Some(entry) = self.instances.get_mut(key) {
            entry.ready = ready;
        }
    }

    /// The latest value on each of the view `key`'s ports, by port name.
    pub fn latest(&self, key: &str) -> Vec<(String, Signal)> {
        self.instances
            .get(key)
            .map(|entry| {
                entry
                    .latest
                    .iter()
                    .map(|(port, signal)| (port.clone(), signal.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;

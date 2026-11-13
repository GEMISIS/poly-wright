//! The header's entries: the panel-wide ones above the tab strip, the
//! tab-scoped ones under the strip of the tabs they sit on (placed once
//! from the layout, by [`panel_spec::header_scopes`]), and drawing them
//! in rows.

use std::collections::BTreeMap;
use std::sync::Arc;

use egui::Ui;
use panel_spec::HeaderScope;

use super::{header_rows, row_kind};
use crate::host::{FrameOutput, PanelHost};
use crate::panel::{Instance, PanelView};
use crate::theme::Theme;

/// Where the header's entries are drawn, as indexes of the panel's
/// instances (the header's come first, in order): worked out once, when
/// the view is built.
#[derive(Debug, Default)]
pub(crate) struct HeaderPlaces {
    /// The panel-wide entries, above the tab strip.
    wide: Vec<usize>,
    /// The tab-scoped ones: by tab node path, then tab.
    under: BTreeMap<String, BTreeMap<usize, Vec<usize>>>,
}

impl HeaderPlaces {
    /// The places for entries with `scopes`, in the header's order.
    pub(crate) fn new(scopes: &[HeaderScope]) -> Self {
        let mut places = Self::default();
        for (at, scope) in scopes.iter().enumerate() {
            match scope {
                HeaderScope::Wide => places.wide.push(at),
                HeaderScope::Tabs(homes) => {
                    for home in homes {
                        let node = places.under.entry(home.path.clone()).or_default();
                        for tab in &home.tabs {
                            node.entry(*tab).or_default().push(at);
                        }
                    }
                }
            }
        }
        places
    }
}

impl PanelView {
    /// Header entries in rows, under the id `salt` (the tab node they are
    /// drawn under, or `wide`) so a copy under another strip keeps its own
    /// state. A run of buttons (entries with no component: ctl.create,
    /// ctl.invoke, ctl.run) shares one row that wraps when narrow, as does
    /// a run of agents' statuses; any other component has its own line.
    pub(super) fn header_block(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        entries: &[Arc<Instance>],
        salt: &str,
        theme: &Theme,
        out: &mut FrameOutput,
    ) {
        // An empty block takes no room (a scope would add a gap).
        if entries.is_empty() {
            return;
        }
        salt.clone_into(&mut self.id_salt);
        ui.push_id(salt, |ui| {
            for run in header_rows(entries) {
                match run {
                    [one] if row_kind(one).is_none() => {
                        self.instance(ui, host, one, theme, false, out);
                    }
                    blocks => self.button_row(ui, host, blocks, theme, out),
                }
            }
        });
        self.id_salt.clear();
    }

    /// The header's panel-wide entries: drawn above the tab strip, the
    /// same on every tab, so the strip never moves. The tab-scoped ones
    /// are drawn under their strips ([`PanelView::scoped_under`]).
    pub(crate) fn header_now(&self) -> Vec<Arc<Instance>> {
        self.entries(&self.places.wide)
    }

    /// The tab-scoped header entries that sit on tab `at` of the tab node
    /// at `path`: under its strip, whatever the tabs inside that tab are
    /// doing.
    pub(super) fn scoped_under(&self, path: &str, at: usize) -> Vec<Arc<Instance>> {
        let found = self.places.under.get(path).and_then(|node| node.get(&at));
        self.entries(found.map_or(&[], Vec::as_slice))
    }

    /// The header instances at `places`.
    fn entries(&self, places: &[usize]) -> Vec<Arc<Instance>> {
        places
            .iter()
            .map(|at| Arc::clone(&self.instances[*at]))
            .collect()
    }
}

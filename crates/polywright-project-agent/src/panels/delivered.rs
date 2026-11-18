//! Whether a panel designer task delivered what its request was for.
//!
//! The plan stage records, for a panel whose request names one thing it is
//! for (a diagram, a map, a chart), the catalog component that shows it
//! (`plan_main`, [`crate::context_mcp::mains_of`]). When the task ends,
//! each such panel is judged as it stands in the run's copy, whether or not
//! the run changed it: one without that component, or not there at all,
//! did not deliver it, whatever else it holds. It is treated as a refused
//! panel is (it does not land and is not among those added) and named with
//! why ([`not_delivered`]); the task fails only when no panel was
//! delivered. Anything else a writer left out is a note on a task that
//! succeeded. Which thing the request was for is read from that record,
//! never from words in the summary.

use std::collections::{BTreeMap, BTreeSet};

use panel_spec::PanelSpec;
use polywright_backend::tools::{LeftOut, PanelsDesigned};

use super::Gathered;
use crate::context_mcp::PlannedMain;

/// How a task that did not deliver what its request was for ends, before
/// what and why.
pub(crate) const NOT_DELIVERED: &str = "Not delivered:";

/// Why, when the writer of a panel added without its main component said
/// nothing of it.
pub(crate) const NO_REASON: &str = "its writer did not say why";

/// Why, when a panel planned with a main component was not added and
/// nothing else says why.
pub(crate) const NOT_ADDED: &str = "no spec of it was written";

/// A panel that did not deliver what its request was for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Undelivered {
    /// The panel, by id.
    pub(crate) panel: String,
    /// Its title, when it was added.
    pub(crate) title: Option<String>,
    /// What its plan recorded it is for.
    pub(crate) main: PlannedMain,
    /// Why it is missing, in words.
    pub(crate) why: String,
}

impl Undelivered {
    /// It, named with why: `Architecture (it has no diagram (view.diagram),
    /// which the request was for: ...)`.
    pub(crate) fn said(&self) -> String {
        let PlannedMain {
            component,
            what,
            entry,
        } = &self.main;
        let why = self.why.trim().trim_end_matches('.');
        match (&self.title, entry) {
            (Some(title), None) => format!(
                "{title} (it has no {what} ({component}), which the request was for: {why})"
            ),
            (Some(title), Some(entry)) => format!(
                "{title} (it does not show the page {entry:?} ({component}), which the request \
                 was for: {why})"
            ),
            (None, None) => format!(
                "{} (it was to show {what} ({component}), which the request was for, and was \
                 not added: {why})",
                self.panel
            ),
            (None, Some(entry)) => format!(
                "{} (it was to show {what} ({component}, the page {entry:?}), which the request \
                 was for, and was not added: {why})",
                self.panel
            ),
        }
    }
}

/// The panels of `mains` (what the plan recorded each is for) that
/// `gathered` did not deliver it in, each judged by its spec as it stands
/// in the run's copy (`spec_of`), whether or not the run changed it: one
/// this run wrote that was refused, written outside its scope or never
/// written, or that is not in the copy, was not added, with why; one whose
/// spec holds no instance of its main component has none, with why its
/// writer left it out. One the run never wrote is judged as it is.
pub(crate) fn undelivered(
    gathered: &Gathered,
    mains: BTreeMap<String, PlannedMain>,
    spec_of: &dyn Fn(&str) -> Option<PanelSpec>,
) -> Vec<Undelivered> {
    let catalog = panel_spec::catalog::Catalog::builtin();
    let mut missing = Vec::new();
    for (panel, main) in mains {
        let refused = gathered.refused.iter().chain(&gathered.outside);
        let refused = refused.into_iter().any(|(id, _)| *id == panel);
        let spec = (!refused).then(|| spec_of(&panel)).flatten();
        let undelivered = match spec {
            Some(spec) if shows(&spec, &main, &catalog) => None,
            Some(spec) => {
                let added = gathered.added.iter().find(|(id, _)| *id == panel);
                let title = added.map_or(spec.title, |(_, title)| title.clone());
                Some(Undelivered {
                    why: writer_said(&gathered.left_out, &panel),
                    title: Some(title),
                    panel,
                    main,
                })
            }
            None => Some(Undelivered {
                why: not_added(gathered, &panel),
                title: None,
                panel,
                main,
            }),
        };
        missing.extend(undelivered);
    }
    missing
}

/// Hold `gathered` to what the plan recorded each panel is for (`mains`),
/// each panel's spec read from the run's copy by `spec_of`; `scope` is the
/// existing panels the run may change, and `said` the designer's answer.
///
/// - A main for a panel the answer does not name is set aside, with a note,
///   only when its component is shown some other way (a panel added, or one
///   in scope left as it was); otherwise it is judged, and is not added.
/// - A panel the designer reported written that no write reached, but that
///   shows its component as it stands, is unchanged; one it reported
///   failed stays unlanded, with why.
/// - A panel that does not deliver it is held back as a refused one is.
/// - The documents that land are those a panel that lands or stands binds.
pub(crate) fn hold_mains(
    gathered: &mut Gathered,
    said: Option<&PanelsDesigned>,
    mut mains: BTreeMap<String, PlannedMain>,
    scope: &BTreeSet<String>,
    spec_of: &dyn Fn(&str) -> Option<PanelSpec>,
) {
    let catalog = panel_spec::catalog::Catalog::builtin();
    let refused: BTreeSet<String> = gathered
        .refused
        .iter()
        .chain(&gathered.outside)
        .map(|(id, _)| id.clone())
        .collect();
    let standing = |gathered: &Gathered| -> BTreeSet<String> {
        let added = gathered.added.iter().map(|(id, _)| id.clone());
        let kept = scope.iter().filter(|id| !refused.contains(*id)).cloned();
        added.chain(kept).collect()
    };
    if let Some(said) = said {
        let named: BTreeSet<&str> = said
            .panels
            .iter()
            .map(|panel| panel.id.as_str())
            .chain(said.failed.iter().map(|failed| failed.id.as_str()))
            .chain(gathered.added.iter().map(|(id, _)| id.as_str()))
            .collect();
        let shown = |main: &PlannedMain| {
            let specs = standing(gathered).into_iter().filter_map(|id| spec_of(&id));
            specs.into_iter().any(|spec| shows(&spec, main, &catalog))
        };
        let stray: Vec<String> = mains
            .iter()
            .filter(|(id, main)| !named.contains(id.as_str()) && shown(main))
            .map(|(id, _)| id.clone())
            .collect();
        for id in &stray {
            mains.remove(id);
        }
        gathered.stray_mains = stray;
    }
    let held: Vec<String> = mains.keys().cloned().collect();
    gathered.undelivered = undelivered(gathered, mains, spec_of);
    let gone: BTreeSet<String> = gathered
        .undelivered
        .iter()
        .map(|one| one.panel.clone())
        .collect();
    let written = |id: &str| {
        said.is_some_and(|said| {
            said.panels.iter().any(|panel| panel.id == id)
                && !said.failed.iter().any(|failed| failed.id == id)
        })
    };
    for id in held.iter().filter(|id| !gone.contains(*id) && written(id)) {
        if let Some(at) = gathered.unlanded.iter().position(|(known, _)| known == id) {
            gathered.unlanded.remove(at);
            gathered.unchanged.push(id.clone());
        }
    }
    for id in &gone {
        gathered.added.retain(|(added, _)| added != id);
        gathered.polish.remove(id);
        gathered.unrepaired.remove(id);
        gathered.unlooked.remove(id);
    }
    let landing = standing(gathered)
        .into_iter()
        .filter(|id| !gone.contains(id));
    gathered.shown_docs = landing
        .filter_map(|id| spec_of(&id))
        .flat_map(|spec| crate::run_docs::bound_docs(&spec))
        .collect();
}

/// Whether `spec` holds an instance of the main's catalog component, in its
/// layout or its header; for a component that shows a page of the project,
/// one that shows the page the plan named, not any other.
pub(crate) fn shows(
    spec: &PanelSpec,
    main: &PlannedMain,
    catalog: &panel_spec::catalog::Catalog,
) -> bool {
    let prop = catalog
        .components
        .get(&main.component)
        .and_then(|one| one.project_files().into_iter().next());
    let page = prop.zip(main.entry.as_deref());
    let all = spec.components.iter().chain(&spec.header);
    all.filter(|instance| instance.component.as_deref() == Some(main.component.as_str()))
        .any(|instance| {
            page.is_none_or(|(prop, entry)| {
                let shown = instance.props.get(prop).and_then(|value| value.as_str());
                shown == Some(entry)
            })
        })
}

/// What the writer of `panel` said it left out, each reason once, in its
/// words; [`NO_REASON`] when it said nothing.
fn writer_said(left_out: &[LeftOut], panel: &str) -> String {
    let mut whys: Vec<String> = Vec::new();
    let prefix = format!("{panel}: ");
    for entry in left_out {
        let why = match entry {
            LeftOut::Entry {
                panel: Some(named),
                why,
                ..
            } if named == panel => why.trim().to_string(),
            LeftOut::Plain(line) => line.strip_prefix(&prefix).unwrap_or_default().to_string(),
            _ => String::new(),
        };
        if !why.is_empty() && !whys.contains(&why) {
            whys.push(why);
        }
    }
    match whys.is_empty() {
        true => NO_REASON.to_string(),
        false => whys.join("; "),
    }
}

/// Why `panel` was not added, as `gathered` says it: refused, never
/// written or outside the run's scope; [`NOT_ADDED`] when it says nothing.
fn not_added(gathered: &Gathered, panel: &str) -> String {
    let known = gathered.refused.iter().chain(&gathered.unlanded);
    known
        .chain(&gathered.outside)
        .find(|(id, _)| id == panel)
        .map_or_else(|| NOT_ADDED.to_string(), |(_, why)| why.clone())
}

/// The sentence that names each panel of `missing` with why it was not
/// delivered; `None` when each was.
pub(crate) fn not_delivered(missing: &[Undelivered]) -> Option<String> {
    let said: Vec<String> = missing.iter().map(Undelivered::said).collect();
    (!said.is_empty()).then(|| format!("{NOT_DELIVERED} {}.", said.join("; ")))
}

#[cfg(test)]
mod tests;

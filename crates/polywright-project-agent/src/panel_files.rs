//! The project's panels as their files hold them, and which of them run
//! each command.

use std::collections::{BTreeMap, BTreeSet};

use panel_spec::spec::{ComponentInstance, PanelSpec};
use panel_spec::{ItemRef, Source};
use polywright_core::panel;

/// The pack of a Run button.
const RUN: &str = "ctl.run";

/// Every panel of the project at `root`, committed and local, read as the
/// panel host and the renderer read one (its YAML's merge keys applied),
/// each with its file's text; a panel that does not read is left out.
pub(crate) fn project_panels(root: &std::path::Path) -> Vec<(PanelSpec, String)> {
    panel::read_panels(root)
        .into_iter()
        .filter_map(|(_, read)| {
            read.ok().and_then(|file| {
                let text = panel::to_text(&file);
                panel_spec::yaml::parse_panel(&text)
                    .ok()
                    .map(|spec| (spec, text))
            })
        })
        .collect()
}

/// Every panel the project at `root` has, by id: its panel files, committed
/// or local, and the panels its `workspace` lists.
pub(crate) fn existing_panels(
    root: &std::path::Path,
    workspace: Option<polywright_core::workspace::WorkspaceManifest>,
) -> BTreeSet<String> {
    let files = panel::read_panels(root)
        .into_iter()
        .filter_map(|(_, panel)| panel.ok().map(|panel| panel.id));
    let listed = workspace.into_iter();
    let listed = listed.flat_map(|workspace| workspace.views.into_iter().map(|view| view.id));
    files.chain(listed).collect()
}

/// The panels among `specs` whose Run buttons run each command item, by
/// its key: each panel's title and id, `Build (build)`.
pub(crate) fn run_buttons(specs: &[(PanelSpec, String)]) -> BTreeMap<String, Vec<String>> {
    run_panels(specs)
        .into_iter()
        .map(|(key, panels)| {
            let named = panels
                .iter()
                .map(|spec| format!("{} ({})", spec.title, spec.panel_id));
            (key, named.collect())
        })
        .collect()
}

/// [`run_buttons`], with each panel's spec, in the order of `specs`.
pub(crate) fn run_panels(specs: &[(PanelSpec, String)]) -> BTreeMap<String, Vec<&PanelSpec>> {
    let mut on: BTreeMap<String, Vec<&PanelSpec>> = BTreeMap::new();
    for (spec, _) in specs {
        for key in runs(spec) {
            on.entry(key).or_default().push(spec);
        }
    }
    on
}

/// The command items `spec`'s Run buttons run: a button's `command`, else
/// the item its part is bound to.
fn runs(spec: &PanelSpec) -> BTreeSet<String> {
    let mut runs = BTreeSet::new();
    for instance in spec.header.iter().chain(&spec.components) {
        for pack in instance.controllers.iter().filter(|pack| pack.id == RUN) {
            let command = pack.param_str("command").map(str::to_owned);
            runs.extend(command.or_else(|| bound_key(instance)));
        }
    }
    runs
}

/// The key of the one item `instance` is bound to, if it is bound to one
/// by key.
fn bound_key(instance: &ComponentInstance) -> Option<String> {
    match &instance.bind.as_ref()?.source {
        Source::Item(ItemRef::Key(key)) => Some(key.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests;

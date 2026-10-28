//! The panel format, as the panel designer is told it: a few lines on what
//! a spec is, then the catalog in brief and the presets, both made from
//! panel-spec itself ([`panel_spec::catalog::Catalog::builtin`],
//! [`panel_spec::presets::PresetLayers::builtin`]), so the guide never
//! drifts from what the check holds a spec to. A writer reads a
//! component's or pack's whole props with `describe_catalog`.

use panel_spec::catalog::Catalog;
use panel_spec::presets::PresetLayers;

/// What a spec is, before the catalog.
const FORMAT: &str = r#"# Panel specs
A panel is one YAML spec: `panel_id` (1-64 lowercase letters, digits and dashes), `title`, `description`, a `layout` (a preset template with its slots filled, or a split tree of slots), named `selections` (`{kind, default: first}`), and `components`, each in a slot: a catalog `component`, what it is bound to (`bind`: `{item: kind/id}`, `{item: $selection}`, `{items: [kind]}`, an item's part), its `props`, and the controller packs that make it editable (`controllers`; none is view-only). `header` holds controller-only entries such as a New button.
- Bind to the project's real kinds and items, never sample rows.
- A kind is editable where a component bound to it carries an editing pack (ctl.field_edit, ctl.text_edit, ctl.pixel_edit, ctl.tile_paint, ctl.arrange, ...).
- An agent is started from a panel with ctl.invoke, and its state shown with view.agent_status bound to it.
- The check (check_panel_spec) answers with every problem, each with where, what was expected and what would fit."#;

/// The panel format: what a spec is, every component, pack and transform in
/// a line, and the presets to start from, each with its params and the
/// spec it makes.
pub(crate) fn panel_guide() -> String {
    let catalog = Catalog::builtin();
    let mut guide = format!("{FORMAT}\n\n# Components\n");
    for component in catalog.components.values() {
        guide.push_str(&format!("- {}: {}\n", component.id, component.summary));
    }
    guide.push_str("\n# Controller packs\n");
    for pack in catalog.packs.values() {
        guide.push_str(&format!("- {}: {}\n", pack.id, pack.summary));
    }
    guide.push_str("\n# Transforms\n");
    for transform in catalog.transforms.values() {
        let heavy = match transform.heavy {
            true => " (heavy: runs when the user presses Refresh)",
            false => "",
        };
        guide.push_str(&format!(
            "- {}: {}{heavy}\n",
            transform.id, transform.summary
        ));
    }
    let presets = PresetLayers::builtin();
    let described = presets.describe();
    guide.push_str("\n# Layout templates\n");
    for template in described["templates"].as_array().into_iter().flatten() {
        let slots: Vec<&str> = template["slots"]
            .as_object()
            .into_iter()
            .flat_map(|slots| slots.keys().map(String::as_str))
            .collect();
        guide.push_str(&format!(
            "- {} ({}): {}\n",
            template["id"].as_str().unwrap_or_default(),
            slots.join(", "),
            template["summary"].as_str().unwrap_or_default()
        ));
    }
    guide.push_str("\n# Presets\nStart a panel from the one closest to it, its params filled from the brief.\n");
    for template in described["bundles"].as_array().into_iter().flatten() {
        let id = template["id"].as_str().unwrap_or_default();
        let bundle = presets.bundle(id).expect("a described bundle is there");
        guide.push_str(&format!(
            "\n## {id}\n{}\nParams: {}\n{}",
            bundle.summary,
            bundle.params["properties"],
            panel_spec::yaml::to_yaml(&bundle.spec)
        ));
    }
    guide
}

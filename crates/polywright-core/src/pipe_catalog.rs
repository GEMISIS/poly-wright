//! PolyWright's pipeui catalog: the baseline elements plus PolyWright's own,
//! `diagram`. The one catalog the agents' guide and schema, the panel
//! checker and the renderer all use.

use pipeui_core::Catalog;
use pipeui_core::catalog::{Children, ElementSpec, PortSpec, PropSpec, PropType, Surface};
use pipeui_core::payload::PortMode;
use pipeui_core::wellknown::EVENT;

/// PolyWright's `diagram`: a Mermaid flowchart drawn natively.
pub const DIAGRAM: ElementSpec = ElementSpec {
    kind: "diagram",
    summary: "A Mermaid flowchart (the subset PolyWright draws natively), such as a system's parts and how they connect.",
    accepts: &[PortSpec {
        name: "value",
        mimes: &["text/vnd.mermaid", "text/plain"],
        mode: PortMode::Value,
        doc: "The flowchart's Mermaid source, such as a docs file's content.",
    }],
    emits: &[PortSpec {
        name: "select",
        mimes: &[EVENT],
        mode: PortMode::Event,
        doc: "The user clicked a node; hit is the node's id.",
    }],
    props: &[
        PropSpec {
            name: "source",
            ty: PropType::String,
            required: false,
            doc: "The Mermaid source when nothing is piped to value: flowchart LR or TD, nodes, edges with labels, subgraphs.",
        },
        PropSpec {
            name: "details",
            ty: PropType::Json,
            required: false,
            doc: "What a node shows when clicked, by node id: {\"api\": {\"text\": \"Serves requests\", \"file\": \"src/api.ts\", \"panel\": \"endpoints\"}}, each key optional.",
        },
    ],
    surface: Surface::Native,
    children: Children::None,
    example: r#"{"kind": "diagram", "id": "arch", "source": "flowchart LR\n  web[Web app] -->|REST| api[API]"}"#,
};

/// The baseline catalog extended with [`DIAGRAM`].
pub fn catalog() -> Catalog {
    let mut catalog = Catalog::baseline();
    catalog.extend(&[DIAGRAM]);
    catalog
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalog_is_the_baseline_and_a_diagram() {
        let catalog = catalog();
        assert_eq!(catalog.specs().len(), Catalog::baseline().specs().len() + 1);
        assert_eq!(catalog.get("diagram"), Some(&DIAGRAM));
        assert!(catalog.guide().contains("## diagram"));
        let doc = serde_json::json!({
            "pipeui": 1, "id": "arch", "title": "Architecture",
            "ui": serde_json::from_str::<serde_json::Value>(DIAGRAM.example).unwrap(),
        });
        let report = pipeui_core::check(
            &doc,
            &catalog,
            &pipeui_core::recipes::get("json-table").unwrap().reader(),
            None,
        );
        assert!(report.is_ok(), "{report}");
    }
}

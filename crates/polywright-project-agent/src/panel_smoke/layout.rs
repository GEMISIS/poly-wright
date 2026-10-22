//! The rules about how a panel is laid out, read from its document alone:
//! a picture drawn twice, and a card cut off by a scroll.

use std::collections::BTreeMap;

use pipeui_core::compile::Compiled;
use pipeui_core::diag::Report;
use pipeui_core::doc::Element;

use super::{Rule, problem};

/// The picture and scroll rules, read from the document alone.
pub(super) fn layout_rules(
    compiled: &Compiled,
    elements: &[(String, Element)],
    report: &mut Report,
) {
    let pictures: BTreeMap<&str, &str> = elements
        .iter()
        .filter(|(_, element)| matches!(element.kind.as_str(), "image" | "raster"))
        .filter_map(|(at, element)| Some((element.id.as_deref()?, at.as_str())))
        .collect();
    let mut sources: BTreeMap<(&str, &str), Vec<&str>> = BTreeMap::new();
    for edge in &compiled.edges {
        if edge.to.port == "src"
            && let Some(at) = pictures.get(edge.to.node.as_str())
        {
            sources
                .entry((edge.from.node.as_str(), edge.from.port.as_str()))
                .or_default()
                .push(at);
        }
    }
    for ((node, port), shown) in sources {
        if let [_, second, ..] = shown[..] {
            report.error(problem(
                Rule::TwicePictured,
                second,
                format!(
                    "{node}.{port} feeds {} pictures: the same one is drawn twice",
                    shown.len()
                ),
                "Show it once: keep the editor (a raster edits the very picture) or a preview, \
                 not both.",
            ));
        }
    }
    for (at, element) in elements {
        let mut hidden = None;
        let max = element.prop("max_height").is_some();
        if element.kind == "scroll" && max {
            element.walk(at, &mut |_, inner| {
                if hidden.is_none() && matches!(inner.kind.as_str(), "card" | "form" | "text_input")
                {
                    hidden = Some(inner.kind.clone());
                }
            });
        }
        if let Some(kind) = hidden {
            report.error(problem(
                Rule::CutOff,
                at,
                format!("a scroll of a fixed height holds a {kind}, which it cuts off"),
                "Drop the scroll's max_height (the page scrolls), or scroll only text, a table \
                 or a log.",
            ));
        }
    }
}

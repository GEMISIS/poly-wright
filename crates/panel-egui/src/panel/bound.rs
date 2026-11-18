//! The kind a component's binding names, for a view whose columns or
//! words follow it: what the binding says, and what a link it follows
//! declares, never what the rows happen to be.

use panel_spec::{ItemRef, Source};
use serde_json::Value;

use super::{Instance, PanelView};

impl PanelView {
    /// The kind `instance`'s binding lists or holds, as the binding and the
    /// kinds `host` knows say it: a kind query's kind, a selection's
    /// declared kind, a key's kind, and the kind a link (or a link field)
    /// of one of those declares. Never the rows': unknown when they don't
    /// say.
    pub(super) fn bound_kind(
        &self,
        instance: &Instance,
        host: &dyn crate::view::ViewHost,
    ) -> Option<String> {
        let selected = |name: &str| self.spec.selections.get(name)?.kind.clone();
        let of = |item: &ItemRef| match item {
            ItemRef::Selection(name) => selected(name),
            ItemRef::Key(key) => key.split_once('/').map(|(kind, _)| kind.to_owned()),
            // What a selection's item links to is of the kind its link
            // names.
            ItemRef::Linked { selection, link } => {
                link_target(&host.kind_schema(&selected(selection)?)?, link)
            }
        };
        let through = |from: &ItemRef, link: &str| {
            let schema = host.kind_schema(&of(from)?)?;
            link_target(&schema, link)
        };
        match &instance.binding.as_ref()?.source {
            Source::Items { kind, .. } => Some(kind.clone()),
            Source::Selection(name) => of(&ItemRef::Selection(name.clone())),
            Source::Item(item) => of(item),
            Source::Linked { from, link } => through(from, link),
            Source::Field { item, path } => through(item, path.trim_start_matches('/')),
            Source::Named(_) | Source::Log(_) => None,
        }
    }
}

/// The kind the link field `name` of a kind with fields `schema` points at,
/// as its `ref:<kind>` format declares (one link or a list of them); none
/// when it declares none.
pub(crate) fn link_target(schema: &Value, name: &str) -> Option<String> {
    let field = &schema["properties"][name];
    let format = field["format"]
        .as_str()
        .or(field["items"]["format"].as_str())?;
    let kind = format.strip_prefix("ref:")?;
    (!kind.is_empty()).then(|| kind.to_owned())
}

//! A button that starts an agent to apply values an edit applies already.
//!
//! A value the project's code reads through its item's values file, or a
//! constant bound to it, reaches the code when it is edited: setting the
//! field rewrites the file's member or the constant's literal in the same
//! change ([`polywright_context::bound`]). An agent button that "applies"
//! or "syncs" such values starts a paid developer run for nothing: live
//! run 8's tuning panel had `Apply frog tuning` and `Apply beetle tuning`
//! beside sliders the game read at run time. The panel check notes such a
//! button ([`notes`]): a `ctl.invoke` with no `slot` whose words apply,
//! sync or push, on an item (by key, or a selection of its kind) whose
//! values are bound.

use panel_spec::spec::PanelSpec;
use panel_spec::{ErrorCode, PanelError, Where};
use polywright_context::Store;
use polywright_context::bound::VALUES_SLOT;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::KindId;

/// The words that say a button applies values to the code.
const APPLYING: [&str; 3] = ["apply", "sync", "push"];

/// Whether `text` says it applies values: a word of it is one of
/// [`APPLYING`], or starts with one (`applies`, `syncing`).
fn applies(text: &str) -> bool {
    text.to_lowercase()
        .split(|ch: char| !ch.is_alphanumeric())
        .any(|word| APPLYING.iter().any(|verb| word.starts_with(verb)))
}

/// Whether `item`'s values reach the code when edited: it has a values
/// file, or a field bound to a constant.
fn bound(item: &ItemRecord) -> bool {
    item.parts.iter().any(|part| part.slot == VALUES_SLOT) || !item.constants.is_empty()
}

/// The items a button aimed at `aim` (`kind/id`, or `$selection`) works
/// on in `spec`, as `store` holds them.
fn aimed(spec: &PanelSpec, store: &Store, aim: &str) -> Vec<ItemRecord> {
    let items = store.backend();
    match aim.strip_prefix('$') {
        Some(selection) => {
            let kind = spec
                .selections
                .get(selection)
                .and_then(|selection| selection.kind.as_deref());
            let kind = kind.and_then(|kind| KindId::new(kind).ok());
            let found = kind.map(|kind| items.load_items(&kind));
            found.and_then(Result::ok).unwrap_or_default()
        }
        None => ItemKey::parse(aim)
            .ok()
            .and_then(|key| items.load_item(&key).ok().flatten())
            .into_iter()
            .collect(),
    }
}

/// A note for each agent button of `spec` that applies values its item's
/// edits apply already, as `store` holds the items.
pub(crate) fn notes(spec: &PanelSpec, store: &Store) -> Vec<PanelError> {
    let mut found = Vec::new();
    let instances = spec.header.iter().chain(&spec.components);
    for instance in instances {
        let buttons = instance
            .controllers
            .iter()
            .filter(|pack| pack.id == "ctl.invoke" && pack.param_str("slot").is_none());
        for button in buttons {
            let label = button.param_str("label").unwrap_or_default();
            let prompt = button.param_str("prompt").unwrap_or_default();
            let Some(aim) = button.param_str("item") else {
                continue;
            };
            if !applies(&format!("{label} {prompt}")) {
                continue;
            }
            if !aimed(spec, store, aim).iter().any(bound) {
                continue;
            }
            let agent = button.param_str("agent").unwrap_or_default();
            let at = Where::new()
                .panel(&spec.panel_id)
                .component(instance.slot.as_deref().unwrap_or("header"))
                .pack("ctl.invoke");
            found.push(
                PanelError::new(
                    ErrorCode::PackNotApplicable,
                    format!(
                        "`{label}` starts {agent} to apply {aim}'s values, but the code reads \
                         them from its values file or bound constants: an edit reaches the \
                         code at once, so the button starts a paid run for nothing"
                    ),
                )
                .expected("no agent button to apply, sync or push values an edit applies")
                .note()
                .at(at),
            );
        }
    }
    found
}

#[cfg(test)]
mod tests;

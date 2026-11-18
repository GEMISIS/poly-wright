//! The line the file page says of the item part a picture, sound or video
//! is: the item's title and the part's slot in words, and the panel that
//! shows the item, worked out once when they change rather than each
//! frame.

use polywright_core::conversation::FilePart;

use super::Owner;
use crate::model::panels::Panels;

/// What the owner line says of `slot` of the item called `title`, such as
/// `Hero’s sprite sheet`.
pub(crate) fn owner_line(title: &str, slot: &str) -> String {
    format!("{title}\u{2019}s {}", slot.replace(['_', '-'], " "))
}

/// `part`, named as `panels` say now.
pub(crate) fn named(part: FilePart, panels: &Panels) -> Owner {
    let line = owner_line(&item_title(panels, &part.item), &part.slot);
    let panel = panel_showing(panels, &part.item);
    Owner { part, line, panel }
}

/// The item `key`'s title, as the model's pickable items name it, else
/// its id.
fn item_title(panels: &Panels, key: &str) -> String {
    let (kind, id) = key.split_once('/').unwrap_or(("", key));
    let picks = panels.model.pickable.picks(kind, &Default::default());
    picks
        .iter()
        .find(|pick| pick.key == key)
        .map_or_else(|| id.to_owned(), |pick| pick.label.clone())
}

/// The first panel that shows the items of `key`'s kind through a
/// selection: its id, its title and the selection.
fn panel_showing(panels: &Panels, key: &str) -> Option<(String, String, String)> {
    let kind = key.split_once('/').map_or(key, |(kind, _)| kind);
    panels.listed.iter().find_map(|panel| {
        let spec = panel.spec.as_ref()?;
        let (name, _) = spec
            .selections
            .iter()
            .find(|(_, decl)| !decl.is_region() && decl.kind.as_deref() == Some(kind))?;
        Some((panel.id.clone(), panel.title.clone(), name.clone()))
    })
}

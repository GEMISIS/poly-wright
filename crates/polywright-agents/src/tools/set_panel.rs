//! `set_panel`: how a model writes a panel as an arrangement.

use polywright_backend::ToolSpec;
use polywright_backend::tools::SET_PANEL;
use serde_json::{Value, json};

use super::spec;

/// The tool's parameters: an arrangement's own, with a summary beside
/// them.
fn parameters() -> Value {
    let mut schema = panel_spec::arrange::schema();
    schema["properties"]["summary"] = json!({
        "type": "string",
        "description": "What this makes or changes, in a few words, for the panel's version history."
    });
    schema
}

/// The `set_panel` tool.
pub(crate) fn set_panel() -> ToolSpec {
    spec(
        SET_PANEL,
        "Make a panel, or change one, by writing its arrangement whole. A panel shows the \
         project's kinds: a `list` area shows the items of a kind (as a table, a gallery, a \
         tree, a timeline or a graph), and an `item` area shows the pieces of the item picked \
         in that kind's list, each piece drawn by the component its kind chose for it. Picking \
         an item in a list shows it in every item area of that kind. A list with `of` shows \
         only the items that belong to the item picked in another list (a beat's frames), and \
         a new one made there belongs to it. Buttons for agents that make a piece the panel \
         shows are added for you; add an `action` area only for another agent or a command. \
         You never name components, bindings or selections. An arrangement with an id the \
         project has replaces that panel, and the version before is kept, so restore_panel \
         undoes it; a new id makes a panel. It is checked against the project's kinds first: \
         what doesn't fit comes back in the arrangement's own words (a kind or a piece that \
         isn't there, with the ones that are), and nothing is saved. A two-way door: follow \
         the user's autonomy setting. Prefer few areas, and leave `show` out to show every \
         piece.",
        parameters(),
    )
}

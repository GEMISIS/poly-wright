//! `set_panel`: how a model makes a panel, by writing its arrangement or
//! by asking the panel builder for one.

use polywright_backend::ToolSpec;
use polywright_backend::tools::SET_PANEL;
use serde_json::{Value, json};

use super::spec;

/// The tool's parameters: an arrangement's own, or a `request` (with the
/// `panel` it changes) in their place, and a summary beside either. The
/// schema requires none of them, since which are needed depends on the
/// way taken: the call is held to exactly one of `areas` and `request`
/// when it is read.
fn parameters() -> Value {
    let mut schema = panel_spec::arrange::schema();
    schema["description"] = json!(
        "Either an arrangement written whole (id, title, layout, areas), or a request for the \
         panel builder (request, and panel when it changes one). Never both."
    );
    schema["required"] = json!([]);
    schema["properties"]["request"] = json!({
        "type": "string",
        "description": "In place of areas: what the panel is for, or what to change in it, in \
                        words. The panel builder arranges it from the project's kinds and \
                        pieces, and the call answers when the panel is made."
    });
    schema["properties"]["panel"] = json!({
        "type": "string",
        "description": "With request: the id of the panel to change. Left out, a new panel is \
                        made."
    });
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
        "Make a panel, or change one. Two ways, never both in one call. (1) Write its \
         arrangement whole: `id`, `title`, `layout` and `areas`. (2) Give a `request`: what the \
         panel is for, or what to change in the panel named by `panel`, in words; the panel \
         builder arranges it, and the call answers when the panel is made or with what kept it \
         from being made. Write the arrangement yourself when the panel is a list beside its \
         item, or a list `of` another; hand anything larger, and a change the user described \
         in their own words, to `request`. A panel shows the \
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

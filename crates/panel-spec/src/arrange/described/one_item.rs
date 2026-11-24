//! The ways an item's area shows the picked item's plain values: the words
//! of an item area's `as`.

use super::{ComponentInfo, Group, OptionInfo, OptionKind};

/// What an item's area shows while no item is picked.
const NONE_PICKED: &str = "A line asking to pick one (\"Select a note\") while no item of the \
                           kind is picked.";

/// The pieces an item's area shows.
const SHOW: OptionInfo = OptionInfo {
    name: "show",
    about: "The pieces shown, in order. Each is drawn by the component its piece has: plain \
            values together, and a piece with a surface of its own (a document, a picture, a \
            sound) on that surface under them.",
    kind: OptionKind::Pieces,
    choices: &[],
    default: "every piece of the kind",
};

/// The ways an item is shown, the one it gets when `as` is left out first.
pub(super) const ENTRIES: [ComponentInfo; 2] = [
    ComponentInfo {
        id: "form",
        group: Group::One,
        shows: "The picked item's plain values as a form, a labelled field each.",
        takes: &[],
        use_for: "Reading and editing an item, piece by piece. What an item gets when `as` is \
                  left out.",
        not_for: "A glance at an item that is mostly its picture and its name (card).",
        empty: NONE_PICKED,
        options: &[SHOW],
        edits: true,
        draws: "view.field_grid",
    },
    ComponentInfo {
        id: "card",
        group: Group::One,
        shows: "The picked item as a card: its picture when it has one, its name, then its \
                plain values.",
        takes: &[],
        use_for: "An item recognised by its picture and name, with a few values under them.",
        not_for: "An item with many values to fill in, which read better as a form (form).",
        empty: NONE_PICKED,
        options: &[SHOW],
        edits: true,
        draws: "view.item_card",
    },
];

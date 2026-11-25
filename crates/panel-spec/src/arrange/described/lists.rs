//! The ways a list shows many items of a kind: the words of a list area's
//! `as`.

use super::{ComponentInfo, Group, OptionInfo, OptionKind};

/// What a list shows while its kind has no items.
const NO_ITEMS: &str = "A line saying the kind has no items yet (\"No notes yet\"), under its \
                        New button.";

/// The ways a list is shown, in the order an arrangement's schema lists
/// them.
pub(super) const ENTRIES: [ComponentInfo; 7] = [
    ComponentInfo {
        id: "table",
        group: Group::Many,
        shows: "Items as rows, their pieces as columns. A click picks a row; rows drag into \
                another order when the kind has a number piece named `order`.",
        takes: &[],
        use_for: "Many items told apart and compared by a few short pieces: a name, a status, a \
                  number, a link. What a kind with no picture gets when `as` is left out.",
        not_for: "Items best recognised by a picture (gallery), or filed under paths (tree).",
        empty: NO_ITEMS,
        options: &[OptionInfo {
            name: "show",
            about: "The pieces shown as columns, in order. A file piece's column says whether \
                    the file is made, and a link's the names of the items linked. The piece \
                    that names the items leads the row when it is not among them.",
            kind: OptionKind::Pieces,
            choices: &[],
            default: "the first four short pieces, then how long its sound or clip runs",
        }],
        edits: false,
        draws: "view.table",
    },
    ComponentInfo {
        id: "gallery",
        group: Group::Many,
        shows: "Items as thumbnails, one card each, with a caption. A click picks a card; \
                cards drag into another order when the kind has a number piece named `order`.",
        takes: &[],
        use_for: "A kind with an image file piece, picked by eye. What a kind with a picture \
                  gets when `as` is left out.",
        not_for: "A kind with no picture, or items compared by several values (table).",
        empty: NO_ITEMS,
        options: &[OptionInfo {
            name: "show",
            about: "The first image file piece named is the thumbnail, and the first piece \
                    named that is no file is the caption.",
            kind: OptionKind::Pieces,
            choices: &[],
            default: "the kind's first image file piece, captioned by the piece that names its \
                      items",
        }],
        edits: false,
        draws: "view.gallery",
    },
    ComponentInfo {
        id: "tree",
        group: Group::Many,
        shows: "Items nested in folders that fold, by a path.",
        takes: &[],
        use_for: "Items filed under slash-separated paths, such as docs/guide/intro: files, \
                  sections of an outline, anything kept in folders.",
        not_for: "Items with no path, which would all sit at the top (table).",
        empty: NO_ITEMS,
        options: &[OptionInfo {
            name: "show",
            about: "The first text piece named holds each item's path.",
            kind: OptionKind::Pieces,
            choices: &[],
            default: "each item's id",
        }],
        edits: false,
        draws: "view.tree",
    },
    ComponentInfo {
        id: "timeline",
        group: Group::Many,
        shows: "Items as clips on named lanes over a time ruler.",
        takes: &[],
        use_for: "Items placed in time, where the kind has the pieces `lane` (text), `start_ms` \
                  and `duration_ms` (numbers): clips, sections, scheduled things.",
        not_for: "A kind without those three pieces, whose items would all sit at the start of \
                  one lane (table).",
        empty: NO_ITEMS,
        options: &[],
        edits: false,
        draws: "view.lanes",
    },
    ComponentInfo {
        id: "graph",
        group: Group::Many,
        shows: "Items as nodes, the links between them as labelled edges.",
        takes: &[],
        use_for: "A kind whose items link to each other, where what matters is how they \
                  connect: steps that lead to steps, sources that cite sources.",
        not_for: "Items with no links among themselves, which would be loose nodes (table).",
        empty: NO_ITEMS,
        options: &[],
        edits: false,
        draws: "view.graph",
    },
    ComponentInfo {
        id: "board",
        group: Group::Many,
        shows: "Items as cards in columns, one column for each value of a choice piece. A click \
                picks a card; cards drag into another order within a column when the kind has \
                a number piece named `order`.",
        takes: &[],
        use_for: "Items that move through a fixed set of stages or sorts, where the kind has a \
                  choice piece: a status, a phase, a priority. Dragging a card to another column \
                  sets the piece.",
        not_for: "A kind with no choice piece, or items compared by several values (table).",
        empty: NO_ITEMS,
        options: &[
            OptionInfo {
                name: "by",
                about: "The choice piece whose values are the columns, in the order the kind \
                        lists them. Items with no value yet sit in a last column.",
                kind: OptionKind::Piece,
                choices: &[],
                default: "the kind's choice piece, when it has only one",
            },
            OptionInfo {
                name: "show",
                about: "The first two short pieces named are shown on each card, under what \
                        names the item.",
                kind: OptionKind::Pieces,
                choices: &[],
                default: "the first two short pieces",
            },
        ],
        edits: true,
        draws: "view.board",
    },
    ComponentInfo {
        id: "chart",
        group: Group::Many,
        shows: "Number pieces plotted across the items, as a line, bars or marks.",
        takes: &[],
        use_for: "Seeing how a number changes from item to item, where the kind has a number \
                  piece: a measure over the years, a score for each run, a cost for each option.",
        not_for: "A kind with no number piece, or reading each item's exact values (table).",
        empty: "A line saying there is nothing to chart yet and what is missing (\"Nothing to \
                chart yet: no run has a score\").",
        options: &[
            OptionInfo {
                name: "x",
                about: "The piece along the x axis, each item labelled by its value. Items \
                        are plotted in its order when it is a number.",
                kind: OptionKind::Piece,
                choices: &[],
                default: "what names the items",
            },
            OptionInfo {
                name: "y",
                about: "The number pieces plotted, a series each.",
                kind: OptionKind::Pieces,
                choices: &[],
                default: "the kind's first number piece",
            },
            OptionInfo {
                name: "kind",
                about: "How it is drawn. A scatter chart places each mark at its x along the \
                        axis when x is a number.",
                kind: OptionKind::Choice,
                choices: &["line", "bar", "scatter"],
                default: "line",
            },
        ],
        edits: false,
        draws: "view.chart",
    },
];

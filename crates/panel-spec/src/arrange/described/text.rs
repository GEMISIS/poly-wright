//! The components that show text.

use super::{ComponentInfo, FIELD_EMPTY, FORM, Group, OptionInfo, OptionKind, Takes};

/// How a long text is laid out when read.
const FORMAT: OptionInfo = OptionInfo {
    name: "format",
    about: "How the text is laid out when read.",
    kind: OptionKind::Choice,
    choices: &crate::catalog::TEXT_FORMATS,
    default: "markdown",
};

/// How tall a box of text is.
const ROWS: OptionInfo = OptionInfo {
    name: "rows",
    about: "How many lines tall its box is, written {\"min\": 3, \"max\": 12}: it starts at \
            the least and grows with the text to the most, then scrolls.",
    kind: OptionKind::Range,
    choices: &[],
    default: "4 to 14 lines",
};

/// The language of a piece of code.
const LANGUAGE: OptionInfo = OptionInfo {
    name: "language",
    about: "The language it is written in, which it is colored by; text for none of these.",
    kind: OptionKind::Choice,
    choices: &crate::catalog::CODE_LANGUAGES,
    default: "text",
};

/// The text components. A long text with none chosen gets the first that
/// takes it, `text.area`.
pub(super) const ENTRIES: [ComponentInfo; 6] = [
    ComponentInfo {
        id: "text.line",
        group: Group::Piece,
        shows: "One line of text.",
        takes: &[Takes::ShortText],
        use_for: "A name, a title, a short label.",
        not_for: "Anything longer than a line (text.area).",
        empty: FIELD_EMPTY,
        options: &[],
        edits: true,
        draws: FORM,
    },
    ComponentInfo {
        id: "text.area",
        group: Group::Piece,
        shows: "A few lines of plain text, in the item's form.",
        takes: &[Takes::LongText],
        use_for: "Short notes, a summary, a description of a few sentences.",
        not_for: "Text someone writes at length and rereads (text.doc), or text a program reads \
                  (text.code).",
        empty: FIELD_EMPTY,
        options: &[ROWS],
        edits: true,
        draws: FORM,
    },
    ComponentInfo {
        id: "text.doc",
        group: Group::Piece,
        shows: "A document with a place of its own to write and to read.",
        takes: &[Takes::LongText],
        use_for: "Prose written at length: a scene, a chapter, lyrics, an argument, a spec.",
        not_for: "A sentence or two (text.area).",
        empty: "Its label, the piece's hint where the text goes, and \"Nothing written yet\" \
                when read.",
        options: &[FORMAT, ROWS],
        edits: true,
        draws: "view.text_doc",
    },
    ComponentInfo {
        id: "text.code",
        group: Group::Piece,
        shows: "Source text in a fixed-width face, colored by its language.",
        takes: &[Takes::LongText],
        use_for: "Text a program reads: code, a config, a query, a shader.",
        not_for: "Prose (text.doc).",
        empty: "Its label and the piece's hint where the text goes.",
        options: &[LANGUAGE],
        edits: true,
        draws: "view.text_doc",
    },
    ComponentInfo {
        id: "text.diagram",
        group: Group::Piece,
        shows: "A flowchart drawn from Mermaid text, with its source to write.",
        takes: &[Takes::LongText],
        use_for: "A text piece that holds a Mermaid diagram.",
        not_for: "Any text that is not a Mermaid diagram.",
        empty: "Its source box, saying how a chart is written, and \"Nothing to draw yet\".",
        options: &[],
        edits: true,
        draws: "view.diagram",
    },
    ComponentInfo {
        id: "text.list",
        group: Group::Piece,
        shows: "A list of short lines.",
        takes: &[Takes::TextList],
        use_for: "Checkpoints, aliases, bullet points.",
        not_for: "Prose (text.area).",
        empty: "An empty list with a way to add a line.",
        options: &[],
        edits: true,
        draws: FORM,
    },
];

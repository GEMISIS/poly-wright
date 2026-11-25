//! The components that show a file, each on a surface of its own.

use super::{ComponentInfo, FILE_EMPTY, Group, OptionInfo, OptionKind, Takes};
use crate::catalog::FRAMES_SHOWN;

/// The file components. The ones for a file cut a particular way (held to
/// a contract) come before the one for any picture, so a file that several
/// fit as well gets the more particular one when nobody chooses.
pub(super) const ENTRIES: [ComponentInfo; 10] = [
    ComponentInfo {
        id: "image.frames",
        group: Group::Piece,
        shows: "A picture cut into frames: its sheet as it is, each frame's cell outlined, over \
                the frames played, with a tab for each state. A cell clicked on the sheet plays \
                its state.",
        takes: &[Takes::Contract("sprite_animation")],
        use_for: "A picture that moves: a sprite sheet, an animation's frames.",
        not_for: "A single still picture (image).",
        empty: FILE_EMPTY,
        options: &[OptionInfo {
            name: "show",
            about: "What of it is shown: the frames played, the sheet as it is, or both.",
            kind: OptionKind::Choice,
            choices: &FRAMES_SHOWN,
            default: "both",
        }],
        edits: false,
        draws: "view.animation",
    },
    ComponentInfo {
        id: "image.tiles",
        group: Group::Piece,
        shows: "A picture cut into named tiles: each tile's own picture over its name, with how \
                many there are and their size. A click picks one.",
        takes: &[Takes::Contract("tile_sheet")],
        use_for: "A sheet of separate small pictures picked one at a time: a tile set, an icon set.",
        not_for: "A single picture (image).",
        empty: FILE_EMPTY,
        options: &[],
        edits: false,
        draws: "view.tile_set",
    },
    ComponentInfo {
        id: "grid",
        group: Group::Piece,
        shows: "A grid of cells drawn from a tile sheet, with what is placed on it as markers.",
        takes: &[Takes::Contract("tile_map")],
        use_for: "A map laid out in cells: a level, a board, a floor plan in tiles.",
        not_for: "A picture (image).",
        empty: FILE_EMPTY,
        options: &[OptionInfo {
            name: "paint",
            about: "Whether a person changes the map in place: paints its cells with the \
                    linked tile set's tiles, and places, moves and takes off the things its \
                    spec names. On unless set to false.",
            kind: OptionKind::Flag,
            choices: &[],
            default: "true",
        }],
        edits: true,
        draws: "view.tile_grid",
    },
    ComponentInfo {
        id: "image",
        group: Group::Piece,
        shows: "One picture, with zoom and pan built in.",
        // A picture cut into frames or tiles is still a picture.
        takes: &[
            Takes::Family("image"),
            Takes::Contract("sprite_animation"),
            Takes::Contract("tile_sheet"),
        ],
        use_for: "Any still picture: a drawing, a photo, a frame, a cover, a texture.",
        not_for: "A picture cut into frames (image.frames) or into tiles (image.tiles).",
        empty: FILE_EMPTY,
        options: &[
            OptionInfo {
                name: "edit",
                about: "Whether a person paints on the picture in place: pencil, eraser and fill, \
                    in layers, saved as a new version of its file. Off unless set to true.",
                kind: OptionKind::Flag,
                choices: &[],
                default: "false",
            },
            OptionInfo {
                name: "select",
                about: "Whether a person drags out a part of it (a rectangle of the picture), which the agent that \
                    makes the piece is then asked to work on alone. Off unless set to true.",
                kind: OptionKind::Flag,
                choices: &[],
                default: "false",
            },
        ],
        edits: false,
        draws: "view.image_canvas",
    },
    ComponentInfo {
        id: "audio",
        group: Group::Piece,
        shows: "A sound as a waveform. Play, pause, step and scrub are part of it: nothing \
                turns them on.",
        takes: &[Takes::Family("audio")],
        use_for: "Any sound: music, speech, an effect, a recording.",
        not_for: "A file that is not a sound (file).",
        empty: FILE_EMPTY,
        options: &[OptionInfo {
            name: "select",
            about: "Whether a person drags out a part of it (a stretch of its time), which the agent that \
                    makes the piece is then asked to work on alone. Off unless set to true.",
            kind: OptionKind::Flag,
            choices: &[],
            default: "false",
        }],
        edits: false,
        draws: "view.audio",
    },
    ComponentInfo {
        id: "video",
        group: Group::Piece,
        shows: "A clip. Play, pause and scrub are part of it: nothing turns them on.",
        takes: &[Takes::Family("video")],
        use_for: "Any moving picture: footage, a render, a screen recording.",
        not_for: "A file that is not a video (file).",
        empty: FILE_EMPTY,
        options: &[OptionInfo {
            name: "select",
            about: "Whether a person drags out a part of it (a stretch of its time), which the agent that \
                    makes the piece is then asked to work on alone. Off unless set to true.",
            kind: OptionKind::Flag,
            choices: &[],
            default: "false",
        }],
        edits: false,
        draws: "view.video",
    },
    ComponentInfo {
        id: "model3d",
        group: Group::Piece,
        shows: "A 3D model in a viewer.",
        takes: &[Takes::Family("model")],
        use_for: "A mesh or a scene.",
        not_for: "A file that is not a 3D model (file).",
        empty: FILE_EMPTY,
        options: &[],
        edits: false,
        draws: "view.model3d",
    },
    ComponentInfo {
        id: "table.file",
        group: Group::Piece,
        shows: "A CSV or TSV file as a table of its rows, and its number columns as a chart.",
        takes: &[
            Takes::Type("text/csv"),
            Takes::Type("text/tab-separated-values"),
        ],
        use_for: "Rows of data kept in a file: measurements, a price list, an export from \
                  another program.",
        not_for: "A spreadsheet in another format, which opens in its own app (file); a few \
                  rows typed by hand (rows).",
        empty: FILE_EMPTY,
        options: &[
            OptionInfo {
                name: "header",
                about: "Whether the file's first row names its columns.",
                kind: OptionKind::Choice,
                choices: &["yes", "no"],
                default: "yes",
            },
            OptionInfo {
                name: "start",
                about: "What it opens on, when the file has a column of numbers: its rows, \
                        or a chart of the number columns.",
                kind: OptionKind::Choice,
                choices: &["table", "chart"],
                default: "table",
            },
        ],
        edits: false,
        draws: "view.table_file",
    },
    ComponentInfo {
        id: "document",
        group: Group::Piece,
        shows: "A PDF to read, a page at a time, with its page count and a button that opens \
                it in its own app.",
        takes: &[Takes::Type("application/pdf")],
        use_for: "A paged document read as it was laid out: a paper, a report, a contract, a \
                  printed score.",
        not_for: "Text written and edited in the project (text.doc); a document in another \
                  format, which opens in its own app (file).",
        empty: FILE_EMPTY,
        options: &[],
        edits: false,
        draws: "view.document",
    },
    ComponentInfo {
        id: "file",
        group: Group::Piece,
        shows: "Any file: its name, type and size, its first lines when it is text, and a button \
                that opens it in its own app.",
        takes: &[Takes::AnyFile],
        use_for: "A file no other component shows: a word-processor document, a spreadsheet, \
                  an archive.",
        not_for: "A picture, a sound, a video, a model, a CSV file or a PDF, which have \
                  components of their own.",
        empty: FILE_EMPTY,
        options: &[],
        edits: false,
        draws: "view.file",
    },
];

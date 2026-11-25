//! The buttons a panel has. Two are asked for with an `action` area, by
//! the id of what they start; the other two come with a list.

use super::{ComponentInfo, Group, OptionInfo, OptionKind};

/// The buttons.
pub(super) const ENTRIES: [ComponentInfo; 4] = [
    ComponentInfo {
        id: "make",
        group: Group::Action,
        shows: "A button that starts an agent, written `action: <agent id>`. It sits above the \
                panel, says the agent's name, and works on the picked item of a kind the agent \
                makes a piece of. Beside it, it says how its work goes and, when it has none \
                going, where the agent stands: working on another task, waiting for you, or \
                how its last task ended.",
        takes: &[],
        use_for: "An agent whose work is not one shown piece: one that works on a whole item, \
                  or on the project.",
        not_for: "An agent that makes a piece an item area shows. That piece already has its \
                  own button, added without being asked for.",
        empty: "Off, saying to select one first, while the item it works on is not picked. Off \
                with the reason while no model can run the agent.",
        options: &[OptionInfo {
            name: "action",
            about: "The id of the agent, as the project's agents list it.",
            kind: OptionKind::Text,
            choices: &[],
            default: "",
        }],
        edits: false,
        draws: "ctl.invoke",
    },
    ComponentInfo {
        id: "command",
        group: Group::Action,
        shows: "A button that runs one of the project's commands, written `action: <command \
                id>`. It sits above the panel, says \"Run\" and the command's name, and shows \
                how the run went.",
        takes: &[],
        use_for: "Something the project runs: a build, a test, an export.",
        not_for: "Work an agent does (make).",
        empty: "Off with the reason while the command's program is not there, with a way to \
                check again.",
        options: &[OptionInfo {
            name: "action",
            about: "The id of the command, as the project's commands list it.",
            kind: OptionKind::Text,
            choices: &[],
            default: "",
        }],
        edits: false,
        draws: "ctl.run",
    },
    ComponentInfo {
        id: "new",
        group: Group::Action,
        shows: "A button that makes a new item of a list's kind (\"New note\") and picks it. \
                Every list has one without it being written; on a list `of` another kind the \
                new item is linked to the picked item of that kind.",
        takes: &[],
        use_for: "Nothing to write: it comes with each list area.",
        not_for: "Making an item's content, which is an agent's work (make).",
        empty: "On a list `of` another kind it shows only while an item of that kind is picked.",
        options: &[],
        edits: false,
        draws: "ctl.create",
    },
    ComponentInfo {
        id: "duplicate",
        group: Group::Action,
        shows: "Duplicate, in the menu of each row of a table and each card of a gallery (a \
                right click): a new item like that one, with its values, its files and its \
                links, picked once it is made. No agent runs.",
        takes: &[],
        use_for: "Nothing to write: it comes with each table and gallery.",
        not_for: "Making an item from nothing (new), or making its content, which is an agent's \
                  work (make).",
        empty: "A list with no items has no row to duplicate.",
        options: &[],
        edits: false,
        draws: "ctl.copy",
    },
];

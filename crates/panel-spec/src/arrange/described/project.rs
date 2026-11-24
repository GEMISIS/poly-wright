//! The areas that show the project itself, not the items of a kind. Each
//! is the head of an area of its own.

use super::{ComponentInfo, Group, OptionInfo, OptionKind};

/// The project areas.
pub(super) const ENTRIES: [ComponentInfo; 3] = [
    ComponentInfo {
        id: "live",
        group: Group::Project,
        shows: "The project running, as it is now. Written as the word `live`.",
        takes: &[],
        use_for: "A project that runs and can be watched: an app, a site, a simulation.",
        not_for: "One item's file (an item area shows it), or a page the project keeps (web).",
        empty: "\"Not running: start it to see it here\".",
        options: &[],
        edits: false,
        draws: "view.preview_frame",
    },
    ComponentInfo {
        id: "web",
        group: Group::Project,
        shows: "A web page the project already has, written `web: <path>`.",
        takes: &[],
        use_for: "Something no other component shows, which the project has a page for: a \
                  report, a custom viewer, a dashboard.",
        not_for: "Anything a list or an item area can show. No page is made for it: the path \
                  must be a page that is there.",
        empty: "The page's path in a blank area until the page is loaded.",
        options: &[OptionInfo {
            name: "web",
            about: "The path of the page in the project, such as web/index.html.",
            kind: OptionKind::Text,
            choices: &[],
            default: "",
        }],
        edits: false,
        draws: "view.web",
    },
    ComponentInfo {
        id: "history",
        group: Group::Project,
        shows: "What changed in the project, newest first: when, who and what. Written as the \
                word `history`.",
        takes: &[],
        use_for: "Following what people and agents did, beside the work itself.",
        not_for: "The items themselves (a list).",
        empty: "\"No changes yet\".",
        options: &[],
        edits: false,
        draws: "view.log",
    },
];

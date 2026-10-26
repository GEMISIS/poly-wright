//! PolyWright's pipeui catalog: the baseline elements, what an `open` sink
//! can open in PolyWright besides a file, and the project's items as
//! sources and sinks ([`crate::pipe_items`]). The one catalog the agents'
//! guide and schema, the panel checker and the renderer all use.

use pipeui_core::Catalog;
use pipeui_core::catalog::shape::{Field, Ty, opt, req};
use pipeui_core::catalog::{HostKind, PortSpec};
use pipeui_core::host::CommandCategory;
use pipeui_core::open::{FILE, OpenTarget};
use pipeui_core::payload::PortMode;
use pipeui_core::wellknown::STATUS;

use crate::pipe_items;

/// The Settings sections an `open` request can name, in the order the
/// dialog lists them.
pub const SETTINGS_SECTIONS: &[&str] = &[
    "general",
    "notifications",
    "model",
    "media",
    "project",
    "workspace",
    "decisions",
    "setup",
    "advanced",
];

/// Another panel of the project, by id.
pub const PANEL: OpenTarget = OpenTarget {
    name: "panel",
    summary: "Another panel of this project, shown in place of this one.",
    fields: &[req("id", Ty::PanelId, "The panel's id.")],
};

/// A task, in the drawer's Tasks tab.
pub const TASK: OpenTarget = OpenTarget {
    name: "task",
    summary: "A task an agent works on, shown in the drawer's Tasks tab.",
    fields: &[req("id", Ty::Text, "The task's id.")],
};

/// The History page, on a task's changes.
pub const HISTORY: OpenTarget = OpenTarget {
    name: "history",
    summary: "The History page of what tasks changed, on one task's changes when given.",
    fields: &[opt("id", Ty::Text, "The task whose changes it shows.")],
};

/// The Decisions page, at one decision.
pub const DECISION: OpenTarget = OpenTarget {
    name: "decision",
    summary: "The Decisions page of choices and assumptions, scrolled to one when given.",
    fields: &[opt("id", Ty::Text, "The decision's id.")],
};

/// The Agents page.
pub const AGENTS: OpenTarget = OpenTarget {
    name: "agents",
    summary: "The Agents page: the project's agents and their models.",
    fields: &[],
};

/// The Settings dialog, at a section.
pub const SETTINGS: OpenTarget = OpenTarget {
    name: "settings",
    summary: "The Settings dialog, at a section when given.",
    fields: &[opt(
        "section",
        Ty::Enum(SETTINGS_SECTIONS),
        "The section to show.",
    )],
};

/// The project's start page.
pub const START: OpenTarget = OpenTarget {
    name: "start",
    summary: "The project's start page.",
    fields: &[],
};

/// Everything PolyWright's `open` sinks open, `file` first.
pub const OPEN_TARGETS: [OpenTarget; 8] = [
    FILE, PANEL, TASK, HISTORY, DECISION, AGENTS, SETTINGS, START,
];

/// A port of a host source or sink.
const fn port(
    name: &'static str,
    mimes: &'static [&'static str],
    mode: PortMode,
    doc: &'static str,
) -> PortSpec {
    PortSpec {
        name,
        mimes,
        mode,
        doc,
        user_only: false,
    }
}

/// What the item sinks take.
const JSON: &[&str] = &["application/json"];

/// What the item sinks emit.
const ONE_ITEM: &[&str] = &[pipe_items::ITEM];

/// A sink held to one kind, when it names it.
const OF: Field = opt(
    "of",
    Ty::Text,
    "Only items of this kind, by its id; any kind when absent.",
);

/// An item sink's `subject`: the item the panel has open.
const SUBJECT: PortSpec = port(
    "subject",
    JSON,
    PortMode::Value,
    "The item the panel has open: the selection builtin's subject (the editor's own). A value for any other item is refused, never saved; so is one while nothing is open.",
);

/// What an approval strip calls a sink that asks first.
const TITLE: Field = opt(
    "title",
    Ty::Text,
    "What the approval asks to do, such as \"Delete the shot\".",
);

/// The project's items of one kind.
pub const ITEMS_SOURCE: HostKind = HostKind {
    kind: "items",
    summary: "The project's items of one kind (see the kinds input), kept current as their records or part files change.",
    fields: &[
        req("of", Ty::Text, "The kind, by its id."),
        opt(
            "query",
            Ty::Json,
            "Only the items whose fields equal these values: {\"field\": value, ...}; \"id\" matches the item's id.",
        ),
    ],
    accepts: &[],
    emits: &[port(
        "value",
        &[pipe_items::ITEMS],
        PortMode::Value,
        "{\"kind\", \"items\": [{\"key\": \"kind/id\", \"id\", \"fields\", \"parts\": [file refs with slot, sha256 and status], \"refs\": [{\"name\", \"key\"}], \"links\": {\"<ref name>\": [\"kind/id\", ...]}, \"provenance\"}]}, by id. links holds refs by name, for reading: a template lists a chapter's characters with {{#links.characters}}{{.}} {{/links.characters}} (refs is a list, so refs.characters is never there); a ref with no links is left out.",
    )],
    category: None,
};

/// Changes an item's fields and refs.
pub const ITEM_UPDATE: HostKind = HostKind {
    kind: "item_update",
    summary: "Changes an item's fields and links, checked against its kind. Pipe a subject-bound form's submit straight to update: it already says which item.",
    fields: &[OF],
    accepts: &[
        port(
            "update",
            JSON,
            PortMode::Event,
            "{\"key\": \"kind/id\", \"fields\": {...}, \"refs\": [{\"name\", \"key\"}]}: fields are merged (null removes one); refs, when given, replace its links. Only what the user does: a form's submit, or a transform a click fires.",
        )
        .only_by_user(),
        SUBJECT,
    ],
    emits: &[port(
        "updated",
        ONE_ITEM,
        PortMode::Event,
        "The item as saved.",
    )],
    category: None,
};

/// Makes a new item.
pub const ITEM_CREATE: HostKind = HostKind {
    kind: "item_create",
    summary: "Makes a new item of one kind, checked against it.",
    fields: &[req("of", Ty::Text, "The kind of the items it makes.")],
    accepts: &[port(
        "create",
        JSON,
        PortMode::Event,
        "{\"id\", \"fields\": {...}, \"refs\": [{\"name\", \"key\"}]}: an id is made when none is given. Only what the user does: a transform a click fires, or a form's submit.",
    )
    .only_by_user()],
    emits: &[port(
        "created",
        ONE_ITEM,
        PortMode::Event,
        "The item as saved.",
    )],
    category: None,
};

/// Deletes an item's record.
pub const ITEM_DELETE: HostKind = HostKind {
    kind: "item_delete",
    summary: "Deletes an item's record (its files stay): a one-way door, so it always asks first.",
    fields: &[OF, TITLE],
    accepts: &[
        port(
            "delete",
            &["application/json", "text/plain"],
            PortMode::Event,
            "{\"key\": \"kind/id\"}, or the key as text, from a transform a click fires.",
        )
        .only_by_user(),
        SUBJECT,
    ],
    emits: &[port(
        "deleted",
        ONE_ITEM,
        PortMode::Event,
        "The item as it was.",
    )],
    category: Some(CommandCategory::Destructive),
};

/// Starts one of the project's agents on items.
pub const DISPATCH: HostKind = HostKind {
    kind: "dispatch",
    summary: "Starts one of the project's agents on items, as a task (asking first as the autonomy setting says); what it makes lands as new or changed items.",
    fields: &[
        req("agent", Ty::Text, "The agent, by its id."),
        TITLE,
        opt(
            "prompt",
            Ty::Text,
            "What to ask the agent, besides the items.",
        ),
    ],
    accepts: &[port(
        "dispatch",
        JSON,
        PortMode::Event,
        "{\"items\": [\"kind/id\", ...], \"prompt\", \"target\": \"kind/id\", \"animation\": {\"state\", \"frame\", \"budget\": \"cheap\"|\"full\"}}: the items' files are attached; target is the item its output fills (for an agent that makes that kind); animation redraws one state or one frame of an animated part (an animation element's state value), cheap drawing 2-4 frames a state; a bare click starts it on no items. Only what the user does reaches it: a button's click, or a transform the click fires that names the open item (its fire is the click); never a selection's item or an items value, which also arrive whenever the list loads or changes. While a run of the same agent on the same items is going, another is refused, never started twice.",
    )
    .only_by_user()],
    emits: &[
        port(
            "started",
            JSON,
            PortMode::Event,
            "{\"task\": id, \"title\"}: the task it started.",
        ),
        port(
            "state",
            &[STATUS],
            PortMode::Value,
            "A status for a badge: the run it started (pending), or why it refused one (warn).",
        ),
        port(
            "error",
            &["text/plain"],
            PortMode::Event,
            "Why it refused a value, in a sentence: a run on the same items is going, or the agent can't start. Pipe it to a caption beside the button.",
        ),
    ],
    // A two-way door: under Autonomous it runs at once, even an agent whose
    // model costs money; under Balanced and Guide me it asks first.
    category: Some(CommandCategory::Edit),
};

/// Reads and writes the file of one of an item's parts.
pub const ITEM_PART: HostKind = HostKind {
    kind: "item_part",
    summary: "Reads and writes the file of one of an item's parts, for a native editor: send it the part to edit (the editor's selection's target or subject, never one a script picks), and the editor's saves; each save is recorded on the item.",
    fields: &[
        OF,
        opt(
            "slot",
            Ty::Text,
            "The slot it reads and writes when its target names none (a subject names the item alone).",
        ),
    ],
    accepts: &[
        port(
            "target",
            JSON,
            PortMode::Value,
            "The part to edit: {\"key\": \"kind/id\", \"slot\"}, or the item itself (its kind's first slot that takes the file is used); a JSON part's file comes back on content, and an animated part as an animation element's value.",
        ),
        port(
            "write",
            &["*/*"],
            PortMode::Event,
            "The edited file, of its own type: a native editor's save. It is written where the part's file is (or where the kind keeps it) and recorded on the item; an animation element's save is laid out as the part's sheet or frames and index.",
        )
        .only_by_user(),
    ],
    emits: &[
        port(
            "content",
            &["application/json", "text/plain"],
            PortMode::Value,
            "The part's file, for the editor's value: a text part's (a slot that takes text/*, such as a markdown script) as text/plain, for a text_input's value; a JSON part's (a map, an edit list) as JSON; an animated part's states and frames, for an animation element's value; null when a JSON part's file isn't JSON (so the last item's document never stays); nothing while the part has no file.",
        ),
        port("written", ONE_ITEM, PortMode::Event, "The item as saved."),
    ],
    category: None,
};

/// One of the project's agents as it stands, live.
pub const AGENT_STATUS: HostKind = HostKind {
    kind: "agent_status",
    summary: "One of the project's agents as it stands, sent again whenever that changes: ready, being set up, missing or failed, and the runs it has going. Bind badges and buttons to it; never write an agent's state as static text.",
    fields: &[req("agent", Ty::Text, "The agent, by its id.")],
    accepts: &[],
    emits: &[
        port(
            "value",
            JSON,
            PortMode::Value,
            "{\"agent\", \"name\", \"state\": \"ready\"|\"being_set_up\"|\"missing\"|\"failed\", \"why\", \"running\": n, \"tasks\": [{\"task\", \"title\", \"items\"}], \"last\": {\"task\", \"title\", \"outcome\", \"cost_micros\", \"summary\", \"diff\", \"areas\", \"notes\"}, \"recent\": [the latest ended runs like last, newest first]}.",
        ),
        port(
            "status",
            &[STATUS],
            PortMode::Value,
            "The same as a status, for a badge's value: ok when ready, pending while set up or working, error when missing or failed; its last run and what it cost on hover.",
        ),
        port(
            "busy",
            JSON,
            PortMode::Value,
            "true while a run is going: pipe it to the busy port of the buttons that start the agent.",
        ),
        port(
            "disabled",
            JSON,
            PortMode::Value,
            "true until the agent is ready: pipe it to the disabled port of the buttons that start it.",
        ),
    ],
    category: None,
};

/// The sources PolyWright adds.
pub const HOST_SOURCES: [HostKind; 2] = [ITEMS_SOURCE, AGENT_STATUS];

/// The sinks PolyWright adds.
pub const HOST_SINKS: [HostKind; 5] = [ITEM_UPDATE, ITEM_CREATE, ITEM_DELETE, ITEM_PART, DISPATCH];

/// Whether the port `port` of PolyWright's sink kind `kind` takes only what
/// the user does ([`PortSpec::user_only`]): it starts an agent or changes
/// the project's items.
pub fn user_only(kind: &str, port: &str) -> bool {
    HOST_SINKS
        .iter()
        .filter(|sink| sink.kind == kind)
        .flat_map(|sink| sink.accepts)
        .any(|accepted| accepted.name == port && accepted.user_only)
}

/// The baseline catalog, opening [`OPEN_TARGETS`], with the project's
/// items as sources and sinks.
pub fn catalog() -> Catalog {
    let mut catalog = Catalog::baseline();
    catalog.add_open_targets(&OPEN_TARGETS);
    catalog.add_host_sources(&HOST_SOURCES);
    catalog.add_host_sinks(&HOST_SINKS);
    catalog
}

#[cfg(test)]
mod tests {
    use pipeui_core::open::OpenRequest;
    use pipeui_core::payload::Payload;
    use pipeui_core::{Mime, wellknown};
    use serde_json::json;

    use super::*;

    #[test]
    fn the_catalog_is_the_baseline_opening_polywright_s_targets() {
        let catalog = catalog();
        assert_eq!(catalog.specs(), Catalog::baseline().specs());
        assert_eq!(catalog.open_targets(), OPEN_TARGETS);
        let guide = catalog.guide();
        for target in OPEN_TARGETS {
            assert!(guide.contains(target.summary), "{}", target.name);
        }
    }

    #[test]
    fn the_catalog_adds_the_project_s_items_as_sources_and_sinks() {
        let catalog = catalog();
        assert_eq!(catalog.host_sources(), HOST_SOURCES);
        assert_eq!(catalog.host_sinks(), HOST_SINKS);
        assert_eq!(ITEM_DELETE.category, Some(CommandCategory::Destructive));
        assert!(DISPATCH.category.is_some_and(|c| !c.is_one_way()));
        let guide = catalog.guide();
        for kind in HOST_SOURCES.iter().chain(&HOST_SINKS) {
            assert!(
                guide.contains(&format!("\n## {}\n", kind.kind)),
                "{}",
                kind.kind
            );
        }
        assert!(guide.contains(pipe_items::ITEMS));
        // An agent's state is live, and a dispatch says why it refused.
        assert!(guide.contains("\n## agent_status\n"));
        let emitted: Vec<&str> = DISPATCH.emits.iter().map(|port| port.name).collect();
        assert_eq!(emitted, ["started", "state", "error"]);
        let status: Vec<&str> = AGENT_STATUS.emits.iter().map(|port| port.name).collect();
        assert_eq!(status, ["value", "status", "busy", "disabled"]);
        // The table helper builds what it says, at run time too.
        let built = port("updated", ONE_ITEM, PortMode::Event, "The item as saved.");
        assert_eq!(built, ITEM_UPDATE.emits[0]);
    }

    #[test]
    fn what_starts_work_or_changes_items_takes_only_what_the_user_does() {
        let only: Vec<(&str, &str)> = HOST_SINKS
            .iter()
            .flat_map(|sink| sink.accepts.iter().map(|port| (sink.kind, port.name)))
            .filter(|(kind, port)| user_only(kind, port))
            .collect();
        assert_eq!(
            only,
            [
                ("item_update", "update"),
                ("item_create", "create"),
                ("item_delete", "delete"),
                ("item_part", "write"),
                ("dispatch", "dispatch"),
            ]
        );
        // What a sink is bound to (the open item, a part to read) binds.
        assert!(!user_only("item_update", "subject"));
        assert!(!user_only("item_part", "target"));
        assert!(!user_only("items", "value"));
        // The dispatch sink no longer invites a value that follows a refresh.
        assert!(
            !DISPATCH.accepts[0]
                .doc
                .contains("an items value or one item fits too")
        );
    }

    #[test]
    fn requests_are_checked_against_the_targets() {
        let targets = catalog().open_targets().to_vec();
        let mime = Mime::parse(wellknown::OPEN).unwrap();
        let read = |value: serde_json::Value| {
            OpenRequest::from_payload(&Payload::json_as(mime.clone(), &value), &targets)
        };
        let settings = read(json!({"target": "settings", "section": "model"})).unwrap();
        assert_eq!(settings.extra["section"], "model");
        assert!(read(json!({"target": "settings", "section": "colors"})).is_err());
        assert!(read(json!({"target": "panel", "id": "Roadmap"})).is_err());
        assert!(read(json!({"target": "task"})).is_err());
        assert_eq!(read(json!({"target": "start"})).unwrap().target, "start");
        let history = read(json!({"target": "history", "id": "t1"})).unwrap();
        assert_eq!(history.id.as_deref(), Some("t1"));
    }
}

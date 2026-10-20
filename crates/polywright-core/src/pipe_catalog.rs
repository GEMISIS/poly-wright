//! PolyWright's pipeui catalog: the baseline elements, and what an `open`
//! sink can open in PolyWright besides a file. The one catalog the agents'
//! guide and schema, the panel checker and the renderer all use.

use pipeui_core::Catalog;
use pipeui_core::catalog::shape::{Ty, opt, req};
use pipeui_core::open::{FILE, OpenTarget};

/// The Settings sections an `open` request can name, in the order the
/// dialog lists them.
pub const SETTINGS_SECTIONS: &[&str] = &[
    "general",
    "notifications",
    "model",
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

/// The baseline catalog, opening [`OPEN_TARGETS`].
pub fn catalog() -> Catalog {
    let mut catalog = Catalog::baseline();
    catalog.add_open_targets(&OPEN_TARGETS);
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

//! A designer task delivers what its plan recorded the request is for, or
//! reads as not delivered, saying what and why.

use polywright_backend::tools::{PanelNamed, PanelsDesigned};
use polywright_context::stage::{RunDesk, StagedRun};
use polywright_core::TaskId;
use polywright_core::landing::{FileChange as Landed, Lander};
use polywright_core::panel::{self, PanelStorage};
use polywright_core::task::{TaskResult, TaskStatus};
use serde_json::json;

use super::super::tests::{designer_task, entry, put, unit};
use super::super::{Ending, Gathered, LEFT_OUT, NONE_ADDED, RUN_ENDED_EARLY};
use super::*;
use crate::context_mcp::{ContextSite, MAIN_TOOL};

/// The diagram the request was for.
fn diagram() -> PlannedMain {
    PlannedMain {
        component: "view.diagram".to_string(),
        what: "architecture diagram".to_string(),
        entry: None,
    }
}

/// A page the request was for, shown by `view.web`.
fn page(entry: Option<&str>) -> PlannedMain {
    PlannedMain {
        component: "view.web".to_string(),
        what: "node canvas".to_string(),
        entry: entry.map(str::to_string),
    }
}

#[test]
fn a_web_view_delivers_the_page_the_plan_named_and_no_other() {
    let gathered = Gathered {
        added: vec![("arch".to_string(), "Architecture".to_string())],
        ..Gathered::default()
    };
    let showing = |entry: &str| {
        format!(
            "panel_id: arch\ntitle: A\nlayout: main\ncomponents:\n  - slot: main\n    \
             component: view.web\n    props: {{ entry: {entry} }}\n"
        )
    };
    let right = showing("web/canvas.html");
    let other = showing("web/other.html");
    let mains = [("arch", page(Some("web/canvas.html")))];
    assert!(missing(&gathered, &mains, &[("arch", &right)]).is_empty());
    let found = missing(&gathered, &mains, &[("arch", &other)]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].main.entry.as_deref(), Some("web/canvas.html"));
    // The host opens a name as written: one with stray spaces is another page.
    let spaced = showing("\"  web/canvas.html \"");
    assert_eq!(missing(&gathered, &mains, &[("arch", &spaced)]).len(), 1);
    // The words name the page the plan recorded, titled or not added.
    assert_eq!(
        found[0].said(),
        "Architecture (it does not show the page \"web/canvas.html\" (view.web), which the request was \
         for: its writer did not say why)"
    );
    let gone = missing(&gathered, &mains, &[]);
    assert_eq!(
        gone[0].said(),
        "arch (it was to show node canvas (view.web, the page \"web/canvas.html\"), which the \
         request was for, and was not added: no spec of it was written)"
    );
    assert!(!found[0].said().contains("no node canvas"));
    // A record from before there was an entry reads as any web view.
    let old = [("arch", page(None))];
    assert!(missing(&gathered, &old, &[("arch", &other)]).is_empty());
}

/// A spec of the panel `id` with one `component` in it, bound to `bind`.
fn spec_with(id: &str, component: &str, bind: &str) -> String {
    format!(
        "panel_id: {id}\ntitle: Architecture\nlayout: main\ncomponents:\n  - slot: main\n    \
         component: {component}\n    bind: {{ item: {bind} }}\n"
    )
}

/// What `gathered` leaves undelivered of `mains`, each panel's spec read
/// from `specs`.
fn missing(
    gathered: &Gathered,
    mains: &[(&str, PlannedMain)],
    specs: &[(&str, &str)],
) -> Vec<Undelivered> {
    let specs: Vec<(String, String)> = specs
        .iter()
        .map(|(id, text)| (id.to_string(), text.to_string()))
        .collect();
    let spec_of = move |id: &str| {
        let (_, text) = specs.iter().find(|(known, _)| known == id)?;
        panel_spec::yaml::parse_panel(text).ok()
    };
    let mains = mains
        .iter()
        .map(|(id, main)| (id.to_string(), main.clone()))
        .collect();
    undelivered(gathered, mains, &spec_of)
}

#[test]
fn a_panel_without_what_the_request_was_for_is_not_delivered() {
    let gathered = Gathered {
        added: vec![("arch".to_string(), "Architecture".to_string())],
        left_out: vec![
            entry(Some("arch"), "diagram", "no tool wrote its source."),
            entry(Some("other"), "x", "not this panel"),
            LeftOut::Plain("arch: no tool wrote its source.".to_string()),
            LeftOut::Plain("arch: it reads from a file nobody wrote".to_string()),
        ],
        ..Gathered::default()
    };
    let table = "panel_id: arch\ntitle: Arch\nlayout: main\ncomponents:\n  - slot: main\n    component: view.table\n    bind: { items: [file] }\n";
    let holds = spec_with("arch", "view.diagram", "file/docs/map.md, asset: content");
    // Holding it, in the layout or the header, delivers it.
    assert!(missing(&gathered, &[("arch", diagram())], &[("arch", &holds)]).is_empty());
    let header = "panel_id: arch\ntitle: A\nlayout: main\nheader:\n  - component: view.diagram\n    bind: { item: file/docs/map.md }\ncomponents:\n  - slot: main\n    component: view.table\n    bind: { items: [file] }\n";
    assert!(missing(&gathered, &[("arch", diagram())], &[("arch", header)]).is_empty());
    // Not holding it does not, named by its title as added.
    let found = missing(&gathered, &[("arch", diagram())], &[("arch", table)]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].title.as_deref(), Some("Architecture"));
    assert_eq!(
        found[0].why,
        "no tool wrote its source.; it reads from a file nobody wrote"
    );
    // A panel the run didn't change is named by its spec's title.
    let untouched = Gathered {
        added: Vec::new(),
        left_out: Vec::new(),
        ..gathered.clone()
    };
    let found = missing(&untouched, &[("arch", diagram())], &[("arch", table)]);
    assert_eq!(found[0].title.as_deref(), Some("Arch"));
    assert_eq!(found[0].why, NO_REASON);
    assert_eq!(
        not_delivered(&found).unwrap(),
        format!(
            "{NOT_DELIVERED} Arch (it has no architecture diagram (view.diagram), which the \
             request was for: {NO_REASON})."
        )
    );
    assert_eq!(not_delivered(&[]), None);
}

#[test]
fn a_panel_planned_for_it_and_not_there_or_refused_is_not_added() {
    let gathered = Gathered {
        refused: vec![("arch".to_string(), "it doesn't check".to_string())],
        unlanded: vec![(
            "map".to_string(),
            "its writer ran out of replies".to_string(),
        )],
        ..Gathered::default()
    };
    let holds = spec_with("arch", "view.diagram", "file/docs/map.md");
    // Refused, though a spec of it is there; not there, with why; and not
    // there with nothing said.
    let mains = [("arch", diagram()), ("gone", diagram()), ("map", diagram())];
    let found = missing(&gathered, &mains, &[("arch", &holds)]);
    assert_eq!(found[0].why, "it doesn't check");
    assert_eq!(found[1].why, NOT_ADDED);
    assert_eq!(found[2].why, "its writer ran out of replies");
    assert_eq!(
        found[2].said(),
        "map (it was to show architecture diagram (view.diagram), which the request was for, \
         and was not added: its writer ran out of replies)"
    );
    // One the designer reported that no write reached, but that shows it,
    // is delivered.
    let shown = missing(&gathered, &[("map", diagram())], &[("map", &holds)]);
    assert!(shown.is_empty());
}

/// The undelivered entry for the panel `id`, titled `title`.
fn lacking(id: &str, title: &str) -> Undelivered {
    Undelivered {
        panel: id.to_string(),
        title: Some(title.to_string()),
        main: diagram(),
        why: "no tool wrote its source".to_string(),
    }
}

#[test]
fn one_panel_of_three_undelivered_leaves_the_others_added_and_says_it() {
    let gathered = Gathered {
        added: vec![
            ("board".to_string(), "Board".to_string()),
            ("files".to_string(), "Files".to_string()),
        ],
        undelivered: vec![lacking("arch", "Architecture")],
        left_out: vec![entry(Some("board"), "legend", "nothing draws one")],
        ..Gathered::default()
    };
    let mut result = TaskResult::default();
    assert_eq!(
        gathered.outcome(TaskStatus::Succeeded, &mut result),
        TaskStatus::Succeeded
    );
    gathered.report(&mut result);
    let summary = &result.summary;
    assert!(summary.contains("Added Board and Files."), "{summary}");
    assert!(summary.contains(LEFT_OUT), "{summary}");
    assert!(
        summary.contains("All 2 panels added are ready to use."),
        "{summary}"
    );
    assert!(
        summary.ends_with(
            "Not delivered: Architecture (it has no architecture diagram (view.diagram), which \
             the request was for: no tool wrote its source)."
        ),
        "{summary}"
    );
    // A run that failed after adding them still succeeded with them.
    let mut result = TaskResult::default();
    let ended = TaskStatus::Failed {
        message: "out of turns".to_string(),
    };
    assert_eq!(gathered.outcome(ended, &mut result), TaskStatus::Succeeded);
    assert_eq!(result.notes, [format!("{RUN_ENDED_EARLY}out of turns")]);
    assert_eq!(
        gathered.outcome(TaskStatus::Cancelled, &mut result),
        TaskStatus::Cancelled
    );
}

#[test]
fn with_nothing_delivered_the_task_fails_saying_why_first() {
    let words = "Not delivered: Architecture (it has no architecture diagram (view.diagram), \
                 which the request was for: no tool wrote its source).";
    // The only panel, undelivered.
    let only = Gathered {
        undelivered: vec![lacking("arch", "Architecture")],
        ..Gathered::default()
    };
    let mut result = TaskResult::default();
    assert_eq!(
        only.outcome(TaskStatus::Succeeded, &mut result),
        TaskStatus::Failed {
            message: words.to_string()
        }
    );
    // With another refused beside it, both are said.
    let both = Gathered {
        refused: vec![("board".to_string(), "it doesn't check".to_string())],
        ..only.clone()
    };
    assert_eq!(
        both.outcome(TaskStatus::Succeeded, &mut result),
        TaskStatus::Failed {
            message: format!("{words} {NONE_ADDED} board (it doesn't check).")
        }
    );
    // A run that failed: its own message, then what is missing.
    let failed = TaskStatus::Failed {
        message: "The model stopped answering.".to_string(),
    };
    assert_eq!(
        only.outcome(failed.clone(), &mut result),
        TaskStatus::Failed {
            message: format!("The model stopped answering. {words}")
        }
    );
    assert_eq!(
        Gathered::default().outcome(failed.clone(), &mut result),
        failed
    );
    // A plan that planned nothing for want of kinds says so.
    let kinds = Gathered {
        no_plan: Some(crate::context_mcp::NoPlan {
            missing_kinds: vec!["level".to_string()],
            why: "Levels need a kind.".to_string(),
            unread: Vec::new(),
        }),
        ..Gathered::default()
    };
    let TaskStatus::Failed { message } = kinds.outcome(TaskStatus::Succeeded, &mut result) else {
        panic!("a plan with missing kinds fails");
    };
    assert!(message.contains("level kind"), "{message}");
    // With panels missing too, those come first, each with why.
    let both = Gathered {
        refused: vec![("board".to_string(), "it doesn't check".to_string())],
        ..kinds.clone()
    };
    assert_eq!(
        both.outcome(TaskStatus::Succeeded, &mut result),
        TaskStatus::Failed {
            message: format!("{NONE_ADDED} board (it doesn't check).")
        }
    );
    let mut result = TaskResult::default();
    only.report(&mut result);
    assert!(result.summary.ends_with(words), "{}", result.summary);
    assert!(
        !result.summary.contains("ready to use"),
        "{}",
        result.summary
    );
}

/// The designer task's run `task_d`, recording the mains `mains` (each
/// `[panel, component, what]`) as its plan stage does.
fn record_mains(
    root: &std::path::Path,
    work: &std::path::Path,
    panels: &[&str],
    mains: serde_json::Value,
) {
    let desk = RunDesk {
        run: "task_d".to_string(),
        panels: panels.iter().map(|id| id.to_string()).collect(),
        new_panels: 1,
        workspace: Some(work.to_path_buf()),
        ..RunDesk::default()
    };
    StagedRun::new(root, "task_d").write_desk(&desk).unwrap();
    let answer = crate::context_mcp::call(&site(root), MAIN_TOOL, &json!({"mains": mains}));
    assert_eq!(answer["isError"], false, "{answer}");
}

/// The context site of the run `task_d` of the project at `root`.
fn site(root: &std::path::Path) -> ContextSite {
    ContextSite {
        project: root.to_path_buf(),
        run: "task_d".to_string(),
    }
}

/// The designer's answer naming the panel `id` written.
fn designed(id: &str) -> TaskResult {
    let designed = PanelsDesigned {
        panels: vec![PanelNamed {
            id: id.to_string(),
            title: "Architecture".to_string(),
            jobs: Vec::new(),
        }],
        ..PanelsDesigned::default()
    };
    TaskResult {
        summary: serde_json::to_string(&designed).unwrap(),
        ..TaskResult::default()
    }
}

#[test]
fn a_diagram_panel_and_its_document_land_together_and_deliver_it() {
    let unit = unit();
    let lander = &unit.rig.lander;
    let work = lander.open(&TaskId("task_d".to_string())).unwrap().dir;
    let record = designer_task(&work, "arch");
    let root = unit.rig.project.root.clone();
    // The plan recorded the diagram as what the panel is for, and a main
    // for an id it then dropped.
    record_mains(
        &root,
        &work,
        &[],
        json!([
            {"panel": "arch", "component": "view.diagram", "what": "architecture diagram"},
        ]),
    );
    // Its writer wrote the document and the panel bound to it.
    let doc = crate::context_mcp::call(
        &site(&root),
        crate::context_mcp::DOC_TOOL,
        &json!({"path": "docs/arch.md", "panel": "arch", "text": crate::context_mcp::docs::tests::MAP}),
    );
    assert_eq!(doc["isError"], false, "{doc}");
    put(
        &work,
        "arch",
        &spec_with("arch", "view.diagram", "file/docs/arch.md, asset: content"),
    );
    lander.set_changes(
        &record.id,
        vec![
            Landed::Added(".polywright/panels/arch.yaml".to_string()),
            Landed::Added("docs/arch.md".to_string()),
        ],
    );
    let mut result = designed("arch");
    let gathered = unit
        .service
        .gather_panels(&record, Some(&result), &Ending::default())
        .unwrap();
    // The panel checks against the document in the copy, and both land.
    assert_eq!(
        gathered.added,
        [("arch".to_string(), "Architecture".to_string())]
    );
    assert!(gathered.refused.is_empty(), "{:?}", gathered.refused);
    assert!(gathered.kept_out.is_empty() && gathered.reverted.is_empty());
    assert!(
        gathered.undelivered.is_empty(),
        "{:?}",
        gathered.undelivered
    );
    assert_eq!(
        gathered.outcome(TaskStatus::Succeeded, &mut result),
        TaskStatus::Succeeded
    );
    // A diagram whose document does not draw is refused when the task ends.
    std::fs::write(work.join("docs/arch.md"), "# Arch\n\nNo diagram.\n").unwrap();
    let gathered = unit
        .service
        .gather_panels(&record, Some(&result), &Ending::default())
        .unwrap();
    assert!(
        gathered.refused[0].1.contains("can't be drawn"),
        "{:?}",
        gathered.refused
    );
    assert_eq!(gathered.undelivered.len(), 1, "{gathered:?}");
    // A panel that shows something else instead is not delivered: it is not
    // added, and its file goes back.
    let other = panel::from_text(
        &spec_with("arch", "view.table", "{ items: [file] }")
            .replace("item: { items: [file] }", "items: [file]"),
    )
    .unwrap();
    panel::write_panel(&work, PanelStorage::Committed, &other).unwrap();
    lander.set_changes(
        &record.id,
        vec![Landed::Added(".polywright/panels/arch.yaml".to_string())],
    );
    let mut result = designed("arch");
    let gathered = unit
        .service
        .gather_panels(&record, Some(&result), &Ending::default())
        .unwrap();
    assert_eq!(gathered.undelivered.len(), 1, "{gathered:?}");
    assert!(gathered.added.is_empty(), "{gathered:?}");
    assert_eq!(gathered.reverted, [".polywright/panels/arch.yaml"]);
    let status = gathered.outcome(TaskStatus::Succeeded, &mut result);
    let TaskStatus::Failed { message } = status else {
        panic!("{status:?}");
    };
    assert!(message.starts_with(NOT_DELIVERED), "{message}");
    assert!(
        message.contains("architecture diagram (view.diagram)"),
        "{message}"
    );
}

#[test]
fn a_panel_that_shows_it_already_is_delivered_unchanged() {
    let unit = unit();
    let lander = &unit.rig.lander;
    let work = lander.open(&TaskId("task_d".to_string())).unwrap().dir;
    let mut record = designer_task(&work, "arch");
    record.constraints.clear();
    record.instructions = "Add a diagram to arch.".to_string();
    let root = unit.rig.project.root.clone();
    // The project has the panel, showing a diagram, and the run left it as
    // it was.
    let shows = spec_with("arch", "view.diagram", "file/README.md");
    let existing = panel::from_text(&shows).unwrap();
    panel::write_panel(&root, PanelStorage::Committed, &existing).unwrap();
    panel::write_panel(&work, PanelStorage::Committed, &existing).unwrap();
    record_mains(
        &root,
        &work,
        &["arch"],
        json!([{"panel": "arch", "component": "view.diagram", "what": "the diagram"}]),
    );
    // And one for an id its plan then renamed, whose diagram arch shows:
    // set aside.
    let kept = StagedRun::new(&root, "task_d").dir().join("main");
    let main = |component: &str| format!(r#"{{"component": "{component}", "what": "x"}}"#);
    std::fs::write(kept.join("gone"), main("view.diagram")).unwrap();
    let mut result = designed("arch");
    let gathered = unit
        .service
        .gather_panels(&record, Some(&result), &Ending::default())
        .unwrap();
    assert!(gathered.undelivered.is_empty(), "{gathered:?}");
    // Reported written, and no write reached it: it is there, as it was.
    assert!(gathered.unlanded.is_empty(), "{gathered:?}");
    assert_eq!(gathered.unchanged, ["arch"]);
    assert_eq!(gathered.stray_mains, ["gone"]);
    assert_eq!(
        gathered.outcome(TaskStatus::Succeeded, &mut result),
        TaskStatus::Succeeded
    );
    gathered.report(&mut result);
    assert_eq!(
        result.notes,
        [format!("{} gone.", super::super::STRAY_MAINS)]
    );
    // One the answer doesn't name whose chart nothing shows is not
    // delivered: not added.
    std::fs::write(kept.join("gone"), main("view.chart")).unwrap();
    let mut result = designed("arch");
    let gathered = unit
        .service
        .gather_panels(&record, Some(&result), &Ending::default())
        .unwrap();
    assert!(gathered.stray_mains.is_empty());
    assert_eq!(gathered.undelivered[0].panel, "gone");
    assert_eq!(gathered.undelivered[0].title, None);
    let TaskStatus::Failed { message } = gathered.outcome(TaskStatus::Succeeded, &mut result)
    else {
        panic!("nothing delivered");
    };
    assert!(message.starts_with(NOT_DELIVERED), "{message}");
    std::fs::remove_file(kept.join("gone")).unwrap();
    // A writer the designer reported failed stays unlanded, with why.
    // (It may name it written too: failed wins.)
    let failed = PanelsDesigned {
        panels: vec![PanelNamed {
            id: "arch".to_string(),
            title: "Arch".to_string(),
            jobs: Vec::new(),
        }],
        failed: vec![polywright_backend::tools::PanelFailed {
            id: "arch".to_string(),
            why: "its writer ran out of replies".to_string(),
        }],
        ..PanelsDesigned::default()
    };
    let mut result = TaskResult {
        summary: serde_json::to_string(&failed).unwrap(),
        ..TaskResult::default()
    };
    let gathered = unit
        .service
        .gather_panels(&record, Some(&result), &Ending::default())
        .unwrap();
    assert!(gathered.unchanged.is_empty(), "{gathered:?}");
    assert!(gathered.undelivered.is_empty(), "{gathered:?}");
    assert_eq!(gathered.unlanded[0].0, "arch");
    let TaskStatus::Failed { message } = gathered.outcome(TaskStatus::Succeeded, &mut result)
    else {
        panic!("none added");
    };
    assert!(message.starts_with(NONE_ADDED), "{message}");
    // With no answer to read the plan from, every main is held.
    std::fs::write(kept.join("gone"), main("view.chart")).unwrap();
    let gathered = unit
        .service
        .gather_panels(&record, None, &Ending::default())
        .unwrap();
    assert!(gathered.stray_mains.is_empty());
    assert_eq!(gathered.undelivered[0].panel, "gone");
    // A panel without it in the copy now is not delivered.
    let table = "panel_id: arch\ntitle: Arch\nlayout: main\ncomponents:\n  - slot: main\n    component: view.table\n    bind: { items: [file] }\n";
    put(&work, "arch", table);
    let gathered = unit
        .service
        .gather_panels(&record, Some(&designed("arch")), &Ending::default())
        .unwrap();
    assert_eq!(gathered.undelivered[0].title.as_deref(), Some("Arch"));
    assert_eq!(gathered.unlanded.len(), 1);
}

/// Write `text` as `path` for the panel `panel` in the run `task_d` of the
/// project at `root`.
fn doc_for(root: &std::path::Path, panel: &str, path: &str, text: &str) {
    let args = json!({"path": path, "panel": panel, "text": text});
    let answer = crate::context_mcp::call(&site(root), crate::context_mcp::DOC_TOOL, &args);
    assert_eq!(answer["isError"], false, "{answer}");
}

#[test]
fn a_document_lands_only_with_a_panel_that_shows_it() {
    let unit = unit();
    let lander = &unit.rig.lander;
    let work = lander.open(&TaskId("task_d".to_string())).unwrap().dir;
    let record = designer_task(&work, "arch, flows");
    let root = unit.rig.project.root.clone();
    record_mains(
        &root,
        &work,
        &["arch", "flows"],
        json!([
            {"panel": "arch", "component": "view.diagram", "what": "the architecture"},
            {"panel": "flows", "component": "view.diagram", "what": "the flows"},
        ]),
    );
    let small = "# Map\n\n```mermaid\nflowchart TD\n  a --> b\n```\n";
    doc_for(&root, "arch", "docs/arch.md", small);
    doc_for(&root, "flows", "docs/flows.md", small);
    put(
        &work,
        "arch",
        &spec_with("arch", "view.diagram", "file/docs/arch.md, asset: content"),
    );
    // Its writer showed the flows as text, not as the diagram asked for.
    let text = spec_with(
        "flows",
        "view.text_doc",
        "file/docs/flows.md, asset: content",
    )
    .replace("title: Architecture", "title: Flows");
    put(&work, "flows", &text);
    let changed = |path: &str| Landed::Added(path.to_string());
    lander.set_changes(
        &record.id,
        vec![
            changed(".polywright/panels/arch.yaml"),
            changed(".polywright/panels/flows.yaml"),
            changed("docs/arch.md"),
            changed("docs/flows.md"),
        ],
    );
    let mut result = designed("arch");
    let gathered = unit
        .service
        .gather_panels(&record, Some(&result), &Ending::default())
        .unwrap();
    assert_eq!(
        gathered.added,
        [("arch".to_string(), "Architecture".to_string())]
    );
    assert_eq!(gathered.undelivered[0].panel, "flows");
    assert_eq!(gathered.reverted, [".polywright/panels/flows.yaml"]);
    assert_eq!(gathered.docs_back, ["docs/flows.md"]);
    assert_eq!(
        gathered.outcome(TaskStatus::Succeeded, &mut result),
        TaskStatus::Succeeded
    );
    gathered.report(&mut result);
    let summary = &result.summary;
    assert!(summary.contains("Added Architecture."), "{summary}");
    assert!(
        summary.contains(&format!("{} docs/flows.md.", super::super::DOCS_BACK)),
        "{summary}"
    );
    assert!(
        summary.contains("Not delivered: Flows (it has no the flows"),
        "{summary}"
    );
}

#[test]
fn a_document_rewritten_for_a_panel_left_as_it_was_lands() {
    let unit = unit();
    let lander = &unit.rig.lander;
    let work = lander.open(&TaskId("task_d".to_string())).unwrap().dir;
    let mut record = designer_task(&work, "arch");
    record.constraints.clear();
    record.instructions = "Fix the diagram of arch.".to_string();
    let root = unit.rig.project.root.clone();
    // The project's arch binds docs/arch.md, in the project and the copy.
    let shows = spec_with("arch", "view.diagram", "file/docs/arch.md, asset: content");
    let existing = panel::from_text(&shows).unwrap();
    let old = "# Arch\n\n```mermaid\nflowchart TD\n  a --> b\n```\n";
    for at in [&root, &work] {
        panel::write_panel(at, PanelStorage::Committed, &existing).unwrap();
        std::fs::create_dir_all(at.join("docs")).unwrap();
        std::fs::write(at.join("docs/arch.md"), old).unwrap();
    }
    record_mains(
        &root,
        &work,
        &["arch"],
        json!([{"panel": "arch", "component": "view.diagram", "what": "the diagram"}]),
    );
    // Its writer rewrote the document only: the binding is the project's.
    doc_for(
        &root,
        "arch",
        "docs/arch.md",
        &old.replace("a --> b", "a --> c"),
    );
    lander.set_changes(
        &record.id,
        vec![Landed::Modified("docs/arch.md".to_string())],
    );
    let mut result = designed("arch");
    let gathered = unit
        .service
        .gather_panels(&record, Some(&result), &Ending::default())
        .unwrap();
    assert!(gathered.undelivered.is_empty(), "{gathered:?}");
    assert!(gathered.docs_back.is_empty(), "{gathered:?}");
    assert!(gathered.shown_docs.contains("docs/arch.md"));
    assert_eq!(
        gathered.outcome(TaskStatus::Succeeded, &mut result),
        TaskStatus::Succeeded
    );
}

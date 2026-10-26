//! Tests for [`super`]: declaring sections, holding a builder to its own,
//! and joining them.

use serde_json::{Value, json};

use super::*;

/// A section declared as `id` with `exports`, `inputs` and `uses`.
fn declared(id: &str, exports: &[&str], inputs: &[&str], uses: &[&str]) -> Declared {
    let list = |ports: &[&str]| ports.iter().map(|p| p.to_string()).collect();
    Declared {
        id: id.to_string(),
        purpose: format!("The {id}."),
        container: None,
        parent: None,
        exports: list(exports),
        inputs: list(inputs),
        uses: list(uses),
        parts: Vec::new(),
    }
}

/// A list section exporting its open subject, and an editor using it and
/// taking a save from the list section's button.
fn two() -> Vec<Declared> {
    vec![
        declared("list", &["list-open.subject"], &[], &["editor-canvas.save"]),
        declared(
            "editor",
            &[],
            &["editor-canvas.save"],
            &["list-open.subject"],
        ),
    ]
}

#[test]
fn ownership_is_by_namespace() {
    assert!(owns("list", "list"));
    assert!(owns("list", "list-open"));
    assert!(!owns("list", "lists"));
    assert!(!owns("list", "editor-list"));
    assert_eq!(
        plan_file("p"),
        ".polywright/local/panel-build/p/sections.json"
    );
    assert_eq!(
        brief_file("p", "s"),
        ".polywright/local/panel-build/p/sections/s.md"
    );
}

#[test]
fn declaring_sections_makes_their_roots_and_the_plan() {
    let mut doc = crate::panel_doc::blank("p", "P");
    let mut sections = two();
    sections[1].container = Some("card".into());
    let plan = declare(&mut doc, &sections).unwrap();
    assert_eq!(
        doc["ui"]["children"][0],
        json!({"kind": "column", "id": "list", "gap": 8, "children": []})
    );
    assert_eq!(doc["ui"]["children"][1]["kind"], "card");
    assert_eq!(plan.sections.len(), 2);
    assert!(plan.building());
    assert_eq!(
        plan.section("editor").map(|s| s.uses.clone()),
        Ok(vec!["list-open.subject".to_string()])
    );
    assert!(
        plan.section("x")
            .unwrap_err()
            .contains("its sections are: list, editor")
    );
    // A root it has already stays as it is.
    let again = declare(&mut doc, &sections).unwrap();
    assert_eq!(again, plan);
    assert_eq!(doc["ui"]["children"].as_array().map(Vec::len), Some(2));
    assert!(!Plan::default().building());
}

#[test]
fn a_declaration_that_doesn_t_hold_says_every_problem() {
    let mut doc = crate::panel_doc::blank("p", "P");
    let wrong = declare(&mut doc, &[declared("one", &[], &[], &[])]).unwrap_err();
    assert!(wrong.contains("at least two sections"), "{wrong}");
    let six: Vec<Declared> = ["a", "b", "c", "d", "e", "f"]
        .iter()
        .map(|id| declared(id, &[], &[], &[]))
        .collect();
    let wrong = declare(&mut doc, &six).unwrap_err();
    assert!(wrong.contains("at most 5 sections"), "{wrong}");
    let sections = vec![
        declared("Bad", &[], &[], &[]),
        declared("a", &["b-x.y", "nope"], &[], &["c-z.w"]),
        declared("a", &[], &[], &[]),
        declared("a-b", &[], &[], &[]),
    ];
    let wrong = declare(&mut doc, &sections).unwrap_err();
    for said in [
        "\"Bad\" is not an id",
        "a declares b-x.y, which isn't its own",
        "\"nope\" is not a port reference",
        "a uses c-z.w, which no other section",
        "a is declared twice",
        "a-b would be inside a's namespace",
    ] {
        assert!(wrong.contains(said), "{said}: {wrong}");
    }
    // A root that can't be placed.
    let mut lost = two();
    lost[0].parent = Some("nowhere".into());
    assert!(
        declare(&mut doc, &lost)
            .unwrap_err()
            .contains("no element nowhere")
    );
}

#[test]
fn a_section_changes_only_its_own_and_pipes_across_its_interface() {
    let mut doc = crate::panel_doc::blank("p", "P");
    let plan = declare(&mut doc, &two()).unwrap();
    let list = Scope {
        section: plan.section("list").unwrap(),
        plan: &plan,
    };
    let editor = Scope {
        section: plan.section("editor").unwrap(),
        plan: &plan,
    };
    assert_eq!(list.may_change("list-open"), Ok(()));
    assert!(
        list.may_change("editor-canvas")
            .unwrap_err()
            .contains("outside your section list")
    );
    let ids = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
    assert_eq!(
        list.may_add_element(&ids(&["list-table"]), Some("list")),
        Ok(())
    );
    assert_eq!(
        list.may_add_element(&ids(&["list-x"]), Some("list-card")),
        Ok(())
    );
    assert!(
        list.may_add_element(&ids(&["list-x"]), None)
            .unwrap_err()
            .contains("parent \"list\"")
    );
    assert!(
        list.may_add_element(&ids(&["list-x"]), Some("editor"))
            .is_err()
    );
    assert!(
        list.may_add_element(&ids(&["other"]), Some("list"))
            .is_err()
    );
    // Within it; reading another's export; driving another's input.
    assert_eq!(
        list.may_pipe("list-items.value", "list-open.items", &[]),
        Ok(())
    );
    assert_eq!(
        editor.may_pipe("list-open.subject", "editor-canvas.subject", &[]),
        Ok(())
    );
    assert_eq!(
        list.may_pipe("list-save.click", "editor-canvas.save", &[]),
        Ok(())
    );
    // Not another's port it doesn't offer, nor its own offered to itself.
    assert!(
        editor
            .may_pipe("list-open.rows", "editor-canvas.value", &[])
            .unwrap_err()
            .contains("leaves your section editor")
    );
    assert!(
        list.may_pipe("list-save.click", "editor-canvas.undo", &[])
            .is_err()
    );
    assert!(editor.may_pipe("list-a.b", "list-c.d", &[]).is_err());
    // Through its own transforms only.
    assert_eq!(list.may_pipe("list-a.b", "list-c.d", &["list-t"]), Ok(()));
    let through = list.may_pipe("list-a.b", "list-c.d", &["editor-t"]);
    assert!(
        through
            .unwrap_err()
            .contains("editor-t is outside your section list")
    );
}

#[test]
fn a_section_s_problems_name_what_it_lacks() {
    let mut doc = crate::panel_doc::blank("p", "P");
    let plan = declare(&mut doc, &two()).unwrap();
    let list = plan.section("list").unwrap();
    let stray = crate::panel_doc::Addition {
        role: "element",
        id: "stray",
        node: json!({"kind": "text"}),
        parent: Some("list"),
        index: None,
    };
    crate::panel_doc::add(&mut doc, stray).unwrap();
    assert_eq!(
        problems(&doc, &plan, list),
        [
            "stray is inside section list but not named list-...: rename it",
            "section list offers list-open.subject, but has no list-open",
            "section list was to use editor-canvas.save, but no pipe of its joins it",
        ]
    );
    // Made whole: its node, and the pipes that join both sections.
    doc["transforms"] = json!({"list-open": {"kind": "builtin", "name": "selection"}});
    doc["ui"]["children"][0]["children"] = json!([{"kind": "button", "id": "list-save"}]);
    doc["ui"]["children"][1]["children"] = json!([{"kind": "raster", "id": "editor-canvas"}]);
    doc["pipes"] = json!([
        {"from": "list-save.click", "to": "editor-canvas.save"},
        {"from": "list-open.subject", "to": "editor-canvas.subject"}
    ]);
    assert!(problems(&doc, &plan, list).is_empty());
    assert!(problems(&doc, &plan, plan.section("editor").unwrap()).is_empty());
    // A root that went.
    let gone = crate::panel_doc::blank("p", "P");
    assert_eq!(
        problems(&gone, &plan, list)[0],
        "section list has no element list: its root is gone"
    );
    let (joined, left) = assemble(&doc, &plan);
    assert!(joined.assembled && !joined.building());
    assert_eq!(
        left,
        [
            "section list was not finished by its builder: finish it here",
            "section editor was not finished by its builder: finish it here",
        ]
    );
    let mut done = plan.clone();
    done.sections.iter_mut().for_each(|s| s.done = true);
    assert!(assemble(&doc, &done).1.is_empty());
}

#[test]
fn the_plan_is_kept_beside_the_brief_and_each_section_gets_its_own() {
    let temp = tempfile::tempdir().unwrap();
    assert_eq!(load(temp.path(), "p"), None);
    let mut doc = crate::panel_doc::blank("p", "P");
    let plan = declare(&mut doc, &two()).unwrap();
    save(temp.path(), "p", &plan).unwrap();
    assert_eq!(load(temp.path(), "p"), Some(plan.clone()));
    // A new build of the panel forgets it, and its briefs.
    std::fs::create_dir_all(temp.path().join(brief_file("p", "a")).parent().unwrap()).unwrap();
    forget(temp.path(), "p");
    assert_eq!(load(temp.path(), "p"), None);
    assert!(!temp.path().join(briefs_dir("p")).exists());
    forget(temp.path(), "../p");
    save(temp.path(), "p", &plan).unwrap();
    // A plan that can't be read is none.
    std::fs::write(temp.path().join(plan_file("p")), "{").unwrap();
    assert_eq!(load(temp.path(), "p"), None);
    // Where nothing can be kept.
    let file = temp.path().join("file");
    std::fs::write(&file, "x").unwrap();
    assert!(save(&file, "p", &plan).is_err());
    let brief = brief("p", &plan, plan.section("editor").unwrap(), "panel p");
    for said in [
        "# Section editor of the panel p\n\nThe editor.",
        "Pass \"panel\": \"p\" and \"section\": \"editor\"",
        "- exports (others read these, so build them): none",
        "- inputs (others drive these, so build them): editor-canvas.save",
        "- reads (pipe each to a port of your own, such as a form's items or a text's value): \
         list-open.subject",
        "- drives (pipe a port of your own to each): none",
        "Every one is joined before you submit",
        "- list: The list. (exports list-open.subject; inputs none)",
        "The panel as the skeleton left it:\npanel p\n",
    ] {
        assert!(brief.contains(said), "{said}: {brief}");
    }
    // What one section drives of another's is said apart from what it reads.
    let list = super::brief("p", &plan, plan.section("list").unwrap(), "panel p");
    for said in [
        "- reads (pipe each to a port of your own, such as a form's items or a text's value): none",
        "- drives (pipe a port of your own to each): editor-canvas.save",
    ] {
        assert!(list.contains(said), "{said}: {list}");
    }
    let items = items("p", &plan);
    assert_eq!(items[1]["id"], "p-editor");
    let task = items[1]["inputs"]["task"].as_str().unwrap_or_default();
    assert!(
        task.contains(".polywright/local/panel-build/p/sections/editor.md"),
        "{task}"
    );
    let none: Value = items;
    assert_eq!(none.as_array().map(Vec::len), Some(2));
}

#[test]
fn what_a_root_held_goes_to_its_own_section_never_another_s_or_a_taken_id() {
    let mut doc = json!({"ui": {"kind": "column", "children": [
        {"kind": "row", "id": "bar", "children": [
            {"kind": "button", "id": "go", "label": "Go"},
            {"kind": "button", "id": "stop", "label": "Stop"},
            {"kind": "text", "id": "bar-stop"},
            {"kind": "column", "id": "inner", "children": [{"kind": "text", "id": "deep"}]},
            {"kind": "text", "id": "inner-note"},
            {"kind": "text"}
        ]}
    ]}, "pipes": [{"from": "go.click", "to": "gone.run"}]});
    let mut sections = vec![
        declared("bar", &["go.click"], &[], &[]),
        declared("inner", &[], &[], &["go.click", "gone.value"]),
    ];
    sections[0].purpose = "go starts it; going, gone and ago stay; (go) too.".to_string();
    let renamed = adopt(&mut doc, &mut sections);
    // A taken id, and one another section owns, are left for problems().
    assert_eq!(
        renamed,
        [
            ("go".to_string(), "bar-go".to_string()),
            ("deep".to_string(), "inner-deep".to_string())
        ]
    );
    let bar = &doc["ui"]["children"][0]["children"];
    assert_eq!(bar[1]["id"], "stop");
    assert_eq!(bar[3]["children"][0]["id"], "inner-deep");
    assert_eq!(doc["pipes"][0]["from"], "bar-go.click");
    assert_eq!(
        sections[0].purpose,
        "bar-go starts it; going, gone and ago stay; (bar-go) too."
    );
    assert_eq!(sections[0].exports, ["bar-go.click"]);
    assert_eq!(sections[1].uses, ["bar-go.click", "gone.value"]);
    // A section with no root yet holds nothing to rename.
    let mut fresh = vec![declared("x", &[], &[], &[])];
    assert!(adopt(&mut doc, &mut fresh).is_empty());
}

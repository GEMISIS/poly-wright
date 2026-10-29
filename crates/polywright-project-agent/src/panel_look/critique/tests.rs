//! The look's critique, read strictly from its fields.

use serde_json::json;

use super::*;

/// The board panel: a header with New, a field grid and a table.
fn board() -> PanelSpec {
    panel_spec::yaml::parse_panel(
        "panel_id: board
title: Board
layout: { template: editor, main: main, side: side }
header:
  - controllers: [{ pack: ctl.create, kind: shot }]
components:
  - slot: main
    component: view.field_grid
    bind: { item: \"shot/opening\" }
  - slot: side
    component: view.table
    bind: { items: [shot] }
",
    )
    .unwrap()
}

/// A finding of `severity` about `component`, asking for `action`.
fn finding(severity: &str, component: &str, action: &str) -> Value {
    json!({
        "severity": severity,
        "component": component,
        "action": action,
        "problem": "It shows nothing.",
        "fix": "Bind it to every shot.",
    })
}

fn request() -> LookRequest {
    LookRequest {
        hash: "h".to_owned(),
        title: "Board".to_owned(),
        description: String::new(),
        brief: String::new(),
        round: 1,
        repairing: Vec::new(),
    }
}

#[test]
fn the_tool_closes_the_fields_to_the_panel_s_components_and_the_catalog_s_packs() {
    let catalog = Catalog::builtin();
    let spec = board();
    assert_eq!(components(&spec), ["header", "main", "side", WHOLE_PANEL]);
    let tool = tool(&spec, &catalog);
    assert_eq!(tool.name, SUBMIT_CRITIQUE);
    let item = &tool.parameters["properties"]["findings"]["items"];
    assert_eq!(
        item["properties"]["component"]["enum"],
        json!(components(&spec))
    );
    assert_eq!(item["properties"]["action"]["enum"], json!(Action::NAMES));
    let packs = item["properties"]["pack"]["enum"].as_array().unwrap();
    assert!(packs.contains(&json!("ctl.select")));
    assert_eq!(item["additionalProperties"], false);
    assert_eq!(
        tool.parameters["required"],
        json!(["ok", "findings", "summary"])
    );
    // Each action the schema names is one a finding reads.
    for name in Action::NAMES {
        let read: Action = serde_json::from_value(json!(name)).unwrap();
        assert_eq!(serde_json::to_value(read).unwrap(), json!(name));
    }
}

#[test]
fn only_a_critique_that_holds_to_its_fields_is_read() {
    let (spec, catalog) = (board(), Catalog::builtin());
    let good =
        json!({"ok": true, "findings": [finding("polish", "side", "reword")], "summary": "Fine."});
    let critique = read(&good, &spec, &catalog).unwrap();
    assert!(critique.ok);
    assert_eq!(critique.findings[0].severity, Severity::Polish);
    let refused = |arguments: Value| read(&arguments, &spec, &catalog).unwrap_err();
    // No `ok`, an unknown field, or a severity out of its enum.
    assert!(refused(json!({"findings": [], "summary": ""})).contains("ok"));
    assert!(
        refused(json!({"ok": true, "findings": [], "summary": "", "verdict": "good"}))
            .contains("verdict")
    );
    let mut loud = finding("severe", "main", "reword");
    assert!(
        refused(json!({"ok": false, "findings": [loud.clone()], "summary": ""})).contains("severe")
    );
    // An `ok` its findings contradict.
    loud["severity"] = json!("blocking");
    assert_eq!(
        refused(json!({"ok": true, "findings": [loud], "summary": ""})),
        "`ok` is true, but a finding is blocking"
    );
    assert_eq!(
        refused(json!({"ok": false, "findings": [], "summary": ""})),
        "`ok` is false, but no finding is blocking"
    );
    // A component the panel doesn't have, a pack missing, unknown or
    // misplaced, and a finding with no words.
    let mut ghost = finding("polish", "ghost", "reword");
    let said = refused(json!({"ok": true, "findings": [ghost.clone()], "summary": ""}));
    assert!(said.contains("findings[0].component \"ghost\" is none of the panel's: one of header, main, side, panel"), "{said}");
    ghost["component"] = json!("main");
    ghost["action"] = json!("add_pack");
    let said = refused(json!({"ok": true, "findings": [ghost.clone()], "summary": ""}));
    assert_eq!(said, "findings[0] adds a pack but names none in `pack`");
    ghost["pack"] = json!("ctl.nothing");
    let said = refused(json!({"ok": true, "findings": [ghost.clone()], "summary": ""}));
    assert_eq!(said, "findings[0].pack \"ctl.nothing\" is no pack");
    ghost["action"] = json!("reword");
    let said = refused(json!({"ok": true, "findings": [ghost.clone()], "summary": ""}));
    assert_eq!(said, "findings[0] names a `pack` but doesn't add one");
    let mut blank = finding("polish", "main", "reword");
    blank["fix"] = json!(" ");
    let said = refused(json!({"ok": true, "findings": [blank], "summary": ""}));
    assert_eq!(said, "findings[0] says no problem or no fix");
}

/// Live run 5's Level Maps panel, as its writer wrote it.
const LEVEL_MAPS: &str = r#"panel_id: level-maps
title: Level Maps
layout: { template: editor, bottom: [fields], main: [map], side: [levels] }
selections:
  level: { kind: level, default: first }
header:
  - component: view.agent_status
    bind: { item: agent/level-designer }
components:
  - slot: levels
    component: view.table
    bind: { items: [level] }
    controllers: [{ pack: ctl.select, into: level }]
  - slot: map
    component: view.tile_grid
    bind: { item: $level }
    props: { part: tilemap }
    controllers: [ctl.tile_paint, ctl.arrange, ctl.navigate]
  - slot: fields
    component: view.field_grid
    bind: { item: $level }
  - slot: ghost
    component: view.nothing
  - slot: bare
"#;

/// A blocking finding about `component`, asking for `action` with `pack`.
fn blocking(component: &str, action: Action, pack: Option<&str>) -> Finding {
    Finding {
        severity: Severity::Blocking,
        component: component.to_owned(),
        action,
        pack: pack.map(str::to_owned),
        problem: "It is wrong.".to_owned(),
        fix: "Change it.".to_owned(),
    }
}

#[test]
fn a_finding_the_catalog_can_t_do_never_sends_a_panel_back() {
    // Live run 5: each of the three was what the validator refuses or the
    // runtime decides, so the writer could do none of them; now each is
    // told by its fields, never by its words.
    let spec = panel_spec::yaml::parse_panel(LEVEL_MAPS).unwrap();
    let critique = Critique {
        ok: false,
        findings: vec![
            blocking("map", Action::BindFile, None),
            blocking("header", Action::SetProp, None),
            blocking("map", Action::AddPack, Some("ctl.arrange")),
            blocking("fields", Action::SetProp, None),
            Finding {
                severity: Severity::Polish,
                ..blocking("levels", Action::Reword, None)
            },
        ],
        summary: "The map never renders.".to_owned(),
    };
    let verdict = critique.verdict(&request(), &spec);
    assert_eq!(verdict.judged, Judged::Repair);
    let blocked: Vec<&str> = verdict
        .problems
        .iter()
        .map(|found| found.component.as_str())
        .collect();
    assert_eq!(blocked, ["fields"], "only what can be done blocks it");
    let why: Vec<Option<&str>> = verdict
        .polish
        .iter()
        .map(|found| found.not_doable.as_deref())
        .collect();
    assert!(
        why[0]
            .unwrap()
            .starts_with("`view.tile_grid` takes one_of(grid | record{}), never a file"),
        "{why:?}"
    );
    assert!(
        why[1]
            .unwrap()
            .contains("`view.agent_status` shows the agent's state")
    );
    assert_eq!(
        why[2],
        Some("`view.tile_grid` carries ctl.arrange already; what it shows is the renderer's")
    );
    assert_eq!(why[3], None, "polish as it was");
    assert!(verdict.polish[0].said().ends_with("(not doable as asked: `view.tile_grid` takes one_of(grid | record{}), never a file; a JSON part is read through its props)"));
    // What can be done stays blocking: another agent for its status, a
    // pack it doesn't carry, a file bound where one is taken, and a
    // component the catalog doesn't know, or none.
    let catalog = Catalog::builtin();
    for doable in [
        blocking("header", Action::BindItem, None),
        blocking("map", Action::AddPack, Some("ctl.select_region")),
        blocking("ghost", Action::BindFile, None),
        blocking("bare", Action::BindFile, None),
        blocking("panel", Action::Rearrange, None),
    ] {
        let found = doable.found();
        assert_eq!(undoable(&found, &spec, &catalog), None, "{found:?}");
    }
    let mut canvas = spec.clone();
    canvas.components[1].component = Some("view.image_canvas".to_owned());
    let picture = blocking("map", Action::BindFile, None).found();
    assert_eq!(undoable(&picture, &canvas, &catalog), None);
    // Nothing blocking left: the panel is good, its polish kept.
    let fine = Critique {
        ok: true,
        findings: vec![blocking("header", Action::SetProp, None)],
        summary: String::new(),
    };
    assert_eq!(fine.verdict(&request(), &spec).judged, Judged::Good);
}

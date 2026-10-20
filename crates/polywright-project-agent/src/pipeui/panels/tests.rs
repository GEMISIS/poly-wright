use pipeui_core::recipes;
use polywright_core::panel::{PanelError, PanelFile, PanelStorage};
use polywright_core::workspace::ViewSpec;
use polywright_testkit::TempProject;
use serde_json::json;

use super::*;

fn view(doc: Value, accepted: bool) -> ViewSpec {
    let id = doc["id"].as_str().unwrap().to_owned();
    let panel = PanelFile {
        title: format!("Title {id}"),
        description: format!("About {id}"),
        id,
        a2ui: doc,
    };
    ViewSpec::from_panel(panel, PanelStorage::Committed, accepted)
}

fn recipe(name: &str) -> Value {
    recipes::get(name).unwrap().document()
}

fn steps(synced: &Synced) -> Vec<String> {
    synced
        .steps
        .iter()
        .map(|step| match step {
            Step::Open(id, _, mode) => format!("open {id} {mode:?}"),
            Step::Reload(id, _) => format!("reload {id}"),
            Step::Close(id) => format!("close {id}"),
        })
        .collect()
}

struct Rig {
    _temp: TempProject,
    assets: PanelAssets,
    known: BTreeMap<String, Known>,
}

impl Rig {
    fn new() -> Self {
        let temp = TempProject::named("t");
        Self {
            assets: PanelAssets::new(temp.path()),
            _temp: temp,
            known: BTreeMap::new(),
        }
    }

    fn sync(&mut self, views: Vec<ViewSpec>, touched: &[&str]) -> Synced {
        let workspace = WorkspaceManifest { views };
        let touched = touched.iter().map(|id| (*id).to_owned()).collect();
        let ui = |panel: &str| (panel == "config-editor").then(|| json!({"tab": 1}));
        sync(&mut self.known, &workspace, &touched, &self.assets, &ui)
    }
}

#[test]
fn pipeui_panels_open_live_or_in_preview_and_the_rest_are_left_out() {
    let mut rig = Rig::new();
    let broken_doc = json!({"pipeui": 1, "id": "broken", "title": "B", "ui": {"kind": "nope"}});
    let old = ViewSpec::from_panel(
        PanelFile {
            id: "old".into(),
            title: "Old".into(),
            description: String::new(),
            a2ui: json!({"components": []}),
        },
        PanelStorage::Committed,
        true,
    );
    let unreadable = ViewSpec::broken(
        "gone",
        PanelStorage::Local,
        &PanelError::Format("bad".into()),
        true,
    );
    let synced = rig.sync(
        vec![
            view(recipe("config-editor"), true),
            view(recipe("json-table"), false),
            view(broken_doc, true),
            old,
            unreadable,
        ],
        &[],
    );
    assert_eq!(
        steps(&synced),
        ["open config-editor Live", "open items Preview"]
    );
    let ids: Vec<&str> = synced
        .panels
        .iter()
        .map(|panel| panel.id.as_str())
        .collect();
    assert_eq!(ids, ["config-editor", "items", "broken"]);
    let editor = &synced.panels[0];
    assert_eq!(editor.title, "Title config-editor");
    assert_eq!(editor.description, "About config-editor");
    assert!(editor.accepted && editor.compiled.is_some() && editor.report.is_ok());
    assert_eq!(editor.ui_state, Some(json!({"tab": 1})));
    assert_eq!(synced.panels[1].ui_state, None);
    let broken = &synced.panels[2];
    assert!(broken.compiled.is_none() && !broken.report.is_ok());
    assert_eq!(synced.declared.writes, ["config/settings.json"]);
    assert!(
        synced
            .declared
            .reads
            .contains(&"data/items.json".to_owned())
    );
    // Nothing changed: nothing to do.
    let again = rig.sync(
        vec![
            view(recipe("config-editor"), true),
            view(recipe("json-table"), false),
        ],
        &[],
    );
    assert!(again.steps.is_empty(), "{:?}", steps(&again));
}

#[test]
fn a_panel_reloads_closes_and_reopens_as_it_changes() {
    let mut rig = Rig::new();
    let editor = || view(recipe("config-editor"), true);
    let table = |accepted| view(recipe("json-table"), accepted);
    rig.sync(vec![editor(), table(false)], &[]);
    let touched = rig.sync(vec![editor(), table(false)], &["config-editor"]);
    assert_eq!(steps(&touched), ["reload config-editor"]);
    let mut edited = recipe("config-editor");
    edited["description"] = json!("Edited");
    let changed = rig.sync(vec![view(edited, true), table(false)], &[]);
    assert_eq!(steps(&changed), ["reload config-editor"]);
    let accepted = rig.sync(vec![editor(), table(true)], &[]);
    assert_eq!(
        steps(&accepted),
        ["reload config-editor", "close items", "open items Live"]
    );
    let mut broken = recipe("config-editor");
    broken["ui"] = json!({"kind": "nope"});
    let failing = rig.sync(vec![view(broken.clone(), true), table(true)], &[]);
    assert_eq!(steps(&failing), ["close config-editor"]);
    let still = rig.sync(vec![view(broken, true), table(true)], &[]);
    assert!(still.steps.is_empty());
    let fixed = rig.sync(vec![editor(), table(true)], &[]);
    assert_eq!(steps(&fixed), ["open config-editor Live"]);
    let removed = rig.sync(vec![table(true)], &[]);
    assert_eq!(steps(&removed), ["close config-editor"]);
    let mut broken = recipe("config-editor");
    broken["ui"] = json!({"kind": "nope"});
    rig.sync(vec![view(broken, true), table(true)], &[]);
    let gone = rig.sync(vec![table(true)], &[]);
    assert!(
        gone.steps.is_empty(),
        "a panel that never ran closes nothing"
    );
}

//! Web views and 3D models in the shell (contract §16.8): placeholders
//! without a host, where each view shows (or hides) for the host, the
//! network prompt, the 3D details, and the pages' requests.

use std::path::PathBuf;

use egui_kittest::kittest::Queryable;
use polywright_core::web_panel::WebCall;
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_core::{Command, Event};
use polywright_testkit::tracing_guard;
use polywright_webview::{PanelCall, PanelReply, PanelRequest};
use serde_json::{Value, json};

use super::{ROOT, Rig, Setup};
use crate::screens::project::web::{ASK_ABOUT_PART, STOPPED};
use crate::tests::fixtures::{conv, view};
use crate::views::Page;
use crate::views::generated::web::{ALLOW, ASK_PART, DONT_ALLOW, wants};

/// A panel with a document, a web view and a 3D model.
const PARTS: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["intro", "map", "robot"]},
  {"id": "intro", "component": "Text", "text": "Routes and parts"},
  {"id": "map", "component": "WebView", "src": ".polywright/panels/parts/index.html",
   "note": "No native map yet", "height": 200, "capabilities": {"files": ["data/routes.json"]}},
  {"id": "robot", "component": "Model3D", "file": "models/robot.glb", "height": 200,
   "details": {"arm": {"text": "The arm lifts", "file": "cad/arm.step", "panel": "tiles"}}}
]}"#;

/// A panel whose web view loads map tiles.
const TILES: &str = r#"{"components": [
  {"id": "root", "component": "WebView", "src": ".polywright/panels/tiles/index.html",
   "note": "No native map yet", "aspect": "16:9",
   "capabilities": {"network": ["https://tile.openstreetmap.org", "https://b.example"]}}
]}"#;

/// A panel whose web view's page is in another panel's folder.
const ASTRAY: &str = r#"{"components": [
  {"id": "root", "component": "WebView", "src": ".polywright/panels/parts/index.html",
   "note": "Lost"}
]}"#;

fn views() -> Vec<ViewSpec> {
    vec![
        view("parts", "Parts", PARTS, true),
        view("tiles", "Tiles", TILES, true),
        view("astray", "Astray", ASTRAY, true),
    ]
}

/// A loaded rig, with or without a web host, whose workspace holds the
/// test panels, on the Parts panel.
fn rig(web: bool) -> Rig {
    let mut rig = Setup {
        web,
        ..Setup::default()
    }
    .build()
    .loaded();
    rig.emit(Event::Workspace(WorkspaceManifest { views: views() }));
    rig.harness.run();
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.show("Parts");
    rig.commands();
    rig
}

/// The keys of the views the host was last told about, and whether each
/// shows.
fn surfaces(rig: &Rig) -> Vec<(String, bool)> {
    rig.web
        .last()
        .surfaces
        .into_iter()
        .map(|surface| {
            let shown = matches!(surface.placement, polywright_webview::Placement::Show(_));
            (surface.page.key, shown)
        })
        .collect()
}

/// Hand the shell `call` from the view `key` of `panel`, and draw.
fn ask(rig: &mut Rig, key: &str, panel: &str, folder: Option<&str>, id: u64, call: PanelCall) {
    rig.web.push_request(PanelRequest {
        key: key.to_owned(),
        panel: panel.to_owned(),
        folder: folder.map(str::to_owned),
        id,
        call,
    });
    rig.harness.step();
    rig.harness.step();
}

fn reply(key: &str, id: u64, result: Result<Value, String>) -> PanelReply {
    PanelReply {
        key: key.to_owned(),
        id,
        result,
    }
}

#[test]
fn without_a_host_web_views_and_models_are_placeholders() {
    let _trace = tracing_guard();
    let mut rig = rig(false);
    assert!(rig.has_label("Routes and parts"));
    assert!(rig.has_label("Web view: No native map yet"));
    assert!(rig.has_label("3D model: models/robot.glb"));
    assert!(rig.has_label(crate::screens::project::panel::WEB_PANEL));
    rig.click("Why this is a web panel");
    assert!(rig.has_label("No native map yet"));
    assert!(rig.web.all_frames().is_empty());
}

#[test]
fn the_host_is_told_where_each_view_shows() {
    let _trace = tracing_guard();
    let mut rig = rig(true);
    assert_eq!(
        surfaces(&rig),
        [
            ("parts:map".to_owned(), true),
            ("parts:robot".to_owned(), true)
        ]
    );
    let frame = rig.web.last();
    let map = &frame.surfaces[0];
    let polywright_webview::Placement::Show(bounds) = map.placement else {
        unreachable!("shown")
    };
    assert_eq!(
        bounds.height, 198,
        "200 points at one pixel per point, inside the frame's hairline"
    );
    assert_eq!(map.page.files, ["data/routes.json"]);
    assert_eq!(map.page.root, PathBuf::from(ROOT));
    assert!(
        frame
            .theme
            .vars
            .iter()
            .any(|(name, _)| name == "--pw-accent")
    );
    assert!(!frame.pressed_outside);

    // An overlay over one hides it; closing it shows it again.
    rig.click("Why this is a web panel");
    assert_eq!(
        surfaces(&rig),
        [
            ("parts:map".to_owned(), false),
            ("parts:robot".to_owned(), true)
        ]
    );
    rig.harness.key_press(eframe::egui::Key::Escape);
    rig.harness.run();
    assert!(surfaces(&rig).iter().all(|(_, shown)| *shown));

    // Another page hides them but keeps them alive.
    rig.show("History");
    assert_eq!(
        surfaces(&rig),
        [
            ("parts:map".to_owned(), false),
            ("parts:robot".to_owned(), false)
        ]
    );
    rig.harness.state_mut().close_project();
    rig.harness.run();
    assert!(rig.web.last().surfaces.is_empty(), "no project, no views");
}

#[test]
fn a_press_outside_the_views_takes_the_keyboard_back() {
    let _trace = tracing_guard();
    let mut rig = rig(true);
    rig.web.focus(Some("parts:map"));
    rig.harness.get_by_label("Routes and parts").click();
    rig.harness.step();
    let pressed = rig
        .web
        .all_frames()
        .iter()
        .any(|frame| frame.pressed_outside);
    assert!(pressed);
    rig.harness
        .get_by_label("Web view: No native map yet")
        .click();
    rig.harness.step();
    assert!(
        !rig.web.last().pressed_outside,
        "a press in a view is its own"
    );
}

#[test]
fn a_panels_notes_are_its_web_views_wherever_they_are() {
    use polywright_a2ui::{Node, ViewSize, WebCapabilities};
    let web = |note: &str| Node::WebView {
        id: note.to_owned(),
        src: String::new(),
        note: note.to_owned(),
        capabilities: WebCapabilities::default(),
        size: ViewSize::Height(200),
    };
    let tree = Node::Column(vec![
        Node::Row(vec![web("row")]),
        Node::List(vec![Node::Divider]),
        Node::Card(Box::new(web("card"))),
        Node::Tabs {
            id: "t".to_owned(),
            tabs: vec![("A".to_owned(), web("tab"))],
        },
    ]);
    assert_eq!(
        crate::views::generated::web::notes(&tree),
        ["row", "card", "tab"]
    );
}

#[test]
fn a_view_that_cannot_start_says_so() {
    let _trace = tracing_guard();
    let mut rig = rig(true);
    rig.web.fail(&["parts:map", "parts:robot"], "no webview");
    rig.harness.step();
    rig.harness.step();
    let failed = crate::web::state(&rig.harness.ctx, |web| web.failed.get("parts:map").cloned());
    assert_eq!(failed.as_deref(), Some("no webview"));
    assert_eq!(
        surfaces(&rig),
        [
            ("parts:map".to_owned(), false),
            ("parts:robot".to_owned(), false)
        ],
        "its frame says why, and it is not tried again"
    );
}

#[test]
fn network_origins_are_asked_about_before_the_view_loads() {
    let _trace = tracing_guard();
    let mut rig = rig(true);
    rig.show("Tiles");
    assert!(rig.has_label(&wants("https://tile.openstreetmap.org")));
    assert!(
        rig.web
            .last()
            .surfaces
            .iter()
            .all(|surface| surface.page.panel != "tiles")
    );
    rig.click(ALLOW);
    assert!(rig.has_label(&wants("https://b.example")));
    rig.click(DONT_ALLOW);
    let frame = rig.web.last();
    let tiles = frame
        .surfaces
        .iter()
        .find(|surface| surface.page.key == "tiles:root")
        .expect("the tiles view");
    assert_eq!(tiles.page.network, ["https://tile.openstreetmap.org"]);
    let decided = rig.app().prefs.projects[ROOT].web_origins["tiles"].clone();
    assert_eq!(decided.get("https://tile.openstreetmap.org"), Some(&true));
    assert_eq!(decided.get("https://b.example"), Some(&false));
}

#[test]
fn a_page_in_another_panels_folder_does_not_load() {
    let _trace = tracing_guard();
    let mut rig = rig(true);
    rig.show("Astray");
    assert!(rig.has_label("Web view: Lost"));
    assert!(
        rig.web
            .last()
            .surfaces
            .iter()
            .all(|surface| surface.page.panel != "astray")
    );
}

#[test]
fn reads_and_data_go_to_the_service_and_its_replies_come_back() {
    let _trace = tracing_guard();
    let mut rig = rig(true);
    let folder = Some(".polywright/panels/parts");
    ask(
        &mut rig,
        "parts:map",
        "parts",
        folder,
        1,
        PanelCall::ReadFile("data/routes.json".into()),
    );
    ask(&mut rig, "parts:map", "parts", folder, 2, PanelCall::Data);
    ask(
        &mut rig,
        "parts:map",
        "parts",
        folder,
        3,
        PanelCall::SetData(json!({"z": 4})),
    );
    let command = |request, call| Command::WebPanel {
        view: "parts".to_owned(),
        instance: "parts:map".to_owned(),
        folder: folder.map(str::to_owned),
        request,
        call,
    };
    assert_eq!(
        rig.commands(),
        [
            command(1, WebCall::ReadFile("data/routes.json".into())),
            command(2, WebCall::Data),
            command(3, WebCall::SetData(json!({"z": 4}))),
        ]
    );
    rig.emit(Event::WebPanelReply {
        instance: "parts:map".to_owned(),
        request: 1,
        result: Ok(json!("[]")),
    });
    rig.harness.run();
    assert_eq!(
        rig.web.take_replies(),
        [reply("parts:map", 1, Ok(json!("[]")))]
    );
}

#[test]
fn questions_opens_and_selections_are_carried_out_at_once() {
    let _trace = tracing_guard();
    let mut rig = rig(true);
    ask(
        &mut rig,
        "parts:map",
        "parts",
        None,
        1,
        PanelCall::Ask("What is this route?".into()),
    );
    assert!(rig.project_screen().ui_state.drawer_open);
    assert_eq!(
        rig.commands(),
        [Command::SendMessage {
            conversation: conv(),
            text: "What is this route?".to_owned(),
            panel: Some("parts".to_owned()),
        }]
    );
    ask(
        &mut rig,
        "parts:map",
        "parts",
        None,
        2,
        PanelCall::OpenFile("cad/arm.step".into()),
    );
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::File("cad/arm.step".to_owned()),
        "the file opens in the editor"
    );
    rig.show("Parts");
    ask(
        &mut rig,
        "parts:map",
        "parts",
        None,
        3,
        PanelCall::OpenPanel("nope".into()),
    );
    ask(
        &mut rig,
        "parts:robot",
        "parts",
        None,
        4,
        PanelCall::Select(Some("arm".into())),
    );
    assert!(rig.has_label("The arm lifts"));
    ask(
        &mut rig,
        "parts:robot",
        "parts",
        None,
        5,
        PanelCall::Select(None),
    );
    assert!(!rig.has_label("The arm lifts"));
    ask(
        &mut rig,
        "parts:map",
        "parts",
        None,
        6,
        PanelCall::OpenPanel("tiles".into()),
    );
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::Panel("tiles".to_owned())
    );
    let done = Ok(Value::Null);
    assert_eq!(
        rig.web.take_replies(),
        [
            reply("parts:map", 1, done.clone()),
            reply("parts:map", 2, done.clone()),
            reply(
                "parts:map",
                3,
                Err("This project has no panel \"nope\"".to_owned())
            ),
            reply("parts:robot", 4, done.clone()),
            reply("parts:robot", 5, done.clone()),
            reply("parts:map", 6, done),
        ]
    );
}

#[test]
fn a_question_before_a_conversation_waits_for_one() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        web: true,
        ..Setup::default()
    }
    .build();
    rig.harness.run();
    ask(
        &mut rig,
        "parts:map",
        "parts",
        None,
        1,
        PanelCall::Ask("Why?".into()),
    );
    let unsent = &rig.project_screen().ui_state.unsent;
    assert_eq!(unsent.len(), 1);
    assert_eq!(unsent[0].panel.as_deref(), Some("parts"));
}

#[test]
fn a_parts_details_ask_open_and_clear() {
    let _trace = tracing_guard();
    let mut rig = rig(true);
    ask(
        &mut rig,
        "parts:robot",
        "parts",
        None,
        1,
        PanelCall::Select(Some("arm".into())),
    );
    rig.reveal_and_click(ASK_PART);
    assert_eq!(
        rig.commands(),
        [Command::ViewAction {
            view: "parts".to_owned(),
            action: ASK_ABOUT_PART.to_owned(),
            context: json!({"model": "models/robot.glb", "part": "arm", "detail": "The arm lifts"}),
        }]
    );
    assert!(rig.project_screen().ui_state.drawer_open);
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.reveal_and_click("Open file");
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::File("cad/arm.step".to_owned())
    );
    rig.show("Parts");
    rig.reveal_and_click("Clear the selection");
    assert!(!rig.has_label("The arm lifts"));
    ask(
        &mut rig,
        "parts:robot",
        "parts",
        None,
        2,
        PanelCall::Select(Some("arm".into())),
    );
    rig.reveal_and_click("Open panel");
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::Panel("tiles".to_owned())
    );
    ask(
        &mut rig,
        "parts:robot",
        "parts",
        None,
        3,
        PanelCall::Select(Some("wheel".into())),
    );
    rig.show("Parts");
    assert!(
        rig.has_label("wheel"),
        "a part with no details still names itself"
    );
}

#[test]
fn requests_with_no_service_or_no_project_are_refused() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        web: true,
        worker_alive: false,
        ..Setup::default()
    }
    .build();
    rig.harness.run();
    let folder = Some(".polywright/panels/parts");
    ask(&mut rig, "parts:map", "parts", folder, 1, PanelCall::Data);
    assert_eq!(
        rig.web.take_replies(),
        [reply("parts:map", 1, Err(STOPPED.to_owned()))]
    );
    rig.harness.state_mut().close_project();
    ask(&mut rig, "parts:map", "parts", folder, 2, PanelCall::Data);
    assert_eq!(
        rig.web.take_replies(),
        [reply(
            "parts:map",
            2,
            Err(crate::web::NO_PROJECT.to_owned())
        )]
    );
}

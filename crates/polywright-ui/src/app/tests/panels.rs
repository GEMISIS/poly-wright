//! Panels in the project window, against a fake worker: a listed panel's
//! bindings are asked for and its slices drawn; selections pick the detail;
//! problems, approvals, runs and refusals show above it with their
//! controls; pictures are asked for and uploaded; the Spec drawer says what
//! the panel is made of; and nothing reaches the worker that the user did
//! not do.

use polywright_core::clock::Timestamp;
use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::PanelError;
use panel_spec::slice::{ModelSlice, PartStatus, SliceItem, SlicePart};
use polywright_core::worker::{
    ConflictCard, DecodedImage, HostedPanel, KindView, ModelSnapshot, PanelCommand, PanelEvent,
    RecordBadge, RunAsk, RunVerdict, SettleOption,
};
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{Command, Event};
use polywright_testkit::tracing_guard;
use serde_json::{Value, json};

use super::{Rig, Setup};
use crate::screens::project::panels::{
    ALWAYS_ALLOW, ASK_FIX, BROKEN, CANCEL_PROMPT, DENY, EDIT_PROMPT, PROBLEMS, PROMPT,
    PROMPT_FIELD, RUN_ONCE, SAVE_PROMPT, SPEC, STALE_BADGE, STOP,
};
use crate::tests::fixtures::view;

/// The Brand Assets panel: a table that selects, a gallery of pictures and
/// the selected asset's fields.
const BRAND: &str = "\
panel_id: brand
title: Brand Assets
layout:
  split:
    direction: horizontal
    a: assets
    b: { split: { direction: vertical, a: pictures, b: details } }
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: pictures
    component: view.gallery
    bind: { items: [brand_asset] }
    props: { asset: content }
  - slot: details
    component: view.field_grid
    bind: { item: $asset }
    controllers: [ctl.field_edit]
";

/// The panel as the worker lists it, with `errors`.
fn hosted(errors: Vec<PanelError>) -> HostedPanel {
    let spec = panel_spec::parse_panel(BRAND).unwrap();
    HostedPanel {
        id: "brand".to_owned(),
        title: "Brand Assets".to_owned(),
        spec: Some(Arc::new(spec)),
        errors,
        saved: None,
        can_update: false,
    }
}

/// A brand asset titled `title`, with a picture.
fn asset(id: &str, title: &str) -> SliceItem {
    let mut item = SliceItem::new("brand_asset", id);
    item.fields.insert("title".to_owned(), json!(title));
    item.parts.push(SlicePart {
        sha256: Some(format!("sha-{id}")),
        status: PartStatus::Made,
        ..SlicePart::made("content", &format!("art/{id}.png"), "image/png")
    });
    item
}

/// A loaded rig showing `panel`, the workspace listing it.
fn rig_with(panel: HostedPanel) -> Rig {
    rig_in(false, panel, BRAND)
}

/// A loaded rig, with a web host when `web`, showing `panel` made from
/// `yaml`.
fn rig_in(web: bool, panel: HostedPanel, yaml: &str) -> Rig {
    rig_sized(eframe::egui::vec2(1280.0, 1400.0), web, panel, yaml)
}

/// A loaded rig in a window `size` big, otherwise as [`rig_in`].
fn rig_sized(size: egui::Vec2, web: bool, panel: HostedPanel, yaml: &str) -> Rig {
    let mut rig = Setup {
        size,
        web,
        ..Setup::default()
    }
    .build()
    .loaded();
    let doc = serde_json::to_string(&panel_spec::from_yaml::<Value>(yaml).unwrap()).unwrap();
    rig.emit(Event::Workspace(WorkspaceManifest {
        views: vec![view("brand", "Brand Assets", &doc, true)],
    }));
    let mut snapshot = ModelSnapshot::default();
    let policy = panel_spec::EditPolicy::Authored;
    let schema = json!({"type": "object", "properties": {"title": {"type": "string"}}});
    snapshot.kinds.insert(
        "brand_asset".to_owned(),
        KindView {
            schema: Some(schema),
            policy,
            extends: None,
        },
    );
    rig.emit(Event::Panel(PanelEvent::Model(Arc::new(snapshot))));
    rig.emit(Event::Panel(PanelEvent::Listed(vec![panel])));
    settle(&mut rig);
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.harness
        .query_all_by_label("Brand Assets")
        .find(|node| node.accesskit_node().role() == egui::accesskit::Role::Tab)
        .expect("the nav row")
        .click();
    settle(&mut rig);
    rig
}

/// Draw a few frames: a pending slice spins, so the shell never settles
/// on its own.
fn settle(rig: &mut Rig) {
    for _ in 0..4 {
        rig.harness.step();
    }
}

/// The panel commands sent since the last call.
fn panel_commands(rig: &Rig) -> Vec<PanelCommand> {
    rig.commands()
        .into_iter()
        .filter_map(|command| match command {
            Command::Panel(command) => Some(command),
            _ => None,
        })
        .collect()
}

/// Answer every Resolve among `commands` with `slice_for` its binding's
/// text, returning how many were answered.
fn answer(
    rig: &mut Rig,
    commands: &[PanelCommand],
    slice_for: &dyn Fn(&str) -> ModelSlice,
) -> usize {
    let mut answered = 0;
    for command in commands {
        if let PanelCommand::Resolve { panel, requests } = command {
            let slices = requests
                .iter()
                .map(|request| {
                    let bound = request.binding.to_value().to_string();
                    (request.key.clone(), slice_for(&bound))
                })
                .collect();
            answered += requests.len();
            rig.emit(Event::Panel(PanelEvent::Slices {
                panel: panel.clone(),
                slices,
                generation: 0,
            }));
        }
    }
    settle(rig);
    answered
}

/// The slices of the Brand Assets panel's bindings.
fn brand_slices(bound: &str) -> ModelSlice {
    match bound.contains("$asset") {
        true => ModelSlice::Item {
            item: asset("shore", "Honolulu shoreline"),
        },
        false => ModelSlice::Collection {
            items: vec![asset("shore", "Honolulu shoreline"), asset("logo", "Logo")],
        },
    }
}

#[test]
fn a_panel_asks_for_its_slices_draws_them_and_follows_its_selection() {
    let _trace = tracing_guard();
    let mut rig = rig_with(hosted(Vec::new()));
    let first = panel_commands(&rig);
    let asked = answer(&mut rig, &first, &brand_slices);
    assert!(asked >= 1, "{first:?}");
    // The first asset is selected by default, so its details are asked for
    // next; the selection is saved, debounced by the worker.
    let next = panel_commands(&rig);
    answer(&mut rig, &next, &brand_slices);
    assert!(rig.has_label_containing("Honolulu shoreline"));
    assert!(rig.has_label_containing("Logo"));
    let later = panel_commands(&rig);
    let all: Vec<&PanelCommand> = next.iter().chain(&later).collect();
    assert!(
        all.iter()
            .any(|command| matches!(command, PanelCommand::SaveViewState { panel, .. } if panel == "brand")),
        "{all:?}"
    );
    // The gallery asked for its pictures, each once.
    let pictures: Vec<&PanelCommand> = first
        .iter()
        .chain(&next)
        .chain(&later)
        .filter(|command| matches!(command, PanelCommand::LoadPicture { .. }))
        .collect();
    assert!(!pictures.is_empty(), "{all:?}");
    // A picture that arrives is uploaded; a broken one is a placeholder.
    for (item, picture) in [
        (
            "brand_asset/shore",
            Ok(DecodedImage {
                width: 2,
                height: 1,
                rgba: Arc::from(vec![255u8; 8]),
            }),
        ),
        ("brand_asset/logo", Err("not a picture".to_owned())),
        ("brand_asset/other", Err("never asked".to_owned())),
    ] {
        rig.emit(Event::Panel(PanelEvent::Picture {
            panel: "brand".to_owned(),
            item: item.to_owned(),
            slot: "content".to_owned(),
            picture,
            sha256: None,
        }));
    }
    settle(&mut rig);
    // A picture whose fingerprint changed is asked for again.
    let mut changed = asset("shore", "Honolulu shoreline");
    changed.parts[0].sha256 = Some("sha-new".to_owned());
    let key: String = match &first[0] {
        PanelCommand::Resolve { requests, .. } => requests[0].key.clone(),
        other => panic!("{other:?}"),
    };
    rig.emit(Event::Panel(PanelEvent::Slices {
        panel: "brand".to_owned(),
        slices: vec![(
            key.clone(),
            ModelSlice::Collection {
                items: vec![changed],
            },
        )],
        generation: 0,
    }));
    settle(&mut rig);
    let again = panel_commands(&rig);
    assert!(
        again.iter().any(|command| matches!(command, PanelCommand::LoadPicture { item, .. } if item == "brand_asset/shore")),
        "{again:?}"
    );
    // A creation is handed to the view, and slices for another panel are
    // passed over.
    rig.emit(Event::Panel(PanelEvent::Created {
        panel: "brand".to_owned(),
        kind: "brand_asset".to_owned(),
        key: "brand_asset/new".to_owned(),
    }));
    rig.emit(Event::Panel(PanelEvent::Slices {
        panel: "other".to_owned(),
        slices: Vec::new(),
        generation: 0,
    }));
    settle(&mut rig);
    panel_commands(&rig);
    // A slice the worker stops keeping live is dropped and asked again;
    // a key not here changes nothing.
    for keys in [vec!["nothing".to_owned()], vec![key.clone()]] {
        rig.emit(Event::Panel(PanelEvent::Untracked {
            panel: "brand".to_owned(),
            keys,
        }));
    }
    settle(&mut rig);
    let asked = panel_commands(&rig);
    assert!(
        asked.iter().any(|command| matches!(
            command,
            PanelCommand::Resolve { requests, .. } if requests.iter().any(|request| request.key == key)
        )),
        "{asked:?}"
    );
}

#[test]
fn problems_show_above_the_panel_and_ask_to_fix_sends_them() {
    let _trace = tracing_guard();
    let error = PanelError::new(panel_spec::ErrorCode::UnknownPack, "no pack ctl.paint")
        .suggest(["ctl.tile_paint"]);
    let mut rig = rig_with(hosted(vec![error.clone()]));
    assert!(rig.has_label(PROBLEMS));
    assert!(rig.has_label("no pack ctl.paint"));
    panel_commands(&rig);
    rig.click(ASK_FIX);
    let sent = panel_commands(&rig);
    assert!(
        sent.iter().any(|command| matches!(command, PanelCommand::AskFix { errors, .. } if errors.as_slice() == std::slice::from_ref(&error))),
        "{sent:?}"
    );
    // The Spec drawer lists the components and the problems, with its own
    // Ask to fix.
    let mut rig = rig_with(hosted(vec![error.clone()]));
    panel_commands(&rig);
    rig.reveal_and_click(SPEC);
    assert!(rig.has_label_containing("assets · view.table"));
    assert!(rig.has_label_containing("view only"));
    rig.reveal_and_click(&format!("{ASK_FIX} (Spec)"));
    assert!(
        panel_commands(&rig)
            .iter()
            .any(|command| matches!(command, PanelCommand::AskFix { .. }))
    );
}

#[test]
fn a_panel_that_can_be_updated_says_so_and_is_updated_on_one_click() {
    use crate::screens::project::panels::{CAN_UPDATE, UPDATE};
    let _trace = tracing_guard();
    // A panel as this build makes it says nothing.
    let rig = rig_with(hosted(Vec::new()));
    assert!(!rig.has_label(CAN_UPDATE));
    assert!(!rig.has_label(UPDATE));
    // One an older build made says it can be updated, and showing it
    // asks the worker for nothing of the kind: only a click does.
    let older = HostedPanel {
        can_update: true,
        ..hosted(Vec::new())
    };
    let mut rig = rig_with(older.clone());
    assert!(rig.has_label(CAN_UPDATE));
    let asked = |commands: &[PanelCommand]| {
        commands
            .iter()
            .filter(
                |command| matches!(command, PanelCommand::Recompile { panel } if panel == "brand"),
            )
            .count()
    };
    assert_eq!(asked(&panel_commands(&rig)), 0);
    rig.click(UPDATE);
    assert_eq!(asked(&panel_commands(&rig)), 1);
    // Asked, the button is busy until the worker answers: a second click
    // asks nothing more.
    settle(&mut rig);
    let button = rig.harness.get_by_label(UPDATE);
    assert!(button.accesskit_node().is_disabled());
    // Listed again as this build makes it, the notice is gone.
    rig.emit(Event::Panel(PanelEvent::Listed(vec![hosted(Vec::new())])));
    settle(&mut rig);
    assert!(!rig.has_label(CAN_UPDATE));
    // Refused, it is offered again, under why.
    let mut rig = rig_with(older);
    rig.click(UPDATE);
    settle(&mut rig);
    rig.emit(Event::Panel(PanelEvent::Refused {
        panel: "brand".to_owned(),
        errors: vec![PanelError::new(
            panel_spec::ErrorCode::OutOfScope,
            "The panel \"brand\" was left as it was: no kind `asset`",
        )],
    }));
    settle(&mut rig);
    assert!(rig.has_label_containing("was left as it was"));
    let button = rig.harness.get_by_label(UPDATE);
    assert!(!button.accesskit_node().is_disabled());
}

#[test]
fn the_spec_drawer_opens_in_view_under_a_panel_with_problems() {
    let _trace = tracing_guard();
    let error = PanelError::new(panel_spec::ErrorCode::UnknownPack, "no pack ctl.paint");
    let errors = vec![error.clone(), error.clone(), error];
    let height = 800.0;
    let mut rig = rig_sized(egui::vec2(1100.0, height), false, hosted(errors), BRAND);
    // Closed, its toggle shows under the panel without scrolling.
    let toggle = rig.harness.get_by_label(SPEC).rect();
    assert!(toggle.bottom() < height, "{toggle:?}");
    rig.click(SPEC);
    for _ in 0..40 {
        rig.harness.step();
    }
    // Open, it is brought into view: its first entry and its Ask to fix.
    let entry = rig
        .harness
        .query_all_by_label_contains("assets · view.table")
        .next()
        .expect("the drawer's first entry")
        .rect();
    assert!(entry.top() > 0.0 && entry.bottom() < height, "{entry:?}");
    // Closed again, it keeps to its line.
    rig.click(SPEC);
    settle(&mut rig);
}

#[test]
fn the_view_leaves_the_spec_drawer_its_height_and_keeps_its_least() {
    use crate::screens::project::panels::{VIEW_LEAST, view_height};
    let roomy = view_height(800.0, 24.0);
    assert!(roomy > 700.0 && roomy < 800.0 - 24.0, "{roomy}");
    assert_eq!(view_height(200.0, 180.0), VIEW_LEAST);
}

#[test]
fn a_panel_that_does_not_parse_says_so_and_can_be_fixed() {
    let _trace = tracing_guard();
    let error = PanelError::new(panel_spec::ErrorCode::ParseError, "bad YAML at line 2");
    let broken = HostedPanel {
        spec: None,
        ..hosted(vec![error])
    };
    let mut rig = rig_with(broken);
    assert!(rig.has_label(BROKEN));
    rig.click(SPEC);
    assert!(rig.label_count(BROKEN) >= 2);
}

/// A run waiting on the panel.
fn ask(run: u64, can_remember: bool) -> RunAsk {
    RunAsk {
        run,
        command: "command/tests".to_owned(),
        title: "Tests".to_owned(),
        argv: vec!["cargo".to_owned(), "test".to_owned()],
        before: Vec::new(),
        cwd: None,
        env: Default::default(),
        timeout_s: None,
        scripts: Vec::new(),
        category: "check".to_owned(),
        can_remember,
        asked_in: None,
        panel_title: "Brand Assets".to_owned(),
    }
}

#[test]
fn an_open_conflict_is_badged_with_its_choices_and_a_bad_record_is_kept() {
    let _trace = tracing_guard();
    let mut rig = rig_with(hosted(Vec::new()));
    let card = ConflictCard {
        id: "stale:brand_asset/shore#picture".to_owned(),
        item: "brand_asset/shore".to_owned(),
        title: "Shore's picture changed outside".to_owned(),
        why: "its layers change pixels the new version changed too".to_owned(),
        options: vec![SettleOption {
            choice: "rebase".to_owned(),
            label: "Move my edits onto the new version".to_owned(),
            loses: "They may not line up.".to_owned(),
        }],
    };
    let snapshot = ModelSnapshot {
        conflicts: vec![card],
        problems: vec![
            RecordBadge {
                path: ".polywright/items/brand_asset/dune.yaml".to_owned(),
                item: Some("brand_asset/dune".to_owned()),
                message: "it doesn't fit its kind".to_owned(),
            },
            RecordBadge {
                path: ".polywright/items/brand_asset/x.yaml".to_owned(),
                item: None,
                message: "unreadable".to_owned(),
            },
        ],
        ..ModelSnapshot::default()
    };
    rig.emit(Event::Panel(PanelEvent::Model(Arc::new(snapshot))));
    settle(&mut rig);
    panel_commands(&rig);
    assert!(rig.label_count(STALE_BADGE) > 0);
    assert!(rig.label_count("brand_asset/dune: it doesn't fit its kind") > 0);
    assert!(rig.label_count(".polywright/items/brand_asset/x.yaml: unreadable") > 0);
    assert!(
        panel_commands(&rig).is_empty(),
        "nothing is settled unasked"
    );
    rig.click("Move my edits onto the new version brand_asset/shore");
    let sent = panel_commands(&rig);
    assert!(sent.contains(&PanelCommand::Settle {
        conflict: "stale:brand_asset/shore#picture".to_owned(),
        choice: "rebase".to_owned(),
    }));
}

#[test]
fn approvals_runs_and_refusals_have_their_controls() {
    let _trace = tracing_guard();
    let mut rig = rig_with(hosted(Vec::new()));
    let panel = || "brand".to_owned();
    for run in [1, 2] {
        let mut ask = ask(run, run == 1);
        if run == 1 {
            // Where and how it runs shows on its card; variables by name.
            ask.cwd = Some("tools".to_owned());
            ask.env = [("MODE", "fast"), ("API_URL", "http://x")]
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .into();
            ask.timeout_s = Some(30);
            ask.scripts = vec!["scripts/build.sh".to_owned()];
            // What runs before it is approved with it, so it shows.
            ask.before = vec![vec!["cargo".to_owned(), "fetch".to_owned()]];
        }
        rig.emit(Event::Panel(PanelEvent::Approval {
            panel: panel(),
            ask,
        }));
    }
    settle(&mut rig);
    assert!(rig.has_label(
        "first runs cargo fetch · in tools · sets API_URL, MODE · stops after 30s · runs \
             scripts/build.sh"
    ));
    assert!(!rig.has_label_containing("http://x"), "no values");
    panel_commands(&rig);
    rig.click(&format!("{ALWAYS_ALLOW} Tests"));
    let sent = panel_commands(&rig);
    assert!(sent.contains(&PanelCommand::Approve {
        panel: panel(),
        run: 1,
        verdict: RunVerdict::Always,
    }));
    rig.emit(Event::Panel(PanelEvent::ApprovalClosed {
        panel: panel(),
        run: 1,
    }));
    settle(&mut rig);
    // A one-way command offers no Always allow.
    assert_eq!(rig.label_count(&format!("{ALWAYS_ALLOW} Tests")), 0);
    rig.click(&format!("{RUN_ONCE} Tests"));
    rig.emit(Event::Panel(PanelEvent::ApprovalClosed {
        panel: panel(),
        run: 2,
    }));
    rig.emit(Event::Panel(PanelEvent::Approval {
        panel: panel(),
        ask: ask(3, true),
    }));
    settle(&mut rig);
    rig.click(&format!("{DENY} Tests"));
    let sent = panel_commands(&rig);
    assert!(sent.iter().any(|command| matches!(
        command,
        PanelCommand::Approve {
            run: 2,
            verdict: RunVerdict::Once,
            ..
        }
    )));
    assert!(sent.iter().any(|command| matches!(
        command,
        PanelCommand::Approve {
            run: 3,
            verdict: RunVerdict::Deny,
            ..
        }
    )));
    // A run going can be stopped; when it ends, the stop goes.
    rig.emit(Event::Panel(PanelEvent::Running {
        panel: panel(),
        run: 4,
        title: "Tests".to_owned(),
        going: true,
    }));
    settle(&mut rig);
    rig.click(&format!("{STOP} Tests"));
    assert!(panel_commands(&rig).contains(&PanelCommand::Cancel {
        panel: panel(),
        run: 4
    }));
    rig.emit(Event::Panel(PanelEvent::Running {
        panel: panel(),
        run: 4,
        title: "Tests".to_owned(),
        going: false,
    }));
    // A refusal shows its message, and goes when dismissed.
    rig.emit(Event::Panel(PanelEvent::Refused {
        panel: panel(),
        errors: vec![PanelError::new(
            panel_spec::ErrorCode::MutationNotPermitted,
            "That asset is locked.",
        )],
    }));
    settle(&mut rig);
    assert!(rig.has_label("That asset is locked."));
    assert_eq!(rig.label_count(&format!("{STOP} Tests")), 0);
    rig.click("Dismiss");
    assert!(!rig.has_label("That asset is locked."));
    // A button's work that just ended is drawn until it is ready again.
    rig.emit(Event::Panel(PanelEvent::Actions {
        panel: panel(),
        actions: vec![panel_spec::Action {
            key: panel_spec::ActionKey::command("command/tests"),
            state: panel_spec::ActionState::Done,
            title: "Tests".to_owned(),
            since_ms: 1,
            said: String::new(),
            output: String::new(),
            step: None,
        }],
    }));
    settle(&mut rig);
    assert_eq!(rig.project_screen().model.panels.actions[&panel()].len(), 1);
}

/// A panel that is one web view of a project page.
const SITE: &str = "\
panel_id: brand
title: Brand Assets
layout: { split: { direction: vertical, a: main, b: clip } }
components:
  - slot: main
    component: view.web
    props: { entry: site/index.html }
  - slot: clip
    component: view.video
    bind: { items: [brand_asset] }
";

#[test]
fn a_web_view_shows_its_page_through_the_web_host_or_says_it_cannot() {
    let _trace = tracing_guard();
    let spec = panel_spec::parse_panel(SITE).unwrap();
    let panel = HostedPanel {
        spec: Some(Arc::new(spec)),
        ..hosted(Vec::new())
    };
    let mut rig = rig_in(true, panel.clone(), SITE);
    // The video shows its file through a surface this build has no player
    // for.
    let mut clip = asset("clip", "Clip");
    clip.parts[0] = SlicePart {
        sha256: Some("sha-clip".to_owned()),
        status: PartStatus::Made,
        ..SlicePart::made("content", "clip.mp4", "video/mp4")
    };
    let asked = panel_commands(&rig);
    answer(&mut rig, &asked, &|_| ModelSlice::Asset {
        item: clip.clone(),
        slot: "content".to_owned(),
    });
    let frames = rig.web.frames();
    let shown = frames
        .iter()
        .flat_map(|frame| frame.surfaces.iter())
        .find(|surface| surface.page.key == "brand:main")
        .expect("the page is shown");
    assert_eq!(
        shown.page.source,
        panel_web::Source::Site {
            dir: "site".to_owned(),
            page: "index.html".to_owned(),
            live: true,
        }
    );
    // Without a web host it says it is not available; an entry with no
    // folder is served from the project root.
    let rig = rig_in(false, panel, SITE);
    assert!(rig.web.frames().is_empty());
    let placed = panel_egui::view::SurfacePlacement {
        component: "main".to_owned(),
        kind: panel_egui::view::SurfaceKind::Web,
        source: "index.html".to_owned(),
        slot: None,
        rect: eframe::egui::Rect::ZERO,
    };
    let cache = crate::screens::project::panels::host::SliceCache::default();
    let bridge = crate::screens::project::panels::bridge::BridgeState::new("x");
    let fill = crate::screens::project::panels::surfaces::Fill {
        panel: "x",
        root: std::path::Path::new("/p"),
        cache: &cache,
        bridge: &bridge,
        playback: &BTreeMap::new(),
    };
    let page = crate::screens::project::panels::surfaces::web_page(&fill, &placed);
    assert!(matches!(&page.source, panel_web::Source::Site { dir, .. } if dir.is_empty()));
    assert!(!page.has_bridge(), "no ctl.web_bridge, no bridge");
}

/// A panel whose buttons make, run and ask, and whose table writes a
/// selection it never declared.
const GESTURES: &str = "\
panel_id: brand
title: Brand Assets
layout: { split: { direction: horizontal, a: assets, b: details } }
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
header:
  - controllers: [{ pack: ctl.create, kind: brand_asset, select: asset, label: New asset }]
  - controllers: [{ pack: ctl.run, command: command/tests, label: Run tests }]
  - controllers: [{ pack: ctl.invoke, agent: writer }]
  - controllers: [{ pack: ctl.invoke, agent: writer, label: Broken, prompt: \"{{item.nope}}\" }]
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
    controllers:
      - { pack: ctl.select, into: elsewhere }
      - { pack: ctl.invoke, agent: painter, label: Ask painter, prompt: Bluer }
  - slot: details
    component: view.field_grid
    bind: { item: $asset }
";

/// A panel with one agent's buttons in its header and in a view, and
/// another agent's: live run 8's Make clip, for a Sound Designer no model
/// could run.
const AGENT_BUTTONS: &str = "\
panel_id: brand
title: Brand Assets
layout: { split: { direction: horizontal, a: assets, b: details } }
selections:
  asset: { kind: brand_asset, cardinality: one, default: first }
header:
  - component: view.agent_status
    bind: { item: agent/painter }
  - controllers: [{ pack: ctl.invoke, agent: painter, item: $asset, slot: content, label: Make clip, prompt: Make it }]
  - controllers: [{ pack: ctl.invoke, agent: writer, item: $asset, label: Describe, prompt: Describe it }]
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
    controllers: [{ pack: ctl.select, into: asset }]
  - slot: details
    component: view.field_grid
    bind: { item: $asset }
    controllers: [{ pack: ctl.invoke, agent: painter, label: Remake, prompt: Again }]
";

#[test]
fn every_button_of_an_agent_that_can_t_run_is_off_in_the_header_and_in_its_view() {
    let _trace = tracing_guard();
    let spec = panel_spec::parse_panel(AGENT_BUTTONS).unwrap();
    let panel = HostedPanel {
        spec: Some(Arc::new(spec)),
        ..hosted(Vec::new())
    };
    let mut rig = rig_in(false, panel, AGENT_BUTTONS);
    for _ in 0..3 {
        let asked = panel_commands(&rig);
        answer(&mut rig, &asked, &brand_slices);
    }
    let disabled = |rig: &Rig, label: &str| rig.control(label).accesskit_node().is_disabled();
    // While both can run, every button is on.
    for label in ["Make clip", "Remake", "Describe"] {
        assert!(!disabled(&rig, label), "{label}");
    }
    // The worker says the painter can't run: its buttons are off, in the
    // header and in its view, each saying why; the writer's stays on.
    let mut snapshot = rig.project_screen().model.panels.model.as_ref().clone();
    snapshot
        .unavailable
        .insert("painter".to_owned(), "no model paints".to_owned());
    rig.emit(Event::Panel(PanelEvent::Model(Arc::new(snapshot.clone()))));
    settle(&mut rig);
    assert!(disabled(&rig, "Make clip"));
    assert!(disabled(&rig, "Remake"));
    assert!(!disabled(&rig, "Describe"));
    assert!(rig.has_label_containing("no model paints"));
    // A press of an off button asks nothing of the worker.
    panel_commands(&rig);
    rig.control("Make clip").click();
    settle(&mut rig);
    let sent = panel_commands(&rig);
    assert!(
        !sent
            .iter()
            .any(|command| matches!(command, PanelCommand::Invoke { .. })),
        "{sent:?}"
    );
    // Once it can run again, they are on again.
    snapshot.unavailable.clear();
    rig.emit(Event::Panel(PanelEvent::Model(Arc::new(snapshot))));
    settle(&mut rig);
    assert!(!disabled(&rig, "Make clip"));
    assert!(!disabled(&rig, "Remake"));
}

#[test]
fn the_panel_a_person_asked_for_is_shown_once_it_is_made() {
    let _trace = tracing_guard();
    let mut rig = rig_with(hosted(Vec::new()));
    let page = |rig: &Rig| rig.project_screen().ui_state.page.clone();
    rig.project_screen_mut().ui_state.page = crate::views::Page::History;
    settle(&mut rig);
    assert_eq!(page(&rig), crate::views::Page::History);
    // The worker says the panel they asked for was made: it is the one
    // shown, once.
    rig.emit(Event::Panel(PanelEvent::Built {
        panel: "brand".to_owned(),
    }));
    settle(&mut rig);
    assert_eq!(page(&rig), crate::views::Page::Panel("brand".to_owned()));
    rig.project_screen_mut().ui_state.page = crate::views::Page::History;
    settle(&mut rig);
    assert_eq!(page(&rig), crate::views::Page::History);
}

#[test]
fn a_new_item_is_selected_once_the_worker_says_it_was_made() {
    // Live run 8: New level made a level, and the panel was to move to it.
    let _trace = tracing_guard();
    let spec = panel_spec::parse_panel(GESTURES).unwrap();
    let panel = HostedPanel {
        spec: Some(Arc::new(spec)),
        ..hosted(Vec::new())
    };
    let mut rig = rig_in(false, panel, GESTURES);
    for _ in 0..3 {
        let asked = panel_commands(&rig);
        answer(&mut rig, &asked, &brand_slices);
    }
    let selected = |rig: &Rig| {
        rig.project_screen().panels.pages["brand"]
            .view
            .view_state()
            .selected("asset")
            .to_vec()
    };
    assert_eq!(selected(&rig), ["brand_asset/shore"]);
    rig.click("New asset");
    panel_commands(&rig);
    rig.emit(Event::Panel(PanelEvent::Created {
        panel: "brand".to_owned(),
        kind: "brand_asset".to_owned(),
        key: "brand_asset/new".to_owned(),
    }));
    settle(&mut rig);
    assert_eq!(selected(&rig), ["brand_asset/new"]);
    // The lists come back with it, and it stays picked.
    let with_new = |bound: &str| match bound.contains("$asset") {
        true => ModelSlice::Item {
            item: asset("new", "Brand asset 1"),
        },
        false => ModelSlice::Collection {
            items: vec![
                asset("shore", "Honolulu shoreline"),
                asset("logo", "Logo"),
                asset("new", "Brand asset 1"),
            ],
        },
    };
    for _ in 0..3 {
        let asked = panel_commands(&rig);
        answer(&mut rig, &asked, &with_new);
    }
    assert_eq!(selected(&rig), ["brand_asset/new"]);
}

#[test]
fn presses_go_to_the_worker_as_the_user_s_and_a_changed_spec_keeps_its_place() {
    let _trace = tracing_guard();
    let spec = panel_spec::parse_panel(GESTURES).unwrap();
    let panel = HostedPanel {
        spec: Some(Arc::new(spec)),
        ..hosted(Vec::new())
    };
    let mut rig = rig_in(false, panel.clone(), GESTURES);
    for _ in 0..3 {
        let asked = panel_commands(&rig);
        answer(&mut rig, &asked, &brand_slices);
    }
    rig.click("New asset");
    rig.click("Run tests");
    rig.click("Ask painter");
    let sent = panel_commands(&rig);
    assert!(
        sent.iter().any(
            |command| matches!(command, PanelCommand::Submit { mutations, .. }
        if matches!(mutations[0], panel_spec::Mutation::CreateItem { .. }))
        ),
        "{sent:?}"
    );
    assert!(sent.contains(&PanelCommand::Run {
        panel: "brand".to_owned(),
        command: "command/tests".to_owned(),
    }));
    assert!(
        sent.iter()
            .any(|command| matches!(command, PanelCommand::Invoke { ask, .. }
        if ask.agent == "painter" && ask.items.contains(&"brand_asset/shore".to_owned()))),
        "{sent:?}"
    );
    // The Spec drawer of a panel with no problems: controls with no
    // binding, and no Ask to fix.
    rig.reveal_and_click(SPEC);
    assert!(rig.has_label_containing("(controls only)"));
    // News for a panel the window has no view of is passed over.
    rig.emit(Event::Panel(PanelEvent::Created {
        panel: "other".to_owned(),
        kind: "brand_asset".to_owned(),
        key: "brand_asset/x".to_owned(),
    }));
    rig.emit(Event::Panel(PanelEvent::Picture {
        panel: "other".to_owned(),
        item: "brand_asset/x".to_owned(),
        slot: "content".to_owned(),
        picture: Err("none".to_owned()),
        sha256: None,
    }));
    // The Inbox counts what waits.
    let waiting = polywright_core::inbox::InboxEntry {
        id: "a".to_owned(),
        run: "r".to_owned(),
        proposal: polywright_core::inbox::Envelope::new(
            panel_spec::Mutation::DeleteItem {
                item: "brand_asset/x".to_owned(),
            },
            panel_spec::Actor::User,
            panel_spec::Origin::System,
        ),
        target: None,
        diff: String::new(),
        created: Timestamp::now(),
    };
    rig.emit(Event::Inbox(vec![waiting]));
    settle(&mut rig);
    // A row's press writes a selection the spec never declared: the panel
    // says so above itself.
    rig.harness
        .query_all_by_label("Logo")
        .next()
        .expect("the row")
        .click();
    settle(&mut rig);
    assert!(!rig.project_screen().model.panels.refusals["brand"].is_empty());
    // A changed spec is a new view in the same place; a panel that stops
    // parsing has none.
    let mut changed = panel_spec::parse_panel(GESTURES).unwrap();
    changed.title = "Brands".to_owned();
    let renamed = HostedPanel {
        spec: Some(Arc::new(changed)),
        ..panel.clone()
    };
    rig.emit(Event::Panel(PanelEvent::Listed(vec![renamed.clone()])));
    settle(&mut rig);
    rig.emit(Event::Panel(PanelEvent::Listed(vec![renamed])));
    settle(&mut rig);
    assert!(rig.project_screen().panels.pages.contains_key("brand"));
    let broken = HostedPanel {
        spec: None,
        ..panel
    };
    rig.emit(Event::Panel(PanelEvent::Listed(vec![broken])));
    settle(&mut rig);
    assert!(!rig.project_screen().panels.pages.contains_key("brand"));
}

#[test]
fn the_compact_rail_reaches_the_inbox_the_panels_and_a_new_one() {
    let _trace = tracing_guard();
    let mut rig = rig_with(hosted(Vec::new()));
    rig.click("Toggle compact navigation");
    settle(&mut rig);
    let tabs = |rig: &Rig| -> usize {
        rig.harness
            .query_all_by_role(egui::accesskit::Role::Tab)
            .count()
    };
    assert!(tabs(&rig) >= 7, "start, four pages, a panel, new");
    for at in [2, 5, 6] {
        rig.harness
            .query_all_by_role(egui::accesskit::Role::Tab)
            .nth(at)
            .expect("a rail row")
            .click();
        settle(&mut rig);
    }
    assert!(rig.project_screen().ui_state.nav_compact);
}

#[test]
fn the_web_host_is_told_of_focus_wakes_and_a_closed_project() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        web: true,
        ..Setup::default()
    }
    .build()
    .loaded();
    rig.web.focus_and_wake("brand:main", 0.5);
    settle(&mut rig);
    rig.click(crate::screens::project::toolbar::BACK);
    settle(&mut rig);
    assert!(rig.web.frames().len() > 1);
}

/// A panel of every surface: a bridged web page, a video, a 3D model, a
/// live preview, a sound and a layered picture.
const MEDIA: &str = "\
panel_id: brand
title: Brand Assets
layout:
  split:
    direction: vertical
    a: page
    b:
      split:
        direction: vertical
        a: { split: { direction: horizontal, a: clip, b: model } }
        b:
          split:
            direction: vertical
            a: game
            b: { split: { direction: horizontal, a: take, b: canvas } }
components:
  - slot: page
    component: view.web
    bind: { item: brand_asset/shore }
    props: { entry: site/index.html }
    controllers: [{ pack: ctl.web_bridge, emits: [SetField] }]
  - slot: clip
    component: view.video
    bind: { item: brand_asset/clip }
    controllers: [ctl.transport]
  - slot: model
    component: view.model3d
    bind: { item: brand_asset/robot }
  - slot: game
    component: view.preview_frame
    props: { command: command/game }
    controllers: [{ pack: ctl.run, command: command/game, label: Start game }]
  - slot: take
    component: view.audio
    bind: { item: brand_asset/take }
  - slot: canvas
    component: view.image_canvas
    bind: { item: brand_asset/shore }
";

/// An item `brand_asset/<id>` whose `content` is `path` of `mime`.
fn media_item(id: &str, path: &str, mime: &str) -> SliceItem {
    let mut item = SliceItem::new("brand_asset", id);
    item.parts.push(SlicePart {
        sha256: Some(format!("sha-{id}")),
        status: PartStatus::Made,
        ..SlicePart::made("content", path, mime)
    });
    item
}

/// The Media panel's slices, by the item each binding names.
fn media_slices(bound: &str) -> ModelSlice {
    let mut shore = asset("shore", "Honolulu shoreline");
    shore.parts[0].working = Some(panel_spec::slice::WorkingInfo {
        layers: vec![panel_spec::slice::LayerInfo {
            id: "pasted".to_owned(),
            kind: panel_spec::slice::LayerKind::Image,
            actor: panel_spec::slice::Actor::User,
            visible: true,
            payload: json!({"sha256": "p1", "at": [0, 0]}),
        }],
        ..Default::default()
    });
    let item = if bound.contains("clip") {
        media_item("clip", "media/clip.mp4", "video/mp4")
    } else if bound.contains("robot") {
        media_item("robot", "models/robot.glb", "model/gltf-binary")
    } else if bound.contains("take") {
        media_item("take", "audio/take.wav", "audio/wav")
    } else {
        shore
    };
    ModelSlice::Item { item }
}

/// The page shown as `key` in the last frame the web host was sent.
fn page_shown(rig: &Rig, key: &str) -> Option<panel_web::WebPage> {
    let frames = rig.web.frames();
    frames
        .last()?
        .surfaces
        .iter()
        .find(|surface| surface.page.key == key)
        .map(|surface| surface.page.clone())
}

/// The ports each signal was delivered on to the view `key`, oldest first.
fn delivered_to(rig: &Rig, key: &str) -> Vec<(String, panel_web::payload::Signal)> {
    rig.web
        .delivered
        .try_lock()
        .unwrap()
        .iter()
        .filter(|(to, _, _)| to == key)
        .map(|(_, port, signal)| (port.clone(), signal.clone()))
        .collect()
}

#[test]
fn every_surface_is_filled_through_the_web_host_and_the_worker() {
    let _trace = tracing_guard();
    let spec = panel_spec::parse_panel(MEDIA).unwrap();
    let panel = HostedPanel {
        spec: Some(Arc::new(spec)),
        ..hosted(Vec::new())
    };
    let mut rig = rig_in(true, panel, MEDIA);
    let mut sent = Vec::new();
    for _ in 0..3 {
        let asked = panel_commands(&rig);
        answer(&mut rig, &asked, &media_slices);
        sent.extend(asked);
    }
    sent.extend(panel_commands(&rig));
    // The bridged page is a site with the panel bridge, handed its slice.
    let page = page_shown(&rig, "brand:page").expect("the page");
    assert!(page.has_bridge());
    let slices = delivered_to(&rig, "brand:page");
    let (port, slice) = slices.last().expect("its slice");
    assert_eq!(port, panel_web::page::SLICE_PORT);
    let json = slice.payload().unwrap().as_json().unwrap();
    assert_eq!(json["item"]["key"], "brand_asset/shore");
    // The video and the model show their files in the built-in pages.
    let clip = page_shown(&rig, "brand:clip").expect("the video");
    assert!(matches!(&clip.source, panel_web::Source::Builtin { name, .. } if name == "video"));
    assert_eq!(
        clip.seeds,
        vec![(
            "src".to_owned(),
            panel_web::page::file_ref("media/clip.mp4")
        )]
    );
    let model = page_shown(&rig, "brand:model").expect("the model");
    assert!(matches!(&model.source, panel_web::Source::Builtin { name, .. } if name == "model3d"));
    // The sound's timeline, the video's length and, once the picture
    // under it is here, the pasted layer are asked of the worker.
    let picture = DecodedImage {
        width: 2,
        height: 2,
        rgba: Arc::from(vec![9u8; 16]),
    };
    rig.emit(Event::Panel(PanelEvent::Picture {
        panel: "brand".to_owned(),
        item: "brand_asset/shore".to_owned(),
        slot: "content".to_owned(),
        picture: Ok(picture),
        sha256: Some("sha-shore".to_owned()),
    }));
    settle(&mut rig);
    sent.extend(panel_commands(&rig));
    let tracks: Vec<&PanelCommand> = sent
        .iter()
        .filter(|command| matches!(command, PanelCommand::LoadTrack { .. }))
        .collect();
    assert!(
        tracks.iter().any(|command| matches!(command, PanelCommand::LoadTrack { item, .. } if item == "brand_asset/take")),
        "{sent:?}"
    );
    assert!(
        sent.iter().any(
            |command| matches!(command, PanelCommand::LoadLayer { layer, .. } if layer == "pasted")
        ),
        "{sent:?}"
    );
    for (item, track) in [
        (
            "brand_asset/take",
            Ok(polywright_core::worker::TrackInfo {
                duration_ms: Some(3_000),
                peaks: vec![0.2, 0.9, 0.4],
                sound: None,
            }),
        ),
        (
            "brand_asset/clip",
            Ok(polywright_core::worker::TrackInfo {
                duration_ms: Some(4_000),
                peaks: Vec::new(),
                sound: None,
            }),
        ),
    ] {
        rig.emit(Event::Panel(PanelEvent::Track {
            panel: "brand".to_owned(),
            item: item.to_owned(),
            slot: "content".to_owned(),
            track,
            sha256: Some(item.replace("brand_asset/", "sha-")),
        }));
    }
    let image = DecodedImage {
        width: 1,
        height: 1,
        rgba: Arc::from(vec![1u8, 2, 3, 255]),
    };
    for panel in ["brand", "other"] {
        rig.emit(Event::Panel(PanelEvent::Layer {
            panel: panel.to_owned(),
            item: "brand_asset/shore".to_owned(),
            slot: "content".to_owned(),
            layer: "pasted".to_owned(),
            picture: Ok(image.clone()),
        }));
    }
    settle(&mut rig);
    assert!(rig.has_label_containing("0:03"), "the sound's length");
    // What the page proposes waits on the user, and is then checked
    // against the pack's emits; a change to what it isn't bound to never
    // waits.
    let set =
        json!({"op": "SetField", "item": "brand_asset/shore", "path": "/title", "value": "Shore"});
    let create = json!({"op": "CreateItem", "kind": "brand_asset", "fields": {}});
    let elsewhere = json!({"op": "DeleteItem", "item": "project/important"});
    let proposed = json!([set, create, elsewhere, {"op": "Nope"}]);
    rig.web.emitting.try_lock().unwrap().extend([
        panel_web::Emitted {
            key: "brand:page".to_owned(),
            port: panel_web::page::PROPOSE_PORT.to_owned(),
            signal: panel_web::payload::Signal::Event(panel_web::payload::Payload::json(&proposed)),
        },
        panel_web::Emitted {
            key: "brand:page".to_owned(),
            port: "other".to_owned(),
            signal: panel_web::payload::Signal::Event(panel_web::payload::Payload::json(&json!(1))),
        },
        // Text isn't JSON, and a page no longer shown is let go.
        panel_web::Emitted {
            key: "brand:page".to_owned(),
            port: "other".to_owned(),
            signal: panel_web::payload::Signal::Event(panel_web::payload::Payload::text("hi")),
        },
        panel_web::Emitted {
            key: "gone:page".to_owned(),
            port: "time".to_owned(),
            signal: panel_web::payload::Signal::Value(panel_web::payload::Payload::json(&json!(
                2.5
            ))),
        },
    ]);
    settle(&mut rig);
    let submits = |commands: Vec<PanelCommand>| -> Vec<PanelCommand> {
        commands
            .into_iter()
            .filter(|command| matches!(command, PanelCommand::Submit { .. }))
            .collect()
    };
    assert!(
        submits(panel_commands(&rig)).is_empty(),
        "nothing without the user"
    );
    assert!(rig.has_label(&crate::screens::project::panels::proposals_title(2)));
    assert!(rig.has_label_containing("SetField on brand_asset/shore"));
    rig.click(&format!(
        "{} page",
        crate::screens::project::panels::APPLY_PAGE
    ));
    settle(&mut rig);
    let submitted = submits(panel_commands(&rig));
    assert_eq!(submitted.len(), 1, "{submitted:?}");
    let PanelCommand::Submit {
        pack, mutations, ..
    } = &submitted[0]
    else {
        unreachable!()
    };
    assert_eq!(pack, "ctl.web_bridge");
    assert!(matches!(
        mutations.as_slice(),
        [panel_spec::Mutation::SetField { .. }]
    ));
    let refused = &rig.project_screen().model.panels.refusals["brand"];
    assert!(
        refused
            .iter()
            .any(|error| error.message.contains("CreateItem")),
        "{refused:?}"
    );
    assert!(
        refused
            .iter()
            .any(|error| error.message.contains("isn't a mutation")),
        "{refused:?}"
    );
    assert!(
        refused
            .iter()
            .any(|error| error.message.contains("project/important")),
        "{refused:?}"
    );
    assert!(!rig.has_label_containing("This page wants"), "applied");
    // One more, discarded: nothing is submitted. A refusal for a panel
    // not shown changes nothing here.
    let one =
        json!({"op": "SetField", "item": "brand_asset/shore", "path": "/title", "value": "S"});
    rig.web
        .emitting
        .try_lock()
        .unwrap()
        .push(panel_web::Emitted {
            key: "brand:page".to_owned(),
            port: panel_web::page::PROPOSE_PORT.to_owned(),
            signal: panel_web::payload::Signal::Event(panel_web::payload::Payload::json(&one)),
        });
    rig.emit(Event::Panel(PanelEvent::Refused {
        panel: "not-shown".to_owned(),
        errors: Vec::new(),
    }));
    settle(&mut rig);
    assert!(rig.has_label(&crate::screens::project::panels::proposals_title(1)));
    rig.click(&format!(
        "{} page",
        crate::screens::project::panels::DISCARD_PAGE
    ));
    settle(&mut rig);
    assert!(submits(panel_commands(&rig)).is_empty(), "discarded");
    assert!(!rig.has_label_containing("This page wants"));
    // The video follows its transport.
    rig.reveal_and_click(panel_egui::packs::transport::PLAY);
    settle(&mut rig);
    let ports: Vec<String> = delivered_to(&rig, "brand:clip")
        .into_iter()
        .map(|(port, _)| port)
        .collect();
    assert!(ports.contains(&"play".to_owned()), "{ports:?}");
    rig.reveal_and_click(panel_egui::packs::transport::PAUSE);
    settle(&mut rig);
    let ports: Vec<String> = delivered_to(&rig, "brand:clip")
        .into_iter()
        .map(|(port, _)| port)
        .collect();
    assert!(ports.contains(&"pause".to_owned()), "{ports:?}");
    // Changed files reach the web host, for live reload.
    rig.emit(Event::Panel(PanelEvent::FilesChanged(vec![
        "site/index.html".to_owned(),
    ])));
    settle(&mut rig);
    assert!(
        rig.web
            .files
            .lock()
            .unwrap()
            .contains(&vec!["site/index.html".to_owned()])
    );
    // The preview's button runs into it; its frames show once it runs.
    rig.reveal_and_click("Start game");
    assert!(panel_commands(&rig).contains(&PanelCommand::Preview {
        panel: "brand".to_owned(),
        command: "command/game".to_owned(),
        source: "command/game".to_owned(),
    }));
    let dir = polywright_testkit::TempProject::new();
    let config = pipeui_surface::HubConfig {
        base_dir: dir.path().to_owned(),
        profiles: vec!["file".to_owned()],
    };
    let hub = pipeui_surface::Hub::new(config, pipeui_surface::Seams::default());
    let size = pipeui_surface::Size::new(4, 2, 1.0);
    let view = hub
        .open(pipeui_surface::ViewConfig::new(size), Vec::new())
        .unwrap();
    let live = Arc::new(pipeui_surface::LiveView::new(
        Arc::new(view),
        Box::new(|_| {}),
    ));
    let registry = Arc::new(pipeui_surface::SurfaceRegistry::new(Arc::new(|| {})));
    registry.insert(Arc::clone(&live));
    {
        let mut canvas = live.board().try_lock().unwrap();
        *canvas = pipeui_surface::Canvas::new(4, 2);
        canvas.rgba.fill(200);
    }
    live.frame_ready(pipeui_surface::FrameReady {
        slot: 0,
        generation: 1,
        seq: 1,
        damage: None,
        layout: pipeui_surface::Layout::new("file", pipeui_surface::proto::Format::Rgba8, size, 3),
        dropped: 0,
    });
    let shared = polywright_core::worker::PreviewSurfaces(Arc::clone(&registry));
    rig.emit(Event::Panel(PanelEvent::Surfaces(shared)));
    rig.emit(Event::Panel(PanelEvent::Preview {
        panel: "brand".to_owned(),
        source: "command/game".to_owned(),
        surface: Some(live.surface().to_owned()),
        run: 1,
    }));
    settle(&mut rig);
    assert!(live.take_frame().is_none(), "the frame was taken and shown");
    rig.emit(Event::Panel(PanelEvent::Preview {
        panel: "brand".to_owned(),
        source: "command/game".to_owned(),
        surface: None,
        run: 1,
    }));
    settle(&mut rig);
    assert!(rig.project_screen().model.panels.previews.is_empty());
}

#[test]
fn a_gallerys_videos_ask_for_their_poster_frames_and_show_them() {
    let _trace = tracing_guard();
    let clip = || {
        let mut item = SliceItem::new("brand_asset", "clip");
        item.fields.insert("title".to_owned(), json!("Launch clip"));
        item.parts.push(SlicePart {
            sha256: Some("sha-clip".to_owned()),
            ..SlicePart::made("content", "media/clip.mp4", "video/mp4")
        });
        item
    };
    let videos = move |bound: &str| match bound.contains("$asset") {
        true => ModelSlice::Item { item: clip() },
        false => ModelSlice::Collection {
            items: vec![clip()],
        },
    };
    let mut rig = rig_with(hosted(Vec::new()));
    let first = panel_commands(&rig);
    answer(&mut rig, &first, &videos);
    let next = panel_commands(&rig);
    answer(&mut rig, &next, &videos);
    let asked: Vec<u64> = next
        .iter()
        .chain(&panel_commands(&rig))
        .filter_map(|command| match command {
            PanelCommand::LoadFrame {
                item, slot, at_ms, ..
            } if item == "brand_asset/clip" && slot == "content" => Some(*at_ms),
            _ => None,
        })
        .collect();
    assert_eq!(asked, vec![panel_egui::views::POSTER_MS], "{next:?}");
    // The frame is uploaded; one for a panel not open is passed over.
    for panel in ["brand", "elsewhere"] {
        rig.emit(Event::Panel(PanelEvent::Frame {
            panel: panel.to_owned(),
            item: "brand_asset/clip".to_owned(),
            slot: "content".to_owned(),
            at_ms: panel_egui::views::POSTER_MS,
            picture: Ok(DecodedImage {
                width: 2,
                height: 1,
                rgba: Arc::from(vec![255u8; 8]),
            }),
            sha256: None,
        }));
    }
    settle(&mut rig);
    assert!(rig.has_label_containing("Launch clip"));
    assert!(
        !panel_commands(&rig)
            .iter()
            .any(|command| matches!(command, PanelCommand::LoadFrame { .. })),
        "nothing asked again"
    );
}

/// A card on a heavy transform.
const HEAVY: &str = "\
panel_id: brand
title: Brand Assets
layout: { single: reading }
components:
  - slot: reading
    component: view.item_card
    bind: { item: brand_asset/logo, asset: content, transform: [tf.ocr] }
";

#[test]
fn a_pending_heavy_binding_sends_refresh_with_its_request_only_on_a_click() {
    let _trace = tracing_guard();
    let spec = panel_spec::parse_panel(HEAVY).unwrap();
    let panel = HostedPanel {
        spec: Some(Arc::new(spec)),
        ..hosted(Vec::new())
    };
    let mut rig = rig_in(false, panel, HEAVY);
    let first = panel_commands(&rig);
    let asked = first.iter().find_map(|command| match command {
        PanelCommand::Resolve { requests, .. } => Some(requests.clone()),
        _ => None,
    });
    let asked = asked.expect("the binding is resolved");
    answer(&mut rig, &first, &|_| ModelSlice::Pending);
    assert!(
        !panel_commands(&rig)
            .iter()
            .any(|command| matches!(command, PanelCommand::Refresh { .. })),
        "nothing refreshes by itself"
    );
    rig.click("Refresh");
    let sent = panel_commands(&rig);
    let Some(PanelCommand::Refresh { panel, requests }) = sent
        .into_iter()
        .find(|command| matches!(command, PanelCommand::Refresh { .. }))
    else {
        panic!("a click sends Refresh");
    };
    assert_eq!(panel, "brand");
    assert_eq!(requests, asked);
}

#[test]
fn the_spec_drawer_shows_each_buttons_prompt_with_its_preview_and_edits_it_in_place() {
    let _trace = tracing_guard();
    let spec = panel_spec::parse_panel(GESTURES).unwrap();
    let panel = HostedPanel {
        spec: Some(Arc::new(spec)),
        ..hosted(Vec::new())
    };
    let mut rig = rig_in(false, panel, GESTURES);
    for _ in 0..3 {
        let asked = panel_commands(&rig);
        answer(&mut rig, &asked, &brand_slices);
    }
    rig.reveal_and_click(SPEC);
    // The button's template and what it renders to now; a button with no
    // label or template yet is listed by its agent, rendering nothing.
    assert!(rig.has_label_containing(&format!("{PROMPT} · Ask painter")));
    assert!(rig.has_label_containing(&format!("{PROMPT} · Ask writer")));
    // One whose template names what the panel hasn't shows why instead.
    assert!(rig.has_label_containing("{{item.nope}} names nothing this panel has"));
    assert!(rig.has_label_containing("Bluer"));
    assert!(rig.has_label_containing(&format!("{}: Bluer", crate::widgets::PREVIEW)));
    // Edit: the editor opens on the template; the preview follows what
    // is typed, from the table's items; Cancel puts it away unsaved.
    rig.reveal_and_click(&format!("{EDIT_PROMPT} (Ask painter)"));
    rig.type_into(
        egui::accesskit::Role::MultilineTextInput,
        PROMPT_FIELD,
        ": {{#items}}{{title}}; {{/items}}",
    );
    settle(&mut rig);
    assert!(
        rig.has_label_containing("Bluer: Honolulu shoreline; Logo;"),
        "the preview renders from the items"
    );
    rig.reveal_and_click(&format!("{CANCEL_PROMPT} (Ask painter)"));
    assert!(!rig.has_label(PROMPT_FIELD));
    assert!(
        !panel_commands(&rig)
            .iter()
            .any(|command| matches!(command, PanelCommand::EditPrompt { .. }))
    );
    // Edit again: a template naming what the panel hasn't can't be saved;
    // a good one goes to the worker with the button's place.
    rig.reveal_and_click(&format!("{EDIT_PROMPT} (Ask painter)"));
    rig.type_into(
        egui::accesskit::Role::MultilineTextInput,
        PROMPT_FIELD,
        " {{item.nope}}",
    );
    settle(&mut rig);
    assert!(rig.has_label_containing("{{item.nope}}"));
    assert!(rig.control(SAVE_PROMPT).accesskit_node().is_disabled());
    for _ in 0.." {{item.nope}}".len() {
        rig.harness.key_press(egui::Key::Backspace);
    }
    rig.type_into(
        egui::accesskit::Role::MultilineTextInput,
        PROMPT_FIELD,
        " {{#items}}{{title}}{{/items}}",
    );
    settle(&mut rig);
    rig.reveal_and_click(SAVE_PROMPT);
    let sent = panel_commands(&rig);
    let edit = sent.iter().find_map(|command| match command {
        PanelCommand::EditPrompt {
            panel,
            instance,
            pack,
            template,
        } => Some((panel.clone(), instance.clone(), *pack, template.clone())),
        _ => None,
    });
    assert_eq!(
        edit,
        Some((
            "brand".to_owned(),
            "assets".to_owned(),
            1,
            "Bluer {{#items}}{{title}}{{/items}}".to_owned()
        )),
        "{sent:?}"
    );
    assert!(!rig.has_label(PROMPT_FIELD), "saved, the editor closes");
}

/// Say in the open conversation that the panel `panel` was made, or
/// changed.
fn panel_made(rig: &mut Rig, panel: &str, title: &str, changed: bool) {
    use polywright_core::conversation::{MessageContent, PanelMade, Role};
    let made = MessageContent::PanelMade(Box::new(PanelMade {
        panel: panel.to_owned(),
        title: title.to_owned(),
        changed,
        shows: vec![
            "In columns:".to_owned(),
            "  The brand_asset items".to_owned(),
        ],
        version: None,
    }));
    rig.emit(Event::MessageAdded {
        conversation: crate::tests::fixtures::conv(),
        message: crate::tests::fixtures::message(Role::System, made),
    });
    settle(rig);
}

/// Open the drawer on the chat, with the workspace showing `page`.
fn chat_beside(rig: &mut Rig, page: crate::views::Page) {
    let screen = rig.project_screen_mut();
    screen.ui_state.drawer_open = true;
    screen.ui_state.drawer_tab = crate::views::DrawerTab::Chat;
    screen.ui_state.page = page;
    settle(rig);
}

#[test]
fn a_panel_made_in_the_chat_is_drawn_to_be_looked_at_and_opens() {
    use crate::screens::project::panels::look::WAITING;
    use crate::views::Page;
    use crate::views::conversation::panel_card::{CHANGED, GONE, MADE, NEWER, OPEN, OPENED};
    let _trace = tracing_guard();
    let disabled = |rig: &Rig, label: &str| rig.control(label).accesskit_node().is_disabled();
    let spec = panel_spec::parse_panel(GESTURES).unwrap();
    let panel = HostedPanel {
        spec: Some(Arc::new(spec)),
        ..hosted(Vec::new())
    };
    let mut rig = rig_in(false, panel, GESTURES);
    for _ in 0..3 {
        let asked = panel_commands(&rig);
        answer(&mut rig, &asked, &brand_slices);
    }
    let once = rig.label_count("Logo");
    assert!(once > 0, "the panel draws its items");
    assert!(!disabled(&rig, "New asset"));
    // While the workspace shows the panel, its card says so, and what the
    // panel shows in words: one view of a panel is drawn at a time.
    chat_beside(&mut rig, Page::Panel("brand".to_owned()));
    panel_made(&mut rig, "brand", "Brand Assets", false);
    assert!(rig.has_label(MADE));
    assert!(rig.has_label(OPENED));
    assert!(rig.has_label("  The brand_asset items"));
    assert_eq!(
        rig.label_count("Logo"),
        once,
        "drawn in the workspace alone"
    );

    // With the workspace elsewhere, the card draws the panel itself, with
    // the project's own items.
    chat_beside(&mut rig, Page::History);
    panel_commands(&rig);
    settle(&mut rig);
    assert!(!rig.has_label(OPENED));
    assert!(!rig.has_label("  The brand_asset items"));
    assert_eq!(rig.label_count("Logo"), once, "drawn in its card alone");
    let left = &rig.project_screen().ui_state.chat.previews;
    assert!(left.is_empty(), "each room is filled the frame it is left");
    // It is only looked at: what would make an item is drawn off, and
    // nothing it asks of the worker changes the project or starts work.
    assert!(disabled(&rig, "New asset"));
    let asked = panel_commands(&rig);
    let reads = |command: &&PanelCommand| {
        let resolve = matches!(command, PanelCommand::Resolve { .. });
        resolve || matches!(command, PanelCommand::LoadPicture { .. })
    };
    assert_eq!(asked.iter().filter(reads).count(), asked.len(), "{asked:?}");
    // The appearance changed while only the card draws it: the card
    // draws it in the new theme.
    let dark = rig.harness.ctx.global_style().visuals.dark_mode;
    let other = match dark {
        true => egui::Theme::Light,
        false => egui::Theme::Dark,
    };
    rig.harness.ctx.set_theme(other);
    settle(&mut rig);
    assert_eq!(rig.label_count("Logo"), once, "drawn in its card, retinted");

    // Changed again, the card before says so and the new one draws it.
    panel_made(&mut rig, "brand", "Brand Assets", true);
    assert!(rig.has_label(CHANGED));
    assert!(rig.has_label(NEWER));
    assert_eq!(rig.label_count("Logo"), once);

    // A panel the project no longer has is said to be gone, with no way
    // to open it; one the workspace lists that has no view yet waits.
    panel_made(&mut rig, "ghost", "Ghost", false);
    assert!(rig.has_label(GONE));
    assert!(disabled(&rig, &format!("{OPEN} Ghost")));
    let doc = serde_json::to_string(&panel_spec::from_yaml::<Value>(GESTURES).unwrap()).unwrap();
    rig.emit(Event::Workspace(WorkspaceManifest {
        views: vec![
            view("brand", "Brand Assets", &doc, true),
            view("later", "Later", &doc, true),
        ],
    }));
    panel_made(&mut rig, "later", "Later", false);
    assert!(rig.has_label(WAITING));

    // Open shows the panel in the workspace; its card then says where it
    // is, and there it is a panel to work in again.
    let open = format!("{OPEN} Brand Assets");
    let last = rig.harness.query_all_by_label(&open).last();
    last.expect("the latest card's Open").click();
    settle(&mut rig);
    let page = rig.project_screen().ui_state.page.clone();
    assert_eq!(page, Page::Panel("brand".to_owned()));
    assert!(rig.has_label(OPENED));
    assert!(!disabled(&rig, "New asset"));
}

/// A panel that shows one asset's file as a plain file.
const FILE_PANEL: &str = "\
panel_id: brand
title: Brand Assets
layout: { single: main }
components:
  - slot: main
    component: view.file
    bind: { item: brand_asset/logo, asset: content }
";

#[test]
fn a_file_s_open_button_asks_the_launcher_to_open_it_and_nothing_does_before() {
    let spec = panel_spec::parse_panel(FILE_PANEL).unwrap();
    let panel = HostedPanel {
        id: "brand".to_owned(),
        title: "Brand Assets".to_owned(),
        spec: Some(Arc::new(spec)),
        errors: Vec::new(),
        saved: None,
        can_update: false,
    };
    let mut rig = rig_in(false, panel, FILE_PANEL);
    let asked = panel_commands(&rig);
    let shown = |_: &str| ModelSlice::Asset {
        item: asset("logo", "Logo"),
        slot: "content".to_owned(),
    };
    assert_eq!(answer(&mut rig, &asked, &shown), 1);
    // Shown, the file opens nothing by itself.
    let open = |command: &polywright_core::launcher::LauncherCommand| {
        matches!(
            command,
            polywright_core::launcher::LauncherCommand::OpenFile(_)
        )
    };
    assert!(!rig.launched_all().iter().any(open));
    rig.click(panel_egui::views::file::OPEN);
    let sent: Vec<_> = rig.launched_all().into_iter().filter(open).collect();
    assert_eq!(
        sent,
        [polywright_core::launcher::LauncherCommand::OpenFile(
            std::path::PathBuf::from(super::ROOT).join("art/logo.png")
        )]
    );
}

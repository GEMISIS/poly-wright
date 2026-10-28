use std::collections::BTreeMap;

use eframe::egui::{CentralPanel, Context, Rect};

use super::*;

/// A surface of `kind` for the component `clip`, showing `source`'s
/// `slot`.
fn placed(kind: SurfaceKind, source: &str, slot: Option<&str>) -> SurfacePlacement {
    SurfacePlacement {
        component: "clip".to_owned(),
        kind,
        source: source.to_owned(),
        slot: slot.map(str::to_owned),
        rect: Rect::from_min_max([0.0, 0.0].into(), [100.0, 50.0].into()),
    }
}

/// Fill `surfaces` in a frame of `egui` with a web host, the clip's
/// playhead at `playback`.
fn frame(egui: &Context, playback: Playback, surfaces: &[SurfacePlacement]) {
    let cache = SliceCache::default();
    let bridge = BridgeState::new("p");
    let playing = BTreeMap::from([("clip".to_owned(), playback)]);
    let fill_with = Fill {
        panel: "p",
        root: Path::new("/p"),
        cache: &cache,
        bridge: &bridge,
        playback: &playing,
    };
    let _ = egui.run(Default::default(), |egui| {
        crate::web::begin(egui, true);
        CentralPanel::default().show(egui, |ui| fill(ui, &fill_with, surfaces));
    });
}

#[test]
fn media_with_no_file_shown_has_no_page_and_a_video_follows_its_transport() {
    let egui = Context::default();
    // No slot, or a file the slices don't show: no page.
    let video = placed(SurfaceKind::Video, "art/clip", None);
    let unknown = placed(SurfaceKind::Model, "art/robot", Some("content"));
    frame(&egui, Playback::default(), &[video, unknown]);
    let shown = crate::web::state(&egui, |web| web.shown.len());
    assert_eq!(shown, 0);
    assert_eq!(
        surface_key("p", &placed(SurfaceKind::Web, "x", None)),
        "p:clip"
    );
    // A video page's transport: a seek and a play, then a pause.
    let page = WebPage {
        key: "p:clip".to_owned(),
        root: Path::new("/p").to_path_buf(),
        source: Source::Builtin {
            name: "video".to_owned(),
            query: String::new(),
        },
        files: Vec::new(),
        network: Vec::new(),
        ports: Ports::default(),
        seeds: Vec::new(),
    };
    let ports = |egui: &Context| {
        crate::web::state(egui, |web| {
            web.deliveries
                .iter()
                .map(|(_, port, _)| port.clone())
                .collect::<Vec<_>>()
        })
    };
    let drive = |egui: &Context, now: Playback| {
        let _ = egui.run(Default::default(), |egui| {
            crate::web::begin(egui, true);
            CentralPanel::default().show(egui, |ui| transport(ui, &page.key, now));
        });
    };
    drive(&egui, Playback::default());
    assert!(ports(&egui).is_empty(), "nothing changed");
    let playing = Playback {
        position_ms: 1_500,
        playing: true,
    };
    drive(&egui, playing);
    assert_eq!(ports(&egui), ["seek", "play"]);
    drive(&egui, playing);
    assert!(ports(&egui).is_empty(), "nothing changed again");
    drive(
        &egui,
        Playback {
            playing: false,
            ..playing
        },
    );
    assert_eq!(ports(&egui), ["pause"]);
}

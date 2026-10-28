use std::collections::BTreeMap;

use eframe::egui::{Context, Rect};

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
    let mut output = egui.run_ui(Default::default(), |ui| {
        crate::web::begin(ui.ctx(), true);
        fill(ui, &fill_with, surfaces);
    });
    output.textures_delta.clear();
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
    let ports = |egui: &Context| {
        crate::web::state(egui, |web| {
            web.deliveries
                .iter()
                .map(|(_, port, _)| port.clone())
                .collect::<Vec<_>>()
        })
    };
    let drive = |egui: &Context, now: Playback| {
        let mut output = egui.run_ui(Default::default(), |ui| {
            crate::web::begin(ui.ctx(), true);
            transport(ui, "p:clip", now);
        });
        output.textures_delta.clear();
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

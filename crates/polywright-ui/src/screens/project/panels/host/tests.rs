use std::collections::BTreeMap;

use panel_spec::slice::SlicePart;
use panel_spec::{ItemRef, Source};
use polywright_core::worker::KindView;
use serde_json::json;

use super::*;

fn items(kind: &str) -> Binding {
    Binding::new(Source::Items {
        kind: kind.to_owned(),
        filter: serde_json::Map::new(),
    })
}

fn pictured(id: &str, sha: &str) -> SliceItem {
    let mut item = SliceItem::new("art", id);
    item.parts.push(SlicePart {
        sha256: Some(sha.to_owned()),
        ..SlicePart::made("content", "a.png", "image/png")
    });
    item
}

#[test]
fn a_miss_is_pending_and_asked_for_once_then_answered() {
    let cache = SliceCache::default();
    let binding = items("art");
    let state = ViewState::default();
    assert_eq!(cache.resolve(&binding, &state), ModelSlice::Pending);
    assert_eq!(cache.resolve(&binding, &state), ModelSlice::Pending);
    let Some(PanelCommand::Resolve { panel, requests }) = cache.take_wanted("p") else {
        panic!("a request");
    };
    assert_eq!((panel.as_str(), requests.len()), ("p", 1));
    assert!(cache.take_wanted("p").is_none(), "asked once");
    let mut cache = cache;
    let slice = ModelSlice::Collection {
        items: vec![pictured("a", "1")],
    };
    cache.arrived(vec![(requests[0].key.clone(), slice.clone())]);
    assert_eq!(cache.resolve(&binding, &state), slice);
    assert_eq!(cache.items().count(), 1);
    // Item and asset slices show their item; others show none.
    let one = Binding::new(Source::Item(ItemRef::parse("art/b")));
    let key = slice_key(&one, &state);
    cache.arrived(vec![
        (
            key,
            ModelSlice::Asset {
                item: pictured("b", "2"),
                slot: "content".to_owned(),
            },
        ),
        (
            "x".to_owned(),
            ModelSlice::Empty {
                hint: String::new(),
            },
        ),
    ]);
    assert_eq!(cache.items().count(), 2);
}

#[test]
fn the_cache_keeps_its_newest_slices() {
    let mut cache = SliceCache::default();
    let slices: Vec<(String, ModelSlice)> = (0..MAX_CACHED + 2)
        .map(|n| (format!("k{n}"), ModelSlice::Pending))
        .collect();
    cache.arrived(slices);
    cache.arrived(vec![("k5".to_owned(), ModelSlice::Pending)]);
    assert_eq!(cache.slices.len(), MAX_CACHED);
    assert!(!cache.slices.contains_key("k0"));
    assert_eq!(cache.order.last().map(String::as_str), Some("k5"));
}

#[test]
fn pictures_are_asked_once_uploaded_and_asked_again_when_they_change() {
    let egui = Context::default();
    let mut cache = SliceCache::default();
    let binding = items("art");
    let state = ViewState::default();
    cache.arrived(vec![(
        slice_key(&binding, &state),
        ModelSlice::Collection {
            items: vec![pictured("a", "1")],
        },
    )]);
    let mut pictures = Pictures::default();
    let media = Media::default();
    let live = LiveFrames::default();
    let mut model = ModelSnapshot::default();
    model.kinds.insert(
        "art".to_owned(),
        KindView {
            schema: Some(json!({"type": "object"})),
            policy: EditPolicy::Locked,
        },
    );
    model
        .pickable
        .insert("art".to_owned(), vec![("art/a".to_owned(), "A".to_owned())]);
    {
        let host = UiHost {
            cache: &cache,
            panel: "p",
            pictures: &pictures,
            media: &media,
            frames: &VideoFrames::default(),
            web_live: false,
            live: &live,
            model: &model,
        };
        assert_eq!(host.kind_schema("art"), Some(json!({"type": "object"})));
        assert_eq!(host.kind_schema("none"), None);
        assert_eq!(host.pickable("art").len(), 1);
        assert!(host.pickable("none").is_empty());
        assert_eq!(host.kind_policy("art"), EditPolicy::Locked);
        assert_eq!(host.kind_policy("none"), EditPolicy::Authored);
        assert_eq!(host.image("art/a", "content", 64), None);
        assert_eq!(host.raster("art/a", "content"), None);
        assert_eq!(host.image_size("art/a", "content"), None);
        assert_eq!(
            host.resolve(&binding, &state),
            cache.resolve(&binding, &state)
        );
    }
    let asked = pictures.take_wanted("p");
    assert_eq!(asked.len(), 1, "asked once for all three");
    assert!(pictures.take_wanted("p").is_empty());
    let image = DecodedImage {
        width: 1,
        height: 1,
        rgba: Arc::from(vec![1u8, 2, 3, 4]),
    };
    pictures.arrived(&egui, "art/a", "content", Ok(image.clone()));
    // One never asked for is passed over.
    pictures.arrived(&egui, "art/z", "content", Ok(image));
    {
        let host = UiHost {
            cache: &cache,
            panel: "p",
            pictures: &pictures,
            media: &media,
            frames: &VideoFrames::default(),
            web_live: false,
            live: &live,
            model: &model,
        };
        assert!(host.image("art/a", "content", 64).is_some());
        assert_eq!(host.image_size("art/a", "content"), Some([1, 1]));
    }
    // The same fingerprint keeps it; another drops it.
    pictures.follow(&cache);
    assert_eq!(pictures.pictures.borrow().len(), 1);
    cache.arrived(vec![(
        slice_key(&binding, &state),
        ModelSlice::Collection {
            items: vec![pictured("a", "2")],
        },
    )]);
    pictures.follow(&cache);
    assert!(pictures.pictures.borrow().is_empty());
    // A failed or malformed picture is a placeholder.
    {
        let host = UiHost {
            cache: &cache,
            panel: "p",
            pictures: &pictures,
            media: &media,
            frames: &VideoFrames::default(),
            web_live: false,
            live: &live,
            model: &model,
        };
        assert_eq!(host.image("art/a", "content", 64), None);
    }
    let wrong = DecodedImage {
        width: 2,
        height: 2,
        rgba: Arc::from(vec![0u8; 3]),
    };
    pictures.arrived(&egui, "art/a", "content", Ok(wrong));
    let host = UiHost {
        panel: "p",
        cache: &cache,
        pictures: &pictures,
        media: &media,
        frames: &VideoFrames::default(),
        web_live: false,
        live: &live,
        model: &model,
    };
    assert_eq!(host.raster("art/a", "content"), None);
    let _ = BTreeMap::<u8, u8>::new();
}

/// An item `art/<id>` whose `content` has a working copy with one image
/// layer `l1` of `payload`, and a `take` sound fingerprinted `sha`.
fn layered(id: &str, payload: serde_json::Value, sha: &str) -> SliceItem {
    let mut item = pictured(id, "1");
    item.parts[0].working = Some(panel_spec::slice::WorkingInfo {
        layers: vec![panel_spec::slice::LayerInfo {
            id: "l1".to_owned(),
            kind: panel_spec::slice::LayerKind::Image,
            actor: panel_spec::slice::Actor::User,
            visible: true,
            payload,
        }],
        ..Default::default()
    });
    item.parts.push(SlicePart {
        sha256: Some(sha.to_owned()),
        ..SlicePart::made("take", "a.wav", "audio/wav")
    });
    item
}

#[test]
fn layers_and_tracks_are_asked_by_fingerprint_and_answered() {
    let mut cache = SliceCache::default();
    let binding = items("art");
    let state = ViewState::default();
    let show = |cache: &mut SliceCache, item: SliceItem| {
        let slice = ModelSlice::Collection { items: vec![item] };
        cache.arrived(vec![(slice_key(&binding, &state), slice)]);
    };
    show(&mut cache, layered("a", json!({"sha256": "x"}), "s1"));
    let pictures = Pictures::default();
    let media = Media::default();
    let live = LiveFrames::default();
    let model = ModelSnapshot::default();
    let host = UiHost {
        panel: "p",
        cache: &cache,
        pictures: &pictures,
        media: &media,
        frames: &VideoFrames::default(),
        web_live: false,
        live: &live,
        model: &model,
    };
    assert_eq!(host.layer_raster("art/a", "content", "l1"), None);
    assert_eq!(host.layer_raster("art/a", "content", "nope"), None);
    assert_eq!(host.waveform("art/a", "take", 4), None);
    assert_eq!(host.duration_ms("art/a", "take"), None);
    let asked = media.take_wanted();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(matches!(&asked[0], PanelCommand::LoadLayer { layer, .. } if layer == "l1"));
    assert!(matches!(&asked[1], PanelCommand::LoadTrack { slot, .. } if slot == "take"));
    let image = DecodedImage {
        width: 1,
        height: 1,
        rgba: Arc::from(vec![9u8, 9, 9, 9]),
    };
    media.layer_arrived(("art/a", "content", "l1"), Ok(image));
    let track = TrackInfo {
        duration_ms: Some(2_000),
        peaks: vec![0.5, 1.0],
    };
    media.track_arrived("art/a", "take", Ok(track));
    // Answers for what was never asked are passed over.
    media.layer_arrived(("art/z", "content", "l1"), Err("no".to_owned()));
    media.track_arrived("art/z", "take", Err("no".to_owned()));
    let raster = host.layer_raster("art/a", "content", "l1").unwrap();
    assert_eq!((raster.width, raster.height), (1, 1));
    assert_eq!(host.waveform("art/a", "take", 1), Some(vec![1.0]));
    assert_eq!(host.duration_ms("art/a", "take"), Some(2_000));
    assert!(media.take_wanted().is_empty(), "nothing asked again");
    // A preview's frame has no slot: it is never asked for as a picture,
    // and with no preview running there is none.
    assert_eq!(host.image("command/game", "", 64), None);
    assert_eq!(host.image_size("command/game", ""), None);
    assert!(pictures.take_wanted("p").is_empty());
    for kind in [
        SurfaceKind::Preview,
        SurfaceKind::Video,
        SurfaceKind::Model,
        SurfaceKind::Web,
    ] {
        let request = FrameRequest {
            kind,
            source: "art/a",
            slot: Some("take"),
            position_ms: 0,
            playing: false,
            max_side: 64,
        };
        assert_eq!(host.frame(&request), None);
    }
    assert_eq!(cache.part_path("art/a", "take").as_deref(), Some("a.wav"));
    assert_eq!(cache.part_path("art/a", "nope"), None);
    // Another fingerprint asks again; what the worker couldn't do is none.
    show(&mut cache, layered("a", json!({"sha256": "y"}), "s2"));
    let host = UiHost {
        panel: "p",
        cache: &cache,
        pictures: &pictures,
        media: &media,
        frames: &VideoFrames::default(),
        web_live: false,
        live: &live,
        model: &model,
    };
    assert_eq!(host.layer_raster("art/a", "content", "l1"), None);
    assert_eq!(host.duration_ms("art/a", "take"), None);
    assert_eq!(media.take_wanted().len(), 2);
    media.layer_arrived(("art/a", "content", "l1"), Err("gone".to_owned()));
    media.track_arrived("art/a", "take", Err("gone".to_owned()));
    assert_eq!(host.layer_raster("art/a", "content", "l1"), None);
    assert_eq!(host.waveform("art/a", "take", 4), None);
    let bad = DecodedImage {
        width: 3,
        height: 3,
        rgba: Arc::from(vec![0u8; 2]),
    };
    media.layer_arrived(("art/a", "content", "l1"), Ok(bad));
    assert_eq!(host.layer_raster("art/a", "content", "l1"), None);
}

#[test]
fn a_videos_frame_is_asked_at_its_fingerprint_and_shown() {
    let mut cache = SliceCache::default();
    let mut item = SliceItem::new("clip", "a");
    item.parts.push(SlicePart {
        sha256: Some("v1".to_owned()),
        ..SlicePart::made("content", "a.mp4", "video/mp4")
    });
    let slice = ModelSlice::Collection { items: vec![item] };
    let key = slice_key(&items("clip"), &ViewState::default());
    cache.arrived(vec![(key, slice)]);
    let (pictures, media, frames) = (
        Pictures::default(),
        Media::default(),
        VideoFrames::default(),
    );
    let (live, model) = (LiveFrames::default(), ModelSnapshot::default());
    let host = UiHost {
        panel: "p",
        cache: &cache,
        pictures: &pictures,
        media: &media,
        frames: &frames,
        web_live: false,
        live: &live,
        model: &model,
    };
    let request = |slot| FrameRequest {
        kind: SurfaceKind::Video,
        source: "clip/a",
        slot,
        position_ms: 1_250,
        playing: false,
        max_side: 64,
    };
    assert_eq!(host.frame(&request(None)), None, "no slot, no frame");
    assert!(frames.take_wanted().is_empty());
    assert_eq!(host.frame(&request(Some("content"))), None);
    let asked = frames.take_wanted();
    assert!(
        matches!(&asked[..], [PanelCommand::LoadFrame { item, at_ms: 1_200, .. }] if item == "clip/a"),
        "{asked:?}"
    );
    let egui = Context::default();
    let pixels = DecodedImage {
        width: 1,
        height: 1,
        rgba: Arc::from(vec![9u8; 4]),
    };
    frames.arrived(&egui, ("clip/a", "content"), 1_200, Ok(pixels));
    assert!(host.frame(&request(Some("content"))).is_some());
    // Playing with no webview: a slideshow at the playing step.
    let playing = FrameRequest {
        position_ms: 2_740,
        playing: true,
        ..request(Some("content"))
    };
    assert!(host.frame(&playing).is_some(), "the nearest shows");
    let asked = frames.take_wanted();
    assert!(
        matches!(&asked[..], [PanelCommand::LoadFrame { at_ms: 2_500, .. }]),
        "{asked:?}"
    );
    // Playing in a webview: nothing is decoded.
    let behind = UiHost {
        web_live: true,
        ..host
    };
    let later = FrameRequest {
        position_ms: 9_000,
        ..playing
    };
    assert!(behind.frame(&later).is_some());
    assert!(frames.take_wanted().is_empty());
}

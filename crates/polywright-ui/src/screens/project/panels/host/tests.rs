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
    cache.arrived(0, vec![(requests[0].key.clone(), slice.clone())]);
    assert_eq!(cache.resolve(&binding, &state), slice);
    assert!(cache.item("art/a").is_some());
    // Item and asset slices show their item; others show none.
    let one = Binding::new(Source::Item(ItemRef::parse("art/b")));
    let key = slice_key(&one, &state);
    cache.arrived(
        0,
        vec![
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
        ],
    );
    assert!(cache.item("art/b").is_some() && cache.item("art/z").is_none());
}

#[test]
fn the_cache_keeps_its_newest_slices() {
    let mut cache = SliceCache::default();
    let slices: Vec<(String, ModelSlice)> = (0..MAX_CACHED + 2)
        .map(|n| (format!("k{n}"), ModelSlice::Pending))
        .collect();
    cache.arrived(0, slices);
    cache.arrived(0, vec![("k5".to_owned(), ModelSlice::Pending)]);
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
    cache.arrived(
        0,
        vec![(
            slice_key(&binding, &state),
            ModelSlice::Collection {
                items: vec![pictured("a", "1")],
            },
        )],
    );
    let mut pictures = Pictures::default();
    let media = Media::default();
    let live = LiveFrames::default();
    let mut model = ModelSnapshot::default();
    model.kinds.insert(
        "art".to_owned(),
        KindView {
            schema: Some(json!({"type": "object"})),
            policy: EditPolicy::Locked,
            extends: Some("file".to_owned()),
        },
    );
    model
        .pickable
        .push("art", "art/a", "A", serde_json::Map::new());
    let going = [panel_spec::Action {
        key: panel_spec::ActionKey::command("command/tests"),
        state: panel_spec::ActionState::Running,
        title: "Tests".to_owned(),
        since_ms: 1,
        said: String::new(),
        output: String::new(),
        step: None,
    }];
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
            actions: &going,
            tasks: &[],
            sound: Default::default(),
        };
        // Lent as it is kept, never copied.
        assert!(std::ptr::eq(host.actions(), &going[..]));
        assert_eq!(host.kind_schema("art"), Some(json!({"type": "object"})));
        assert_eq!(host.kind_schema("none"), None);
        assert_eq!(host.kind_extends("art").as_deref(), Some("file"));
        assert_eq!(host.kind_extends("none"), None);
        assert_eq!(host.pickable("art", &serde_json::Map::new()).len(), 1);
        assert!(host.pickable("none", &serde_json::Map::new()).is_empty());
        assert!(
            host.pick_misfit("art", &serde_json::Map::new(), "art/a")
                .is_none()
        );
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
    // Told what its part's spec says before it arrives: pixel art keeps
    // its hard edges, and anything else is left to its size.
    let mut drawn = pictured("a", "1");
    drawn.specs.insert(
        "content".to_owned(),
        panel_spec::slice::SliceSpec {
            contract: panel_spec::contract::ContractRef::current(
                panel_spec::contract::Contract::Image,
            ),
            spec: json!({"width": 256, "height": 256, "pixel_art": true}),
            problems: Vec::new(),
            unmet: Vec::new(),
        },
    );
    pictures.told("art/a", "content", None);
    pictures.told("art/a", "content", Some(&pictured("a", "1")));
    assert!(pictures.pixel_art.is_empty());
    pictures.told("art/a", "content", Some(&drawn));
    assert_eq!(pictures.pixel_art.len(), 1);
    pictures.arrived(&egui, ("art/a", "content", Some("1")), Ok(image.clone()));
    // One never asked for is passed over.
    pictures.arrived(&egui, ("art/z", "content", Some("1")), Ok(image));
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
            actions: &[],
            tasks: &[],
            sound: Default::default(),
        };
        assert!(host.image("art/a", "content", 64).is_some());
        assert!(host.image_failure("art/a", "content").is_none());
        assert_eq!(host.image_size("art/a", "content"), Some([1, 1]));
    }
    // The same fingerprint keeps it; another drops it.
    pictures.follow(&cache);
    assert_eq!(pictures.pictures.borrow().len(), 1);
    cache.arrived(
        0,
        vec![(
            slice_key(&binding, &state),
            ModelSlice::Collection {
                items: vec![pictured("a", "2")],
            },
        )],
    );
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
            actions: &[],
            tasks: &[],
            sound: Default::default(),
        };
        assert_eq!(host.image("art/a", "content", 64), None);
    }
    let wrong = DecodedImage {
        width: 2,
        height: 2,
        rgba: Arc::from(vec![0u8; 3]),
    };
    pictures.arrived(&egui, ("art/a", "content", Some("2")), Ok(wrong));
    let host = UiHost {
        panel: "p",
        cache: &cache,
        pictures: &pictures,
        media: &media,
        frames: &VideoFrames::default(),
        web_live: false,
        live: &live,
        model: &model,
        actions: &[],
        tasks: &[],
        sound: Default::default(),
    };
    assert_eq!(host.raster("art/a", "content"), None);
    // Said as failed, not as still coming; a preview's frame is neither.
    assert!(host.image_failure("art/a", "content").is_some());
    assert!(host.image_failure("art/a", "").is_none());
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
        cache.arrived(0, vec![(slice_key(&binding, &state), slice)]);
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
        actions: &[],
        tasks: &[],
        sound: Default::default(),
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
        sound: None,
    };
    media.track_arrived(("art/a", "take", Some("s1")), Ok(track));
    // Answers for what was never asked are passed over.
    media.layer_arrived(("art/z", "content", "l1"), Err("no".to_owned()));
    media.track_arrived(("art/z", "take", None), Err("no".to_owned()));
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
        actions: &[],
        tasks: &[],
        sound: Default::default(),
    };
    assert_eq!(host.layer_raster("art/a", "content", "l1"), None);
    assert_eq!(host.duration_ms("art/a", "take"), None);
    assert_eq!(media.take_wanted().len(), 2);
    media.layer_arrived(("art/a", "content", "l1"), Err("gone".to_owned()));
    media.track_arrived(("art/a", "take", Some("s2")), Err("gone".to_owned()));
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
    cache.arrived(0, vec![(key, slice)]);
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
        actions: &[],
        tasks: &[],
        sound: Default::default(),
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
    frames.arrived(&egui, ("clip/a", "content", Some("v1")), 1_200, Ok(pixels));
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

#[test]
fn an_older_slice_is_dropped_and_an_untracked_one_is_asked_again() {
    let mut cache = SliceCache::default();
    let binding = items("art");
    let state = ViewState::default();
    let key = slice_key(&binding, &state);
    let showing = |sha: &str| ModelSlice::Collection {
        items: vec![pictured("a", sha)],
    };
    cache.arrived(5, vec![(key.clone(), showing("new"))]);
    // Read before the one kept: dropped. Read at the same generation:
    // it replaces it.
    cache.arrived(4, vec![(key.clone(), showing("old"))]);
    assert_eq!(cache.resolve(&binding, &state), showing("new"));
    cache.arrived(5, vec![(key.clone(), showing("same"))]);
    assert_eq!(cache.resolve(&binding, &state), showing("same"));
    // The worker stops keeping it live: it goes, and is asked again.
    assert!(!cache.untracked(&["other".to_owned()]));
    assert!(cache.untracked(std::slice::from_ref(&key)));
    assert!(cache.order.is_empty());
    assert_eq!(cache.resolve(&binding, &state), ModelSlice::Pending);
    assert!(cache.take_wanted("p").is_some());
    // Untracked while asked: asked again too.
    assert!(!cache.untracked(std::slice::from_ref(&key)));
    assert_eq!(cache.resolve(&binding, &state), ModelSlice::Pending);
    assert!(cache.take_wanted("p").is_some(), "asked again");
}

#[test]
fn two_slices_of_one_item_agree_on_its_newest_fingerprint() {
    let mut cache = SliceCache::default();
    let one = Binding::new(Source::Item(ItemRef::parse("art/a")));
    let state = ViewState::default();
    let collection = slice_key(&items("art"), &state);
    let single = slice_key(&one, &state);
    let item = |item| ModelSlice::Item { item };
    let all = |sha| ModelSlice::Collection {
        items: vec![pictured("a", sha)],
    };
    // The single slice is newer, though the collection arrived after.
    cache.arrived(7, vec![(single.clone(), item(pictured("a", "new")))]);
    cache.arrived(3, vec![(collection.clone(), all("old"))]);
    let sha = |cache: &SliceCache| cache.part("art/a", "content")?.sha256.clone();
    assert_eq!(sha(&cache).as_deref(), Some("new"));
    // Equal generations: the latest to arrive.
    cache.arrived(7, vec![(collection, all("latest"))]);
    assert_eq!(sha(&cache).as_deref(), Some("latest"));
    assert_eq!(cache.part("art/zz", "content"), None);
    // A slot of many files: its picture's fingerprint, not its index's.
    let mut sprite = pictured("s", "png");
    sprite.parts.insert(
        0,
        SlicePart {
            sha256: Some("json".to_owned()),
            ..SlicePart::made("content", "s.json", "application/json")
        },
    );
    cache.arrived(
        8,
        vec![(
            slice_key(&items("sprites"), &state),
            ModelSlice::Collection {
                items: vec![sprite],
            },
        )],
    );
    assert_eq!(
        cache.part("art/s", "content").unwrap().sha256.as_deref(),
        Some("png")
    );
    // A picture asked at the newest fingerprint is kept, frame after
    // frame, so it is asked once, not each frame.
    let mut pictures = Pictures::default();
    let (media, frames, live, model) = (
        Media::default(),
        VideoFrames::default(),
        LiveFrames::default(),
        ModelSnapshot::default(),
    );
    for _ in 0..3 {
        let host = UiHost {
            panel: "p",
            cache: &cache,
            pictures: &pictures,
            media: &media,
            frames: &frames,
            web_live: false,
            live: &live,
            model: &model,
            actions: &[],
            tasks: &[],
            sound: Default::default(),
        };
        assert_eq!(host.image("art/a", "content", 64), None);
        pictures.follow(&cache);
    }
    let asked = pictures.take_wanted("p");
    assert!(
        matches!(&asked[..], [PanelCommand::LoadPicture { sha256: Some(sha), .. }] if sha == "latest"),
        "{asked:?}"
    );
    // A picture no cached slice shows any more is kept.
    cache.untracked(&[single]);
    pictures.follow(&cache);
    assert_eq!(pictures.pictures.borrow().len(), 1);
}

#[test]
fn an_answer_to_an_older_ask_is_dropped() {
    let egui = Context::default();
    let mut cache = SliceCache::default();
    let binding = items("art");
    let state = ViewState::default();
    let key = slice_key(&binding, &state);
    let show = |cache: &mut SliceCache, generation, item: SliceItem| {
        let slice = ModelSlice::Collection { items: vec![item] };
        cache.arrived(generation, vec![(key.clone(), slice)]);
    };
    show(&mut cache, 1, layered("a", json!({}), "s1"));
    let mut pictures = Pictures::default();
    let (media, frames, live, model) = (
        Media::default(),
        VideoFrames::default(),
        LiveFrames::default(),
        ModelSnapshot::default(),
    );
    let ask = |cache: &SliceCache, pictures: &Pictures| {
        let host = UiHost {
            panel: "p",
            cache,
            pictures,
            media: &media,
            frames: &frames,
            web_live: false,
            live: &live,
            model: &model,
            actions: &[],
            tasks: &[],
            sound: Default::default(),
        };
        (
            host.image("art/a", "content", 64),
            host.duration_ms("art/a", "take"),
        )
    };
    assert_eq!(ask(&cache, &pictures), (None, None));
    let sent = media.take_wanted();
    assert!(
        sent.iter().any(|command| matches!(
            command,
            PanelCommand::LoadTrack { sha256: Some(sha), .. } if sha == "s1"
        )),
        "{sent:?}"
    );
    // Both change before their answers come back.
    let mut changed = layered("a", json!({}), "s2");
    changed.parts[0].sha256 = Some("2".to_owned());
    show(&mut cache, 2, changed);
    pictures.follow(&cache);
    assert_eq!(ask(&cache, &pictures), (None, None));
    let image = DecodedImage {
        width: 1,
        height: 1,
        rgba: Arc::from(vec![1u8, 2, 3, 4]),
    };
    let track = TrackInfo {
        duration_ms: Some(9),
        peaks: Vec::new(),
        sound: None,
    };
    pictures.arrived(&egui, ("art/a", "content", Some("1")), Ok(image.clone()));
    media.track_arrived(("art/a", "take", Some("s1")), Ok(track.clone()));
    assert_eq!(ask(&cache, &pictures), (None, None), "the old answers go");
    // A failed answer at the asked fingerprint clears the ask.
    pictures.arrived(&egui, ("art/a", "content", Some("2")), Err("no".to_owned()));
    assert!(matches!(
        pictures.pictures.borrow().values().next(),
        Some((_, Picture::Failed(_)))
    ));
    media.track_arrived(("art/a", "take", Some("s2")), Ok(track));
    assert_eq!(ask(&cache, &pictures), (None, Some(9)));
}

#[test]
fn an_agent_stands_where_its_newest_task_leaves_it() {
    let task: polywright_core::task::TaskRecord = serde_json::from_value(serde_json::json!({
        "id": "task_1",
        "specialist": "painter",
        "title": "Paint",
        "instructions": "Paint it",
        "workdir": "/p",
        "created_at": "2026-10-28T10:00:00Z",
        "status": {"state": "needs_attention", "reason": "approve"},
        "disposition": "pending",
    }))
    .unwrap();
    let cache = SliceCache::default();
    let (pictures, media) = (Pictures::default(), Media::default());
    let mut model = ModelSnapshot::default();
    model
        .unavailable
        .insert("singer".to_owned(), "no model sings".to_owned());
    model.unavailable.insert(
        "command/playtest".to_owned(),
        "godot isn't installed".to_owned(),
    );
    let live = LiveFrames::default();
    let tasks = [task];
    let host = UiHost {
        panel: "p",
        cache: &cache,
        pictures: &pictures,
        media: &media,
        frames: &VideoFrames::default(),
        web_live: false,
        live: &live,
        model: &model,
        actions: &[],
        tasks: &tasks,
        sound: Default::default(),
    };
    assert_eq!(host.agent_state("painter"), Some(ActionState::Waiting));
    assert_eq!(host.agent_state("nobody"), None);
    assert_eq!(host.agent_last_task("painter").as_deref(), Some("Paint"));
    assert_eq!(host.agent_last_task("nobody"), None);
    // Where an agent can't run, the worker said why.
    assert_eq!(
        host.agent_unavailable("singer").as_deref(),
        Some("no model sings")
    );
    assert_eq!(host.agent_unavailable("painter"), None);
    // And where a command can't.
    assert_eq!(
        host.command_unavailable("command/playtest").as_deref(),
        Some("godot isn't installed")
    );
    assert_eq!(host.command_unavailable("command/test"), None);
}

/// A task of `agent` called `title`, made at minute `at`, that ended as
/// `state` and filled `target` (`kind`, `id`) when it names one.
fn task_about(
    title: &str,
    at: u32,
    state: serde_json::Value,
    target: Option<(&str, &str)>,
) -> polywright_core::task::TaskRecord {
    let mut task = serde_json::json!({
        "id": format!("task_{at}"),
        "specialist": "pixel-artist",
        "title": title,
        "instructions": "Make it",
        "workdir": "/p",
        "created_at": format!("2026-10-29T12:{at:02}:00Z"),
        "status": state,
        "disposition": "pending",
    });
    if let Some((kind, id)) = target {
        task["landing"] = serde_json::json!({
            "files": [],
            "items": {"agent": "pixel-artist", "produces": [], "target": {"kind": kind, "id": id}},
        });
    }
    serde_json::from_value(task).unwrap()
}

#[test]
fn a_failure_about_items_the_panel_never_shows_is_not_its_agents_state_there() {
    // Live run 12's Character Sprites header said the Pixel Artist failed:
    // its newest task, the tileset's, which that panel never shows.
    let failed = serde_json::json!({"state": "failed", "message": "bad grid"});
    let done = serde_json::json!({"state": "succeeded"});
    let tasks = [
        task_about(
            "Slice: character/beetle",
            1,
            done,
            Some(("character", "beetle")),
        ),
        task_about(
            "Slice: tileset/pond-bank",
            2,
            failed.clone(),
            Some(("tileset", "pond-bank")),
        ),
    ];
    let mut cache = SliceCache::default();
    let binding = items("character");
    let state = ViewState::default();
    let beetle = SliceItem::new("character", "beetle");
    cache.arrived(
        0,
        vec![(
            slice_key(&binding, &state),
            ModelSlice::Collection {
                items: vec![beetle],
            },
        )],
    );
    let (pictures, media) = (Pictures::default(), Media::default());
    let (model, live, frames) = (
        ModelSnapshot::default(),
        LiveFrames::default(),
        VideoFrames::default(),
    );
    let host_of = |cache, tasks| UiHost {
        panel: "characters",
        cache,
        pictures: &pictures,
        media: &media,
        frames: &frames,
        web_live: false,
        live: &live,
        model: &model,
        actions: &[],
        tasks,
        sound: Default::default(),
    };
    let host = host_of(&cache, &tasks);
    assert_eq!(host.agent_state("pixel-artist"), Some(ActionState::Done));
    assert_eq!(
        host.agent_last_task("pixel-artist").as_deref(),
        Some("Slice: character/beetle")
    );
    // A panel showing the tileset says it failed.
    let mut both = SliceCache::default();
    let pond = SliceItem::new("tileset", "pond-bank");
    both.arrived(
        0,
        vec![(
            slice_key(&items("tileset"), &state),
            ModelSlice::Collection { items: vec![pond] },
        )],
    );
    let host = host_of(&both, &tasks);
    assert!(matches!(
        host.agent_state("pixel-artist"),
        Some(ActionState::Failed { .. })
    ));
    // A failure whose items aren't known still says so.
    let unknown = [task_about("Slice: code", 3, failed, None)];
    let host = host_of(&cache, &unknown);
    assert!(matches!(
        host.agent_state("pixel-artist"),
        Some(ActionState::Failed { .. })
    ));
}

/// A host over `cache` and `pictures`, for one question.
fn ask_host<T>(
    cache: &SliceCache,
    pictures: &Pictures,
    question: impl FnOnce(&UiHost<'_>) -> T,
) -> T {
    let (media, frames, live, model) = (
        Media::default(),
        VideoFrames::default(),
        LiveFrames::default(),
        ModelSnapshot::default(),
    );
    let host = UiHost {
        panel: "p",
        cache,
        pictures,
        media: &media,
        frames: &frames,
        web_live: false,
        live: &live,
        model: &model,
        actions: &[],
        tasks: &[],
        sound: Default::default(),
    };
    question(&host)
}

#[test]
fn asking_whether_a_picture_failed_never_starts_a_load() {
    let cache = SliceCache::default();
    let pictures = Pictures::default();
    let failure = ask_host(&cache, &pictures, |host| {
        host.image_failure("art/a", "content")
    });
    assert_eq!(failure, None);
    assert!(pictures.take_wanted("p").is_empty(), "nothing was asked");
    assert!(pictures.pictures.borrow().is_empty(), "no entry was made");
}

#[test]
fn a_failed_picture_keeps_the_workers_reason_and_is_asked_again_on_a_newer_slice() {
    let egui = Context::default();
    let mut cache = SliceCache::default();
    let binding = items("art");
    let state = ViewState::default();
    let key = slice_key(&binding, &state);
    let show = |cache: &mut SliceCache, generation| {
        let slice = ModelSlice::Collection {
            items: vec![pictured("a", "s1")],
        };
        cache.arrived(generation, vec![(key.clone(), slice)]);
    };
    show(&mut cache, 1);
    let mut pictures = Pictures::default();
    let image = |cache: &SliceCache, pictures: &Pictures| {
        ask_host(cache, pictures, |host| host.image("art/a", "content", 64))
    };
    assert_eq!(image(&cache, &pictures), None);
    assert_eq!(pictures.take_wanted("p").len(), 1);
    let at = ("art/a", "content", Some("s1"));
    pictures.arrived(&egui, at, Err("a.png is cut short.".to_owned()));
    let failure = |cache: &SliceCache, pictures: &Pictures| {
        ask_host(cache, pictures, |host| {
            host.image_failure("art/a", "content")
        })
    };
    assert_eq!(
        failure(&cache, &pictures).as_deref(),
        Some("a.png is cut short.")
    );
    // Seen again for the frames that follow: nothing is asked.
    assert_eq!(image(&cache, &pictures), None);
    assert!(pictures.take_wanted("p").is_empty());
    // A newer slice of the item at the same fingerprint: tried again, once.
    show(&mut cache, 2);
    pictures.follow(&cache);
    assert_eq!(failure(&cache, &pictures), None);
    assert_eq!(image(&cache, &pictures), None);
    let again = pictures.take_wanted("p");
    assert_eq!(again.len(), 1);
    assert!(matches!(
        &again[0],
        PanelCommand::LoadPicture { sha256: Some(sha), .. } if sha == "s1"
    ));
    // A decode that does not fit its size is a failure with a reason too.
    let wrong = DecodedImage {
        width: 2,
        height: 2,
        rgba: Arc::from(vec![0u8; 3]),
    };
    pictures.arrived(&egui, at, Ok(wrong));
    assert!(failure(&cache, &pictures).is_some());
    // A failure no slice shows is kept as it is.
    let empty = SliceCache::default();
    pictures.follow(&empty);
    assert!(failure(&empty, &pictures).is_some());
}

#[test]
fn a_video_that_can_not_be_decoded_is_failed_unless_a_web_view_plays_it() {
    let egui = eframe::egui::Context::default();
    let frames = VideoFrames::default();
    let at = ("clip/a", "content");
    frames.frame("p", at, None, (0, Pace::Still));
    frames.arrived(
        &egui,
        ("clip/a", "content", None),
        0,
        Err("no decoder".to_owned()),
    );
    let cache = SliceCache::default();
    let (pictures, media, live) = (Pictures::default(), Media::default(), LiveFrames::default());
    let model = ModelSnapshot::default();
    let host = |web_live| UiHost {
        cache: &cache,
        panel: "p",
        pictures: &pictures,
        media: &media,
        frames: &frames,
        web_live,
        live: &live,
        model: &model,
        actions: &[],
        tasks: &[],
        sound: Default::default(),
    };
    assert!(host(false).frames_failed("clip/a", "content"));
    // A live web view plays it whatever the decoder says.
    assert!(!host(true).frames_failed("clip/a", "content"));
}

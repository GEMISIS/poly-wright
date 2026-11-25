//! Videos' still frames: decoded once per file and time, decoded again
//! when the file changes, the oldest let go, failures said; and the
//! worker's answer to the panel's ask.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use panel_spec::slice::{Actor, Mutation, Origin};
use polywright_context::Envelope;
use polywright_core::worker::{Event, PanelCommand, PanelEvent};
use serde_json::json;

use super::*;
use crate::panel_host::tests::wait_for;
use crate::tests::support::{Rig, Unit};

/// A unit with a `clip` kind whose items have a `content` file, and
/// `clip/<id>` for each of `files` (id, path, bytes).
fn clips(files: &[(&str, &str, &[u8])]) -> Unit {
    let unit = Rig::new(Vec::new()).unit();
    let model = unit.service.model();
    let user = |mutation| Envelope::new(mutation, Actor::User, Origin::System);
    let kind = Mutation::RegisterType {
        kind: "clip".to_owned(),
        definition: json!({"name": "Clip", "parts": [{"name": "content", "accepts": ["*/*"]}]}),
    };
    model.apply(user(kind)).unwrap();
    for (id, path, bytes) in files {
        let full = unit.service.project.root.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(&full, bytes).unwrap();
        let create = Mutation::CreateItem {
            kind: "clip".to_owned(),
            id: Some((*id).to_owned()),
            fields: serde_json::Map::new(),
        };
        model.apply(user(create)).unwrap();
        let attach = Mutation::SetAsset {
            item: format!("clip/{id}"),
            slot: "content".to_owned(),
            path: (*path).to_owned(),
        };
        model.apply(user(attach)).unwrap();
    }
    unit
}

/// Frames from a fake decoder that counts its decodes: a 2x1 frame whose
/// first byte is the time in tenths of a second, or a failure for a file
/// named `broken.mp4`.
fn counted() -> (Frames, Arc<AtomicUsize>) {
    let decodes = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&decodes);
    let frames = Frames::with(Box::new(move |path, at_ms, max| {
        seen.fetch_add(1, Ordering::SeqCst);
        assert_eq!(max, Some((MAX_SIDE, MAX_SIDE)));
        if path.ends_with("broken.mp4") {
            return Err(FrameError::Decode("bad data".to_owned()));
        }
        Ok(Frame {
            width: 2,
            height: 1,
            rgba: vec![(at_ms / 100) as u8, 0, 0, 255, 0, 0, 0, 255],
        })
    }));
    (frames, decodes)
}

#[test]
fn a_build_that_reads_no_video_frames_says_so_plainly() {
    let unit = clips(&[("film", "media/film.mp4", b"one")]);
    let root = &unit.service.project.root;
    let frames = Frames::with(Box::new(|_, _, _| Err(FrameError::Unsupported)));
    let (why, there) = frames.load_path(root, "media/film.mp4", 0).unwrap_err();
    assert_eq!((why.as_str(), there), (VIDEO_NOT_HERE, true));
}

#[test]
fn a_frame_is_decoded_once_per_file_and_time() {
    let unit = clips(&[
        ("film", "media/film.mp4", b"one"),
        ("bad", "media/broken.mp4", b"two"),
    ]);
    let (root, store) = (&unit.service.project.root, unit.service.model());
    let (frames, decodes) = counted();
    let first = frames
        .load(root, store, "clip/film", "content", 300)
        .unwrap();
    assert_eq!((first.width, first.height, first.rgba[0]), (2, 1, 3));
    let again = frames
        .load(root, store, "clip/film", "content", 300)
        .unwrap();
    assert_eq!(again, first);
    assert_eq!(decodes.load(Ordering::SeqCst), 1, "kept");
    frames
        .load(root, store, "clip/film", "content", 400)
        .unwrap();
    assert_eq!(decodes.load(Ordering::SeqCst), 2, "another time");
    // An edited file is decoded again.
    std::fs::write(root.join("media/film.mp4"), b"longer now").unwrap();
    frames
        .load(root, store, "clip/film", "content", 300)
        .unwrap();
    assert_eq!(decodes.load(Ordering::SeqCst), 3, "a new fingerprint");
    // Past the most kept, the oldest goes.
    for step in 0..MAX_KEPT as u64 {
        frames
            .load(root, store, "clip/film", "content", 10_000 + step)
            .unwrap();
    }
    let before = decodes.load(Ordering::SeqCst);
    frames
        .load(root, store, "clip/film", "content", 400)
        .unwrap();
    assert_eq!(decodes.load(Ordering::SeqCst), before + 1, "let go");
    // What fails says why.
    let broken = frames
        .load(root, store, "clip/bad", "content", 0)
        .unwrap_err();
    assert!(
        broken.contains("media/broken.mp4") && broken.contains("bad data"),
        "{broken}"
    );
    for (item, slot, why) in [
        ("clip/gone", "content", "There is no item"),
        ("clip/film", "other", "has no other"),
    ] {
        let error = frames.load(root, store, item, slot, 0).unwrap_err();
        assert!(error.contains(why), "{error}");
    }
    std::fs::remove_file(root.join("media/film.mp4")).unwrap();
    let gone = frames
        .load(root, store, "clip/film", "content", 9_999)
        .unwrap_err();
    assert!(gone.contains("isn't made yet"), "{gone}");
}

#[test]
fn the_worker_answers_a_panels_ask_for_a_frame() {
    let unit = clips(&[]);
    unit.service.panel(PanelCommand::LoadFrame {
        panel: "clips".to_owned(),
        item: "clip/none".to_owned(),
        slot: "content".to_owned(),
        at_ms: 1_200,
        sha256: None,
    });
    let (at_ms, picture) = wait_for(&unit, "the frame", |event| match event {
        Event::Panel(PanelEvent::Frame { at_ms, picture, .. }) => Some((*at_ms, picture.clone())),
        _ => None,
    });
    assert_eq!(at_ms, 1_200);
    assert!(picture.is_err());
    unit.service.stop_panels();
}

#[cfg(target_os = "macos")]
#[test]
fn a_real_video_is_decoded_through_the_system() {
    let movie = include_bytes!("../../../../media-frames/tests/fixtures/red-blue.mp4");
    let unit = clips(&[("film", "media/film.mp4", movie)]);
    let (root, store) = (&unit.service.project.root, unit.service.model());
    let frame = Frames::default()
        .load(root, store, "clip/film", "content", 1_500)
        .unwrap();
    assert_eq!((frame.width, frame.height), (64, 48));
    assert!(frame.rgba[2] > 180, "blue in the second second");
}

#[test]
fn a_paged_document_s_frame_is_its_page_and_any_other_file_s_its_video_frame() {
    assert!(is_paged(Path::new("papers/tides.pdf")));
    assert!(is_paged(Path::new("papers/TIDES.PDF")));
    assert!(!is_paged(Path::new("film/a.mp4")));
    assert!(!is_paged(Path::new("pdf")));
    // Each is asked of its own reader, which says first when the file is
    // not there: the same on every system.
    let gone = Path::new("/nowhere/tides.pdf");
    assert_eq!(
        decode(gone, 3 * PAGE_MS, None),
        Err(FrameError::NotFound(gone.to_owned()))
    );
    assert_eq!(
        decode(gone, u64::MAX, Some((8, 8))),
        Err(FrameError::NotFound(gone.to_owned()))
    );
    let clip = Path::new("/nowhere/a.mp4");
    assert_eq!(
        decode(clip, 0, None),
        Err(FrameError::NotFound(clip.to_owned()))
    );
}

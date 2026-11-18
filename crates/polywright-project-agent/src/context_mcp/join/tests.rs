//! A run's segments of a part, joined into the part's file in its copy.

use std::path::Path;
use std::time::Duration;

use polywright_context::backend::FsItems;
use polywright_context::join::wav;
use polywright_context::kind::KindDef;
use polywright_context::stage::StagedRun;
use polywright_context::testing::Seed;
use serde_json::{Value, json};

use super::*;
use crate::context_mcp::tests::{Fixture, fixture};
use crate::made_desk::{MadeAnswer, request_id, write_answer};

/// The fixture with Hop's kinds and items, a cutscene kind whose clip runs
/// 3 s, and a desk that proposes changes to them.
fn hop() -> Fixture {
    use crate::tests::wrong_files::{hop_items, hop_kinds};
    let f = fixture();
    let items = FsItems::new(f.root());
    for kind in hop_kinds() {
        items.save_kind(&kind).unwrap();
    }
    let cutscene = "id: cutscene\nname: Cutscene\nparts:\n  - { name: clip, accepts: [\"video/*\"], contract: video@1, spec: { seconds: 3, width: 64, height: 48 } }\n";
    let cutscene: KindDef = panel_spec::yaml::from_yaml(cutscene).unwrap();
    items.save_kind(&cutscene).unwrap();
    for item in hop_items() {
        items.save_item(&item).unwrap();
    }
    f.desk(|desk| {
        for item in hop_items() {
            desk.scope.mutate_items.insert(item.key().to_string());
        }
        desk.scope.create_kinds.insert("cutscene".to_owned());
    });
    f
}

/// The service's answer for `made` in the fixture's run: a file is left
/// at once (one asked for by its sha256 is kept), a refusal is given when
/// it is asked, since asking clears it.
fn made(f: &Fixture, made: &str, bytes: Result<Vec<u8>, &str>) {
    let staged = StagedRun::new(f.root(), &f.site.run);
    match bytes {
        Ok(bytes) => {
            let answer = MadeAnswer {
                made: made.to_owned(),
                error: None,
            };
            write_answer(staged.dir(), &request_id(made), &answer, Some(&bytes));
        }
        Err(why) => crate::tests::support::serve_when_asked(
            staged.dir().to_path_buf(),
            made,
            None,
            Some(why.to_owned()),
        ),
    }
}

/// `seconds` of a quiet tone at 8000 Hz, as a WAV.
fn tone(seconds: f32) -> Vec<u8> {
    let frames = (seconds * 8_000.0) as usize;
    let samples: Vec<f32> = (0..frames)
        .map(|at| 0.3 * (at as f32 * 0.2).sin())
        .collect();
    wav(&samples, 1, 8_000)
}

/// A segment's made entry: its sha256, `n` over.
fn sha(n: u8) -> String {
    format!("{n:02x}").repeat(32)
}

/// The join's call for level one's music of `segments`.
fn music(segments: &[String]) -> Value {
    json!({"item": "level/one", "slot": "music", "segments": segments})
}

#[test]
fn a_runs_segments_join_into_its_items_part_file_in_its_copy() {
    let f = hop();
    made(&f, &sha(1), Ok(tone(30.0)));
    made(&f, &sha(2), Ok(tone(30.0)));
    let (answer, error) = f.call(JOIN_TOOL, music(&[sha(1), sha(2)]));
    assert!(!error, "{answer}");
    assert_eq!(answer["joined"], ".pw-joined/level/one/music.wav");
    assert_eq!(answer["part"], "level/one's music");
    let report = &answer["report"];
    assert_eq!(report["segments"], json!([30.0, 30.0]));
    assert_eq!(report["seams"].as_array().unwrap().len(), 1);
    assert_eq!(report["target"], 60.0);
    assert_eq!(report["seconds"], 59.95);
    assert_eq!(report["short"], 0.05);
    let joined = f.workspace.path().join(".pw-joined/level/one/music.wav");
    let facts = polywright_context::measure::facts_of(&joined, "audio/wav").unwrap();
    assert_eq!(facts.seconds(), Some(59.95));
    // The call's own copies of the segments are gone.
    let staged = StagedRun::new(f.root(), &f.site.run);
    let left: Vec<String> = std::fs::read_dir(staged.dir())
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("join-"))
        .collect();
    assert_eq!(left, Vec::<String>::new());
}

#[test]
fn two_joins_at_once_keep_their_segments_apart() {
    assert_ne!(scratch_name("music"), scratch_name("music"));
    assert!(scratch_name("music").starts_with("join-music-"));
}

#[cfg(target_os = "macos")]
#[test]
fn a_runs_clips_join_cut_to_cut_at_the_length_their_part_asks() {
    let f = hop();
    let clip = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../media-frames/tests/fixtures/red-blue.mp4"),
    )
    .unwrap();
    made(&f, &sha(3), Ok(clip.clone()));
    made(&f, &sha(4), Ok(clip));
    let args = json!({"item": "cutscene/intro", "slot": "clip", "segments": [sha(3), sha(4)]});
    let (answer, error) = f.call(JOIN_TOOL, args);
    assert!(!error, "{answer}");
    assert_eq!(answer["joined"], ".pw-joined/cutscene/intro/clip.mp4");
    assert_eq!(answer["report"]["seconds"], 3.0);
    assert_eq!(answer["report"]["trimmed"], 1.0);
}

#[test]
fn a_join_is_refused_with_what_to_do() {
    let f = hop();
    // Nothing, or more than the most segments, is no join.
    assert_eq!(f.refused(JOIN_TOOL, music(&[])), "SchemaViolation");
    let many: Vec<String> = (0..=MOST as u8).map(sha).collect();
    assert_eq!(f.refused(JOIN_TOOL, music(&many)), "SchemaViolation");
    // A segment named any way but its sha256: only a stored part's hash
    // reaches a segment outside the made region.
    let (named, error) = f.call(JOIN_TOOL, music(&[sha(1), "seg-2.wav".to_owned()]));
    assert!(error);
    let said = named["error"]["message"].as_str().unwrap();
    assert!(
        said.starts_with("segment 2 is \"seg-2.wav\": name each segment by its sha256"),
        "{said}"
    );
    // A part that is no sound or clip.
    let map = json!({"item": "level/one", "slot": "map", "segments": [sha(1)]});
    assert_eq!(f.refused(JOIN_TOOL, map), "BindingUnresolvable");
    let nothing = json!({"item": "level/one", "slot": "nothing", "segments": [sha(1)]});
    assert_eq!(f.refused(JOIN_TOOL, nothing), "BindingUnresolvable");
    // An item the run may not change, as a proposal is.
    let other = json!({"item": "level/new", "slot": "music", "segments": [sha(1)]});
    assert_eq!(f.refused(JOIN_TOOL, other), "OutOfScope");
    // A segment the run didn't make, named.
    made(&f, &sha(5), Err("not something this run made"));
    let (lost, error) = f.call(JOIN_TOOL, music(&[sha(5)]));
    assert!(error);
    let said = lost["error"]["message"].as_str().unwrap();
    assert!(said.starts_with("segment 1: not something"), "{said}");
    // Segments that can't be joined say why.
    made(&f, &sha(6), Ok(b"not a sound".to_vec()));
    assert_eq!(f.refused(JOIN_TOOL, music(&[sha(6)])), "AssetUnavailable");
    // A bad item is refused as every tool refuses one.
    let bad = json!({"item": "Not An Item", "slot": "music", "segments": [sha(1)]});
    assert_eq!(f.refused(JOIN_TOOL, bad), "BindingUnresolvable");
}

#[test]
fn a_run_changes_only_what_its_scope_lets_it() {
    let key = |text: &str| ItemKey::parse(text).unwrap();
    let mut scope = RunScope::default();
    assert!(!may_change(&scope, &key("level/one"), true));
    scope.create_kinds.insert("level".to_owned());
    assert!(may_change(&scope, &key("level/two"), false));
    assert!(!may_change(&scope, &key("level/one"), true));
    scope.mutate_kinds.insert("level".to_owned());
    assert!(may_change(&scope, &key("level/one"), true));
    let mut one = RunScope::default();
    one.mutate_items.insert("level/one".to_owned());
    assert!(may_change(&one, &key("level/one"), true));
}

#[test]
fn a_join_with_nowhere_to_write_is_refused() {
    let f = hop();
    made(&f, &sha(1), Ok(tone(1.0)));
    // No copy of the project.
    f.desk(|desk| {
        desk.scope.mutate_items.insert("level/one".to_owned());
        desk.workspace = None;
    });
    let code = f.refused(JOIN_TOOL, music(&[sha(1)]));
    assert_eq!(code, "MutationNotPermitted");
    // A copy whose joined folder can't be made.
    f.desk(|desk| {
        desk.scope.mutate_items.insert("level/one".to_owned());
    });
    std::fs::write(f.workspace.path().join(JOINED), "a file").unwrap();
    let code = f.refused(JOIN_TOOL, music(&[sha(1)]));
    assert_eq!(code, "MutationNotPermitted");
    // A run whose own folder can't keep the segments.
    std::fs::remove_file(f.workspace.path().join(JOINED)).unwrap();
    let staged = StagedRun::new(f.root(), &f.site.run);
    let file = tempfile::NamedTempFile::new().unwrap();
    let run = Run::open(&f.site).unwrap();
    let scratch = (file.path().join("join"), Media::Audio, "wav");
    let kept = fetch(
        &run,
        (&[sha(1)], &[false]),
        (&scratch.0, scratch.1, scratch.2),
        Duration::ZERO,
    );
    assert_eq!(kept.unwrap_err().code, ErrorCode::MutationNotPermitted);
    assert!(staged.dir().exists());
}

#[test]
fn a_refusal_given_after_the_request_was_left_is_what_the_join_reports() {
    let f = hop();
    let run = Run::open(&f.site).unwrap();
    let staged = StagedRun::new(f.root(), &f.site.run);
    let segment = sha(8);
    let scratch = (staged.dir().join("join"), Media::Audio, "wav");
    // The request is left as the join leaves it, and the service refuses
    // it before the join waits.
    made_desk::post(staged.dir(), &segment).unwrap();
    let refusal = MadeAnswer {
        made: segment.clone(),
        error: Some("not something this run made".to_owned()),
    };
    write_answer(staged.dir(), &request_id(&segment), &refusal, None);
    let said = fetch(
        &run,
        (std::slice::from_ref(&segment), &[true]),
        (&scratch.0, scratch.1, scratch.2),
        Duration::ZERO,
    )
    .unwrap_err();
    assert_eq!(said.message, "segment 1: not something this run made");
    assert!(made_desk::requests(staged.dir()).is_empty(), "asked again");
    // A request that wasn't left is asked, which clears the refusal.
    let again = fetch(
        &run,
        (std::slice::from_ref(&segment), &[false]),
        (&scratch.0, scratch.1, scratch.2),
        Duration::ZERO,
    )
    .unwrap_err();
    assert!(
        again.message.ends_with("wasn't fetched in time"),
        "{again:?}"
    );
    assert_eq!(made_desk::requests(staged.dir()).len(), 1);
}

#[test]
fn a_request_that_could_not_be_left_is_asked_again_and_its_failure_said() {
    let f = hop();
    let run = Run::open(&f.site).unwrap();
    let staged = StagedRun::new(f.root(), &f.site.run);
    std::fs::create_dir_all(staged.dir()).unwrap();
    std::fs::write(staged.dir().join(made_desk::MADE_DIR), "a file").unwrap();
    let refused = media_join(&run, &music(&[sha(9)]), Duration::ZERO).unwrap_err();
    assert!(
        refused
            .message
            .starts_with("segment 1: the made file couldn't be asked for"),
        "{}",
        refused.message
    );
}

#[test]
fn a_segment_not_fetched_in_time_can_be_asked_for_again() {
    let f = hop();
    let run = Run::open(&f.site).unwrap();
    let args = music(&[sha(7)]);
    let refused = media_join(&run, &args, Duration::ZERO).unwrap_err();
    assert!(
        refused.message.contains("wasn't fetched in time"),
        "{}",
        refused.message
    );
    // The service answers late; asked again, it is joined.
    made(&f, &sha(7), Ok(tone(2.0)));
    let joined = media_join(&run, &args, Duration::ZERO).unwrap();
    let text = joined["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("level/one's music"), "{text}");
}

#[test]
fn a_part_joins_as_a_wav_or_an_mp4_by_its_contract() {
    let audio = joined_as(Contract::Audio, &json!({"seconds": 4}));
    assert_eq!(audio, Some((Media::Audio, Some(4.0), "wav")));
    let video = joined_as(
        Contract::Video,
        &json!({"seconds": 8, "width": 64, "height": 48}),
    );
    assert_eq!(video, Some((Media::Video, Some(8.0), "mp4")));
    assert_eq!(joined_as(Contract::Image, &json!({})), None);
    // A spec that isn't one is nothing to join at.
    assert_eq!(joined_as(Contract::Audio, &json!(3)), None);
    assert_eq!(joined_as(Contract::Video, &json!(3)), None);
}

#[test]
fn arguments_that_dont_fit_are_refused() {
    let f = hop();
    let run = Run::open(&f.site).unwrap();
    let args = json!({"item": "level/one", "slot": "music", "segments": [], "seconds": 3});
    let refused = media_join(&run, &args, Duration::ZERO).unwrap_err();
    assert_eq!(refused.code, ErrorCode::SchemaViolation);
}

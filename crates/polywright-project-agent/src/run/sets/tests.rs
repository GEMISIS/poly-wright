//! The pieces of a set block's run that need no service: what a worker's
//! failure says, where a file is kept, what a join made in words, and how
//! many segments a length is made in. The runs themselves, from a dispatch
//! to what lands, are `crate::tests::hooked_sets`.

use polywright_backend::{InputValue as Sent, RunOutputs, RunStanding};
use polywright_context::join::{Report, Seam};
use polywright_core::capability::limits::Ceiling;
use polywright_core::item::ItemKey;
use polywright_core::kind::{KindCatalog, KindDef};

use super::long::joined_line;
use super::*;

/// What a worker's run handed back, standing as `standing`.
fn standing(standing: RunStanding) -> RunOutputs {
    RunOutputs {
        run_id: "worker-1".to_owned(),
        standing,
        answer: None,
        artifacts: Vec::new(),
        segment: 1,
        segment_artifacts: Vec::new(),
    }
}

#[test]
fn a_worker_that_handed_back_nothing_says_how_its_run_ended() {
    let said = |run| none_from("walk frame 2", "image", &standing(run));
    assert_eq!(
        said(RunStanding::Failed(Some("the model refused".to_owned()))),
        "walk frame 2's worker handed back no image: it failed (the model refused)."
    );
    assert_eq!(
        said(RunStanding::Failed(None)),
        "walk frame 2's worker handed back no image: it failed."
    );
    assert_eq!(
        said(RunStanding::Cancelled),
        "walk frame 2's worker handed back no image: it was stopped."
    );
    assert_eq!(
        said(RunStanding::Done),
        "walk frame 2's worker handed back no image."
    );
}

#[test]
fn a_file_is_kept_where_landing_reads_it_or_its_failure_is_said() {
    let dir = tempfile::tempdir().unwrap();
    let mut notes = Vec::new();
    put(dir.path(), ".pw-animation/walk-1.png", b"one", &mut notes);
    assert_eq!(
        std::fs::read(dir.path().join(".pw-animation/walk-1.png")).unwrap(),
        b"one"
    );
    assert!(notes.is_empty());
    // A file where its folder should be: nothing can be kept under it.
    std::fs::write(dir.path().join(".pw-pieces"), b"in the way").unwrap();
    put(dir.path(), ".pw-pieces/1.png", b"two", &mut notes);
    assert_eq!(notes.len(), 1);
    assert!(
        notes[0].starts_with("PolyWright couldn't keep .pw-pieces/1.png: "),
        "{notes:?}"
    );
}

#[test]
fn what_a_run_draws_from_is_the_staged_file_under_the_sets_folder() {
    assert_eq!(
        drawn_from(".pw-animation/old/walk-2.png", ".pw-animation"),
        ".pw-sets/old/walk-2.png"
    );
    assert_eq!(
        drawn_from("/elsewhere.png", ".pw-pieces"),
        ".pw-sets/elsewhere.png"
    );
    assert_eq!(
        record(vec![("id", Sent::text("walk-1")), ("frame", Sent::Int(1))]),
        Sent::Record(
            [
                ("frame".to_owned(), Sent::Int(1)),
                ("id".to_owned(), Sent::text("walk-1")),
            ]
            .into()
        )
    );
}

/// A join of three segments to 90 s, its seams as `seams`.
fn report(seams: &[(f64, u64)], (trimmed, short): (f64, f64)) -> Report {
    Report {
        mime: "audio/wav".to_owned(),
        seconds: 90.0,
        segments: vec![30.0, 30.0, 30.0],
        seams: seams
            .iter()
            .zip(1..)
            .map(|((at, crossfade_ms), after)| Seam {
                after,
                at: *at,
                crossfade_ms: *crossfade_ms,
            })
            .collect(),
        target: Some(90.0),
        trimmed,
        short,
    }
}

#[test]
fn a_join_says_its_length_its_seams_and_what_was_cut_or_is_missing() {
    let said = |report: &Report| joined_line("level/one's music", 3, report);
    assert_eq!(
        said(&report(&[(30.0, 50), (60.0, 50)], (2.5, 0.0))),
        "Joined level/one's music from 3 segments in order: 90.0 s, its seams at 30.0 s (50 ms \
         crossfade), 60.0 s (50 ms crossfade), cut by 2.5 s to stop at 90 s."
    );
    assert_eq!(
        said(&report(&[(30.0, 0)], (0.0, 4.0))),
        "Joined level/one's music from 3 segments in order: 90.0 s, its seams at 30.0 s (a \
         cut), 4.0 s short of the 90 s asked."
    );
    let alone = Report {
        target: None,
        ..report(&[], (0.0, 0.0))
    };
    assert_eq!(
        said(&alone),
        "Joined level/one's music from 3 segments in order: 90.0 s."
    );
}

/// A level whose music asks 90 s, whose jingle asks no length, and whose
/// ambience asks an hour.
fn level() -> KindCatalog {
    let def: KindDef = toml::from_str(
        r#"
id = "level"
name = "Level"
[[parts]]
name = "music"
accepts = ["audio/*"]
purpose = "music"
contract = "audio@1"
spec = { seconds = 90 }
[[parts]]
name = "jingle"
accepts = ["audio/*"]
purpose = "music"
[[parts]]
name = "ambience"
accepts = ["audio/*"]
purpose = "music"
contract = "audio@1"
spec = { seconds = 3600 }
"#,
    )
    .unwrap();
    KindCatalog::with_project(vec![def]).0
}

/// The segments a long block makes `piece` of the level in, as `ceilings`
/// say one request makes.
fn segments(piece: &str, ceilings: &[Ceiling]) -> Result<Vec<(String, u32)>, String> {
    let catalog = level();
    let target = ItemKey::parse("level/one").unwrap();
    let asked = Asked {
        agent: "composer",
        blueprint: "polywright-make-long-music",
        target: &target,
        piece,
    };
    let planned = super::long::plan((&catalog, Some(&target), None), ceilings, &asked);
    planned.map(|job| match job {
        Job::Long(segments) => segments,
        other => panic!("{other:?}"),
    })
}

#[test]
fn a_length_is_made_in_as_many_segments_as_one_request_makes_and_no_more() {
    let music = |seconds| Ceiling {
        mime: "audio/*".to_owned(),
        purpose: Some("music".to_owned()),
        seconds,
    };
    let seg = |n: u32, seconds| (format!("segment-{n}"), seconds);
    assert_eq!(
        segments("music", &[music(30.0)]),
        Ok(vec![seg(1, 30), seg(2, 30), seg(3, 30)])
    );
    assert_eq!(
        segments("music", &[music(40.0)]),
        Ok(vec![seg(1, 30), seg(2, 30), seg(3, 30)])
    );
    // Nothing known to be short: one segment, the whole length.
    assert_eq!(segments("music", &[]), Ok(vec![seg(1, 90)]));
    assert_eq!(
        segments("ambience", &[music(30.0)]),
        Err(
            "\"composer\" can't start on level/one: its `ambience` asks 3600 s, 120 segments of \
             the most one request was seen to make, and a part is made in at most 10: ask for a \
             shorter one"
                .to_owned()
        )
    );
    assert_eq!(
        segments("jingle", &[]),
        Err(
            "\"composer\" can't start on level/one: its `jingle` asks no length, so there is \
             nothing to make in segments: give its spec one, or hook the agent up to the block \
             that makes one of the length its model makes"
                .to_owned()
        )
    );
}

#[test]
fn a_long_block_s_segments_are_sent_as_records_in_order() {
    let handed = super::long::hand(vec![
        ("segment-1".to_owned(), 30),
        ("segment-2".to_owned(), 30),
    ]);
    let segment = |n: i64| {
        record(vec![
            ("id", Sent::text(&format!("segment-{n}"))),
            ("n", Sent::Int(n)),
            ("of", Sent::Int(2)),
            ("seconds", Sent::Int(30)),
        ])
    };
    assert_eq!(
        handed,
        Handed {
            inputs: vec![TaskInput::new(
                "segments",
                Sent::List(vec![segment(1), segment(2)])
            )],
            items: vec!["segment-1".to_owned(), "segment-2".to_owned()],
        }
    );
}

/// A run below a long block's that made `item`, handing back its sound.
fn segment(item: &str) -> ChildOutputs {
    ChildOutputs {
        parent_id: "run".to_owned(),
        work_item: Some(item.to_owned()),
        blueprint: "polywright-make-music".to_owned(),
        outputs: RunOutputs {
            artifacts: vec![polywright_backend::RunArtifact {
                name: "audio".to_owned(),
                mime_type: "audio/wav".to_owned(),
                path: format!("{item}.wav"),
                sha256: None,
                size: None,
            }],
            ..standing(RunStanding::Done)
        },
    }
}

#[test]
fn an_item_no_worker_made_is_said_and_a_file_that_cant_be_kept_is_left_out() {
    let unit = crate::tests::support::Rig::new(Vec::new()).unit();
    let dir = tempfile::tempdir().unwrap();
    let piece = polywright_core::kind::pieces::Piece {
        n: 1,
        name: None,
        path: "art/sheet.png".to_owned(),
        shape: None,
        look: String::new(),
    };
    let job = PiecesJob {
        kind: polywright_core::kind::KindId::new("tileset").unwrap(),
        slot: "sheet".to_owned(),
        count: 1,
        pieces: vec![piece],
        files: Vec::new(),
        rules: String::new(),
        sheet: None,
        backdrop: String::new(),
    };
    // A piece whose spec gives it no shape is sent with none.
    let sent = super::pieces::hand(job.clone(), &mut ItemPlan::default());
    let shapes = |record: &Sent| match record {
        Sent::Record(fields) => fields.contains_key("shape"),
        _ => true,
    };
    let records = match &sent.inputs[1].value {
        Sent::List(records) => records.clone(),
        _ => Vec::new(),
    };
    assert_eq!(records.len(), 1);
    assert!(!records.iter().any(shapes));
    let pieces = blocks::block(blocks::MAKE_PIECES_ID).unwrap();
    let ran = Ran::of(&[], pieces.workers().unwrap());
    let mut notes = Vec::new();
    let handed = unit
        .service
        .stage_pieces(dir.path(), &job, &ran, &mut notes);
    assert_eq!(handed, [("piece-1".to_owned(), "piece 1".to_owned())]);
    assert_eq!(
        notes,
        ["piece 1 was never handed to a worker, so nothing was made of it."]
    );
    // A segment made, where its file can't be kept, and one never made:
    // nothing is left to join.
    std::fs::write(dir.path().join(SETS_FOLDER), b"in the way").unwrap();
    let wav = crate::tests::wrong_files::wav(1.0);
    unit.rig.backend.inner.on_run_file(Ok(wav));
    let children = [segment("segment-1")];
    let music = blocks::block(blocks::MAKE_LONG_MUSIC_ID).unwrap();
    let ran = Ran::of(&children, music.workers().unwrap());
    let plan = ItemPlan {
        target: Some(ItemKey::parse("sound/theme").unwrap()),
        slot: Some("audio".to_owned()),
        ..ItemPlan::default()
    };
    let hooked = HookedRun {
        items: vec!["segment-1".to_owned(), "segment-2".to_owned()],
        ..HookedRun::default()
    };
    let mut notes = Vec::new();
    let joined = blocks::Joined::Audio;
    let handed =
        unit.service
            .join_segments(dir.path(), (&plan, &hooked), (joined, &ran), &mut notes);
    assert_eq!(handed.len(), 2);
    assert_eq!(notes.len(), 3, "{notes:#?}");
    assert!(
        notes[0].starts_with("PolyWright couldn't keep 1.wav: "),
        "{notes:#?}"
    );
    assert_eq!(
        notes[1],
        "segment 2 was never handed to a worker, so nothing was made of it."
    );
    assert_eq!(
        notes[2],
        "sound/theme's audio wasn't joined from its segments: there are no segments to join"
    );
}

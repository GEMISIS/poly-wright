//! A sheet's frames cut out and seated together.

use super::*;

/// The live run of 2026-11-19's Moss Slime run row, as it landed: six 32
/// by 32 frames, each fitted on its own.
const SLIME_RUN: &[u8] = include_bytes!("../fixtures/moss-slime-run.png");

/// The same run's Fiona run row.
const FIONA_RUN: &[u8] = include_bytes!("../fixtures/fiona-run.png");

const WHITE: [u8; 4] = [255, 255, 255, 255];
const RED: [u8; 4] = [200, 30, 30, 255];

fn spec(side: u32, pixel_art: bool) -> ImageSpec {
    ImageSpec {
        width: side,
        height: side,
        alpha: true,
        pixel_art,
    }
}

/// A 64 pixel white picture with a red box at each of `boxes` (left, top,
/// width, height).
fn picture(boxes: &[(u32, u32, u32, u32)]) -> DynamicImage {
    let mut pixels = RgbaImage::from_pixel(64, 64, Rgba(WHITE));
    for &(left, top, width, height) in boxes {
        for y in top..top + height {
            for x in left..left + width {
                pixels.put_pixel(x, y, Rgba(RED));
            }
        }
    }
    DynamicImage::ImageRgba8(pixels)
}

fn cut_box(at: (u32, u32, u32, u32)) -> CutOut {
    cut(&picture(&[at])).unwrap()
}

/// `cuts` seated: the first the key pose when `keyed`, the rest frames of
/// state 0.
fn seated(cuts: &[CutOut], keyed: bool, spec: &ImageSpec) -> Vec<Seated> {
    let members: Vec<Member<'_>> = cuts
        .iter()
        .enumerate()
        .map(|(at, cut)| Member {
            cut,
            state: (!keyed || at > 0).then_some(0),
            alone: false,
            was: None,
        })
        .collect();
    seat(&members, (None, &[]), spec)
}

/// Where each seated picture's drawing is: left, top, width and height.
fn boxes(seated: &[Seated]) -> Vec<(u32, u32, u32, u32)> {
    seated
        .iter()
        .map(|seated| bounds(&seated.picture).unwrap())
        .collect()
}

/// The frames of a `side` wide strip of them.
fn frames(strip: &[u8], side: u32) -> Vec<DynamicImage> {
    let strip = image::load_from_memory(strip).unwrap().to_rgba8();
    (0..strip.width() / side)
        .map(|at| {
            let frame = image::imageops::crop_imm(&strip, at * side, 0, side, side).to_image();
            DynamicImage::ImageRgba8(frame)
        })
        .collect()
}

#[test]
fn a_sheet_s_frames_keep_the_key_pose_s_scale_and_stand_on_the_bottom_centre() {
    // The key pose, 16 by 32, fits a 16 pixel cell at half; a frame of its
    // size drawn elsewhere across the picture, a crouch half as tall and a
    // lunge twice as wide all keep that half, each on the bottom edge,
    // centred.
    let cuts = [
        cut_box((24, 16, 16, 32)),
        cut_box((4, 16, 16, 32)),
        cut_box((40, 32, 16, 16)),
        cut_box((10, 24, 32, 24)),
    ];
    let seated = seated(&cuts, true, &spec(16, true));
    assert_eq!(
        boxes(&seated),
        [(4, 0, 8, 16), (4, 0, 8, 16), (4, 8, 8, 8), (0, 4, 16, 12)]
    );
    assert!(seated.iter().all(|seated| seated.over.is_none()));
    // Each cell is the spec's size, the subject its own colour.
    assert_eq!(seated[2].picture.dimensions(), (16, 16));
    assert_eq!(seated[2].picture.get_pixel(7, 13), &Rgba(RED));
}

#[test]
fn a_frame_wider_than_the_key_pose_allows_shrinks_every_frame_alike() {
    // The key pose is 32 tall, so alone it would fill the cell's height; a
    // frame 40 wide needs more room, and all three are scaled as it is.
    let cuts = [
        cut_box((24, 16, 16, 32)),
        cut_box((12, 16, 40, 32)),
        cut_box((24, 16, 16, 32)),
    ];
    let seated = seated(&cuts, true, &spec(32, true));
    assert_eq!(
        boxes(&seated),
        [(10, 6, 13, 26), (0, 6, 32, 26), (10, 6, 13, 26)]
    );
}

#[test]
fn a_state_whose_frames_travel_keeps_its_rise_and_drift_is_flattened() {
    let key = cut_box((24, 16, 16, 32));
    // A jump: a crouch on the ground, a peak 10 pixels up, a landing.
    let jump = [
        cut_box((24, 44, 16, 16)),
        cut_box((24, 34, 16, 16)),
        cut_box((24, 44, 16, 16)),
    ];
    // An idle drawn two pixels higher in one picture: the model's drift.
    let idle = [cut_box((24, 16, 16, 32)), cut_box((24, 14, 16, 32))];
    let mut members = vec![Member {
        cut: &key,
        state: None,
        alone: false,
        was: None,
    }];
    members.extend(jump.iter().map(|cut| Member {
        cut,
        state: Some(0),
        alone: false,
        was: None,
    }));
    members.extend(idle.iter().map(|cut| Member {
        cut,
        state: Some(1),
        alone: false,
        was: None,
    }));
    let seated = seat(&members, (None, &[]), &spec(32, true));
    assert_eq!(
        boxes(&seated),
        [
            (8, 0, 16, 32),
            (8, 16, 16, 16),
            (8, 6, 16, 16),
            (8, 16, 16, 16),
            (8, 0, 16, 32),
            (8, 0, 16, 32),
        ]
    );
}

#[test]
fn a_rise_is_kept_only_as_far_as_the_cell_has_room_over_the_frame() {
    // The peak stands 30 pixels up in its picture: more than the cell has
    // over a frame that tall, so it stops at the cell's top.
    let cuts = [
        cut_box((24, 16, 16, 32)),
        cut_box((24, 40, 16, 24)),
        cut_box((24, 10, 16, 24)),
    ];
    let seated = seated(&cuts, true, &spec(16, true));
    assert_eq!(
        boxes(&seated),
        [(4, 0, 8, 16), (4, 4, 8, 12), (4, 0, 8, 12)]
    );
}

#[test]
fn a_frame_far_too_large_is_fitted_on_its_own_and_said() {
    let cuts = [
        cut_box((24, 16, 16, 32)),
        cut_box((2, 2, 60, 60)),
        cut_box((24, 16, 16, 32)),
    ];
    let seated = seated(&cuts, true, &spec(16, true));
    // The others keep the key pose's scale; the large one fills its cell.
    assert_eq!(
        boxes(&seated),
        [(4, 0, 8, 16), (0, 0, 16, 16), (4, 0, 8, 16)]
    );
    let over: Vec<Option<String>> = seated
        .iter()
        .map(|seated| seated.over.map(|over| format!("{over:.2}")))
        .collect();
    assert_eq!(over, [None, Some("1.88".to_owned()), None]);
}

#[test]
fn a_frame_drawn_beside_a_kept_key_pose_keeps_the_size_the_model_was_shown() {
    // The part's key pose, in its 16 pixel cell: 8 wide and 14 tall.
    let mut key = RgbaImage::new(16, 16);
    for (x, y) in (1..15).flat_map(|y| (4..12).map(move |x| (x, y))) {
        key.put_pixel(x, y, Rgba(RED));
    }
    let kept = CutOut::of(&key, false).unwrap();
    // The model, shown that key pose enlarged, drew a frame as large in
    // its own picture, and a tucked one standing 20 pixels up.
    let same = cut_box((16, 4, 32, 56));
    let up = cut_box((16, 8, 32, 32));
    let member = |cut, alone| Member {
        cut,
        state: Some(0),
        alone,
        was: None,
    };
    let seated = seat(
        &[member(&same, true), member(&up, true)],
        (Some(&kept), &[]),
        &spec(16, true),
    );
    // Each is measured from the key pose's ground line, the frames of its
    // state it stands beside not being here.
    assert_eq!(boxes(&seated), [(4, 2, 8, 14), (4, 3, 8, 8)]);
    // A state drawn whole stands on its own lowest frame.
    let seated = seat(
        &[member(&up, false), member(&up, false)],
        (Some(&kept), &[]),
        &spec(16, true),
    );
    assert_eq!(boxes(&seated), [(4, 8, 8, 8), (4, 8, 8, 8)]);
    assert!(CutOut::of(&RgbaImage::new(4, 4), false).is_none());
}

#[test]
fn frames_that_replace_frames_the_part_has_take_their_size_from_those() {
    // The part's frames stood 8 pixels tall in a 16 pixel cell. The model
    // redrew three with room about each, 32 of its picture's 64 pixels
    // tall, and one of them half as tall again: each is 8 tall once more
    // but that one, and the scale is the middle one's, whatever one frame
    // was drawn at.
    let cuts = [
        cut_box((24, 16, 16, 32)),
        cut_box((24, 16, 16, 32)),
        cut_box((24, 0, 16, 48)),
    ];
    let replacing = |was: [Option<u32>; 3]| -> Vec<(u32, u32, u32, u32)> {
        let members: Vec<Member<'_>> = cuts
            .iter()
            .zip(was)
            .map(|(cut, was)| Member {
                cut,
                state: Some(0),
                alone: true,
                was,
            })
            .collect();
        boxes(&seat(&members, (None, &[]), &spec(16, true)))
    };
    assert_eq!(
        replacing([Some(8), Some(8), Some(8)]),
        [(6, 8, 4, 8), (6, 8, 4, 8), (6, 4, 4, 12)]
    );
    // A frame that replaces none keeps the scale of those that do.
    assert_eq!(
        replacing([Some(8), None, None]),
        [(6, 8, 4, 8), (6, 8, 4, 8), (6, 4, 4, 12)]
    ); // Frames that replace none take theirs from the frames the part has:
    // the new frame of middle height, 32 of its picture's 64, comes out
    // the middle height of those, 8 of 4, 8 and 9 pixels.
    let members: Vec<Member<'_>> = cuts
        .iter()
        .map(|cut| Member {
            cut,
            state: Some(0),
            alone: true,
            was: None,
        })
        .collect();
    let beside = seat(&members, (None, &[9, 4, 8]), &spec(16, true));
    assert_eq!(boxes(&beside), [(6, 8, 4, 8), (6, 8, 4, 8), (6, 4, 4, 12)]);
}

#[test]
fn with_no_key_pose_the_frame_of_middle_height_sets_the_scale() {
    let cuts = [
        cut_box((24, 40, 16, 16)),
        cut_box((24, 24, 16, 32)),
        cut_box((24, 8, 16, 48)),
    ];
    let seated = seated(&cuts, false, &spec(16, true));
    assert_eq!(boxes(&seated), [(4, 8, 8, 8), (4, 0, 8, 16), (6, 0, 5, 16)]);
    assert!(seat(&[], (None, &[]), &spec(16, true)).is_empty());
}

#[test]
fn a_part_standing_apart_is_removed_and_one_beside_the_body_stays() {
    // A body, a second blob 20 pixels off, and a speck in a corner.
    let apart = picture(&[(8, 20, 24, 24), (52, 30, 10, 10), (2, 2, 1, 1)]);
    let cut_out = cut(&apart).unwrap();
    assert!(cut_out.shed);
    assert_eq!(cut_out.pixels.dimensions(), (24, 24));
    // A speck alone is removed too, and is not worth saying.
    let speck = cut(&picture(&[(8, 20, 24, 24), (60, 2, 1, 1)])).unwrap();
    assert!(!speck.shed);
    assert_eq!(speck.pixels.dimensions(), (24, 24));
    // What stands a pixel off the body is part of it.
    let beside = cut(&picture(&[(8, 20, 24, 24), (33, 30, 6, 6)])).unwrap();
    assert!(!beside.shed);
    assert_eq!(beside.pixels.dimensions(), (31, 24));
    assert_eq!(
        cut(&picture(&[])).unwrap_err(),
        "nothing is left of the picture once its background is removed"
    );
}

#[test]
fn a_frame_is_centred_on_its_weight_not_on_its_box() {
    // A body with a thin cape streaming 8 pixels behind it.
    let runner = cut(&picture(&[(36, 16, 16, 32), (28, 20, 8, 2)])).unwrap();
    let key = cut_box((24, 16, 16, 32));
    let ran = seated(&[key, runner], true, &spec(32, true));
    // The body sits where the key pose's does, 8 to 23 across the cell;
    // centred on its box it would start at 12.
    assert_eq!(boxes(&ran), [(8, 0, 16, 32), (0, 0, 24, 32)]);
    let solid = |x: u32| ran[1].picture.get_pixel(x, 20)[3] == 255;
    assert!(solid(8) && solid(23) && !solid(7));
    // Weight at a picture's far side never pushes it out of its cell.
    let right = cut(&picture(&[(44, 16, 8, 32), (28, 30, 16, 2)])).unwrap();
    let left = cut(&picture(&[(28, 16, 8, 32), (36, 30, 16, 2)])).unwrap();
    let key = cut_box((24, 16, 16, 32));
    let leant = seated(&[key, right, left], true, &spec(32, true));
    assert_eq!(
        boxes(&leant),
        [(8, 0, 16, 32), (0, 0, 24, 32), (8, 0, 24, 32)]
    );
}

#[test]
fn a_picture_that_is_not_pixel_art_is_scaled_smoothly() {
    let cuts = [cut_box((24, 16, 16, 32)), cut_box((24, 16, 16, 32))];
    let seated = seated(&cuts, true, &spec(16, false));
    assert_eq!(seated[1].picture.dimensions(), (16, 16));
    assert_eq!(seated[1].picture.get_pixel(8, 12)[3], 255);
    assert_eq!(seated[1].picture.get_pixel(1, 12)[3], 0);
}

/// `cuts`, frames that landed before frames were seated together, seated
/// now. Each was centred in its own cell then, so where it stood in its
/// picture says nothing of its motion: each is a state of its own here,
/// and none is taken to travel.
fn apart(cuts: &[CutOut]) -> Vec<Seated> {
    let members: Vec<Member<'_>> = cuts
        .iter()
        .enumerate()
        .map(|(at, cut)| Member {
            cut,
            state: Some(at),
            alone: false,
            was: None,
        })
        .collect();
    seat(&members, (None, &[]), &spec(32, true))
}

/// The lowest row with anything solid in each of `pictures`.
fn ground_lines(pictures: &[RgbaImage]) -> Vec<u32> {
    pictures
        .iter()
        .map(|picture| {
            let solid = picture.enumerate_pixels().filter(|(_, _, p)| p[3] >= 128);
            solid.map(|(_, y, _)| y).max().unwrap()
        })
        .collect()
}

#[test]
fn the_live_run_s_frames_come_to_share_a_ground_line() {
    for (strip, landed) in [
        (SLIME_RUN, [22, 31, 24, 25, 22, 24]),
        (FIONA_RUN, [31, 26, 27, 26, 26, 25]),
    ] {
        let frames = frames(strip, 32);
        // As they landed, no two frames in a row stood on one line.
        let before: Vec<RgbaImage> = frames.iter().map(DynamicImage::to_rgba8).collect();
        assert_eq!(ground_lines(&before), landed);
        let cuts: Vec<CutOut> = frames.iter().map(|frame| cut(frame).unwrap()).collect();
        let seated = apart(&cuts);
        let after: Vec<RgbaImage> = seated.into_iter().map(|seated| seated.picture).collect();
        assert_eq!(ground_lines(&after), [31; 6]);
    }
}

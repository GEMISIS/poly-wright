//! One palette across a tile set, and each tile measured.

use std::collections::BTreeSet;

use super::*;

/// The sheet the live run of 2026-11-24 landed for its moonlit forest
/// set: 21 tiles of 16 pixels, eight to a row.
const MOONLIT: &[u8] = include_bytes!("fixtures/moonlit-forest-sheet.png");

/// That set's tiles, in order; all subjects but `ground_center`, a fill.
const MOONLIT_NAMES: [&str; 21] = [
    "ground_top_left",
    "ground_top",
    "ground_top_right",
    "ground_left",
    "ground_center",
    "ground_right",
    "ground_bottom_left",
    "ground_bottom",
    "ground_bottom_right",
    "ground_inner_top_left",
    "ground_inner_top_right",
    "ground_inner_bottom_left",
    "ground_inner_bottom_right",
    "platform_left",
    "platform_middle",
    "platform_right",
    "platform_single",
    "ground_single",
    "ground_column_top",
    "ground_column_middle",
    "ground_column_bottom",
];

fn moonlit() -> RgbaImage {
    image::load_from_memory(MOONLIT).unwrap().to_rgba8()
}

fn moonlit_tiles(sheet: &RgbaImage) -> Vec<Tile<'static>> {
    let cell = |at: u32| image::imageops::crop_imm(sheet, (at % 8) * 16, (at / 8) * 16, 16, 16);
    MOONLIT_NAMES
        .iter()
        .zip(0..)
        .map(|(name, at)| Tile {
            n: at + 1,
            name,
            shape: match *name == "ground_center" {
                true => PieceShape::Fill,
                false => PieceShape::Subject,
            },
            look: "",
            pixels: cell(at).to_image(),
        })
        .collect()
}

fn colors(pixels: &RgbaImage) -> BTreeSet<[u8; 3]> {
    let solid = pixels.pixels().filter(|pixel| pixel[3] >= 128);
    solid.map(|pixel| [pixel[0], pixel[1], pixel[2]]).collect()
}

const CLEAR: [u8; 4] = [0, 0, 0, 0];
const SOIL: [u8; 4] = [70, 50, 40, 255];
const MOSS: [u8; 4] = [110, 140, 90, 255];

/// An 8 pixel tile, each pixel what `paint` says of it.
fn tile<'a>(
    (n, name): (u32, &'a str),
    shape: PieceShape,
    paint: impl Fn(u32, u32) -> [u8; 4],
) -> Tile<'a> {
    Tile {
        n,
        name,
        shape,
        look: "",
        pixels: RgbaImage::from_fn(8, 8, |x, y| Rgba(paint(x, y))),
    }
}

/// Soil with a speck of moss, so it is no flat color.
fn soil(x: u32, y: u32) -> [u8; 4] {
    match (x, y) == (3, 3) {
        true => MOSS,
        false => SOIL,
    }
}

fn pointers(found: &[ContractError]) -> Vec<&str> {
    found.iter().map(|error| error.pointer.as_str()).collect()
}

#[test]
fn a_set_s_colors_are_cut_to_one_palette_and_few_colors_are_left_alone() {
    assert_eq!((colors_for(8), colors_for(9)), (16, 32));
    // The live sheet: 1,516 colors across its tiles.
    let mut sheet = moonlit();
    assert_eq!(colors(&sheet).len(), 1516);
    let before = sheet.clone();
    one_palette(&mut sheet, colors_for(21));
    assert_eq!(colors(&sheet).len(), 32);
    // Only colors change: what is solid stays solid, what is not stays as
    // it was.
    let alpha = |pixels: &RgbaImage| pixels.pixels().map(|p| p[3]).collect::<Vec<u8>>();
    assert_eq!(alpha(&sheet), alpha(&before));
    // Each pixel stays near the color it had: soil is still soil.
    let moved = sheet
        .pixels()
        .zip(before.pixels())
        .filter(|(p, _)| p[3] >= 128);
    let far = moved
        .map(|(now, was)| {
            (0..3)
                .map(|at| now[at].abs_diff(was[at]))
                .max()
                .unwrap_or(0)
        })
        .max();
    assert!(far.unwrap() <= 40, "{far:?}");
    // A sheet within its palette is left exactly as it is.
    let settled = sheet.clone();
    one_palette(&mut sheet, 32);
    assert_eq!(sheet, settled);
    // Two colors asked of four: cut where half the pixels are each side.
    let mut four = RgbaImage::from_fn(4, 1, |x, _| {
        Rgba([[10, 20, 190, 200][x as usize], 0, 0, 255])
    });
    one_palette(&mut four, 2);
    assert_eq!(
        four.pixels().map(|p| p[0]).collect::<Vec<u8>>(),
        [15, 15, 195, 195]
    );
    // Nothing drawn, nothing to do.
    let mut clear = RgbaImage::new(2, 2);
    one_palette(&mut clear, 4);
    assert_eq!(clear, RgbaImage::new(2, 2));
}

#[test]
fn the_live_run_s_weak_tiles_are_each_found() {
    let found = check(&moonlit_tiles(&moonlit()));
    let said: Vec<(&str, &str)> = found
        .iter()
        .map(|error| {
            let what = error.actual.split_once(") ").map_or("", |(_, what)| what);
            (error.pointer.as_str(), what.split(':').next().unwrap_or(""))
        })
        .collect();
    assert_eq!(
        said,
        [
            ("/drawn/tiles/2", "does not join ground_top_left"),
            ("/drawn/tiles/3", "does not join ground_top"),
            ("/drawn/tiles/8", "does not join ground_bottom_left"),
            ("/drawn/tiles/9", "does not join ground_bottom"),
            ("/drawn/tiles/14", "is nearly empty"),
            ("/drawn/tiles/15", "does not join platform_left"),
            ("/drawn/tiles/16", "is mostly half see-through"),
            ("/drawn/tiles/19", "is mostly half see-through"),
            ("/drawn/tiles/21", "is mostly half see-through"),
        ]
    );
    assert_eq!(
        found[4].actual,
        "tile 14 (platform_left) is nearly empty: 18 of its 256 pixels are drawn"
    );
}

#[test]
fn a_tile_is_measured_on_its_own_as_what_it_is() {
    let fill = PieceShape::Fill;
    let subject = PieceShape::Subject;
    let sound = [
        tile((1, "dirt"), fill, soil),
        // A subject that draws a good part of its cell.
        tile((2, "bush"), subject, |x, y| match x < 4 && y < 4 {
            true => MOSS,
            false => CLEAR,
        }),
    ];
    assert_eq!(check(&sound), []);
    let mut sky = tile((3, "sky"), fill, |_, _| [90, 120, 200, 255]);
    let weak = [
        // A subject of three pixels.
        tile((1, "pebble"), subject, |x, y| match y == 0 && x < 3 {
            true => SOIL,
            false => CLEAR,
        }),
        // Mostly a haze.
        tile((2, "mist"), subject, |x, _| match x < 2 {
            true => SOIL,
            false => [200, 200, 200, 60],
        }),
        tile((3, "sky"), fill, |_, _| [90, 120, 200, 255]),
        // Lit from the left, darker a little each column: its sides never
        // meet.
        tile((4, "wall"), fill, |x, _| {
            let shade = 220 - x as u8 * 22;
            [shade, shade, shade, 255]
        }),
    ];
    let found = check(&weak);
    assert_eq!(
        pointers(&found),
        [
            "/drawn/tiles/1",
            "/drawn/tiles/2",
            "/drawn/tiles/3",
            "/drawn/tiles/4"
        ]
    );
    assert_eq!(
        found[1].actual,
        "tile 2 (mist) is mostly half see-through: 16 of the 64 pixels it draws are solid"
    );
    assert_eq!(found[2].actual, "tile 3 (sky) is one flat color");
    assert_eq!(
        found[3].actual,
        "tile 4 (wall) does not tile: 8 of its 8 rows differ from one side to the other"
    );
    // A fill its look says is flat is right flat.
    sky.look = "A plain flat blue sky.";
    assert_eq!(check(&[sky]), []);
    // A pattern with edges of its own, half light and half dark, meets
    // itself no more sharply than it does inside: it tiles.
    let stripes = tile((1, "stripes"), fill, |x, _| match x < 4 {
        true => [220, 220, 220, 255],
        false => [60, 60, 60, 255],
    });
    assert_eq!(check(&[stripes]), []);
}

#[test]
fn a_tile_named_as_another_s_neighbour_must_meet_its_edge() {
    let subject = PieceShape::Subject;
    // A platform in the top three rows, and one drawn in the bottom three.
    let top = |_, y| match y < 3 {
        true => SOIL,
        false => CLEAR,
    };
    let low = |_, y| match y > 4 {
        true => SOIL,
        false => CLEAR,
    };
    let joined = [
        tile((1, "platform-left"), subject, top),
        tile((2, "platform-middle"), subject, top),
        tile((3, "platform-right"), subject, top),
    ];
    assert_eq!(check(&joined), []);
    let parted = [
        tile((1, "platform-left"), subject, top),
        tile((2, "platform-middle"), subject, low),
        tile((3, "platform-right"), subject, top),
        // A left piece with nothing named beside it, and a tile that is
        // no left piece at all.
        tile((4, "ledge_left"), subject, top),
        tile((5, "left"), subject, low),
    ];
    let found = check(&parted);
    assert_eq!(pointers(&found), ["/drawn/tiles/2", "/drawn/tiles/3"]);
    assert_eq!(
        found[0].actual,
        "tile 2 (platform-middle) does not join platform-left: 6 of the 6 rows where they meet \
         differ"
    );
    // The piece between may be called by the set's bare name, with no
    // right piece; one already found wrong is said once; and shades far
    // apart do not join either.
    let bare = [
        tile((1, "ground_left"), subject, |_, _| SOIL),
        tile((2, "ground"), subject, |_, _| [230, 230, 230, 255]),
        tile((3, "cliff_left"), subject, top),
        tile((4, "cliff_center"), subject, |_, _| CLEAR),
    ];
    let found = check(&bare);
    assert_eq!(pointers(&found), ["/drawn/tiles/2", "/drawn/tiles/4"]);
    assert!(found[1].actual.contains("is nearly empty"));
}

//! A panel's page cut into window-size screens for the vision model.

use super::super::TabView;
use super::*;

/// A shot of a panel `height` points tall, as the camera takes it: a
/// screen of bytes for each of the screens its page is cut into, none for a
/// page of one screen.
fn shot(height: u32) -> Shot {
    let cuts = screens_of(height, SHOT_SIZE[1]);
    let screens = match cuts.len() {
        1 => Vec::new(),
        _ => cuts
            .iter()
            .map(|(top, _)| top.to_string().into_bytes())
            .collect(),
    };
    Shot {
        png: b"page".to_vec(),
        screens,
        height,
        cut: Vec::new(),
        settled: true,
    }
}

/// Shots of one panel `height` points tall with items, and a fitting one
/// without.
fn shots(height: u32) -> Shots {
    Shots {
        populated: vec![(TabView::default(), shot(height))],
        itemless: Vec::new(),
        empty: shot(600),
    }
}

#[test]
fn a_page_is_cut_at_the_window_s_height_three_screens_at_most() {
    let window = SHOT_SIZE[1];
    // Fits, or runs past by a hairline: one screen, the window's size.
    for height in [0, 500, 800, 801, 802] {
        assert_eq!(page_height(height, window), window, "{height}");
        assert_eq!(screens_of(height, window), vec![(0, 800)], "{height}");
    }
    // 2.3 screens: 800, 800 and what is left.
    assert_eq!(page_height(1840, window), 1840);
    assert_eq!(
        screens_of(1840, window),
        vec![(0, 800), (800, 1600), (1600, 1840)]
    );
    // Five screens: three, to the most a page is pictured.
    assert_eq!(page_height(4000, window), SHOT_MOST_HEIGHT);
    assert_eq!(
        screens_of(4000, window),
        vec![(0, 800), (800, 1600), (1600, 2400)]
    );
    // A window taller than the most is pictured whole.
    assert_eq!(page_height(10, 4000), 4000);
}

#[test]
fn a_panel_that_fits_is_sent_as_one_screen_named_as_its_shot() {
    let shots = shots(780);
    let named = shots.named();
    assert_eq!(
        named
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["with-items.png", "empty.png"]
    );
    assert_eq!(named[0].1, b"page");
    let words = shots.page_words();
    assert!(
        words.contains("- with-items.png: with items, the whole panel, within the first screen."),
        "{words}"
    );
    assert!(
        words.contains("- empty.png: with no items, the whole panel, within the first screen."),
        "{words}"
    );
    assert!(
        words.contains("the first screen is its top 800 points"),
        "{words}"
    );
}

#[test]
fn a_panel_of_two_screens_and_a_bit_is_sent_as_three_named_in_order_with_their_points() {
    let shots = shots(1840);
    let named = shots.named();
    let names: Vec<&str> = named.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "with-items-screen-1.png",
            "with-items-screen-2.png",
            "with-items-screen-3.png",
            "empty.png"
        ]
    );
    let pictures: Vec<&[u8]> = named.iter().map(|(_, png)| *png).collect();
    assert_eq!(pictures[..3], [&b"0"[..], b"800", b"1600"]);
    let words = shots.page_words();
    for line in [
        "- with-items.png (with items) is one page, sent as 3 screens:",
        "- with-items-screen-1.png: with items, screen 1 of 3 (points 0 to 800 down the page).",
        "- with-items-screen-2.png: with items, screen 2 of 3 (points 800 to 1600 down the page).",
        "- with-items-screen-3.png: with items, screen 3 of 3 (points 1600 to 1840 down the page).",
    ] {
        assert!(words.contains(line), "{line}\n{words}");
    }
    assert!(!words.contains("not pictured"), "{words}");
}

#[test]
fn a_panel_of_five_screens_is_sent_as_three_and_the_words_say_the_rest_was_not_pictured() {
    let shots = shots(4000);
    assert_eq!(shots.named().len(), 4);
    let words = shots.page_words();
    assert!(
        words.contains(
            "- with-items-screen-3.png: with items, screen 3 of 3 (points 1600 to 2400 down the \
             page)."
        ),
        "{words}"
    );
    assert!(
        words.contains(
            "- with-items.png (with items): the whole panel is 4000 points tall; past point 2400 \
             it was not pictured: never report what may lie there as missing."
        ),
        "{words}"
    );
}

#[test]
fn a_shot_whose_screens_do_not_match_its_cuts_is_sent_as_its_whole_page() {
    // Two screens for a page of three: the whole page is sent, as its
    // words say, never its first screen.
    let mut odd = shot(1840);
    odd.screens.pop();
    let shots = Shots {
        populated: vec![(TabView::default(), odd)],
        itemless: Vec::new(),
        empty: shot(600),
    };
    assert_eq!(
        shots.named()[0],
        ("with-items.png".to_owned(), &b"page"[..])
    );
    let words = shots.page_words();
    assert!(
        words.contains("- with-items.png: with items, the whole page down to point 1840."),
        "{words}"
    );
}

#[test]
fn the_opening_words_say_a_long_page_comes_as_several_screens() {
    // The words before the pictures hold whether a page is one screen or
    // several, and point to the list of screens.
    for height in [600, 1840] {
        let said = shots(height).said();
        assert_eq!(
            said,
            "The pictures: the panel with items, then empty. A page longer than one screen \
             comes as several screens, in order, as listed below."
        );
    }
}

#[test]
fn shots_of_several_tab_views_are_told_apart_and_a_page_not_cut_is_sent_whole() {
    // A camera that cut no screens: the page is sent whole, said so.
    let whole = Shot {
        screens: Vec::new(),
        ..shot(1840)
    };
    let shots = Shots {
        populated: vec![(TabView::default(), shot(600)), (TabView::default(), whole)],
        itemless: Vec::new(),
        empty: shot(600),
    };
    let named = shots.named();
    assert_eq!(named[1], ("with-items-2.png".to_owned(), &b"page"[..]));
    let words = shots.page_words();
    assert!(
        words.contains(
            "- with-items-1.png: with items, on tab view 1, the whole panel, within the first \
             screen."
        ),
        "{words}"
    );
    assert!(
        words.contains(
            "- with-items-2.png: with items, on tab view 2, the whole page down to point 1840."
        ),
        "{words}"
    );
}

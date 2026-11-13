//! How the nav's height is shared.

use super::*;
use crate::prefs::FilesPrefs;
use crate::theme::Text;

/// A label's single line.
fn line() -> f32 {
    Text::Label.line_height()
}

fn lists(panels: usize, open: usize) -> Lists {
    Lists {
        label: line(),
        open_label: line(),
        panels,
        open,
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn the_pages_need_their_list_the_tabs_and_the_open_files() {
    let three = lists(3, 0);
    let list = space::S4 + line() + GAP + space::S8 + 5.0 * STEP - GAP;
    assert!(near(three.need(), list + TABS));
    let two_rows = space::S4 + line() + GAP + space::S8 + 2.0 * STEP - GAP;
    assert!(near(three.least(), two_rows + TABS));
    let open = lists(3, 4);
    let files = GAP + space::S12 + line() + GAP + space::S8 + 4.0 * STEP - GAP;
    assert!(near(open.need(), list + TABS + files));
    let one_row = space::S4 + line() + GAP + space::S8 + STEP - GAP;
    let one_file = GAP + space::S12 + line() + GAP + space::S8 + STEP - GAP;
    assert!(near(open.least(), one_row + TABS + one_file));
    // A label that wraps is budgeted at its height.
    let wrapped = Lists {
        label: 2.0 * line(),
        ..three
    };
    assert!(near(wrapped.need(), three.need() + line()));
}

#[test]
fn with_room_for_all_each_list_is_as_tall_as_it_needs() {
    let open = lists(3, 2);
    let heights = open.share(open.need() + STEP);
    assert!(near(heights.list, open.list_need()));
    assert!(near(heights.open, open.open_need()));
    assert_eq!(lists(3, 0).share(lists(3, 0).need()).open, 0.0);
}

#[test]
fn spare_room_is_shared_evenly_each_up_to_its_need() {
    // Both long: each its least, then half of what is left.
    let both = lists(12, 10);
    let spare = 4.0 * STEP;
    let heights = both.share(both.least() - TABS + TABS + spare);
    assert!(near(heights.list, both.list_least() + spare / 2.0));
    assert!(near(heights.open, both.open_least() + spare / 2.0));
    // Few open files: they take all they need, the panels the rest.
    let few_open = lists(12, 2);
    let room = few_open.least() + 6.0 * STEP;
    let heights = few_open.share(room);
    assert!(near(heights.open, few_open.open_need()));
    assert!(near(heights.list + TABS + heights.open, room));
    // Few panels: they take all they need, the open files the rest.
    let few_panels = lists(1, 12);
    let room = few_panels.least() + 6.0 * STEP;
    let heights = few_panels.share(room);
    assert!(near(heights.list, few_panels.list_need()));
    assert!(near(heights.list + TABS + heights.open, room));
}

#[test]
fn short_of_both_leasts_the_open_files_go_first_then_the_panels() {
    let many = lists(12, 10);
    let room = many.least() - STEP;
    let heights = many.share(room);
    assert_eq!(heights.open, 0.0);
    assert!(near(heights.list, room - TABS));
    // Less than the label and a row: no sliver of the list.
    let none = many.share(TABS + many.list(1) - 1.0);
    assert_eq!((none.list, none.open), (0.0, 0.0));
    let nothing = many.share(0.0);
    assert_eq!((nothing.list, nothing.open), (0.0, 0.0));
}

#[test]
fn files_keep_their_share_their_least_and_leave_the_pages_what_they_need() {
    let start = FilesPrefs::default();
    let pages = lists(3, 0);
    let tall = 2000.0;
    // Room for both: the files' share.
    let share = files_height(tall, start, pages.need(), pages.least());
    assert!(near(share, tall * start.share), "{share}");
    // The pages need more: the files give it up, down to their least.
    let height = pages.need() + FILES_LEAST + 2.0 * SPLIT_GAP + STEP;
    let given = files_height(height, start, pages.need(), pages.least());
    assert!(near(given, FILES_LEAST + STEP), "{given}");
    // A share the user dragged to stands while it leaves the pages their
    // least.
    let dragged = FilesPrefs {
        share: 0.6,
        ..start
    };
    let held = files_height(tall, dragged, tall, pages.least());
    assert!(near(held, tall * 0.6), "{held}");
    let most = FilesPrefs {
        share: shell::FILES_SHARE_MAX,
        ..start
    };
    let held = files_height(tall, most, tall, pages.least());
    assert!(near(held, tall * shell::FILES_SHARE_MAX), "{held}");
    // Folded: just the header; and never more than the nav.
    let folded = FilesPrefs {
        folded: true,
        ..start
    };
    assert!(near(files_height(tall, folded, 0.0, 0.0), SECTION_HEADER));
    let gaps = 2.0 * SPLIT_GAP;
    assert!(near(files_height(gaps, folded, 0.0, 0.0), 0.0));
}

#[test]
fn shorter_still_the_files_give_up_whole_rows_down_to_their_header() {
    let start = FilesPrefs::default();
    let pages = lists(12, 3);
    let gaps = 2.0 * SPLIT_GAP;
    // Room for the pages' least and the header and one row and a bit.
    let height = pages.least() + gaps + SECTION_HEADER + FILE_ROW + GAP;
    let files = files_height(height, start, pages.need(), pages.least());
    assert!(near(files, SECTION_HEADER + FILE_ROW), "{files}");
    let height = pages.least() + gaps + SECTION_HEADER - GAP;
    let files = files_height(height, start, pages.need(), pages.least());
    assert!(near(files, SECTION_HEADER), "{files}");
}

#[test]
fn the_tabs_keep_their_room_at_every_height_that_holds_them() {
    let gaps = 2.0 * SPLIT_GAP;
    let least = TABS + SECTION_HEADER + gaps;
    for pages in [lists(3, 0), lists(12, 0), lists(12, 10)] {
        for share in [
            shell::FILES_SHARE,
            shell::FILES_SHARE_MIN,
            shell::FILES_SHARE_MAX,
        ] {
            let files_prefs = FilesPrefs {
                share,
                ..FilesPrefs::default()
            };
            let mut height = least;
            while height < 1200.0 {
                let files = files_height(height, files_prefs, pages.need(), pages.least());
                assert!(
                    height - files - gaps >= TABS - 0.01,
                    "{height}: files {files} leave no room for the tabs"
                );
                assert!(files >= SECTION_HEADER - 0.01);
                height += GAP;
            }
        }
    }
}

#[test]
fn a_dragged_share_is_held_to_what_the_files_may_be() {
    let pages = lists(12, 0);
    let height = 600.0;
    let gaps = 2.0 * SPLIT_GAP;
    let up = held_share(0.0, height, pages.least());
    assert!(near(up, shell::FILES_SHARE_MIN.max(FILES_LEAST / height)));
    let down = held_share(1.0, height, pages.least());
    let most = (height - pages.least() - gaps) / height;
    assert!(near(down, most.min(shell::FILES_SHARE_MAX)));
    assert!(near(held_share(0.3, height, pages.least()), 0.3));
    // Too short for the files' least: the one height they may be.
    let short = pages.least() + gaps + SECTION_HEADER;
    let held = held_share(0.5, short, pages.least());
    assert!(near(held * short, SECTION_HEADER), "{held}");
    // No height to share: still a number.
    assert!(held_share(0.3, 0.0, pages.least()).is_finite());
}

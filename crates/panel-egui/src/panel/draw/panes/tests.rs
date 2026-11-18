//! Sharing the room by what panes need.

use super::*;

/// Content of a natural height.
fn fixed(least: f32) -> Need {
    Need::fixed(least)
}

/// Content that grows, needing `least`.
fn grows(least: f32) -> Need {
    Need { least, grows: true }
}

#[test]
fn a_natural_pane_gets_just_its_height_and_one_that_grows_the_rest() {
    // Media that grows over a form of 300: the form gets 300.
    assert_eq!(
        pane_heights(810.0, 10.0, 0.6, [grows(250.0), fixed(300.0)]),
        (500.0, 300.0)
    );
    // A form over a list: the form gets its height, the list the rest.
    assert_eq!(
        pane_heights(810.0, 10.0, 0.6, [fixed(300.0), grows(200.0)]),
        (300.0, 500.0)
    );
}

#[test]
fn two_that_grow_share_by_the_ratio_and_two_natural_ones_keep_their_height() {
    assert_eq!(
        pane_heights(1010.0, 10.0, 0.6, [grows(200.0), grows(200.0)]),
        (600.0, 400.0)
    );
    assert_eq!(
        pane_heights(1010.0, 10.0, 0.6, [fixed(100.0), fixed(700.0)]),
        (100.0, 700.0)
    );
    // Two that grow, before anything about them is measured: the ratio.
    assert_eq!(
        pane_heights(1010.0, 10.0, 0.3, [grows(0.0); 2]),
        (300.0, 700.0)
    );
}

#[test]
fn a_pane_s_share_of_the_first_screen_never_follows_what_its_view_needs() {
    // Two that grow: the ratio, however much either needed last frame.
    for needs in [
        [grows(0.0); 2],
        [grows(900.0), grows(200.0)],
        [grows(200.0), grows(2000.0)],
    ] {
        assert_eq!(
            pane_shares(1010.0, 10.0, 0.6, needs),
            Some((600.0, 400.0)),
            "{needs:?}"
        );
    }
    // Over a pane of a natural height, what that leaves.
    assert_eq!(
        pane_shares(1010.0, 10.0, 0.6, [grows(900.0), fixed(300.0)]),
        Some((700.0, 300.0))
    );
    // Never under the least a growing view keeps, and none without an end.
    assert_eq!(
        pane_shares(400.0, 10.0, 0.6, [grows(900.0), fixed(390.0)]),
        Some((LEAST_VIEW, 390.0))
    );
    assert_eq!(
        pane_shares(f32::INFINITY, 10.0, 0.6, [grows(10.0); 2]),
        None
    );
    // A grid's rows alike.
    assert_eq!(
        row_shares(420.0, 20.0, &[fixed(100.0), grows(900.0)]),
        Some(vec![LEAST_VIEW, 300.0])
    );
    assert_eq!(row_shares(f32::INFINITY, 0.0, &[fixed(10.0)]), None);
}

#[test]
fn a_natural_pane_beside_a_taller_one_is_not_stretched() {
    assert_eq!(given(fixed(180.0), 600.0), 180.0);
    assert_eq!(given(grows(180.0), 600.0), 600.0);
}

#[test]
fn panes_that_need_more_than_the_room_each_get_their_least() {
    assert_eq!(
        pane_heights(500.0, 10.0, 0.6, [grows(250.0), fixed(400.0)]),
        (250.0, 400.0)
    );
    // A room with no height left (below the fold), or none at all.
    assert_eq!(
        pane_heights(-40.0, 10.0, 0.5, [fixed(80.0), fixed(90.0)]),
        (80.0, 90.0)
    );
    assert_eq!(
        pane_heights(f32::INFINITY, 10.0, 0.5, [fixed(80.0), fixed(90.0)]),
        (80.0, 90.0)
    );
}

#[test]
fn side_by_side_panes_are_the_room_high_or_what_the_higher_needs() {
    assert_eq!(side_height(600.0, [fixed(200.0), grows(250.0)]), 600.0);
    assert_eq!(side_height(600.0, [fixed(900.0), grows(250.0)]), 900.0);
    assert_eq!(side_height(f32::NAN, [fixed(90.0), grows(80.0)]), 90.0);
    assert_eq!(side_height(-20.0, [fixed(0.0), fixed(0.0)]), 0.0);
}

#[test]
fn a_grid_s_growing_rows_share_what_is_left() {
    // Two rows of 100 and 200 in 420 with 20 between: 100 left over.
    assert_eq!(
        row_heights(420.0, 20.0, &[fixed(100.0), grows(200.0)]),
        vec![100.0, 300.0]
    );
    // None grows: each keeps its own height, what is over is left.
    assert_eq!(
        row_heights(420.0, 20.0, &[fixed(100.0), fixed(200.0)]),
        vec![100.0, 200.0]
    );
    // They don't fit: each its least.
    assert_eq!(
        row_heights(200.0, 20.0, &[fixed(100.0), grows(200.0)]),
        vec![100.0, 200.0]
    );
    assert_eq!(row_heights(f32::INFINITY, 0.0, &[fixed(10.0)]), vec![10.0]);
}

#[test]
fn a_pane_not_measured_yet_is_given_a_height_to_be_measured_in() {
    // Below the fold, with no room left, it still gets its unknown height.
    assert_eq!(
        pane_heights(0.0, 10.0, 0.5, [UNKNOWN, fixed(80.0)]),
        (UNKNOWN_PANE, 80.0)
    );
}

#[test]
fn a_need_moves_when_its_height_or_its_kind_does() {
    assert!(!fixed(100.0).moved(&fixed(100.2)));
    assert!(fixed(100.0).moved(&fixed(101.0)));
    assert!(fixed(100.0).moved(&grows(100.0)));
}

#[test]
fn a_filling_panel_s_pane_takes_the_room_only_for_a_view_that_grows() {
    assert_eq!(root_height(None, 500.0), 500.0);
    assert_eq!(root_height(Some(grows(200.0)), 500.0), 500.0);
    assert_eq!(root_height(Some(grows(600.0)), 500.0), 600.0);
    assert_eq!(root_height(Some(fixed(200.0)), 500.0), 200.0);
}

#[test]
fn a_lower_floor_keeps_a_growing_view_at_what_it_says() {
    use crate::panel::need::pane_least_above;
    assert_eq!(
        pane_least_above(64.0, Some(20.0), [10.0, 10.0, 10.0]),
        grows(64.0)
    );
    assert_eq!(
        pane_least_above(64.0, Some(150.0), [10.0, 10.0, 30.0]),
        grows(170.0)
    );
    assert_eq!(
        pane_least_above(64.0, None, [10.0, 10.0, 30.0]),
        fixed(30.0)
    );
}

#[test]
fn needs_add_up_over_and_beside() {
    let over = fixed(100.0).over(grows(50.0), 10.0);
    assert_eq!(over, grows(160.0));
    assert_eq!(fixed(100.0).beside(fixed(40.0)), fixed(100.0));
    assert_eq!(fixed(10.0).plus(5.0), fixed(15.0));
}

#[test]
fn a_pane_needs_what_its_view_says_else_its_natural_height() {
    use crate::panel::{LEAST_VIEW, pane_least};
    // A canvas says what it needs: its controls and problems count too.
    assert_eq!(pane_least(Some(300.0), 400.0, 400.0, 450.0), grows(350.0));
    assert_eq!(pane_least(Some(20.0), 10.0, 10.0, 10.0), grows(LEAST_VIEW));
    // A form says nothing: it needs all it holds, even what scrolled.
    assert_eq!(pane_least(None, 200.0, 900.0, 250.0), fixed(950.0));
}

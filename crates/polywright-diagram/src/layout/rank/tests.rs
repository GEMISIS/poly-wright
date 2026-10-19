//! Rows from links: longest path, cycles reversed, sources pulled down.

use super::*;

fn link(from: usize, to: usize) -> Link {
    Link {
        from,
        to,
        minlen: 2,
    }
}

#[test]
fn a_chain_steps_down_a_row_pair_at_a_time() {
    let (rows, up) = rank(3, &[link(0, 1), link(1, 2)]);
    assert_eq!(rows, [0, 2, 4]);
    assert_eq!(up, [false, false]);
}

#[test]
fn a_cycle_reverses_the_edge_that_closes_it() {
    let (rows, up) = rank(3, &[link(0, 1), link(1, 2), link(2, 0)]);
    assert_eq!(rows, [0, 2, 4]);
    assert_eq!(up, [false, false, true]);
    let (rows, up) = rank(2, &[link(0, 1), link(1, 0)]);
    assert_eq!(rows, [0, 2]);
    assert_eq!(up, [false, true]);
}

#[test]
fn a_source_moves_down_beside_its_only_successor() {
    // 0 → 1 → 2 → 3, and 4 → 3: 4 sits just above 3, not at the top.
    let (rows, _) = rank(5, &[link(0, 1), link(1, 2), link(2, 3), link(4, 3)]);
    assert_eq!(rows, [0, 2, 4, 6, 4]);
}

#[test]
fn longer_links_and_loose_items_keep_their_rows() {
    let (rows, _) = rank(
        3,
        &[Link {
            from: 0,
            to: 1,
            minlen: 6,
        }],
    );
    assert_eq!(rows, [0, 6, 0]);
    assert_eq!(rank(0, &[]), (vec![], vec![]));
}

#[test]
fn an_item_with_more_edges_above_stays_put() {
    // 0 and 1 both feed 2, which feeds 3: 2 stays right under them.
    let (rows, _) = rank(4, &[link(0, 2), link(1, 2), link(2, 3)]);
    assert_eq!(rows, [0, 0, 2, 4]);
}

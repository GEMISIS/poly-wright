//! What a chart that opens partly out of view says, blocking and accepted.

use super::*;

/// A chart 1200 points wide at its floor, in a pane 700 wide, on a panel
/// `panel` wide.
fn wide(panel: f32) -> Unseen {
    Unseen {
        share: 0.42,
        by: 500.0,
        nodes: 4,
        of: 11,
        needs: 1200.0,
        has: 700.0,
        panel,
    }
}

#[test]
fn a_chart_the_whole_panel_would_show_blocks_with_what_to_do() {
    let cut = wide(1250.0).cut(Cut::new("arch", "diagram", "Code map"));
    assert!(cut.blocks);
    assert_eq!(cut.by, 500.0);
    assert_eq!(
        cut.words(),
        "The chart in Code map (`diagram`) is cut off: 42% of its width doesn't show across \
         when it opens (4 of its 11 nodes out of view, behind \"Show all\"). At its smallest \
         readable size it needs 1200 points across; its pane gives it 700."
    );
    // What always works first; then that a split helps only with width to
    // spare beside it, and which way `ratio` goes.
    assert_eq!(
        cut.fix.as_deref(),
        Some(
            "Give `diagram` its own full-width row, the rest under it (`{split: {direction: \
             vertical, a: diagram, b: <the rest>}}`). More of a split helps only where what \
             sits beside it has width to spare: `ratio` is `a`'s share, so smaller when \
             `diagram` is `b`. Which way the chart flows is its canvas's."
        )
    );
}

#[test]
fn a_chart_wider_than_the_whole_panel_is_accepted_and_says_so() {
    let mut chart = wide(1100.4);
    chart.of = 1;
    chart.share = 0.001;
    let cut = chart.cut(Cut::new("arch", "diagram", "Code map"));
    assert!(!cut.blocks);
    assert_eq!(cut.fix, None);
    assert_eq!(
        cut.words(),
        "The chart in Code map (`diagram`) is cut off: 1% of its width doesn't show across \
         when it opens (its one node out of view, behind \"Show all\"). At its smallest \
         readable size it needs 1200 points across, more than the whole panel's 1100, so no \
         layout shows it whole: it is accepted as it is, with \"Show all\" and panning to \
         reach the rest."
    );
    // Exactly the panel's width shows it.
    assert!(wide(1200.0).fits_panel());
}

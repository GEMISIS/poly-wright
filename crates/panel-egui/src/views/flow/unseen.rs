//! What of a chart doesn't show when its canvas opens, measured for the
//! panel's look ([`crate::cutoff`]) like every other cut: a chart wider
//! than its canvas at the smallest scale it is drawn at opens with its far
//! side behind a faded edge and "Show all". Height is free (the canvas
//! takes the chart's whole height), so at rest only its width can run
//! past.
//!
//! Such a chart sends its panel back to its writer, with what to do: give
//! the diagram more of the panel's width. Which way the chart flows is not
//! the panel's to set: the canvas already turns it when that shows more.
//! The one chart accepted as it is: one that would not show whole even
//! with the whole panel's width, laid out either way.

use crate::cutoff::Cut;

/// A chart that opens with part of its width out of view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Unseen {
    /// The share of its width out of view, 0 to 1.
    pub share: f32,
    /// How many points of its width are out of view.
    pub by: f32,
    /// How many of its nodes are out of view, wholly or in part.
    pub nodes: usize,
    /// How many nodes it has.
    pub of: usize,
    /// The width its canvas needs to show it whole at the smallest scale
    /// it is drawn at, laid out the narrower of its two ways.
    pub needs: f32,
    /// The width its canvas has.
    pub has: f32,
    /// The width of its whole panel: the most its canvas could have.
    pub panel: f32,
}

impl Unseen {
    /// Whether it would show whole with the whole panel's width. When it
    /// would not, no layout of the panel shows it whole at a readable
    /// size, and it is accepted as it is.
    pub fn fits_panel(&self) -> bool {
        self.needs <= self.panel
    }

    /// It as a cut of the component `cut` is of: blocking, with what to
    /// do, while the whole panel's width would show it; accepted, and
    /// saying so, when even that would not.
    pub fn cut(&self, cut: Cut) -> Cut {
        let percent = (self.share * 100.0).round().max(1.0);
        let nodes = match self.of {
            1 => "its one node".to_owned(),
            of => format!("{} of its {of} nodes", self.nodes),
        };
        let unseen = format!(
            "{percent}% of its width doesn't show across when it opens ({nodes} out of view, \
             behind \"Show all\"). At its smallest readable size it needs {} points across",
            self.needs.ceil()
        );
        let part = Some(CHART.to_owned());
        if !self.fits_panel() {
            let how = format!(
                "{unseen}, more than the whole panel's {}, so no layout shows it whole: it is \
                 accepted as it is, with \"Show all\" and panning to reach the rest.",
                self.panel.floor()
            );
            return Cut {
                part,
                by: self.by,
                how: Some(how),
                fix: None,
                blocks: false,
                ..cut
            };
        }
        let how = format!("{unseen}; its pane gives it {}.", self.has.floor());
        let slot = &cut.component;
        let fix = format!(
            "Give `{slot}` its own full-width row, the rest under it (`{{split: {{direction: \
             vertical, a: {slot}, b: <the rest>}}}}`). More of a split helps only where what \
             sits beside it has width to spare: `ratio` is `a`'s share, so smaller when \
             `{slot}` is `b`. Which way the chart flows is its canvas's."
        );
        Cut {
            part,
            by: self.by,
            how: Some(how),
            fix: Some(fix),
            blocks: true,
            ..cut
        }
    }
}

/// The part of a diagram that is cut: its chart.
pub const CHART: &str = "The chart";

#[cfg(test)]
mod tests;

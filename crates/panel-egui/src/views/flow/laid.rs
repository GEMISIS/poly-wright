//! A chart's two layouts: the way its author wrote it, and turned (a
//! left-to-right flow laid out top-down, a top-down one left to right).
//! Both are measured at full size and kept between frames, laid out again
//! only when the chart or what its text measures by changes: the theme's
//! type sizes, the pixels per point, or the fonts (a sample of each size
//! measured each frame stands for them). The turned one is laid out only
//! when it is asked for, which is when the author's way hides part.

use std::sync::{Arc, OnceLock};

use egui::{Id, Ui, Vec2, vec2};
use pipeui_graph::{Direction, Flowchart, Layout, Measure};

use crate::fit;
use crate::theme::Theme;

/// What a chart's text measures by: the theme's body and caption sizes,
/// the pixels per point, and a sample line's width in each size.
type Measures = [f32; 5];

/// A sample line, measured to notice the fonts changing.
const SAMPLE: &str = "Sample 0123 Wg";

/// A chart's two layouts, and what they were laid out from.
pub struct Laid {
    /// The chart they are of.
    chart: Flowchart,
    /// What its text was measured by.
    measures: Measures,
    /// Laid out the author's way.
    pub author: Layout,
    /// Laid out turned, once asked for.
    other: OnceLock<Layout>,
}

impl Laid {
    /// The layout turned, laid out (with `theme`'s type) the first time
    /// it is asked for.
    pub fn other(&self, ui: &Ui, theme: &Theme) -> &Layout {
        self.other.get_or_init(|| {
            let turned = Flowchart {
                direction: turn(self.chart.direction),
                ..self.chart.clone()
            };
            pipeui_graph::layout(&turned, &|what: Measure<'_>| {
                super::measured(ui, theme, what)
            })
        })
    }
}

/// A layout's size, as a vector.
pub fn size_of(layout: &Layout) -> Vec2 {
    vec2(layout.size.width, layout.size.height)
}

/// The way a chart flowing `direction` flows turned: across for down,
/// down for across, each keeping whether it runs forward or back.
pub fn turn(direction: Direction) -> Direction {
    match direction {
        Direction::TopDown => Direction::LeftRight,
        Direction::LeftRight => Direction::TopDown,
        Direction::BottomUp => Direction::RightLeft,
        Direction::RightLeft => Direction::BottomUp,
    }
}

/// What text measures by in `ui` with `theme`'s type.
fn measures(ui: &Ui, theme: &Theme) -> Measures {
    [
        theme.body_size,
        theme.caption_size,
        ui.ctx().pixels_per_point(),
        fit::natural(ui, SAMPLE, theme.font(theme.body_size)),
        fit::natural(ui, SAMPLE, theme.font(theme.caption_size)),
    ]
}

/// The layouts of `chart` drawn under `id` with `theme`'s type: the ones
/// kept from an earlier frame when the chart and what its text measures
/// by are the same, else the author's laid out now and kept.
pub fn laid(ui: &Ui, theme: &Theme, chart: &Flowchart, id: Id) -> Arc<Laid> {
    let key = id.with("flow layouts");
    let measures = measures(ui, theme);
    let kept = ui.data(|data| data.get_temp::<Arc<Laid>>(key));
    if let Some(kept) = kept.filter(|kept| kept.measures == measures && kept.chart == *chart) {
        return kept;
    }
    let laid = Arc::new(Laid {
        author: pipeui_graph::layout(chart, &|what: Measure<'_>| super::measured(ui, theme, what)),
        other: OnceLock::new(),
        chart: chart.clone(),
        measures,
    });
    ui.data_mut(|data| data.insert_temp(key, Arc::clone(&laid)));
    laid
}

#[cfg(test)]
mod tests;

//! Splits, grids and tab rows: how the room is shared between panes.
//!
//! Each pane is sized by what its content needs ([`Need`], measured as it
//! was drawn last frame). Content with a natural height (a form, text, a
//! status, media with its controls) is given all of it and never scrolls
//! inside its pane; what grows (a list scrolling its rows, a picture fitted
//! to its room, a code editor) takes what is left. When what the panes need
//! together is more than the room, each takes its least and the panel
//! scrolls once, as a whole: a pane is never given less than it needs and
//! scrolled on its own.
//!
//! ```mermaid
//! flowchart TD
//!   needs[each pane's Need, from the frame before] --> fits{they fit the room?}
//!   fits -- yes --> share[natural ones get their height; the growing share the rest]
//!   fits -- no --> least[each gets its least; the panel scrolls]
//!   share --> draw[draw each pane]
//!   least --> draw
//!   draw --> measure[measure each pane's Need for the next frame]
//! ```

use egui::{Id, Ui, vec2};
use panel_spec::spec::{Direction, Grid, Layout, Split, Tab};
use serde_json::Value;

use super::super::PanelView;
use super::super::held;
use super::super::need::{CARD_CHROME, LEAST_VIEW, MIN_PINNED_VIEW, Need};
use super::{LAYOUT_STATE, Room, set_tab};
use crate::controls;
use crate::cutoff;
use crate::host::{FrameOutput, PanelHost};
use crate::theme::Theme;
use crate::views::card;

/// The narrowest a pane of a split is allowed to be before it stacks.
pub const MIN_PANE: f32 = 220.0;
/// The narrowest a cell of a grid gets.
pub const MIN_CELL: f32 = 220.0;

/// The width a side-by-side pane is given before the other gets less:
/// a list of rows reads poorly narrower than this.
pub const COMFORTABLE_PANE: f32 = 320.0;
/// What side-by-side panes leave under them, for their cards' edges.
pub const PANE_INSET: f32 = 4.0;
/// The height a pane whose need isn't known yet (the frame it first
/// shows, stacked) is given.
pub const UNKNOWN_PANE: f32 = 240.0;

/// One pane of a split or a grid: where it goes (as high as it is
/// given), what it shows and its path in the layout.
struct Pane<'l> {
    rect: egui::Rect,
    layout: &'l Layout,
    path: String,
    /// Its share of the panel's first screen ([`pane_shares`]), when the
    /// room has an end.
    share: Option<f32>,
}

/// What a pane counts as needing for its share of the first screen: one
/// that grows, nothing of its own, so its share never follows what its
/// view needed last frame; one of a natural height, that height.
fn open(need: Need) -> Need {
    match need.grows {
        true => Need {
            least: 0.0,
            grows: true,
        },
        false => need,
    }
}

/// The shares of the panel's first screen a vertical split's two panes
/// have in `room`, `gap` between, `ratio` going to the first: as
/// [`pane_heights`] gives them, each pane that grows taken to need nothing
/// of its own (a pane of a natural height keeps it), and never under
/// [`LEAST_VIEW`]. What a view in a pane fits itself to when it can (a
/// diagram choosing which way it flows): it never depends on what that
/// view needed last frame, so the choice settles. `None` when the room
/// has no end.
pub fn pane_shares(room: f32, gap: f32, ratio: f32, needs: [Need; 2]) -> Option<(f32, f32)> {
    room.is_finite().then(|| {
        let (a, b) = pane_heights(room, gap, ratio, needs.map(open));
        (a.max(LEAST_VIEW), b.max(LEAST_VIEW))
    })
}

/// The shares of the panel's first screen a grid's rows have in `room`,
/// `gap` between, by what each row needs (`rows`): as [`row_heights`]
/// gives them, rows that grow taken to need nothing of their own (see
/// [`pane_shares`]). `None` when the room has no end.
pub fn row_shares(room: f32, gap: f32, rows: &[Need]) -> Option<Vec<f32>> {
    room.is_finite().then(|| {
        let open: Vec<Need> = rows.iter().copied().map(open).collect();
        row_heights(room, gap, &open)
            .into_iter()
            .map(|share| share.max(LEAST_VIEW))
            .collect()
    })
}

/// The heights of a vertical split's two panes in `room` with `gap`
/// between, `ratio` going to the first, by what each needs (`needs`).
/// When they need more than the room together, each gets its least (the
/// panel scrolls, as a whole). Else one with a natural height gets just
/// that, never stretched, and one that grows the rest; two that grow share
/// it by `ratio`, each keeping its least; two of a natural height leave
/// what is over under them.
pub fn pane_heights(room: f32, gap: f32, ratio: f32, needs: [Need; 2]) -> (f32, f32) {
    let [a, b] = needs;
    let left = match room.is_finite() {
        true => (room - gap).max(0.0),
        false => 0.0,
    };
    if a.least + b.least >= left {
        return (a.least, b.least);
    }
    let first = match (a.grows, b.grows) {
        (false, false) => return (a.least, b.least),
        (false, true) => a.least,
        (true, false) => left - b.least,
        (true, true) => (left * ratio.clamp(0.1, 0.9)).clamp(a.least, left - b.least),
    };
    (first, left - first)
}

/// The height a pane that needs `need` is given of side-by-side panes
/// `height` high: all of it when it grows, else its natural height, never
/// stretched (a command's card beside a list keeps its own height).
fn given(need: Need, height: f32) -> f32 {
    match need.grows {
        true => height,
        false => need.least.min(height),
    }
}

/// The widths of a horizontal split's two panes in `total` with `gap`
/// between, `ratio` going to the first: a pane short of
/// [`COMFORTABLE_PANE`] takes it from the other while that one keeps as
/// much. A pane that needs more than its share (`least`, each pane's: a
/// table's columns, as its view says them) takes it
/// from the other, as far as the other keeps its own need and
/// [`MIN_PANE`]; when both need more than there is, each keeps its share
/// (live run 15's Level Maps at 1200 x 800: a five-column table in a 0.3
/// pane dropped its last column and cut its cells while the pane beside
/// it had slack).
pub fn pane_widths(total: f32, gap: f32, ratio: f32, least: [f32; 2]) -> (f32, f32) {
    let room = total - gap;
    let share = room * ratio.clamp(0.1, 0.9);
    let comfortable = COMFORTABLE_PANE.min(room / 2.0);
    let first = share.clamp(comfortable, (room - comfortable).max(comfortable));
    let second = room - first;
    // What a pane that `has` less than it `needs` takes from the other's
    // slack over its own need.
    let widened = |has: f32, needs: f32, other: f32, other_needs: f32| {
        let slack = other - other_needs.max(MIN_PANE);
        has + (needs - has).clamp(0.0, slack.max(0.0))
    };
    let first = widened(first, least[0], second, least[1]);
    let second = widened(room - first, least[1], first, least[0]);
    (room - second, second)
}

/// The height of the one pane of a panel that fills its `room`, by what it
/// needed as last drawn (`known`): a view that grows takes the room, or
/// its least when that is more; one that doesn't keeps its natural
/// height; before it was drawn the room is all there is to go on.
pub fn root_height(known: Option<Need>, room: f32) -> f32 {
    match known {
        Some(need) if !need.grows => need.least,
        Some(need) => room.max(need.least),
        None => room,
    }
}

/// The height of side-by-side panes in `room`: the room, or more when one
/// of them needs more (`needs`), the panel then scrolling as a whole.
pub fn side_height(room: f32, needs: [Need; 2]) -> f32 {
    let room = if room.is_finite() { room.max(0.0) } else { 0.0 };
    room.max(needs[0].least).max(needs[1].least)
}

/// The heights of a grid's rows in `room` with `gap` between, by what
/// each row needs (`rows`): as [`pane_heights`], each its least when they
/// don't fit; else the rows that grow share what is left over their
/// least, and rows of a natural height keep just that.
pub fn row_heights(room: f32, gap: f32, rows: &[Need]) -> Vec<f32> {
    let gaps = gap * rows.len().saturating_sub(1) as f32;
    let left = match room.is_finite() {
        true => (room - gaps).max(0.0),
        false => 0.0,
    };
    let total: f32 = rows.iter().map(|row| row.least).sum();
    let growing = rows.iter().filter(|row| row.grows).count();
    let extra = (left - total).max(0.0);
    rows.iter()
        .map(|row| match row.grows {
            true => row.least + extra / growing as f32,
            false => row.least,
        })
        .collect()
}

/// How many columns of at least `least` fit in `width` with `gap`
/// between, at most `asked`, at least one.
pub fn columns_that_fit(asked: usize, width: f32, gap: f32, least: f32) -> usize {
    let fit = (((width + gap) / (least + gap)).floor() as usize).max(1);
    asked.clamp(1, fit)
}

/// What a pane not measured yet (the frame it first shows) counts as
/// needing: [`UNKNOWN_PANE`] of natural content, so it is never given
/// nothing.
pub(super) const UNKNOWN: Need = Need::fixed(UNKNOWN_PANE);

impl PanelView {
    /// What the pane at `path` needed last frame, or [`UNKNOWN`].
    fn needed(&self, ui: &Ui, path: &str) -> Need {
        let id = least_id(&self.spec.panel_id, path, HEIGHT);
        ui.data(|data| data.get_temp(id)).unwrap_or(UNKNOWN)
    }

    /// Two layouts side by side, or one over the other, each in its own
    /// pane, sized by what each needs ([`pane_heights`], [`side_height`]);
    /// side by side ones that would be too narrow stack, sized as one over
    /// the other. Its panes divide `share`, what it has of the panel's first
    /// screen ([`pane_shares`]). What it needs, for the node it is in.
    pub(super) fn split(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        split: &Split,
        (path, share): (&str, Option<f32>),
        theme: &Theme,
        out: &mut FrameOutput,
    ) -> Need {
        let gap = theme.group_gap;
        // A hair is left under the panes so their cards' bottom edges
        // show inside the panel's own scroll.
        let room = ui.available_height() - PANE_INSET;
        // What it has of the first screen: its share, never the height its
        // pane was given for what it needed last frame. Given none (the room
        // has no end), it has none to pass on.
        let screen = share.map_or(f32::INFINITY, |share| share - PANE_INSET);
        let total = ui.available_width();
        let ratio = split.ratio as f32;
        let paths = [format!("{path}/a"), format!("{path}/b")];
        let needs = [self.needed(ui, &paths[0]), self.needed(ui, &paths[1])];
        // What each half said it needs last frame, across.
        let wide = paths.clone().map(|half| {
            let id = least_id(&self.spec.panel_id, &half, WIDTH);
            ui.data(|data| data.get_temp(id)).unwrap_or(0.0)
        });
        let top = ui.cursor().min;
        let halves = [&split.a, &split.b];
        let beside = match split.direction {
            Direction::Horizontal => {
                let (first, second) = pane_widths(total, gap, ratio, wide);
                (first >= MIN_PANE && second >= MIN_PANE).then_some((first, second))
            }
            Direction::Vertical => None,
        };
        let (bottom, need) = match beside {
            Some((first, second)) => {
                let height = side_height(room, needs);
                // Side by side, each has the whole room on the first screen.
                let share = screen.is_finite().then_some(screen);
                let lefts = [top.x, top.x + first + gap];
                let mut bottom = top.y;
                let mut need = Need::default();
                for (at, width) in [first, second].into_iter().enumerate() {
                    let pane = Pane {
                        rect: egui::Rect::from_min_size(
                            egui::pos2(lefts[at], top.y),
                            vec2(width, given(needs[at], height)),
                        ),
                        layout: halves[at],
                        path: paths[at].clone(),
                        share,
                    };
                    let (under, drawn) = self.pane_in(ui, host, pane, theme, out);
                    bottom = bottom.max(under);
                    need = need.beside(drawn);
                }
                (bottom, need)
            }
            None => {
                let heights = pane_heights(room, gap, ratio, needs);
                let shares = pane_shares(screen, gap, ratio, needs);
                let a = Pane {
                    rect: egui::Rect::from_min_size(top, vec2(total, heights.0)),
                    layout: halves[0],
                    path: paths[0].clone(),
                    share: shares.map(|shares| shares.0),
                };
                // The second starts where the first was given to end (a
                // split in it ends a hair short), or under what it drew.
                let (under, first) = self.pane_in(ui, host, a, theme, out);
                let under = under.max(top.y + heights.0);
                let b = Pane {
                    rect: egui::Rect::from_min_size(
                        egui::pos2(top.x, under + gap),
                        vec2(total, heights.1),
                    ),
                    layout: halves[1],
                    path: paths[1].clone(),
                    share: shares.map(|shares| shares.1),
                };
                let (bottom, second) = self.pane_in(ui, host, b, theme, out);
                (bottom, first.over(second, gap))
            }
        };
        ui.advance_cursor_after_rect(egui::Rect::from_min_max(
            top,
            egui::pos2(top.x + total, bottom),
        ));
        need
    }

    /// Draw a pane, clipped to its width (a pane whose content can't
    /// shrink to fit, such as a strip of frames or a row of buttons, is cut
    /// at its edge, never pushing the other pane past the room) and as high
    /// as it is given; the bottom of what it drew, and what it needs. What
    /// runs past its height (it was sized by the frame before, or holds
    /// more than it said) scrolls in it and is reported cut off.
    fn pane_in(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        pane: Pane<'_>,
        theme: &Theme,
        out: &mut FrameOutput,
    ) -> (f32, Need) {
        let Pane {
            rect,
            layout,
            path,
            share,
        } = pane;
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(&path)
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        let clip = ui.clip_rect();
        child.set_clip_rect(egui::Rect::from_x_y_ranges(
            rect.left().max(clip.left())..=rect.right().min(clip.right()),
            clip.y_range(),
        ));
        child.set_width(rect.width());
        let outer_short = self.pane_short.take();
        // A pane of one component keeps its card where the pane is and
        // scrolls inside it: scrolled with the card, its edge left and
        // what scrolled ran up to the pane's edge bare (live run 11's
        // Level Editor fields).
        // The parts of one item's area are one column on one card, which
        // scrolls them together.
        let column = self.column_of(layout);
        let lone = match (&column, layout) {
            (None, Layout::Single(slot)) => self.lone_instance(slot),
            _ => None,
        };
        let (need, (holds, showing)) = match (&column, &lone) {
            (Some(parts), _) => self.column_in(&mut child, host, (parts, &path), theme, out),
            (None, Some(instance)) => {
                // Its view is told its share of the first screen as what
                // of its pane is past it, taken from the room it has.
                let room = Room::Pane(share.map(|share| rect.height() - share));
                let mut need = Need::default();
                let mut shown = (egui::Vec2::ZERO, egui::Vec2::ZERO);
                card(&mut child, theme, |ui| {
                    let inner = ui.available_height().max(0.0);
                    ui.set_min_height(inner);
                    let scrolled = egui::ScrollArea::vertical()
                        .id_salt(("pane", &path))
                        .max_height(inner)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            self.instance_body(ui, host, instance, theme, room, out)
                        });
                    need = scrolled.inner.plus(CARD_CHROME);
                    shown = (scrolled.content_size, scrolled.inner_rect.size());
                });
                let subject = self
                    .slices
                    .get(&instance.id)
                    .and_then(|slice| held::subject(slice));
                let need = held::need(&mut self.held, &instance.id, subject, rect.width(), need);
                (need, shown)
            }
            (None, None) => {
                let height = rect.height();
                let scrolled = egui::ScrollArea::vertical()
                    .id_salt(("pane", &path))
                    .max_height(height)
                    .auto_shrink([false, true])
                    .show(&mut child, |ui| {
                        ui.set_width(ui.available_width());
                        self.layout(ui, host, layout, (&path, share), theme, out)
                    });
                let shown = (scrolled.content_size, scrolled.inner_rect.size());
                (scrolled.inner, shown)
            }
        };
        let lone = lone.as_deref();
        cutoff::report(ui, &|| self.pane_cut(layout, lone), holds.y, showing.y);
        // What can't shrink to the pane's width is cut at its edge.
        let edge = || cutoff::Cut {
            part: Some(RIGHT_SIDE.to_owned()),
            ..self.pane_cut(layout, lone)
        };
        cutoff::report(ui, &edge, holds.x, showing.x);
        remember(ui, least_id(&self.spec.panel_id, &path, HEIGHT), need);
        // The width it needs: its own, and what its view is short of it.
        let short = self.pane_short.take();
        let width = short.map_or(0.0, |short| rect.width() + short);
        remember(ui, least_id(&self.spec.panel_id, &path, WIDTH), width);
        self.pane_short = outer_short.into_iter().chain(short).reduce(f32::max);
        (child.min_rect().bottom(), need)
    }

    /// A panel of one component that fills its room (see
    /// [`PanelView::fill_room`]) drawn as a pane: `room` tall (more, when
    /// it needs more: the panel then scrolls), its view taking what its
    /// controls leave; a view that doesn't grow keeps its card at its
    /// natural height. `over` is what stands over it (the header); `prior` what
    /// it needed as last drawn. Returns
    /// whether the panel is one that fills; if not, nothing was drawn.
    pub(super) fn fill_root(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        (layout, room, over, prior): (&Layout, f32, f32, Option<(f32, Need)>),
        theme: &Theme,
        out: &mut FrameOutput,
    ) -> bool {
        let lone = match layout {
            Layout::Single(slot) => self.lone_instance(slot),
            _ => None,
        };
        if !self.fills || lone.is_none() || !room.is_finite() {
            return false;
        }
        let known = prior.map(|(_, need)| need);
        let height = root_height(known, room);
        let rect = egui::Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), height));
        let pane = Pane {
            rect,
            layout,
            path: "root".to_owned(),
            share: Some(room),
        };
        // This pane keeps its view at what the view says; panes beside
        // others keep a comfortable least.
        self.floor = MIN_PINNED_VIEW;
        let (_, need) = self.pane_in(ui, host, pane, theme, out);
        self.floor = LEAST_VIEW;
        ui.allocate_rect(rect, egui::Sense::hover());
        if known.is_none_or(|known| known.moved(&need)) {
            cutoff::moved(ui);
        }
        self.filled = Some((over, need));
        true
    }

    /// Which of the `count` tabs at `path` is open.
    fn tab_at(&self, path: &str, count: usize) -> usize {
        self.state
            .components
            .get(LAYOUT_STATE)
            .and_then(|layout| layout.get("tabs")?.get(path))
            .and_then(Value::as_u64)
            .map_or(0, |at| at as usize)
            .min(count.saturating_sub(1))
    }

    /// A row of tabs over the selected one's content, with the header
    /// entries scoped to it; the content has what is left of `share`, its
    /// share of the first screen, under them. What it needs counts the
    /// strip and that header over what the content needs.
    pub(super) fn tabs(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        tabs: &[Tab],
        (path, share): (&str, Option<f32>),
        theme: &Theme,
        out: &mut FrameOutput,
    ) -> Need {
        let top = ui.cursor().top();
        let mut at = self.tab_at(path, tabs.len());
        let labels: Vec<String> = tabs.iter().map(|tab| tab.title.clone()).collect();
        let id = Id::unique(("tabs", &self.spec.panel_id, path));
        if controls::tabs(ui, id, &labels, &mut at).changed() {
            let layout = self
                .state
                .components
                .entry(LAYOUT_STATE.to_owned())
                .or_insert(Value::Null);
            set_tab(layout, path, at);
        }
        ui.add_space(theme.gap);
        let Some(tab) = tabs.get(at) else {
            return Need::fixed(ui.cursor().top() - top);
        };
        let content = format!("{path}/tab{at}");
        let own = self.scoped_under(path, at);
        if !own.is_empty() {
            self.header_block(ui, host, &own, path, theme, out);
            ui.add_space(theme.gap);
        }
        let above = ui.cursor().top() - top;
        let share = share.map(|share| share - above);
        self.layout(ui, host, &tab.content, (&content, share), theme, out)
            .plus(above)
    }

    /// Cells in rows, as many columns as fit, each cell a pane; the rows
    /// share the room by what they need ([`row_heights`]), so a long cell
    /// never pushes the next row below the fold (live run 10's Code &
    /// Data tab) and a cell of fields shows whole. Its rows divide `share`,
    /// what it has of the first screen ([`row_shares`]). What it needs.
    pub(super) fn grid(
        &mut self,
        ui: &mut Ui,
        host: &dyn PanelHost,
        grid: &Grid,
        (path, share): (&str, Option<f32>),
        theme: &Theme,
        out: &mut FrameOutput,
    ) -> Need {
        let gap = theme.group_gap;
        let width = ui.available_width();
        let across = columns_that_fit(grid.cols.max(1) as usize, width, gap, MIN_CELL);
        let cell = (width - gap * (across - 1) as f32) / across as f32;
        let paths: Vec<String> = (0..grid.cells.len())
            .map(|at| format!("{path}/{at}"))
            .collect();
        let rows: Vec<Need> = paths
            .chunks(across)
            .map(|row| {
                row.iter()
                    .map(|cell| self.needed(ui, cell))
                    .fold(Need::default(), Need::beside)
            })
            .collect();
        let room = ui.available_height() - PANE_INSET;
        let heights = row_heights(room, gap, &rows);
        // Its share of the first screen; none when it was given none.
        let screen = share.map_or(f32::INFINITY, |share| share - PANE_INSET);
        let shares = row_shares(screen, gap, &rows);
        let top = ui.cursor().min;
        let (mut y, mut bottom) = (top.y, top.y);
        let mut need = Need::default();
        for (row, cells) in grid.cells.chunks(across).enumerate() {
            let mut drawn = Need::default();
            let mut under = y;
            for (column, layout) in cells.iter().enumerate() {
                let x = top.x + column as f32 * (cell + gap);
                let pane = Pane {
                    rect: egui::Rect::from_min_size(
                        egui::pos2(x, y),
                        vec2(
                            cell,
                            given(self.needed(ui, &paths[row * across + column]), heights[row]),
                        ),
                    ),
                    layout,
                    path: paths[row * across + column].clone(),
                    share: shares.as_ref().map(|shares| shares[row]),
                };
                let (end, cell_need) = self.pane_in(ui, host, pane, theme, out);
                under = under.max(end);
                drawn = drawn.beside(cell_need);
            }
            need = match row {
                0 => drawn,
                _ => need.over(drawn, gap),
            };
            bottom = under.max(y + heights[row]);
            y = bottom + gap;
        }
        ui.advance_cursor_after_rect(egui::Rect::from_min_max(
            top,
            egui::pos2(top.x + width, bottom),
        ));
        need
    }

    /// What is cut when the pane showing `layout` is: its lone component
    /// (`lone`), else the slots in it.
    fn pane_cut(&self, layout: &Layout, lone: Option<&super::super::Instance>) -> cutoff::Cut {
        let (component, title) = match lone {
            Some(instance) => (instance.id.clone(), self.title_of(instance)),
            None => {
                let slots = layout.slots().join(", ");
                (slots.clone(), format!("The pane of {slots}"))
            }
        };
        cutoff::Cut::new(&self.spec.panel_id, &component, &title)
    }
}

/// What is cut of a pane's content that runs past its right edge.
pub const RIGHT_SIDE: &str = "The right side";

/// The axis of a pane's least kept under [`least_id`]: its height.
const HEIGHT: &str = "height";
/// The axis of a pane's least kept under [`least_id`]: its width.
const WIDTH: &str = "width";

/// Where the least `axis` of the pane at `path` of `panel` is kept.
fn least_id(panel: &str, path: &str, axis: &str) -> Id {
    Id::unique(("pane least", panel, path, axis))
}

/// Keep `least` at `id` for the next frame, drawing again when it moved.
pub(super) fn remember<T>(ui: &Ui, id: Id, least: T)
where
    T: Moved + Clone + Send + Sync + 'static,
{
    let known: Option<T> = ui.data(|data| data.get_temp(id));
    if known.is_none_or(|known| known.moved(&least)) {
        ui.data_mut(|data| data.insert_temp(id, least));
        cutoff::moved(ui);
    }
}

/// A measure kept for the next frame: whether a new one moved from it.
pub(super) trait Moved {
    /// Whether `now` is far enough from `self` to draw again.
    fn moved(&self, now: &Self) -> bool;
}

impl Moved for f32 {
    fn moved(&self, now: &Self) -> bool {
        (self - now).abs() > 0.5
    }
}

impl Moved for Need {
    fn moved(&self, now: &Self) -> bool {
        self.grows != now.grows || self.least.moved(&now.least)
    }
}

#[cfg(test)]
mod tests;

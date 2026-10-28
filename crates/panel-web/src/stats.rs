//! What the webviews were told, counted, for a debug window: how often
//! they are hidden, parked, resized, moved and shown, in total and over
//! the last second. A smooth window shows 0 hides a second while menus,
//! popovers and tooltips come and go.

use std::collections::VecDeque;

/// Over how many seconds a rate is counted.
pub const WINDOW: f64 = 1.0;

/// The most recent events each kind remembers for its rate.
const REMEMBERED: usize = 1024;

/// One kind of change, in [`WebStats::totals`] order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Made invisible (`set_visible(false)`).
    Hide,
    /// Moved off-window, keeping its size.
    Park,
    /// Given a new size.
    Resize,
    /// Moved, keeping its size.
    Move,
    /// Made visible (`set_visible(true)`).
    Show,
    /// Made.
    Create,
}

/// The counts, for the debug window.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WebStats {
    /// Hides over the last second.
    pub hides_per_s: f64,
    /// Parks over the last second.
    pub parks_per_s: f64,
    /// Resizes over the last second.
    pub resizes_per_s: f64,
    /// Moves over the last second.
    pub moves_per_s: f64,
    /// Every change since the host was made: hides, parks, resizes, moves,
    /// shows and webviews made.
    pub totals: [u64; 6],
    /// Webviews alive now.
    pub views: usize,
    /// Of those, showing now.
    pub showing: usize,
}

/// The counter behind [`WebStats`].
#[derive(Debug, Clone, Default)]
pub struct Stats {
    /// When each kind last happened, oldest first, by kind.
    recent: [VecDeque<f64>; 6],
    /// How often each kind happened.
    totals: [u64; 6],
}

impl Stats {
    /// Count `change`, which happened at `now` seconds.
    pub fn record(&mut self, change: Change, now: f64) {
        let index = index(change);
        self.totals[index] += 1;
        let recent = &mut self.recent[index];
        if recent.len() == REMEMBERED {
            recent.pop_front();
        }
        recent.push_back(now);
    }

    /// The counts at `now` seconds, with `views` webviews of which
    /// `showing` show.
    pub fn snapshot(&self, now: f64, views: usize, showing: usize) -> WebStats {
        let rate = |change| {
            let since = now - WINDOW;
            self.recent[index(change)]
                .iter()
                .filter(|at| **at > since)
                .count() as f64
                / WINDOW
        };
        WebStats {
            hides_per_s: rate(Change::Hide),
            parks_per_s: rate(Change::Park),
            resizes_per_s: rate(Change::Resize),
            moves_per_s: rate(Change::Move),
            totals: self.totals,
            views,
            showing,
        }
    }
}

/// Where `change` is counted: its place in [`WebStats::totals`].
fn index(change: Change) -> usize {
    change as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_count_the_last_second_and_totals_everything() {
        let mut stats = Stats::default();
        for at in [0.1, 0.6, 1.2, 1.4] {
            stats.record(Change::Hide, at);
        }
        stats.record(Change::Park, 1.3);
        stats.record(Change::Resize, 1.35);
        stats.record(Change::Move, 1.36);
        stats.record(Change::Show, 0.2);
        stats.record(Change::Create, 0.0);
        let now = stats.snapshot(1.5, 3, 1);
        assert_eq!(
            now,
            WebStats {
                hides_per_s: 3.0,
                parks_per_s: 1.0,
                resizes_per_s: 1.0,
                moves_per_s: 1.0,
                totals: [4, 1, 1, 1, 1, 1],
                views: 3,
                showing: 1,
            }
        );
        assert_eq!(stats.snapshot(9.0, 0, 0).hides_per_s, 0.0);
    }

    #[test]
    fn only_the_most_recent_events_are_remembered() {
        let mut stats = Stats::default();
        for _ in 0..REMEMBERED + 5 {
            stats.record(Change::Park, 1.0);
        }
        assert_eq!(stats.recent[1].len(), REMEMBERED);
        assert_eq!(stats.snapshot(1.0, 0, 0).totals[1], REMEMBERED as u64 + 5);
    }
}

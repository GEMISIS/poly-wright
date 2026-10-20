//! Frame timing: measured, not assumed.
//!
//! eframe reports how long the previous frame kept the CPU busy. The shell
//! keeps the last [`WINDOW`] of those so the debug window can show the median,
//! the 95th percentile, the slowest frame and how many frames hitched.

use std::collections::VecDeque;

/// How many recent frames the statistics cover: about four seconds at 60 Hz.
pub(crate) const WINDOW: usize = 240;

/// A frame slower than this missed a 60 Hz deadline: a hitch.
pub(crate) const HITCH_SECS: f32 = 0.0167;

/// A frame slower than this is logged as a warning: the UI thread was busy
/// long enough for the user to notice.
pub(crate) const SLOW_SECS: f32 = 0.050;

/// The recent frame times, in seconds.
#[derive(Debug, Default)]
pub(crate) struct FrameStats {
    samples: VecDeque<f32>,
    first: Option<f32>,
}

/// A summary of the recent frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct StatsSummary {
    /// How many frames the summary covers.
    pub(crate) frames: usize,
    /// The median frame time, in seconds.
    pub(crate) p50: f32,
    /// The 95th-percentile frame time, in seconds.
    pub(crate) p95: f32,
    /// The slowest frame time, in seconds.
    pub(crate) max: f32,
    /// How many of the frames were slower than [`HITCH_SECS`].
    pub(crate) hitches: usize,
}

impl FrameStats {
    /// Record the previous frame's CPU time, as eframe reports it. eframe has
    /// no time for the very first frame, and the headless test harness never
    /// has one, so `None` is ignored.
    ///
    /// The first time that arrives is kept apart: it pays one-off start-up
    /// costs such as uploading the font atlas, so it is logged as start-up time
    /// rather than counted as a hitch.
    pub(crate) fn record(&mut self, cpu_usage: Option<f32>) {
        let Some(secs) = cpu_usage else {
            return;
        };
        if self.first.is_none() {
            self.first = Some(secs);
            let ms = secs * 1000.0;
            tracing::info!(ms, "the first frame rendered");
            return;
        }
        if self.samples.len() == WINDOW {
            self.samples.pop_front();
        }
        self.samples.push_back(secs);
        if secs > SLOW_SECS {
            let ms = secs * 1000.0;
            tracing::warn!(ms, "slow frame: the UI thread was busy for over 50 ms");
        }
    }

    /// How long the first measured frame took, in seconds.
    pub(crate) fn first_frame(&self) -> Option<f32> {
        self.first
    }

    /// The summary of the recent frames, or `None` before any were measured.
    pub(crate) fn snapshot(&self) -> Option<StatsSummary> {
        if self.samples.is_empty() {
            return None;
        }
        let mut sorted: Vec<f32> = self.samples.iter().copied().collect();
        sorted.sort_by(f32::total_cmp);
        Some(StatsSummary {
            frames: sorted.len(),
            p50: percentile(&sorted, 0.50),
            p95: percentile(&sorted, 0.95),
            max: percentile(&sorted, 1.0),
            hitches: sorted.iter().filter(|&&secs| secs > HITCH_SECS).count(),
        })
    }
}

/// Over how many seconds a [`Rate`] counts.
pub(crate) const RATE_SECS: f64 = 1.0;

/// How often something happened over the last [`RATE_SECS`], such as the
/// native menu bar being rebuilt.
#[derive(Debug, Default)]
pub(crate) struct Rate {
    /// When it happened, oldest first, within the window.
    recent: VecDeque<f64>,
}

impl Rate {
    /// It happened at `now`, in seconds.
    pub(crate) fn record(&mut self, now: f64) {
        self.recent.push_back(now);
        self.forget(now);
    }

    /// How many times it happened in the [`RATE_SECS`] up to `now`.
    pub(crate) fn per_second(&mut self, now: f64) -> f64 {
        self.forget(now);
        self.recent.len() as f64 / RATE_SECS
    }

    /// Forget what happened before the window ending at `now`.
    fn forget(&mut self, now: f64) {
        while self.recent.front().is_some_and(|at| now - at > RATE_SECS) {
            self.recent.pop_front();
        }
    }
}

/// The nearest-rank `quantile` (0 to 1) of ascending `sorted`, or 0 when it
/// is empty.
fn percentile(sorted: &[f32], quantile: f32) -> f32 {
    let rank = (quantile * sorted.len() as f32).ceil() as usize;
    let index = rank.min(sorted.len()).saturating_sub(1);
    sorted.get(index).copied().unwrap_or_default()
}

#[cfg(test)]
mod tests;

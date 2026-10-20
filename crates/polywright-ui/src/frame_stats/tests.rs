use polywright_testkit::tracing_guard;

use super::*;

fn stats_after(samples: &[f32]) -> FrameStats {
    let mut stats = FrameStats::default();
    stats.record(Some(0.2));
    for &secs in samples {
        stats.record(Some(secs));
    }
    stats
}

#[test]
fn nothing_measured_means_no_summary() {
    let mut stats = FrameStats::default();
    stats.record(None);
    assert_eq!(stats.snapshot(), None);
    assert_eq!(stats.first_frame(), None);
}

#[test]
fn the_first_frame_is_start_up_time_not_a_hitch() {
    let _trace = tracing_guard();
    let stats = stats_after(&[]);
    assert_eq!(stats.first_frame(), Some(0.2));
    assert_eq!(stats.snapshot(), None);
}

#[test]
fn the_summary_reports_percentiles_max_and_hitches() {
    let _trace = tracing_guard();
    let mut samples: Vec<f32> = (1..=100).map(|ms| ms as f32 / 1000.0).collect();
    samples.reverse();
    let summary = stats_after(&samples).snapshot().unwrap();
    assert_eq!(
        summary,
        StatsSummary {
            frames: 100,
            p50: 0.050,
            p95: 0.095,
            max: 0.100,
            hitches: 84,
        }
    );
}

#[test]
fn a_single_frame_is_every_percentile() {
    let _trace = tracing_guard();
    let summary = stats_after(&[0.004]).snapshot().unwrap();
    assert_eq!(
        summary,
        StatsSummary {
            frames: 1,
            p50: 0.004,
            p95: 0.004,
            max: 0.004,
            hitches: 0,
        }
    );
}

#[test]
fn only_the_most_recent_window_is_kept() {
    let _trace = tracing_guard();
    let mut samples = vec![0.030; 10];
    samples.extend(std::iter::repeat_n(0.002, WINDOW));
    let summary = stats_after(&samples).snapshot().unwrap();
    assert_eq!(summary.frames, WINDOW);
    assert_eq!(summary.max, 0.002);
    assert_eq!(summary.hitches, 0);
}

#[test]
fn the_hitch_threshold_is_a_60_hz_deadline() {
    let _trace = tracing_guard();
    let summary = stats_after(&[0.0166, 0.0168]).snapshot().unwrap();
    assert_eq!(summary.hitches, 1);
}

#[test]
fn a_rate_counts_the_last_second() {
    let mut rate = Rate::default();
    assert_eq!(rate.per_second(0.0), 0.0);
    rate.record(1.0);
    rate.record(1.5);
    assert_eq!(rate.per_second(1.9), 2.0);
    rate.record(2.4);
    assert_eq!(rate.per_second(2.4), 2.0, "the first is over a second old");
    assert_eq!(rate.per_second(10.0), 0.0);
}

#[test]
fn percentile_handles_the_edges() {
    assert_eq!(percentile(&[1.0, 2.0], 0.0), 1.0);
    assert_eq!(percentile(&[1.0, 2.0], 1.0), 2.0);
    assert_eq!(percentile(&[], 0.5), 0.0);
}

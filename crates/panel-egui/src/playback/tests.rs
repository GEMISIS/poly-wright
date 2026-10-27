use egui::{Context, Id};

use super::*;

/// What the clock says at input time `time`.
fn at(ctx: &Context, time: f64, saved: Playback) -> Playback {
    live_at(ctx, Id::unique("clock"), saved, time)
}

#[test]
fn a_paused_playhead_stays_where_it_was_saved() {
    let ctx = Context::default();
    let saved = Playback {
        position_ms: 500,
        playing: false,
    };
    assert_eq!(at(&ctx, 1.0, saved), saved);
    assert_eq!(at(&ctx, 9.0, saved), saved);
    assert_eq!(live(&ctx, Id::unique("other"), saved), saved);
}

#[test]
fn a_playing_playhead_advances_from_when_it_started() {
    let ctx = Context::default();
    let saved = Playback {
        position_ms: 500,
        playing: true,
    };
    assert_eq!(at(&ctx, 1.0, saved).position_ms, 500);
    assert_eq!(at(&ctx, 1.25, saved).position_ms, 750);
    // A new saved place starts the clock again.
    let moved = Playback {
        position_ms: 0,
        playing: true,
    };
    assert_eq!(at(&ctx, 2.0, moved).position_ms, 0);
    assert_eq!(at(&ctx, 2.5, moved).position_ms, 500);
}

#[test]
fn times_loop_and_read_as_clocks() {
    assert_eq!(looped(1_250, 1_000), 250);
    assert_eq!(looped(1_250, 0), 0);
    assert_eq!(clock(0), "0:00.0");
    assert_eq!(clock(61_250), "1:01.2");
}

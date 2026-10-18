//! Plays cues through an output the binary supplies.

use std::sync::Arc;

use crate::{Cue, CueBank};

/// One sound for the output to play.
#[derive(Debug, Clone)]
pub struct PlayRequest {
    /// Mono samples in `[-1.0, 1.0]`, shared with the [`CueBank`].
    pub samples: Arc<[f32]>,
    /// The samples' rate in Hz.
    pub sample_rate: u32,
    /// The gain to apply while playing, in `[0.0, 1.0]`.
    pub gain: f32,
}

/// Where cues go: the binary's audio device, or a recorder in tests.
pub type Output = Box<dyn Fn(PlayRequest) + Send + Sync>;

/// Plays cues from a [`CueBank`] through an [`Output`].
pub struct Player {
    /// Every cue, already rendered.
    bank: CueBank,
    /// Where requests go.
    output: Output,
}

impl Player {
    /// A player for `bank` that sends every sound to `output`.
    pub fn new(bank: CueBank, output: Output) -> Self {
        Self { bank, output }
    }

    /// Play `cue` at `volume` (clamped to `[0.0, 1.0]`). A volume of zero
    /// sends nothing to the output.
    ///
    /// NaN counts as zero. Playing only clones a shared buffer: it never
    /// synthesizes or allocates.
    pub fn play(&self, cue: Cue, volume: f32) {
        let gain = gain(volume);
        if gain > 0.0 {
            (self.output)(PlayRequest {
                samples: self.bank.get(cue),
                sample_rate: self.bank.sample_rate(),
                gain,
            });
        }
    }
}

/// `volume` clamped to `[0.0, 1.0]`, with NaN as silence.
fn gain(volume: f32) -> f32 {
    if volume.is_nan() {
        0.0
    } else {
        volume.clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::synth;

    /// A player whose output records every request.
    fn recording(rate: u32) -> (Player, Arc<Mutex<Vec<PlayRequest>>>) {
        let played = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&played);
        let output: Output = Box::new(move |request| sink.lock().unwrap().push(request));
        (Player::new(CueBank::new(rate), output), played)
    }

    /// Each recorded request's cue samples, rate and gain, comparable as a
    /// whole.
    fn summary(played: &Mutex<Vec<PlayRequest>>) -> Vec<(Vec<f32>, u32, f32)> {
        played
            .lock()
            .unwrap()
            .iter()
            .map(|r| (r.samples.to_vec(), r.sample_rate, r.gain))
            .collect()
    }

    #[test]
    fn gain_clamps_to_the_unit_range() {
        assert_eq!(gain(0.25), 0.25);
        assert_eq!(gain(1.0), 1.0);
        assert_eq!(gain(1.5), 1.0);
        assert_eq!(gain(f32::INFINITY), 1.0);
        assert_eq!(gain(-0.5), 0.0);
        assert_eq!(gain(f32::NEG_INFINITY), 0.0);
        assert_eq!(gain(f32::NAN), 0.0);
    }

    #[test]
    fn play_sends_the_banked_cue_at_the_clamped_gain() {
        let (player, played) = recording(44_100);
        player.play(Cue::Confirm, 0.5);
        player.play(Cue::Click, 3.0);
        let confirm = synth::render(Cue::Confirm, 44_100);
        let click = synth::render(Cue::Click, 44_100);
        assert_eq!(
            summary(&played),
            [(confirm, 44_100, 0.5), (click, 44_100, 1.0)]
        );
    }

    #[test]
    fn play_shares_the_bank_buffer() {
        let (player, played) = recording(48_000);
        player.play(Cue::Done, 1.0);
        let requests = played.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(Arc::ptr_eq(
            &requests[0].samples,
            &player.bank.get(Cue::Done)
        ));
    }

    #[test]
    fn silent_volumes_send_nothing() {
        let (player, played) = recording(48_000);
        for volume in [0.0, -0.0, -1.0, f32::NEG_INFINITY, f32::NAN] {
            for cue in Cue::ALL {
                player.play(cue, volume);
            }
        }
        assert!(played.lock().unwrap().is_empty());
    }

    #[test]
    fn every_cue_plays_once_per_call() {
        let (player, played) = recording(48_000);
        for cue in Cue::ALL {
            player.play(cue, 0.8);
        }
        let expected: Vec<(Vec<f32>, u32, f32)> = Cue::ALL
            .iter()
            .map(|&cue| (synth::render(cue, 48_000), 48_000, 0.8))
            .collect();
        assert_eq!(summary(&played), expected);
    }

    #[test]
    fn a_player_can_move_between_threads() {
        let (player, played) = recording(48_000);
        std::thread::spawn(move || player.play(Cue::Error, 0.3))
            .join()
            .unwrap();
        assert_eq!(summary(&played)[0].2, 0.3);
    }
}

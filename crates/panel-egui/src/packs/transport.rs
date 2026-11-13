//! `ctl.transport`: play, pause, step and scrub.
//!
//! It only moves the playhead, which is view state
//! ([`ViewState::playback`] under the instance): never a mutation, never
//! logged. The view reports how long its content runs, and whether it
//! loops; a click on its timeline seeks. While it plays, the playhead
//! advances by the clock ([`crate::playback`]).
//!
//! - **Looping or not.** A sprite's frames play round and round. A sound,
//!   a video or clips in time play to their end and rest there (saved,
//!   not playing); Play then starts them over. The time shown is the
//!   view's: the transport and the timeline never disagree.
//! - **Sound.** Each gesture that moves what is heard says so
//!   ([`Press`]): Play, Pause, a step, a seek, the knob taken hold of
//!   (quiet while held, the playhead where the knob is) and let go (it
//!   plays from there). The host follows the gestures, never the view
//!   state as it is. While the host plays the sound, the playhead is
//!   where the sound is; when nothing can be heard (no sound output), the
//!   host's word for why is said beside the controls.

use egui::Ui;
use panel_spec::PackRef;
use panel_spec::slice::{ModelSlice, Playback, ViewState};
use serde_json::{Value, json};

use crate::controls::{self, ButtonStyle};
use crate::pack::{ControllerPack, PackCx, PackOutput};
use crate::packs::pack_state;
use crate::playback::{Press, clock, looped};
use crate::view::{ViewNeeds, ViewResponse};

/// What the play button says.
pub const PLAY: &str = "Play";
/// What it says while playing.
pub const PAUSE: &str = "Pause";
/// What the step buttons say.
pub const BACK: &str = "Step back";
/// What the step buttons say.
pub const FORWARD: &str = "Step forward";

/// `ctl.transport`.
pub struct Transport;

/// Save `playback` as the instance's.
fn save(state: &mut ViewState, cx: &PackCx<'_>, position_ms: u64, playing: bool) {
    let playback = Playback {
        position_ms,
        playing,
    };
    state.playback.insert(cx.instance.to_owned(), playback);
}

/// What the transport keeps of its timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Kept {
    /// How long it runs (0 while there is nothing to play).
    duration: u64,
    /// One step.
    step: u64,
    /// Whether it loops.
    loops: bool,
    /// Whether the knob, taken hold of, held a playhead that played.
    resume: bool,
}

/// What the instance's transport keeps.
fn kept(state: &mut ViewState, cx: &PackCx<'_>) -> Kept {
    let mine = pack_state(state, cx);
    let number = |name: &str| mine.get(name).and_then(Value::as_u64);
    let flag = |name: &str| mine.get(name).and_then(Value::as_bool) == Some(true);
    Kept {
        duration: number("duration").unwrap_or(0),
        step: number("step").unwrap_or(100).max(1),
        loops: flag("loops"),
        resume: flag("resume"),
    }
}

/// Where `position` is shown on a timeline that `kept` describes: round
/// and round for one that loops, else no further than its end.
fn place(position: u64, kept: Kept) -> u64 {
    match kept.loops {
        true => looped(position, kept.duration),
        false => position.min(kept.duration),
    }
}

impl ControllerPack for Transport {
    fn id(&self) -> &'static str {
        "ctl.transport"
    }

    fn configure(&self, _attached: &PackRef, needs: &mut ViewNeeds) {
        needs.transport = true;
    }

    fn has_affordances(&self, _cx: &PackCx<'_>, _slice: &ModelSlice) -> bool {
        true
    }

    fn affordances(
        &self,
        ui: &mut Ui,
        cx: &PackCx<'_>,
        state: &mut ViewState,
        _slice: &ModelSlice,
    ) -> PackOutput {
        let kept = kept(state, cx);
        let Kept { duration, step, .. } = kept;
        let live = cx.playback;
        let now = place(live.position_ms, kept);
        // At the end of a timeline that doesn't loop, Play starts over.
        let from = if !kept.loops && now >= duration {
            0
        } else {
            now
        };
        let mut press = None;
        ui.horizontal_wrapped(|ui| {
            let label = if live.playing { PAUSE } else { PLAY };
            if controls::button(ui, label, ButtonStyle::Primary, duration > 0).clicked() {
                press = Some(match live.playing {
                    true => {
                        save(state, cx, now, false);
                        Press::Stop
                    }
                    false => {
                        save(state, cx, from, true);
                        Press::Play(from)
                    }
                });
            }
            if controls::button(ui, BACK, ButtonStyle::Secondary, duration > 0).clicked() {
                // Round to the end for one that loops; no further back than
                // the start for one that doesn't.
                let back = match kept.loops {
                    true => (now + duration - step % duration) % duration,
                    false => now.saturating_sub(step),
                };
                save(state, cx, back, false);
                press = Some(Press::Stop);
            }
            if controls::button(ui, FORWARD, ButtonStyle::Secondary, duration > 0).clicked() {
                let forward = match kept.loops {
                    true => looped(now + step, duration),
                    false => (now + step).min(duration),
                };
                save(state, cx, forward, false);
                press = Some(Press::Stop);
            }
            // One line, on the next row when the row has no room for it
            // (live run 12's broke over two beside the buttons).
            let time = egui::RichText::new(format!("{} / {}", clock(now), clock(duration)))
                .size(cx.theme.caption_size)
                .color(cx.theme.text_secondary);
            ui.add(egui::Label::new(time).extend());
            // Why nothing is heard (no sound output), once, beside the
            // controls; the playhead still moves.
            if let Some(note) = cx.host.playback_note(cx.instance) {
                let note = egui::RichText::new(note)
                    .size(cx.theme.caption_size)
                    .color(cx.theme.text_secondary);
                // Whole, on the next row when this one has no room for it.
                ui.add(egui::Label::new(note).extend());
            }
        });
        let mut at = now as f64;
        // Nothing to play yet: the playhead rests at the start, not mid-rail.
        let scrub = egui::Slider::new(&mut at, 0.0..=duration.max(1) as f64).show_value(false);
        // As wide as the room.
        let width = ui.available_width();
        let response = ui
            .add_enabled_ui(duration > 0, |ui| {
                controls::slider_on_card(ui, width, scrub)
            })
            .inner;
        let response = response.on_hover_text("Playhead");
        let at = at as u64;
        // A hold whose letting go was never drawn (its panel closed or
        // hidden with the knob held) leaves nothing to resume.
        if kept.resume && !response.dragged() && !response.drag_stopped() {
            pack_state(state, cx)["resume"] = json!(false);
        }
        if response.dragged() {
            // Held: quiet, the playhead where the knob is, until let go.
            if live.playing {
                pack_state(state, cx)["resume"] = json!(true);
                save(state, cx, at, false);
                press = Some(Press::Stop);
            } else if response.changed() {
                save(state, cx, at, false);
            }
        } else if response.drag_stopped() && kept.resume {
            pack_state(state, cx)["resume"] = json!(false);
            save(state, cx, at, true);
            press = Some(Press::Play(at));
        } else if response.changed() {
            save(state, cx, at, live.playing);
            press = Some(match live.playing {
                true => Press::Play(at),
                false => Press::Stop,
            });
        }
        PackOutput {
            press,
            ..PackOutput::default()
        }
    }

    fn handle_input(
        &self,
        cx: &PackCx<'_>,
        state: &mut ViewState,
        _slice: &ModelSlice,
        response: &ViewResponse,
    ) -> PackOutput {
        let known = kept(state, cx);
        match response.timeline {
            Some(timeline) => {
                let mine = pack_state(state, cx);
                let length = json!(timeline.duration_ms);
                let loops = json!(timeline.loops);
                if mine.get("duration") != Some(&length) || mine.get("loops") != Some(&loops) {
                    mine["duration"] = length;
                    mine["step"] = json!(timeline.step_ms);
                    mine["loops"] = loops;
                }
            }
            // Nothing to play now (another item, not made yet): the last
            // length and playhead were another's (live run 10's new level
            // showed the old one's 0:30.6).
            None if known.duration > 0 => {
                pack_state(state, cx)["duration"] = json!(0);
                state
                    .playback
                    .insert(cx.instance.to_owned(), Playback::default());
            }
            None => {}
        }
        let live = cx.playback;
        let mut press = None;
        if let Some(seek) = response.seek {
            save(state, cx, seek, live.playing);
            press = Some(match live.playing {
                true => Press::Play(seek),
                false => Press::Stop,
            });
        } else if let Some(timeline) = response.timeline
            && !timeline.loops
            && timeline.duration_ms > 0
            && live.playing
            && live.position_ms >= timeline.duration_ms
        {
            // Played to its end: it rests there.
            save(state, cx, timeline.duration_ms, false);
        }
        PackOutput {
            press,
            ..PackOutput::default()
        }
    }
}

#[cfg(test)]
mod tests;

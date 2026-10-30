//! `ctl.transport`: play, pause, step and scrub.
//!
//! It only moves the playhead, which is view state
//! ([`ViewState::playback`] under the instance): never a mutation, never
//! logged. The view reports how long its content runs; a click on its
//! timeline seeks. While it plays, the playhead advances by the clock
//! ([`crate::playback`]), and a host that makes sound or moves a native
//! player follows the saved playback.

use egui::Ui;
use panel_spec::PackRef;
use panel_spec::slice::{ModelSlice, Playback, ViewState};
use serde_json::{Value, json};

use crate::controls::{self, ButtonStyle};
use crate::pack::{ControllerPack, PackCx, PackOutput};
use crate::packs::pack_state;
use crate::playback::{clock, looped};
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
fn save(state: &mut ViewState, cx: &PackCx<'_>, playback: Playback) {
    state.playback.insert(cx.instance.to_owned(), playback);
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
        let mine = pack_state(state, cx);
        let duration = mine.get("duration").and_then(Value::as_u64).unwrap_or(0);
        let step = mine
            .get("step")
            .and_then(Value::as_u64)
            .unwrap_or(100)
            .max(1);
        let live = cx.playback;
        let now = looped(live.position_ms, duration);
        ui.horizontal_wrapped(|ui| {
            let label = if live.playing { PAUSE } else { PLAY };
            if controls::button(ui, label, ButtonStyle::Primary, duration > 0).clicked() {
                save(
                    state,
                    cx,
                    Playback {
                        position_ms: now,
                        playing: !live.playing,
                    },
                );
            }
            if controls::button(ui, BACK, ButtonStyle::Secondary, duration > 0).clicked() {
                let back = (now + duration - step % duration) % duration;
                save(
                    state,
                    cx,
                    Playback {
                        position_ms: back,
                        playing: false,
                    },
                );
            }
            if controls::button(ui, FORWARD, ButtonStyle::Secondary, duration > 0).clicked() {
                save(
                    state,
                    cx,
                    Playback {
                        position_ms: looped(now + step, duration),
                        playing: false,
                    },
                );
            }
            // One line, on the next row when the row has no room for it
            // (live run 12's broke over two beside the buttons).
            let time = egui::RichText::new(format!("{} / {}", clock(now), clock(duration)))
                .size(cx.theme.caption_size)
                .color(cx.theme.text_secondary);
            ui.add(egui::Label::new(time).extend());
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
        if response.changed() {
            save(
                state,
                cx,
                Playback {
                    position_ms: at as u64,
                    playing: live.playing,
                },
            );
        }
        PackOutput::default()
    }

    fn handle_input(
        &self,
        cx: &PackCx<'_>,
        state: &mut ViewState,
        _slice: &ModelSlice,
        response: &ViewResponse,
    ) -> PackOutput {
        let known = state
            .components
            .get(&cx.state_key())
            .and_then(|mine| mine.get("duration"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        match response.timeline {
            Some(timeline) => {
                let mine = pack_state(state, cx);
                if mine.get("duration") != Some(&json!(timeline.duration_ms)) {
                    mine["duration"] = json!(timeline.duration_ms);
                    mine["step"] = json!(timeline.step_ms);
                }
            }
            // Nothing to play now (another item, not made yet): the last
            // length and playhead were another's (live run 10's new level
            // showed the old one's 0:30.6).
            None if known > 0 => {
                pack_state(state, cx)["duration"] = json!(0);
                save(state, cx, Playback::default());
            }
            None => {}
        }
        if let Some(seek) = response.seek {
            save(
                state,
                cx,
                Playback {
                    position_ms: seek,
                    playing: cx.playback.playing,
                },
            );
        }
        PackOutput::default()
    }
}

#[cfg(test)]
mod tests;

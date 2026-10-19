//! The shell's side of what comes before the screen: drawing first-run
//! setup over the whole window, the setup sheet over the screen, or, for
//! the few frames before the launcher says what the user has set up,
//! nothing but the canvas.

use eframe::egui::{self, Ui};
use polywright_audio::Cue;

use super::PolyWrightApp;
use crate::theme::colors;
use crate::welcome::connect::ConnectCtx;
use crate::welcome::{Stage, Welcome, gate, onboarding};

impl PolyWrightApp {
    /// Draw what the welcome shows this frame. Returns the cue to play at
    /// once, when the sound question's preview was asked for.
    pub(super) fn welcome(&mut self, ui: &mut Ui, now: f64) -> Vec<Cue> {
        let Welcome {
            stage,
            setup,
            connect,
            refusal,
        } = &mut self.welcome;
        match stage {
            Stage::Checking(_) => {
                let canvas = egui::Frame::NONE.fill(colors(ui).canvas);
                egui::CentralPanel::default().frame(canvas).show(ui, |_| {});
                Vec::new()
            }
            Stage::Onboarding(flow) => {
                let mut ctx = onboarding::Ctx {
                    setup: setup.as_ref(),
                    connect,
                    refusal: refusal.as_deref(),
                    prefs: &mut self.prefs,
                    launcher: &mut self.shell.launcher,
                    now,
                };
                let out = onboarding::show(ui, flow, &mut ctx);
                if out.finished {
                    *stage = Stage::Ready;
                }
                out.preview.then_some(Cue::Done).into_iter().collect()
            }
            Stage::Gate(needs) => {
                let mut ctx = ConnectCtx {
                    setup: setup.as_ref(),
                    state: connect,
                    prefs: &mut self.prefs,
                    launcher: &mut self.shell.launcher,
                    now,
                };
                if gate::show(ui, *needs, &mut ctx) {
                    *stage = Stage::Ready;
                }
                Vec::new()
            }
            Stage::Ready => Vec::new(),
        }
    }

    /// Run first-run setup again, as Settings > General asks.
    pub fn run_setup_again(&mut self) {
        self.settings = None;
        self.welcome.run_again(&self.prefs);
    }
}

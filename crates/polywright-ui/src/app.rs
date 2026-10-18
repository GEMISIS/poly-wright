//! The application: state, frame loop, and persistence.

use eframe::egui;
use polywright_audio::Cue;
use polywright_core::WorkerLink;

use crate::LaunchConfig;

/// Where the shell sends sound cues, with the volume to play them at.
///
/// The shell never calls it while sound is muted. The binary wires it to the
/// audio device; tests record what it receives.
pub type CueSink = Box<dyn Fn(Cue, f32) + Send>;

/// The PolyWright shell.
pub struct PolyWrightApp {
    _private: (),
}

impl PolyWrightApp {
    /// Build the shell.
    ///
    /// `ctx` is the window's egui context, used to install the theme;
    /// `storage` holds settings from the last run, if any.
    pub fn new(
        ctx: &egui::Context,
        storage: Option<&dyn eframe::Storage>,
        config: LaunchConfig,
        worker: WorkerLink,
        cues: CueSink,
    ) -> Self {
        let _ = (ctx, storage, config, worker, cues);
        unimplemented!("work package B3 implements the shell")
    }
}

impl eframe::App for PolyWrightApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let _ = (ui, frame);
        unimplemented!("work package B3 implements the shell")
    }
}

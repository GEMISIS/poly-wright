//! The `polywright` binary: the composition root that wires real I/O (streams,
//! environment, logger, audio device, eframe) into the tested library.
//! Excluded from the coverage gate, so it stays thin. No `windows_subsystem`
//! attribute: it would detach the one binary from the console on Windows and
//! swallow the CLI's output.

use std::process::ExitCode;
use std::sync::{Arc, OnceLock};

use polywright::audio_out::{self, CUE_SAMPLE_RATE, MixerSlot};
use polywright::{Host, SystemEnv, logging, run_from};
use polywright_audio::{CueBank, Player};
use polywright_core::Repaint;
use polywright_ui::{APP_NAME, CueSink, LaunchConfig, PolyWrightApp, native_options};

fn main() -> ExitCode {
    let (mut out, mut err) = (std::io::stdout(), std::io::stderr());
    let host = Host {
        out: &mut out,
        err: &mut err,
        env: &SystemEnv,
        install_logging: &logging::install,
        launch_gui: &launch_gui,
    };
    ExitCode::from(run_from(std::env::args_os().collect(), host))
}

/// Open the default output on its own thread, so a slow or Bluetooth device
/// never delays the window, and keep it open; until then cues are dropped.
fn open_audio(slot: MixerSlot) {
    let opener = move || match rodio::DeviceSinkBuilder::open_default_sink() {
        Ok(sink) => {
            let _ = slot.set(sink.mixer().clone());
            loop {
                std::thread::park(); // `sink` must outlive every cue.
            }
        }
        Err(e) => tracing::warn!("no audio output, so cues are silent: {e:?}"),
    };
    let thread = std::thread::Builder::new().name("polywright-audio".to_string());
    if let Err(e) = thread.spawn(opener) {
        tracing::warn!("could not start the audio thread, so cues are silent: {e}");
    }
}

fn launch_gui(cfg: LaunchConfig) -> anyhow::Result<()> {
    let slot: MixerSlot = Arc::new(OnceLock::new());
    open_audio(Arc::clone(&slot));
    let player = Player::new(CueBank::new(CUE_SAMPLE_RATE), audio_out::output(slot));
    let cues: CueSink = Box::new(move |cue, volume| player.play(cue, volume));
    let options = native_options(&cfg);
    let app: eframe::AppCreator<'_> = Box::new(move |cc| {
        let ctx = cc.egui_ctx.clone();
        let repaint: Repaint = Arc::new(move || ctx.request_repaint());
        let link = polywright_core::spawn_worker(cfg.project.clone(), repaint);
        let app = PolyWrightApp::new(&cc.egui_ctx, cc.storage, cfg, link, cues);
        Ok(Box::new(app))
    });
    // `eframe::Error` is neither Send nor Sync, so it is carried as text.
    eframe::run_native(APP_NAME, options, app).map_err(|e| anyhow::anyhow!("{e}"))
}

//! Test support shared by the crate's test modules.

pub(crate) mod fixtures;

use eframe::egui::{self, Ui};
use egui_kittest::Harness;

use crate::theme::{self, Appearance};

/// A harness drawing `app` over `state` in a 1024×768 window, with the
/// shell's fonts and dark theme installed, as every widget expects.
pub(crate) fn themed<State>(
    app: impl FnMut(&mut Ui, &mut State) + 'static,
    state: State,
) -> Harness<'static, State> {
    themed_in(egui::Theme::Dark, app, state)
}

/// [`themed`], in `theme`.
pub(crate) fn themed_in<State>(
    theme: egui::Theme,
    app: impl FnMut(&mut Ui, &mut State) + 'static,
    state: State,
) -> Harness<'static, State> {
    let appearance = match theme {
        egui::Theme::Dark => Appearance::Dark,
        egui::Theme::Light => Appearance::Light,
    };
    Harness::builder()
        .with_size(egui::vec2(1024.0, 768.0))
        .with_theme(theme)
        .with_max_steps(16)
        .with_context_setup(move |ctx| theme::install(ctx, appearance))
        .build_ui_state(app, state)
}

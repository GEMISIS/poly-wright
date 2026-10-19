use eframe::egui::{self, Theme, vec2};

use super::*;
use crate::tests::themed_in;

/// Every illustration.
const ALL: [Scene; 10] = [
    Scene::Focused,
    Scene::Balanced,
    Scene::Everything,
    Scene::Light,
    Scene::Dark,
    Scene::System,
    Scene::Agent,
    Scene::Activity,
    Scene::Quiet,
    Scene::Chime,
];

/// How many shapes the last frame painted.
fn painted(harness: &egui_kittest::Harness<'_, ()>) -> usize {
    harness.output().shapes.len()
}

#[test]
fn every_illustration_paints_in_both_themes() {
    for theme in [Theme::Dark, Theme::Light] {
        for scene in ALL {
            let harness = themed_in(
                theme,
                move |ui, _: &mut ()| {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(240.0, 150.0), egui::Sense::hover());
                    paint(ui.painter(), rect, scene);
                },
                (),
            );
            assert!(painted(&harness) > 4, "{scene:?} in {theme:?}");
        }
    }
}

#[test]
fn an_illustration_keeps_its_proportions_in_any_rect() {
    let _measured = themed_in(
        Theme::Dark,
        |ui, _: &mut ()| {
            let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(400.0, 100.0));
            let ink = Ink::new(ui.painter(), rect);
            assert_eq!(ink.rect.size(), vec2(160.0, 100.0));
            assert_eq!(ink.rect.center(), rect.center());
            assert_eq!(ink.at(160.0, 100.0), ink.rect.max);
        },
        (),
    );
}

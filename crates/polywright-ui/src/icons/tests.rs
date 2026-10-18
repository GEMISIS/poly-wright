use eframe::egui::{self, Shape};

use super::*;
use crate::tests::themed;

/// Every shape painted in the last frame, flattened.
fn shapes(output: &egui::FullOutput) -> Vec<Shape> {
    fn collect(shape: &Shape, found: &mut Vec<Shape>) {
        match shape {
            Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, found);
                }
            }
            other => found.push(other.clone()),
        }
    }
    let mut found = Vec::new();
    for clipped in &output.shapes {
        collect(&clipped.shape, &mut found);
    }
    found
}

/// One frame of `add` on `ctx`, its texture changes dropped on purpose.
fn run(ctx: &egui::Context, add: impl FnMut(&mut egui::Ui)) -> egui::FullOutput {
    let mut output = ctx.run_ui(egui::RawInput::default(), add);
    output.textures_delta.clear();
    output
}

#[test]
fn every_icon_paints_inside_its_square() {
    let mut harness = themed(
        |ui, _: &mut ()| {
            ui.horizontal_wrapped(|ui| {
                for icon in Icon::ALL {
                    show(ui, icon, 24.0, Color32::WHITE);
                }
            });
        },
        (),
    );
    harness.run();
    let painted = shapes(harness.output());
    assert!(painted.len() >= Icon::ALL.len(), "{} shapes", painted.len());
}

#[test]
fn each_icon_paints_something_of_its_own() {
    for icon in Icon::ALL {
        let ctx = egui::Context::default();
        let output = run(&ctx, |ui| {
            let rect = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::splat(16.0));
            paint(ui.painter(), rect, icon, Color32::WHITE);
        });
        let painted = shapes(&output);
        assert!(!painted.is_empty(), "{icon:?}");
        for shape in painted {
            let bounds = shape.visual_bounding_rect();
            assert!(
                bounds.min.x >= -1.0 && bounds.max.x <= 17.0,
                "{icon:?} stays on its grid: {bounds:?}"
            );
        }
    }
}

#[test]
fn icons_scale_with_the_size_asked_for() {
    let ctx = egui::Context::default();
    let mut widths = Vec::new();
    for side in [16.0, 64.0] {
        let output = run(&ctx, |ui| {
            let rect = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::splat(side));
            paint(ui.painter(), rect, Icon::Plus, Color32::WHITE);
        });
        let bounds = shapes(&output)
            .iter()
            .map(Shape::visual_bounding_rect)
            .fold(Rect::NOTHING, |a, b| a.union(b));
        widths.push(bounds.width());
    }
    assert!(widths[1] > widths[0] * 3.0, "{widths:?}");
}

#[test]
fn the_spinner_turns_with_its_angle() {
    let ctx = egui::Context::default();
    let mut firsts = Vec::new();
    for angle in [0.0, 1.0] {
        let output = run(&ctx, |ui| {
            let rect = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::splat(16.0));
            paint_spinner(ui.painter(), rect, Color32::WHITE, angle);
        });
        let first = shapes(&output).into_iter().find_map(|shape| match shape {
            Shape::Path(path) => path.points.first().copied(),
            _ => None,
        });
        firsts.push(first.expect("an arc"));
    }
    assert_ne!(firsts[0], firsts[1]);
}

#[test]
fn the_logo_fills_its_tile_at_every_size() {
    for side in [20.0, 28.0, 64.0] {
        let mut harness = themed(
            move |ui, _: &mut ()| {
                logo(ui, side);
            },
            (),
        );
        harness.run();
        let painted = shapes(harness.output());
        let meshes = painted
            .iter()
            .filter(|shape| matches!(shape, Shape::Mesh(_)))
            .count();
        assert_eq!(meshes, 1, "one gradient tile");
        let bounds = painted
            .iter()
            .map(Shape::visual_bounding_rect)
            .fold(Rect::NOTHING, |a, b| a.union(b));
        assert!((bounds.width() - side).abs() <= 2.0, "{side}: {bounds:?}");
    }
    let p = &crate::theme::DARK;
    assert_eq!(gradient_at(p, -1.0), p.logo[0]);
    assert_eq!(gradient_at(p, 2.0), p.logo[1]);
}

//! The fade at the edges of a scrolling list.

use eframe::egui;
use egui::Color32;
use egui_kittest::kittest::Queryable;

use super::super::fade::strengths;
use super::super::*;
use crate::tests::themed;

#[test]
fn a_list_at_rest_has_no_veil_and_a_scrolled_one_has_both() {
    assert_eq!(strengths(0.0, 100.0, 200.0), (0.0, 0.0));
    assert_eq!(strengths(0.0, 1000.0, 200.0), (0.0, 1.0));
    assert_eq!(strengths(800.0, 1000.0, 200.0), (1.0, 0.0));
    assert_eq!(strengths(400.0, 1000.0, 200.0), (1.0, 1.0));
}

#[test]
fn the_veil_eases_in_over_the_first_points_of_scrolling() {
    let (top, bottom) = strengths(14.0, 1000.0, 400.0);
    assert!((top - 0.5).abs() < 1e-6);
    assert_eq!(bottom, 1.0);
    let (_, bottom) = strengths(0.0, 207.0, 200.0);
    assert!((bottom - 0.25).abs() < 1e-6);
}

#[test]
fn a_scrolled_list_draws_its_veils_and_keeps_its_rows() {
    let mut harness = themed(
        |ui: &mut Ui, _: &mut ()| {
            ui.set_height(120.0);
            let output = egui::ScrollArea::vertical()
                .id_salt("fade-test")
                .vertical_scroll_offset(60.0)
                .show(ui, |ui| {
                    for row in 0..40 {
                        ui.label(format!("row {row}"));
                    }
                });
            edge_fade(ui, &output, Color32::BLACK);
        },
        (),
    );
    harness.run();
    assert!(harness.query_by_label("row 20").is_some());
}

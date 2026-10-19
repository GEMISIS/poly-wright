//! Cards' sizes, where their text goes, and the colors their kinds take.

use eframe::egui::{Rect, pos2, vec2};
use polywright_diagram::{Node, Shape as Outline, Tone as Hue};

use super::*;
use crate::theme::{DARK, LIGHT};

const SHAPES: [Outline; 8] = [
    Outline::Box,
    Outline::Rounded,
    Outline::Stadium,
    Outline::Circle,
    Outline::Diamond,
    Outline::Subroutine,
    Outline::Cylinder,
    Outline::Flag,
];

fn node(shape: Outline, tone: Option<Hue>) -> Node {
    Node {
        id: "api".to_string(),
        label: "API\nnode · express".to_string(),
        shape,
        tone,
        subgraph: None,
        link: None,
    }
}

#[test]
fn every_shape_holds_its_text_with_room_to_spare() {
    let text = vec2(80.0, 34.0);
    for shape in SHAPES {
        let size = box_size(shape, text);
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(size.width, size.height));
        let at = text_origin(shape, rect, text, 1.0);
        let inside = Rect::from_min_size(at, text);
        assert!(
            rect.contains_rect(inside),
            "{shape:?}: {inside:?} in {rect:?}"
        );
    }
    assert_eq!(box_size(Outline::Box, vec2(10.0, 18.0)).width, MIN_WIDTH);
    let circle = box_size(Outline::Circle, text);
    assert_eq!(circle.width, circle.height);
}

#[test]
fn each_kind_takes_its_own_color_unless_styled() {
    let colors: Vec<Color32> = SHAPES
        .iter()
        .map(|&shape| tone(&DARK, true, &node(shape, None)))
        .collect();
    assert_eq!(colors[0], DARK.info);
    assert_eq!(colors[1], DARK.secondary);
    assert_eq!(colors[2], DARK.secondary);
    assert_eq!(colors[4], DARK.warning);
    let distinct: std::collections::BTreeSet<[u8; 4]> =
        colors.iter().map(|c| c.to_array()).collect();
    assert_eq!(distinct.len(), 7);
    let styled: Vec<Color32> = [
        Hue::Red,
        Hue::Orange,
        Hue::Yellow,
        Hue::Green,
        Hue::Blue,
        Hue::Purple,
    ]
    .into_iter()
    .map(|hue| tone(&LIGHT, false, &node(Outline::Box, Some(hue))))
    .collect();
    assert_eq!(styled[0], LIGHT.accent);
    assert_eq!(styled[2], LIGHT.warning);
    assert_eq!(styled[3], LIGHT.secondary);
    assert_eq!(styled[4], LIGHT.info);
    assert_ne!(
        styled[1],
        tone(&DARK, true, &node(Outline::Box, Some(Hue::Orange)))
    );
}

#[test]
fn shadows_fit_only_the_boxy_shapes() {
    let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 40.0));
    assert_eq!(shadow_corner(Outline::Diamond, rect, 1.0), None);
    assert_eq!(shadow_corner(Outline::Circle, rect, 1.0), None);
    assert_eq!(shadow_corner(Outline::Stadium, rect, 1.0), Some(20));
    assert_eq!(shadow_corner(Outline::Box, rect, 2.0), Some(16));
}

#[test]
fn edges_land_on_whole_pixels_and_names_join_lines() {
    let rect = crisp(Rect::from_min_max(pos2(0.3, 0.6), pos2(10.2, 10.7)), 2.0);
    assert_eq!(
        rect,
        Rect::from_min_max(pos2(0.75, 0.75), pos2(9.75, 10.25))
    );
    assert_eq!(name(&node(Outline::Box, None)), "API, node · express");
    assert_eq!(font(Text::Body, 2.0).size, 28.0);
    assert_eq!(rounded(rect, 100.0).len(), 36);
}

#[test]
fn a_diamond_shows_its_tone_as_a_tint_readable_in_both_themes() {
    let warm = DARK.warning;
    let (rest, outline) = tinted(&DARK, true, warm, false, false);
    let (lit, _) = tinted(&DARK, true, warm, true, false);
    assert_ne!(rest, DARK.raised, "tinted toward its tone");
    assert_ne!(lit, rest, "stronger under the pointer");
    assert_eq!(outline.width, 1.0);
    assert_ne!(outline.color, DARK.border);
    let (_, selected) = tinted(&LIGHT, false, LIGHT.warning, false, true);
    assert_eq!(selected, Stroke::new(1.5, LIGHT.accent));
    // The text stays the body color, so the tint must stay far from it.
    for (p, dark) in [(&DARK, true), (&LIGHT, false)] {
        for lit in [false, true] {
            let (fill, _) = tinted(p, dark, p.warning, lit, false);
            assert!(contrast(fill, p.text) >= 7.0, "{dark} {lit}");
        }
    }
}

/// The WCAG contrast ratio of two colors.
fn contrast(a: Color32, b: Color32) -> f32 {
    let luminance = |c: Color32| {
        let channel = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
    };
    let (hi, lo) = {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y), x.min(y))
    };
    (hi + 0.05) / (lo + 0.05)
}

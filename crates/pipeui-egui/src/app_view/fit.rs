//! Where a frame goes in its box, and back: `fit` places a frame of so
//! many pixels in a box of points, and input under the pointer maps back
//! to frame pixels through the same rect, undoing the scale and the
//! letterbox.

use egui::{Pos2, Rect, Vec2, pos2, vec2};

/// How a frame fills its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Fit {
    /// All of it, as large as fits, letterboxed.
    #[default]
    Contain,
    /// The whole box, cropping what overflows.
    Cover,
    /// The whole box, out of shape if need be.
    Stretch,
    /// One frame pixel to one screen pixel, centred, cropped if larger.
    Pixel,
}

impl Fit {
    /// The `fit` prop, `contain` when absent or unknown.
    pub(crate) fn parse(prop: Option<&str>) -> Self {
        match prop {
            Some("cover") => Self::Cover,
            Some("stretch") => Self::Stretch,
            Some("pixel") => Self::Pixel,
            _ => Self::Contain,
        }
    }
}

/// Where a frame of `size` pixels goes for `box_` (points) at `ppp` pixels
/// per point. It may overflow the box (`cover`, `pixel`); draw it clipped.
pub(crate) fn place(fit: Fit, size: Vec2, box_: Rect, ppp: f32) -> Rect {
    let size = vec2(size.x.max(1.0), size.y.max(1.0));
    let scale = match fit {
        Fit::Stretch => return box_,
        Fit::Contain => (box_.width() / size.x).min(box_.height() / size.y),
        Fit::Cover => (box_.width() / size.x).max(box_.height() / size.y),
        Fit::Pixel => 1.0 / ppp.max(f32::EPSILON),
    };
    Rect::from_center_size(box_.center(), size * scale)
}

/// The frame pixel under screen point `pos`, for a frame of `size` drawn
/// at `dest`.
pub(crate) fn to_frame(pos: Pos2, dest: Rect, size: Vec2) -> Pos2 {
    let x = (pos.x - dest.min.x) * size.x / dest.width().max(f32::EPSILON);
    let y = (pos.y - dest.min.y) * size.y / dest.height().max(f32::EPSILON);
    pos2(x, y)
}

/// The screen point over frame pixel `px`: [`to_frame`]'s inverse, for
/// tests.
#[cfg(test)]
pub(crate) fn to_screen(px: Pos2, dest: Rect, size: Vec2) -> Pos2 {
    let x = dest.min.x + px.x * dest.width() / size.x.max(f32::EPSILON);
    let y = dest.min.y + px.y * dest.height() / size.y.max(f32::EPSILON);
    pos2(x, y)
}

/// How many frame pixels a screen point spans across, at `dest`.
pub(crate) fn pixels_per_point(dest: Rect, size: Vec2) -> f32 {
    size.x / dest.width().max(f32::EPSILON)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tiny deterministic generator, for property-style checks.
    struct Lcg(u64);

    impl Lcg {
        /// A float in `[lo, hi)`.
        fn next(&mut self, lo: f32, hi: f32) -> f32 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
            let unit = (self.0 >> 40) as f32 / (1u64 << 24) as f32;
            lo + unit * (hi - lo)
        }
    }

    #[test]
    fn fit_parses_with_contain_by_default() {
        assert_eq!(Fit::parse(None), Fit::Contain);
        assert_eq!(Fit::parse(Some("contain")), Fit::Contain);
        assert_eq!(Fit::parse(Some("odd")), Fit::Contain);
        assert_eq!(Fit::parse(Some("cover")), Fit::Cover);
        assert_eq!(Fit::parse(Some("stretch")), Fit::Stretch);
        assert_eq!(Fit::parse(Some("pixel")), Fit::Pixel);
    }

    #[test]
    fn each_fit_places_the_frame_as_named() {
        let box_ = Rect::from_min_size(pos2(10.0, 20.0), vec2(400.0, 200.0));
        let wide = vec2(1600.0, 400.0);
        let contain = place(Fit::Contain, wide, box_, 2.0);
        assert_eq!(
            contain,
            Rect::from_center_size(box_.center(), vec2(400.0, 100.0))
        );
        let cover = place(Fit::Cover, wide, box_, 2.0);
        assert_eq!(cover.size(), vec2(800.0, 200.0));
        assert_eq!(place(Fit::Stretch, wide, box_, 2.0), box_);
        let pixel = place(Fit::Pixel, vec2(200.0, 100.0), box_, 2.0);
        assert_eq!(
            pixel,
            Rect::from_center_size(box_.center(), vec2(100.0, 50.0))
        );
        let empty = place(Fit::Contain, Vec2::ZERO, box_, 1.0);
        assert!(empty.width().is_finite());
        assert_eq!(pixels_per_point(pixel, vec2(200.0, 100.0)), 2.0);
    }

    #[test]
    fn mapping_into_frame_pixels_undoes_fit_and_letterbox() {
        let mut rng = Lcg(7);
        for fit in [Fit::Contain, Fit::Cover, Fit::Stretch, Fit::Pixel] {
            for _ in 0..500 {
                let box_ = Rect::from_min_size(
                    pos2(rng.next(-50.0, 300.0), rng.next(-50.0, 300.0)),
                    vec2(rng.next(1.0, 1200.0), rng.next(1.0, 900.0)),
                );
                let size = vec2(rng.next(1.0, 4096.0).round(), rng.next(1.0, 4096.0).round());
                let ppp = rng.next(0.5, 3.0);
                let dest = place(fit, size, box_, ppp);
                let point = pos2(
                    rng.next(dest.min.x, dest.max.x),
                    rng.next(dest.min.y, dest.max.y),
                );
                let px = to_frame(point, dest, size);
                let back = to_screen(px, dest, size);
                assert!((back - point).length() < 0.05 * (1.0 + point.to_vec2().length() / 100.0));
                assert!(
                    px.x >= -0.01 && px.x <= size.x + 0.01,
                    "{fit:?} {px:?} {size:?}"
                );
                assert!(
                    px.y >= -0.01 && px.y <= size.y + 0.01,
                    "{fit:?} {px:?} {size:?}"
                );
                // The corners map to the frame's corners.
                let corner = to_frame(dest.max, dest, size);
                assert!((corner - size.to_pos2()).length() < 0.05 * size.length() / 100.0 + 0.01);
                match fit {
                    Fit::Contain => {
                        assert!(dest.width() <= box_.width() + 0.01);
                        assert!(dest.height() <= box_.height() + 0.01);
                        let fills = (dest.width() - box_.width()).abs() < 0.01
                            || (dest.height() - box_.height()).abs() < 0.01;
                        assert!(fills);
                    }
                    Fit::Cover => {
                        assert!(dest.width() >= box_.width() - 0.01);
                        assert!(dest.height() >= box_.height() - 0.01);
                    }
                    Fit::Stretch => assert_eq!(dest, box_),
                    Fit::Pixel => assert!((dest.width() * ppp - size.x).abs() < 0.05),
                }
                if fit != Fit::Stretch {
                    let shape = dest.width() / dest.height();
                    assert!((shape - size.x / size.y).abs() / (size.x / size.y) < 0.001);
                    assert!((dest.center() - box_.center()).length() < 0.05);
                }
            }
        }
    }
}

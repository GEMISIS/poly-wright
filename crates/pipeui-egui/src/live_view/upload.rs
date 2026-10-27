//! The texture an app view draws: CPU frames uploaded into a texture the
//! view owns (only what changed, when it can), or the host's own texture
//! on the GPU path.

use std::fmt;

use egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions, Vec2, vec2};

use crate::frame::{CpuImage, Damage, Frame, FrameImage};

/// The largest frame side the protocol allows.
pub(crate) const MAX_SIDE: usize = 8192;

/// A texture the view owns.
pub(crate) struct Owned(pub(crate) TextureHandle);

impl fmt::Debug for Owned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Owned({:?})", self.0.id())
    }
}

/// What an app view last took from its host, and what it draws.
#[derive(Debug, Default)]
pub(crate) struct Shown {
    /// The texture CPU frames are uploaded into.
    owned: Option<Owned>,
    /// How `owned` is filtered.
    options: TextureOptions,
    /// The version last taken.
    pub version: Option<u64>,
    /// What to draw: a texture and its size in pixels.
    pub texture: Option<(TextureId, Vec2)>,
}

impl Shown {
    /// Take `frame`, filtered with `options`: upload what changed of a CPU
    /// frame, or name a GPU frame's texture. `Ok(true)` for a new version;
    /// an error says why its pixels can't be shown.
    pub(crate) fn take(
        &mut self,
        ctx: &Context,
        frame: &Frame<'_>,
        options: TextureOptions,
    ) -> Result<bool, String> {
        let [width, height] = frame.size;
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
            return Err(format!("the app sent a {width}×{height} frame"));
        }
        if self.version == Some(frame.version) && self.options == options {
            return Ok(false);
        }
        let size = vec2(width as f32, height as f32);
        let id = match frame.image {
            FrameImage::Texture(id) => {
                self.owned = None;
                id
            }
            FrameImage::Cpu(image) => {
                check(&image, frame.size)?;
                self.upload(ctx, &image, frame.size, options)
            }
        };
        self.options = options;
        self.version = Some(frame.version);
        self.texture = Some((id, size));
        Ok(true)
    }

    /// Upload `image` of `size`: only its damage when that is counted from
    /// the version last taken, else all of it.
    fn upload(
        &mut self,
        ctx: &Context,
        image: &CpuImage<'_>,
        size: [usize; 2],
        options: TextureOptions,
    ) -> TextureId {
        let partial = !image.damage.is_empty()
            && self.version == Some(image.base)
            && self.options == options
            && image.damage.iter().all(|rect| inside(rect, size));
        match &mut self.owned {
            Some(owned) if partial && owned.0.size() == size => {
                for rect in image.damage.iter().filter(|rect| rect[2] * rect[3] > 0) {
                    owned
                        .0
                        .set_partial([rect[0], rect[1]], region(image, *rect), options);
                }
                owned.0.id()
            }
            // A frame larger than the GPU takes is scaled down whole, so
            // its texture is never its size and it never takes the
            // partial path above.
            Some(owned) => {
                let whole = region(image, [0, 0, size[0], size[1]]);
                let whole = crate::texture::fit(whole, crate::texture::max_side(ctx));
                owned.0.set(whole, options);
                owned.0.id()
            }
            None => {
                let whole = region(image, [0, 0, size[0], size[1]]);
                let handle = crate::texture::load(ctx, "pipeui-live-view", whole, options);
                let id = handle.id();
                self.owned = Some(Owned(handle));
                id
            }
        }
    }
}

/// Why `image` can't hold a frame of `size`, if it can't.
fn check(image: &CpuImage<'_>, [width, height]: [usize; 2]) -> Result<(), String> {
    let row = width * 4;
    let needs = image
        .stride
        .checked_mul(height - 1)
        .and_then(|rows| rows.checked_add(row));
    let fits = needs.is_some_and(|needs| image.rgba.len() >= needs);
    match image.stride >= row && fits {
        true => Ok(()),
        false => Err(format!(
            "the frame's pixels don't fit {width}×{height} (stride {}, {} bytes)",
            image.stride,
            image.rgba.len()
        )),
    }
}

/// Whether `rect` lies within a frame of `size`.
fn inside(rect: &Damage, [width, height]: [usize; 2]) -> bool {
    let [x, y, w, h] = *rect;
    x.checked_add(w).is_some_and(|right| right <= width)
        && y.checked_add(h).is_some_and(|bottom| bottom <= height)
}

/// `rect`'s pixels of `image`, packed tight as RGBA bytes.
pub(crate) fn bytes(image: &CpuImage<'_>, [x, y, w, h]: Damage) -> Vec<u8> {
    let mut out = Vec::with_capacity(w * h * 4);
    for row in y..y + h {
        let start = row * image.stride + x * 4;
        out.extend_from_slice(image.rgba.get(start..start + w * 4).unwrap_or_default());
    }
    out
}

/// `rect` of `image` as an egui image.
fn region(image: &CpuImage<'_>, rect: Damage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([rect[2], rect[3]], &bytes(image, rect))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_textures_print_their_id() {
        let ctx = Context::default();
        let handle = ctx.load_texture(
            "t",
            ColorImage::filled([1, 1], egui::Color32::RED),
            TextureOptions::LINEAR,
        );
        assert!(format!("{:?}", Owned(handle)).starts_with("Owned("));
    }

    /// Every upload since the last call but the font atlas's: where it
    /// went (`None` for the whole texture) and its size.
    fn uploads(ctx: &Context) -> Vec<(Option<[usize; 2]>, [usize; 2])> {
        let mut delta = ctx.tex_manager().write().take_delta();
        std::mem::take(&mut delta.set)
            .into_iter()
            .filter(|(id, _)| *id != TextureId::default())
            .flat_map(|(_, deltas)| deltas.into_iter())
            .map(|delta| (delta.pos, delta.image.size()))
            .collect()
    }

    /// A CPU frame of `size` at `version`, over `rgba`.
    fn cpu<'a>(
        rgba: &'a [u8],
        size: [usize; 2],
        version: u64,
        base: u64,
        damage: &'a [Damage],
    ) -> Frame<'a> {
        Frame {
            size,
            version,
            dropped: 0,
            image: FrameImage::Cpu(CpuImage {
                rgba,
                stride: size[0] * 4 + 4,
                base,
                damage,
            }),
        }
    }

    #[test]
    fn cpu_frames_upload_what_changed() {
        let ctx = Context::default();
        let pixels = vec![200u8; 5 * 4 * 3];
        let mut shown = Shown::default();
        let linear = TextureOptions::LINEAR;
        assert_eq!(
            shown.take(&ctx, &cpu(&pixels, [4, 3], 1, 0, &[]), linear),
            Ok(true)
        );
        assert_eq!(uploads(&ctx), [(None, [4, 3])]);
        assert_eq!(
            shown.take(&ctx, &cpu(&pixels, [4, 3], 1, 0, &[]), linear),
            Ok(false)
        );
        let damage = [[1, 1, 2, 1], [0, 0, 0, 0]];
        assert_eq!(
            shown.take(&ctx, &cpu(&pixels, [4, 3], 2, 1, &damage), linear),
            Ok(true)
        );
        assert_eq!(uploads(&ctx), [(Some([1, 1]), [2, 1])]);
        // Damage counted from a version not taken, or out of bounds, or a
        // new filter: everything again.
        assert_eq!(
            shown.take(&ctx, &cpu(&pixels, [4, 3], 4, 3, &damage), linear),
            Ok(true)
        );
        assert_eq!(uploads(&ctx), [(None, [4, 3])]);
        let outside = [[3, 0, 2, 1]];
        assert_eq!(
            shown.take(&ctx, &cpu(&pixels, [4, 3], 5, 4, &outside), linear),
            Ok(true)
        );
        assert_eq!(uploads(&ctx), [(None, [4, 3])]);
        let nearest = TextureOptions::NEAREST;
        assert_eq!(
            shown.take(&ctx, &cpu(&pixels, [4, 3], 5, 4, &damage), nearest),
            Ok(true)
        );
        assert_eq!(uploads(&ctx), [(None, [4, 3])]);
        // A new size reuses the texture, whole.
        assert_eq!(
            shown.take(&ctx, &cpu(&pixels, [3, 2], 6, 5, &damage), nearest),
            Ok(true)
        );
        assert_eq!(uploads(&ctx), [(None, [3, 2])]);
        assert_eq!(shown.texture.map(|(_, size)| size), Some(vec2(3.0, 2.0)));
    }

    #[test]
    fn frames_that_cant_be_shown_say_why() {
        let ctx = Context::default();
        let mut shown = Shown::default();
        let linear = TextureOptions::LINEAR;
        let short = vec![0u8; 8];
        let why = shown
            .take(&ctx, &cpu(&short, [4, 3], 1, 0, &[]), linear)
            .unwrap_err();
        assert!(why.contains("don't fit 4×3"), "{why}");
        let strided = |size: [usize; 2], stride: usize| Frame {
            size,
            version: 1,
            dropped: 0,
            image: FrameImage::Cpu(CpuImage {
                rgba: &short,
                stride,
                base: 0,
                damage: &[],
            }),
        };
        assert!(shown.take(&ctx, &strided([4, 1], 4), linear).is_err());
        assert!(
            shown
                .take(&ctx, &strided([1, 3], usize::MAX), linear)
                .is_err()
        );
        for size in [[0, 1], [1, 0], [MAX_SIDE + 1, 1], [1, MAX_SIDE + 1]] {
            let why = shown
                .take(&ctx, &cpu(&short, size, 1, 0, &[]), linear)
                .unwrap_err();
            assert!(why.contains("frame"), "{why}");
        }
        assert_eq!(shown.texture, None);
    }

    #[test]
    fn gpu_frames_draw_the_hosts_texture() {
        let ctx = Context::default();
        let pixels = vec![9u8; 5 * 4 * 3];
        let mut shown = Shown::default();
        let linear = TextureOptions::LINEAR;
        shown
            .take(&ctx, &cpu(&pixels, [4, 3], 1, 0, &[]), linear)
            .unwrap();
        let theirs = TextureId::User(7);
        let gpu = Frame {
            size: [640, 360],
            version: 2,
            dropped: 1,
            image: FrameImage::Texture(theirs),
        };
        assert_eq!(shown.take(&ctx, &gpu, linear), Ok(true));
        assert_eq!(shown.texture, Some((theirs, vec2(640.0, 360.0))));
        assert!(shown.owned.is_none());
    }

    #[test]
    fn damage_must_lie_inside_the_frame() {
        assert!(inside(&[0, 0, 4, 4], [4, 4]));
        assert!(!inside(&[1, 0, 4, 4], [4, 4]));
        assert!(!inside(&[0, 1, 4, 4], [4, 4]));
        assert!(!inside(&[usize::MAX, 0, 2, 1], [4, 4]));
        assert!(!inside(&[0, usize::MAX, 1, 2], [4, 4]));
    }

    /// A frame wider than the GPU takes is scaled down whole, every time,
    /// never patched in place, and never panics.
    #[test]
    fn a_frame_larger_than_the_gpu_takes_is_scaled_down_whole() {
        let ctx = Context::default();
        let limit = crate::texture::max_side(&ctx);
        let size = [limit + 52, 2];
        let pixels = vec![90u8; (size[0] * 4 + 4) * size[1]];
        let mut shown = Shown::default();
        let linear = TextureOptions::LINEAR;
        assert_eq!(
            shown.take(&ctx, &cpu(&pixels, size, 1, 0, &[]), linear),
            Ok(true)
        );
        assert_eq!(uploads(&ctx), [(None, [limit, 1])]);
        let damage = [[0, 0, 4, 1]];
        assert_eq!(
            shown.take(&ctx, &cpu(&pixels, size, 2, 1, &damage), linear),
            Ok(true)
        );
        assert_eq!(uploads(&ctx), [(None, [limit, 1])]);
    }
}

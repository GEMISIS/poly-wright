//! The picture a canvas shows: the host's texture of the file, or, when
//! the part has a working copy with visible layers and the host has its
//! decoded pixels, the composite of those layers over it
//! ([`panel_spec::raster::composite`], the same function a commit
//! flattens with). A composite is made into a texture once per change of
//! the base or the layers, and kept in egui's memory for the instance.

use std::collections::BTreeMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use egui::{ColorImage, TextureHandle, TextureId, TextureOptions, Ui};
use panel_spec::raster::{Raster, composite};
use panel_spec::slice::{LayerKind, SliceItem, SlicePart};

use crate::view::ViewCx;

/// `size` scaled down, keeping its shape, so neither side passes `max`;
/// `size` itself when it already fits.
pub fn fitted_size([width, height]: [u32; 2], max: u32) -> [u32; 2] {
    let longest = width.max(height);
    if longest <= max || max == 0 {
        return [width, height];
    }
    let scale = |side: u32| ((u64::from(side) * u64::from(max)) / u64::from(longest)).max(1) as u32;
    [scale(width), scale(height)]
}

/// `raster` scaled down (nearest pixel) so neither side passes `max`.
pub fn shrink(raster: &Raster, max: u32) -> Raster {
    let [width, height] = fitted_size([raster.width, raster.height], max);
    if [width, height] == [raster.width, raster.height] {
        return raster.clone();
    }
    let mut out = Raster::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let from_x = u64::from(x) * u64::from(raster.width) / u64::from(width);
            let from_y = u64::from(y) * u64::from(raster.height) / u64::from(height);
            let at = (from_y * u64::from(raster.width) + from_x) as usize;
            out.pixels[(y * width + x) as usize] = raster.pixels[at];
        }
    }
    out
}

/// A cached composite texture: what it was made from, and the texture.
#[derive(Clone)]
struct Cached {
    /// A digest of the base and the layers.
    key: u64,
    /// The texture.
    texture: TextureHandle,
}

/// The texture the canvas shows for `part` of `item`, if there is one yet.
pub(crate) fn picture(
    ui: &Ui,
    cx: &ViewCx<'_>,
    item: &SliceItem,
    part: &SlicePart,
) -> Option<TextureId> {
    let max = ui.ctx().input(|input| input.max_texture_side) as u32;
    let layered = part
        .working
        .as_ref()
        .filter(|working| working.visible().next().is_some());
    let base = layered.and_then(|_| cx.host.raster(&item.key, &part.slot));
    let (Some(working), Some(base)) = (layered, base) else {
        return cx.host.image(&item.key, &part.slot, max);
    };
    let decoded: BTreeMap<String, Arc<Raster>> = working
        .visible()
        .filter(|layer| layer.kind == LayerKind::Image)
        .filter_map(|layer| {
            let pixels = cx.host.layer_raster(&item.key, &part.slot, &layer.id)?;
            Some((layer.id.clone(), pixels))
        })
        .collect();
    let mut hasher = DefaultHasher::new();
    (&item.key, &part.slot, Arc::as_ptr(&base) as usize).hash(&mut hasher);
    serde_json::to_string(&working.layers)
        .unwrap_or_default()
        .hash(&mut hasher);
    for (id, pixels) in &decoded {
        (id, Arc::as_ptr(pixels) as usize).hash(&mut hasher);
    }
    let key = hasher.finish();
    let slot = cx.id.with("composite");
    let cached = ui.ctx().data(|data| data.get_temp::<Cached>(slot));
    if let Some(cached) = cached.filter(|cached| cached.key == key) {
        return Some(cached.texture.id());
    }
    let flat = composite(&base, working, &|layer| decoded.get(&layer.id).cloned());
    let small = shrink(&flat, max);
    let image = ColorImage::from_rgba_unmultiplied(
        [small.width as usize, small.height as usize],
        &small.rgba(),
    );
    let texture = ui.ctx().load_texture(
        format!("composite {} {}", item.key, part.slot),
        image,
        TextureOptions::NEAREST,
    );
    let id = texture.id();
    ui.ctx()
        .data_mut(|data| data.insert_temp(slot, Cached { key, texture }));
    Some(id)
}

#[cfg(test)]
mod tests;

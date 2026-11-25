//! The color a cut-out's background is drawn in, chosen in code.
//!
//! An image model can't draw transparency, so a subject is drawn on a flat
//! background PolyWright removes ([`crate::outputs`]). Asked only for "a
//! plain flat background", a model picks white or grey: the live run of
//! 2026-11-19's frames came back on both, and a white background blended
//! into a pale outline is hard to tell from a pale subject. A strong key
//! color no subject is drawn in is removed wherever it is, the pockets
//! between an arm and a body too, and its blend into the edge is read from
//! its own channels.
//!
//! Which key suits a subject is not the model's to guess: it is the one of
//! three ([`KEYS`]) farthest from the subject's own colors, read from the
//! pictures of it there are (its item's reference picture, the key pose
//! its part keeps) and, where no picture says, from the words it is asked
//! for in (a moss slime is not drawn on green).

use std::path::Path;

use image::RgbaImage;
use polywright_core::item::ItemRecord;

/// A background color a subject is drawn on.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Key {
    /// Its name.
    name: &'static str,
    /// Its color, as a model is told it.
    hex: &'static str,
    /// Which of its red, green and blue are strong; the others are none.
    strong: [bool; 3],
    /// Words that say a subject has colors near it.
    words: &'static [&'static str],
}

/// The keys, the one chosen first when nothing tells them apart first.
const KEYS: [Key; 3] = [
    Key {
        name: "magenta",
        hex: "#FF00FF",
        strong: [true, false, true],
        words: &[
            "magenta", "pink", "purple", "violet", "fuchsia", "lilac", "plum",
        ],
    },
    Key {
        name: "green",
        hex: "#00FF00",
        strong: [false, true, false],
        words: &[
            "green", "lime", "moss", "leaf", "grass", "emerald", "slime", "sage", "olive", "forest",
        ],
    },
    Key {
        name: "blue",
        hex: "#0000FF",
        strong: [false, false, true],
        words: &[
            "blue", "navy", "azure", "cobalt", "indigo", "water", "sky", "ocean",
        ],
    },
];

/// How far a pixel's strong channels stand above its others, at least, for
/// its color to be near a key's.
const NEAR: i32 = 48;

/// The most letters a word runs on past a key's word and still says it
/// (`mossy`, `greens`).
const ENDING: usize = 2;

impl Key {
    /// The key as a model is told it: `magenta (#FF00FF)`.
    pub(crate) fn said(&self) -> String {
        format!("{} ({})", self.name, self.hex)
    }

    /// How many of `pixels`' drawn pixels, in a thousand, have a color
    /// near this key's.
    fn share(&self, pixels: &RgbaImage) -> usize {
        let drawn = pixels.pixels().filter(|pixel| pixel[3] >= 128);
        let (mut near, mut all) = (0, 0);
        for pixel in drawn {
            let channels = [0, 1, 2].map(|at| (self.strong[at], i32::from(pixel[at])));
            let of = |strong: bool| channels.iter().filter(move |c| c.0 == strong);
            let low = of(true).map(|c| c.1).min().unwrap_or_default();
            let high = of(false).map(|c| c.1).max().unwrap_or_default();
            near += usize::from(low - high >= NEAR);
            all += 1;
        }
        near * 1000 / all.max(1)
    }

    /// How many words of `text` say a subject has colors near this key's.
    fn named(&self, text: &str) -> usize {
        let lower = text.to_lowercase();
        let words = lower.split(|c: char| !c.is_alphanumeric());
        words
            .filter(|word| {
                let says = |key: &&str| {
                    word.strip_prefix(*key)
                        .is_some_and(|rest| rest.len() <= ENDING)
                };
                self.words.iter().any(says)
            })
            .count()
    }
}

/// The key a subject shown in `pictures` and asked for in `words` is drawn
/// on: the one the fewest of its pictures' pixels are near, then the one
/// the fewest of its words name, then the first.
pub(crate) fn choose(pictures: &[RgbaImage], words: &str) -> &'static Key {
    let score = |key: &Key| {
        let shown: usize = pictures.iter().map(|picture| key.share(picture)).sum();
        (shown, key.named(words))
    };
    let best = (0..KEYS.len()).min_by_key(|&at| (score(&KEYS[at]), at));
    &KEYS[best.unwrap_or_default()]
}

/// The key the pictures a task draws for `target` are drawn on, as a model
/// is told it: chosen from the pictures the item holds in the project at
/// `root` and, where they don't tell, from its fields and the words of
/// the `task`.
pub(crate) fn for_item(root: &Path, target: Option<&ItemRecord>, task: &str) -> String {
    let pictures = target.map_or_else(Vec::new, |record| pictures_of(root, record));
    let fields = target.map(|record| serde_json::Value::Object(record.fields.clone()));
    let words = format!("{task} {}", fields.unwrap_or_default());
    choose(&pictures, &words).said()
}

/// The pictures `record` holds, read from the project at `root`: what its
/// subject is known to look like. One that can't be read says nothing.
pub(crate) fn pictures_of(root: &Path, record: &ItemRecord) -> Vec<RgbaImage> {
    let pictures = record
        .parts
        .iter()
        .filter(|part| part.blob.mime_type.kind() == "image");
    pictures
        .filter_map(|part| std::fs::read(root.join(part.path.as_str())).ok())
        .filter_map(|bytes| image::load_from_memory(&bytes).ok())
        .map(|picture| picture.to_rgba8())
        .collect()
}

#[cfg(test)]
mod tests;

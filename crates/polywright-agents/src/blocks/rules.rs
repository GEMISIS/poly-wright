//! The words PolyWright seeds into a block as it renders it: how each name
//! of a template makes its medium (`rules`), and whether a check stage on
//! this machine can perceive what was made.

/// What holds for every picture: PolyWright lays out sheets and scales
/// pictures itself.
const ONE_PICTURE: &str = "Never a sheet, grid or set of several in one picture, even when \
     asked for several things: draw the one `task` asks for, and say in the brief which others \
     are left to draw. PolyWright scales each picture to its size, so never draw it small, and \
     never ask for a size in pixels.";

/// How a cut-out is drawn: one subject on a flat background PolyWright
/// removes.
const CUTOUT: &str = "one subject, whole, centered and filling most of the frame, in the \
     proportions of the size `spec` gives, on a plain flat single-color background that the \
     subject does not use: no checkerboard or transparency pattern, gradient, shadow, ground, \
     border or text, since PolyWright removes the background";

/// How a timed sound's brief says its length.
const LENGTH: &str = "The brief says the length in seconds, from `seconds` (else from `spec`), \
     as a plain number: never a word such as short, long or draft in its place, and no length \
     at all when neither gives one.";

/// Which rules a block's `rules` region is seeded with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Rules {
    /// How a whole picture, a cut-out or a tile is drawn.
    Image,
    /// How a sprite is drawn.
    Sprite,
    /// How music is composed.
    Music,
    /// How a line is spoken.
    Speech,
    /// How a sound effect is made.
    Sound,
}

impl Rules {
    /// The rules, as the region holds them.
    pub(super) fn words(self) -> String {
        match self {
            Self::Image => format!(
                "How a picture is drawn here.\n\n\
                 - A picture whose `spec` names no transparent background is a whole scene: \
                 draw everything its words describe (the place, the light, who and what is in \
                 it), filling the picture edge to edge in the proportions of the size `spec` \
                 gives, with no border, margin, caption or text unless its words ask for one.\n\
                 - A picture whose `spec` names a transparent background is {CUTOUT}.\n\
                 - A picture `task` or `spec` calls a fill, a surface a set repeats side by \
                 side (ground, dirt, stone, water, sky), covers its whole picture edge to edge \
                 and tiles seamlessly, with no frame, border, outline or margin, whatever its \
                 background.\n\
                 - {ONE_PICTURE}"
            ),
            Self::Sprite => format!(
                "How a sprite is drawn here.\n\n\
                 - A sprite is {CUTOUT}.\n\
                 - Pixel art is asked for in words, never by a size: crisp pixels with hard \
                 edges, a dark outline, flat shading with a single highlight, a small palette, \
                 no anti-aliasing, blur or soft glow. PolyWright scales the picture down to the \
                 frame's size, so shapes are bold and readable small.\n\
                 - The view and the way the subject faces are named in words (a side view, \
                 facing right), and kept: never turned to face the viewer unless `task` says \
                 so.\n\
                 - When a reference is the subject's key pose, or the frame before this one: \
                 the same subject, seen from the same view and facing the same way, in its \
                 colors, the same size and place on the same plain background, changed only by \
                 the pose `task` gives this frame.\n\
                 - {ONE_PICTURE} PolyWright lays out a sheet from one picture a frame."
            ),
            Self::Music => format!(
                "How music is made here, and how its brief is written.\n\n\
                 - The brief describes one piece of music for a model that composes it: its \
                 genre and mood, its tempo, its instruments, how it opens, develops and ends, \
                 and what it is for. Describe the music; never name an artist, a band or a \
                 song to imitate.\n\
                 - Instrumental unless `task` asks for sung words: say \"instrumental, no \
                 vocals\" plainly. Sung words are given whole, as lyrics.\n\
                 - When `spec` says it loops: the end leads straight back into the start, in \
                 the same key and tempo, with no fade-out, no closing hit left ringing and no \
                 silence at either end. Say so in the brief.\n\
                 - Music only: no spoken words, and no sound effects laid over it.\n\
                 - One piece a run, never a set of several. {LENGTH}"
            ),
            Self::Speech => "How a line is spoken here, and how its brief is written.\n\n\
                 - The model speaks every word of its prompt. So the brief is the words to be \
                 said, exactly, and nothing else: no speaker's name, no stage direction, no \
                 note on the voice, no quotation marks, no heading and no line about the \
                 file.\n\
                 - When `task` gives the words, the brief is those words, unchanged. When it \
                 asks for a line to be written (a greeting, a narrator's line), write it as \
                 `instructions` and `context` say this voice talks, and the brief is that \
                 line.\n\
                 - Write what is hard to say the way it is said: numbers and dates in words, \
                 an abbreviation spelled as it is spoken.\n\
                 - A spoken line runs as long as its words. Never say a length in the brief, \
                 and never add or cut words to reach one: `seconds` is not a target.\n\
                 - One voice a run. Speech only: no music and no sound effects."
                .to_string(),
            Self::Sound => format!(
                "How a sound effect is made here, and how its brief is written.\n\n\
                 - The brief describes one sound for a model that makes sound effects: what \
                 makes it (the thing, its material, the action), how it sounds (sharp or \
                 soft, dry or echoing, near or far), and how it starts and ends.\n\
                 - It starts at once, with no silence before it, and ends clean, unless \
                 `spec` says it loops: then its end leads straight back into its start.\n\
                 - The sound alone: no music, no spoken words, and no background ambience \
                 unless `task` asks for it.\n\
                 - One sound a run, never a set or a sequence of several, even when asked for \
                 several: make the one `task` asks for. {LENGTH}"
            ),
        }
    }
}

/// What a check stage is told when its model takes `mime`: the file is in
/// front of it.
pub(super) fn perceived(mime: &str) -> String {
    format!(
        "This stage's model takes {mime}: the file in `made` is in front of you. Watch or \
         listen to it, whole, and judge it."
    )
}

/// What a check stage is told on a machine where no connected model takes
/// `mime` and calls tools: it passes what it cannot perceive, and says so.
pub(super) fn unperceived(mime: &str) -> String {
    format!(
        "No model connected on this machine takes {mime} and calls tools, so you are given a \
         stand-in for the file in `made`, not the file. Never judge what you cannot perceive, \
         and never fail a file for it. When `made` holds a file, write the verdict `pass`, then \
         the line `not checked: no connected model takes {mime}`. Only when `made` is empty, \
         write `fail`, with the line `nothing was made`."
    )
}

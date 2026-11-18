//! Sound files played from timelines: a panel's sound or video, and the
//! file page's.
//!
//! The window plays through a [`SoundOut`] the binary supplies (its
//! audio output; a fake in every test), as it plays cues through a
//! [`crate::CueSink`]. The interface sounds preference doesn't gate it: a
//! muted interface still plays a file the user pressed Play on.
//!
//! Each frame, every timeline drawn says what file it plays, where its
//! saved playhead is, and what gesture moved it ([`Press`]): Play, Pause,
//! a step, a seek, the knob held and let go ([`drawn`]). At the frame's
//! end ([`finish`]) the sound follows the gestures, never the view state
//! as it is:
//!
//! - **Play** (or a seek while playing, or the knob let go) plays the file
//!   from the playhead, stopping any other. When what it needs isn't there
//!   yet (the worker's answer, the output opening), the press waits, the
//!   playhead held where it was pressed, and the sound starts when it is.
//!   A file with no sound, or no output (said beside the transport), goes
//!   by the clock, silent.
//! - **Pause, a step, a seek while paused, the knob held** stop it.
//! - The timeline no longer drawn, or its file read afresh, stops it: it
//!   rests where it was. A timeline that no longer plays (it rested at its
//!   end) stops it too.
//! - The sound ending before the timeline does goes quiet, and the
//!   playhead carries on by the clock to the timeline's end, where the
//!   transport rests it. A file that can't be played rests where it got
//!   to, saying why.
//! - Nothing else starts sound: a playhead that says it plays with no
//!   press behind it (a saved view state, a panel reopened) rests.
//!
//! What is kept is only for timelines that may be drawn again: a panel's,
//! for its project. A file page's earlier reads, and another project's
//! places, are forgotten.
//!
//! ```mermaid
//! flowchart LR
//!   begin[frame starts: hear] --> views[timelines drawn]
//!   views -->|file, playhead, gesture| drawn
//!   drawn --> finish[frame ends: play, wait, coast or stop]
//!   finish --> out[SoundOut]
//!   out -->|where it is| begin
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use eframe::egui::{Context, Id};
use panel_egui::{Heard, Press};
use panel_spec::slice::Playback;
use polywright_audio::Heard as Track;

/// Where the window's sound files go: the binary's audio output, or a
/// fake in tests.
pub trait SoundOut {
    /// Whether the output is open, or known not to be there: until then a
    /// press waits for it.
    fn ready(&self) -> bool;

    /// Play the file at `path` from `from_ms` milliseconds in, stopping
    /// whatever plays. Err says why nothing can be heard (no sound
    /// output).
    fn play(&self, path: &Path, from_ms: u64) -> Result<(), String>;

    /// Stop what plays.
    fn stop(&self);

    /// What is heard of the file last played.
    fn heard(&self) -> Track;
}

/// Where a timeline is drawn.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Place {
    /// A panel of the open project, by id.
    Panel(String),
    /// The file page, on this read of this file.
    File {
        /// The file.
        path: String,
        /// Which read of it.
        read: u64,
    },
}

/// A timeline, unique in the window: where it is drawn, and its component
/// instance there.
pub(crate) type Owner = (Place, String);

/// A file to play, as the worker read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sound {
    /// Where it is, as the worker read it.
    pub(crate) path: PathBuf,
    /// The fingerprint it was read at, when it has one.
    pub(crate) print: Option<String>,
}

/// What a timeline has to play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Has {
    /// This file's sound.
    Sound(Sound),
    /// No sound (a video without a soundtrack, one heard in a web view, a
    /// file that couldn't be read): it goes by the clock.
    Silent,
    /// Not known yet: the worker hasn't answered.
    Unknown,
}

/// A timeline drawn this frame.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Drawn {
    /// Which it is.
    pub(crate) owner: Owner,
    /// Its saved playhead, after the frame.
    pub(crate) saved: Playback,
    /// What it has to play.
    pub(crate) has: Has,
    /// The gesture on it this frame, if any.
    pub(crate) press: Option<Press>,
}

/// What the window keeps of its sound, in egui's memory.
#[derive(Debug, Clone, Default)]
pub(crate) struct Listening {
    /// The timeline whose sound plays, and its file.
    playing: Option<(Owner, Sound)>,
    /// Where it is, as heard at the frame's start, in milliseconds.
    at: u64,
    /// Timelines going by the clock, silent: from where, and since when
    /// (the input clock, in seconds).
    coasting: BTreeMap<Owner, (u64, f64)>,
    /// Presses waiting for what they need, with where they were pressed.
    waiting: BTreeMap<Owner, u64>,
    /// Timelines whose sound was stopped from outside them, with where:
    /// their playheads rest there.
    stopped: BTreeMap<Owner, u64>,
    /// Why each timeline's sound can't be heard.
    notes: BTreeMap<Owner, String>,
    /// The timelines drawn this frame.
    drawn: Vec<Drawn>,
    /// The input clock at the frame's start, in seconds.
    now: f64,
    /// The project whose panels it keeps.
    project: Option<PathBuf>,
}

/// What a place's timelines hear, for its host: by component instance.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Here {
    /// Where each one's playhead is held or rests.
    pub(crate) heard: BTreeMap<String, Heard>,
    /// Why each one's sound can't be heard.
    pub(crate) notes: BTreeMap<String, String>,
}

impl Listening {
    /// The frame starts at `now`: hear where the sound is, and whether it
    /// ended or failed.
    fn begin(&mut self, out: &dyn SoundOut, now: f64) {
        self.now = now;
        self.drawn.clear();
        let Some((owner, sound)) = self.playing.take() else {
            return;
        };
        match out.heard() {
            Track::Playing(ms) => {
                self.at = ms;
                self.playing = Some((owner, sound));
            }
            // Quiet before the timeline's end: on by the clock from there.
            Track::Ended(ms) => {
                self.coasting.insert(owner, (ms, now));
            }
            Track::Failed(why) => {
                self.stopped.insert(owner.clone(), self.at);
                self.notes.insert(owner, why);
            }
            Track::Quiet => {
                self.stopped.insert(owner, self.at);
            }
        }
    }

    /// Where a timeline going by the clock since `since`, from `from`, is.
    fn coasted(&self, (from, since): (u64, f64)) -> u64 {
        from + ((self.now - since).max(0.0) * 1_000.0) as u64
    }

    /// What the timelines drawn at `place` hear.
    fn here(&self, place: &Place) -> Here {
        let mine = |owner: &Owner| (owner.0 == *place).then(|| owner.1.clone());
        let mut heard = BTreeMap::new();
        for (owner, ms) in &self.stopped {
            heard.extend(mine(owner).map(|component| (component, Heard::Stopped(*ms))));
        }
        for (owner, from) in &self.waiting {
            heard.extend(mine(owner).map(|component| (component, Heard::Playing(*from))));
        }
        for (owner, coast) in &self.coasting {
            let at = Heard::Playing(self.coasted(*coast));
            heard.extend(mine(owner).map(|component| (component, at)));
        }
        if let Some(component) = self.playing.as_ref().and_then(|(owner, _)| mine(owner)) {
            heard.insert(component, Heard::Playing(self.at));
        }
        let notes = self
            .notes
            .iter()
            .filter_map(|(owner, why)| Some((mine(owner)?, why.clone())))
            .collect();
        Here { heard, notes }
    }

    /// The frame ends, showing `project`: play, wait, coast or stop as the
    /// timelines drawn and their gestures say.
    fn finish(&mut self, out: &dyn SoundOut, project: Option<&Path>) {
        let drawn = std::mem::take(&mut self.drawn);
        if self.project.as_deref() != project {
            if self.playing.take().is_some() {
                out.stop();
            }
            *self = Self {
                now: self.now,
                project: project.map(Path::to_path_buf),
                ..Self::default()
            };
        }
        self.follow_playing(out, &drawn);
        self.forget(&drawn);
        for shown in drawn {
            match shown.press {
                Some(press) => self.press(out, &shown, press),
                None => self.carry_on(out, &shown),
            }
        }
    }

    /// Stop what plays when its timeline isn't drawn, its file changed, or
    /// it no longer plays; it rests where it was.
    fn follow_playing(&mut self, out: &dyn SoundOut, drawn: &[Drawn]) {
        let Some((owner, sound)) = self.playing.take() else {
            return;
        };
        let has = Has::Sound(sound.clone());
        let still = drawn
            .iter()
            .any(|shown| shown.owner == owner && shown.has == has && shown.saved.playing);
        match still {
            true => self.playing = Some((owner, sound)),
            false => {
                out.stop();
                self.stopped.insert(owner, self.at);
            }
        }
    }

    /// Forget what belongs to timelines not drawn: their waits, their
    /// notes, their going by the clock (a panel's rests where it got to),
    /// and all of a file page that is no longer shown.
    fn forget(&mut self, drawn: &[Drawn]) {
        let shown = |owner: &Owner| drawn.iter().any(|shown| shown.owner == *owner);
        self.waiting.retain(|owner, _| shown(owner));
        self.notes.retain(|owner, _| shown(owner));
        let gone: Vec<(Owner, u64)> = self
            .coasting
            .iter()
            .filter(|(owner, _)| !shown(owner))
            .map(|(owner, coast)| (owner.clone(), self.coasted(*coast)))
            .collect();
        for (owner, at) in gone {
            self.coasting.remove(&owner);
            self.stopped.insert(owner, at);
        }
        self.stopped
            .retain(|owner, _| matches!(owner.0, Place::Panel(_)) || shown(owner));
    }

    /// `press` on `shown`: whatever held it is done with; Play plays (or
    /// waits), anything else is quiet.
    fn press(&mut self, out: &dyn SoundOut, shown: &Drawn, press: Press) {
        let owner = &shown.owner;
        self.notes.remove(owner);
        self.stopped.remove(owner);
        self.coasting.remove(owner);
        self.waiting.remove(owner);
        let mine = self
            .playing
            .as_ref()
            .is_some_and(|(playing, _)| playing == owner);
        match press {
            Press::Play(from) => {
                // Another Play anywhere stops what plays; it rests there.
                if let Some((before, _)) = self.playing.take().filter(|_| !mine) {
                    out.stop();
                    self.stopped.insert(before, self.at);
                }
                self.waiting.insert(owner.clone(), from);
                self.start(out, shown, from);
            }
            // A Stop leaves its playhead saved as not playing, so what it
            // played was stopped with the rest ([`Self::follow_playing`]).
            Press::Stop => {}
        }
    }

    /// No gesture on `shown`: a press waiting tries again; one at rest is
    /// settled; one that plays with nothing behind it rests.
    fn carry_on(&mut self, out: &dyn SoundOut, shown: &Drawn) {
        let owner = &shown.owner;
        if !shown.saved.playing {
            self.stopped.remove(owner);
            self.coasting.remove(owner);
            self.waiting.remove(owner);
            return;
        }
        let mine = self
            .playing
            .as_ref()
            .is_some_and(|(playing, _)| playing == owner);
        if let Some(&from) = self.waiting.get(owner) {
            self.start(out, shown, from);
        } else if !mine && !self.coasting.contains_key(owner) {
            let at = shown.saved.position_ms;
            self.stopped.entry(owner.clone()).or_insert(at);
        }
    }

    /// Start the press waiting on `shown`, if what it needs is there: its
    /// file's sound and the output, from `from`, where it was pressed. A
    /// file with no sound, or no output, goes by the clock from there.
    fn start(&mut self, out: &dyn SoundOut, shown: &Drawn, from: u64) {
        let owner = &shown.owner;
        let sound = match &shown.has {
            Has::Unknown => return,
            Has::Sound(_) if !out.ready() => return,
            Has::Silent => None,
            Has::Sound(sound) => Some(sound),
        };
        self.waiting.remove(owner);
        let played = sound.map(|sound| (sound, out.play(&sound.path, from)));
        match played {
            Some((sound, Ok(()))) => {
                self.at = from;
                self.playing = Some((owner.clone(), sound.clone()));
            }
            Some((_, Err(why))) => {
                self.notes.insert(owner.clone(), why);
                self.coasting.insert(owner.clone(), (from, self.now));
            }
            None => {
                self.coasting.insert(owner.clone(), (from, self.now));
            }
        }
    }
}

/// Where [`Listening`] is kept.
fn key() -> Id {
    Id::unique("polywright-sound")
}

/// Read or change what the window keeps of its sound.
fn listening<R>(ctx: &Context, change: impl FnOnce(&mut Listening) -> R) -> R {
    ctx.data_mut(|data| change(data.get_temp_mut_or_default::<Listening>(key())))
}

/// The frame starts: hear what plays through `out`. (A playhead that
/// plays draws again every frame, so the window keeps up with it.)
pub(crate) fn begin(ctx: &Context, out: &dyn SoundOut) {
    let now = ctx.input(|input| input.time);
    listening(ctx, |listening| listening.begin(out, now));
}

/// What the timelines drawn at `place` hear, for its host.
pub(crate) fn here(ctx: &Context, place: &Place) -> Here {
    listening(ctx, |listening| listening.here(place))
}

/// `shown` was drawn this frame.
pub(crate) fn drawn(ctx: &Context, shown: Drawn) {
    listening(ctx, |listening| listening.drawn.push(shown));
}

/// The frame ends, showing `project` (none on the start page): play,
/// wait, coast or stop the sound through `out` as the timelines drawn say.
pub(crate) fn finish(ctx: &Context, out: &dyn SoundOut, project: Option<&Path>) {
    listening(ctx, |listening| listening.finish(out, project));
}

#[cfg(test)]
mod tests;

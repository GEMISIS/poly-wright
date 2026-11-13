//! The sound following the gestures, through a fake output: what plays
//! from where, what waits, what goes by the clock, what stops it, what
//! the timelines hear, and what is forgotten.

use std::cell::{Cell, RefCell};

use super::*;

/// A fake output: what it was asked, and what it hears.
#[derive(Default)]
struct Fake {
    /// Every ask, oldest first: `play path from` or `stop`.
    asked: RefCell<Vec<String>>,
    /// What it hears.
    heard: RefCell<Option<Track>>,
    /// Whether there is no sound output.
    silent: bool,
    /// Whether the output is still opening.
    opening: Cell<bool>,
}

impl Fake {
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.asked.borrow_mut())
    }

    fn hear(&self, heard: Track) {
        *self.heard.borrow_mut() = Some(heard);
    }
}

impl SoundOut for Fake {
    fn ready(&self) -> bool {
        !self.opening.get()
    }

    fn play(&self, path: &Path, from_ms: u64) -> Result<(), String> {
        if self.silent {
            return Err(polywright_audio::NO_OUTPUT.to_owned());
        }
        let ask = format!("play {} {from_ms}", path.display());
        self.asked.borrow_mut().push(ask);
        self.hear(Track::Playing(from_ms));
        Ok(())
    }

    fn stop(&self) {
        self.asked.borrow_mut().push("stop".to_owned());
        *self.heard.borrow_mut() = None;
    }

    fn heard(&self) -> Track {
        self.heard.borrow().clone().unwrap_or(Track::Quiet)
    }
}

fn panel(id: &str) -> Place {
    Place::Panel(id.to_owned())
}

fn owner(place: &Place) -> Owner {
    (place.clone(), "wave".to_owned())
}

fn sound(path: &str, print: &str) -> Has {
    Has::Sound(Sound {
        path: PathBuf::from(path),
        print: Some(print.to_owned()),
    })
}

fn jump() -> Has {
    sound("/p/jump.wav", "a")
}

fn at(position_ms: u64, playing: bool) -> Playback {
    Playback {
        position_ms,
        playing,
    }
}

/// `place`'s timeline drawn with `saved`, `has` and `press`.
fn shown(place: &Place, saved: Playback, has: &Has, press: Option<Press>) -> Drawn {
    Drawn {
        owner: owner(place),
        saved,
        has: has.clone(),
        press,
    }
}

/// One frame at `now`: the output heard, `drawn` drawn, then the frame's
/// end, in the project `/p`.
fn frame(listening: &mut Listening, out: &Fake, now: f64, drawn: Vec<Drawn>) {
    listening.begin(out, now);
    listening.drawn.extend(drawn);
    listening.finish(out, Some(Path::new("/p")));
}

/// What `place`'s timeline hears.
fn heard(listening: &Listening, place: &Place) -> Option<Heard> {
    listening.here(place).heard.get("wave").copied()
}

/// A listening that has played the jump sound in `sfx` from `from`.
fn playing(out: &Fake, from: u64) -> Listening {
    let mut listening = Listening::default();
    let sfx = panel("sfx");
    frame(
        &mut listening,
        out,
        0.0,
        vec![shown(&sfx, at(0, false), &jump(), None)],
    );
    let press = Some(Press::Play(from));
    frame(
        &mut listening,
        out,
        0.0,
        vec![shown(&sfx, at(from, true), &jump(), press)],
    );
    assert_eq!(out.take(), [format!("play /p/jump.wav {from}")]);
    listening
}

#[test]
fn play_plays_from_the_playhead_and_the_playhead_follows_the_sound() {
    let out = Fake::default();
    let mut listening = playing(&out, 400);
    out.hear(Track::Playing(900));
    listening.begin(&out, 1.0);
    assert_eq!(heard(&listening, &panel("sfx")), Some(Heard::Playing(900)));
    assert_eq!(listening.here(&panel("other")), Here::default());
}

#[test]
fn every_gesture_moves_the_sound_once_and_nothing_else_does() {
    let out = Fake::default();
    let sfx = panel("sfx");
    let mut listening = playing(&out, 0);
    let draw = |listening: &mut Listening, saved, press| {
        frame(
            listening,
            &out,
            1.0,
            vec![shown(&sfx, saved, &jump(), press)],
        );
    };
    // A seek (or the knob let go) while playing plays from there, once.
    draw(&mut listening, at(1_200, true), Some(Press::Play(1_200)));
    draw(&mut listening, at(1_200, true), None);
    // Back to where Play was saved: the same value, still a gesture.
    draw(&mut listening, at(0, true), Some(Press::Play(0)));
    draw(&mut listening, at(0, true), Some(Press::Play(0)));
    assert_eq!(
        out.take(),
        [
            "play /p/jump.wav 1200",
            "play /p/jump.wav 0",
            "play /p/jump.wav 0"
        ]
    );
    // Pause stops it; a step while paused has nothing to stop.
    draw(&mut listening, at(1_500, false), Some(Press::Stop));
    draw(&mut listening, at(1_600, false), Some(Press::Stop));
    assert_eq!(out.take(), ["stop"]);
    assert_eq!(heard(&listening, &sfx), None);
}

#[test]
fn a_playhead_that_plays_with_no_press_behind_it_rests() {
    let out = Fake::default();
    let mut listening = Listening::default();
    let sfx = panel("sfx");
    // Saved as playing, as on load: nothing starts, it rests.
    frame(
        &mut listening,
        &out,
        0.0,
        vec![shown(&sfx, at(800, true), &jump(), None)],
    );
    assert!(out.take().is_empty());
    assert_eq!(heard(&listening, &sfx), Some(Heard::Stopped(800)));
    // Once it rests, it is settled.
    frame(
        &mut listening,
        &out,
        0.0,
        vec![shown(&sfx, at(800, false), &jump(), None)],
    );
    assert_eq!(heard(&listening, &sfx), None);
}

#[test]
fn another_play_leaving_the_timeline_a_changed_file_or_a_rest_stops_it() {
    let out = Fake::default();
    let (sfx, coins) = (panel("sfx"), panel("coins"));
    let coin = sound("/p/coin.wav", "b");
    let mut listening = playing(&out, 0);
    out.hear(Track::Playing(700));
    // Another Play stops the first, which rests where it was.
    frame(
        &mut listening,
        &out,
        1.0,
        vec![
            shown(&sfx, at(0, true), &jump(), None),
            shown(&coins, at(0, true), &coin, Some(Press::Play(0))),
        ],
    );
    assert_eq!(out.take(), ["stop", "play /p/coin.wav 0"]);
    assert_eq!(heard(&listening, &sfx), Some(Heard::Stopped(700)));
    // The file read afresh stops it.
    let changed = sound("/p/coin.wav", "c");
    frame(
        &mut listening,
        &out,
        1.0,
        vec![shown(&coins, at(0, true), &changed, None)],
    );
    assert_eq!(out.take(), ["stop"]);
    assert_eq!(heard(&listening, &coins), Some(Heard::Stopped(0)));
    // So does the timeline no longer drawn.
    let press = Some(Press::Play(0));
    frame(
        &mut listening,
        &out,
        1.0,
        vec![shown(&coins, at(0, true), &coin, press)],
    );
    assert_eq!(out.take(), ["play /p/coin.wav 0"]);
    frame(&mut listening, &out, 1.0, Vec::new());
    assert_eq!(out.take(), ["stop"]);
    // And a timeline that rested at its end, with no gesture.
    frame(
        &mut listening,
        &out,
        1.0,
        vec![shown(&coins, at(0, true), &coin, press)],
    );
    out.take();
    frame(
        &mut listening,
        &out,
        1.0,
        vec![shown(&coins, at(3_000, false), &coin, None)],
    );
    assert_eq!(out.take(), ["stop"]);
}

#[test]
fn a_sound_that_ends_early_goes_quiet_and_the_clock_carries_on() {
    let out = Fake::default();
    let sfx = panel("sfx");
    let mut listening = playing(&out, 0);
    out.hear(Track::Ended(1_500));
    let drawn = vec![shown(&sfx, at(0, true), &jump(), None)];
    frame(&mut listening, &out, 10.0, drawn.clone());
    assert_eq!(heard(&listening, &sfx), Some(Heard::Playing(1_500)));
    // On by the clock, and not taken for a playhead with nothing behind
    // it.
    frame(&mut listening, &out, 10.5, drawn);
    assert_eq!(heard(&listening, &sfx), Some(Heard::Playing(2_000)));
    // At the timeline's end the transport rests it: settled.
    let drawn = vec![shown(&sfx, at(2_500, false), &jump(), None)];
    frame(&mut listening, &out, 11.0, drawn);
    assert_eq!(heard(&listening, &sfx), None);
    assert!(out.take().is_empty());
}

#[test]
fn a_press_waits_for_the_file_and_the_output_then_plays_from_there() {
    let out = Fake::default();
    let sfx = panel("sfx");
    let mut listening = Listening::default();
    // The worker hasn't answered yet: the playhead waits where pressed.
    let press = Some(Press::Play(300));
    frame(
        &mut listening,
        &out,
        0.0,
        vec![shown(&sfx, at(300, true), &Has::Unknown, press)],
    );
    frame(
        &mut listening,
        &out,
        1.0,
        vec![shown(&sfx, at(300, true), &Has::Unknown, None)],
    );
    assert!(out.take().is_empty());
    assert_eq!(heard(&listening, &sfx), Some(Heard::Playing(300)));
    // It has, but the output is still opening.
    out.opening.set(true);
    frame(
        &mut listening,
        &out,
        2.0,
        vec![shown(&sfx, at(300, true), &jump(), None)],
    );
    assert!(out.take().is_empty());
    out.opening.set(false);
    frame(
        &mut listening,
        &out,
        3.0,
        vec![shown(&sfx, at(300, true), &jump(), None)],
    );
    assert_eq!(out.take(), ["play /p/jump.wav 300"]);
    assert!(
        listening.here(&sfx).notes.is_empty(),
        "no word left standing"
    );
}

#[test]
fn a_wait_is_dropped_by_a_pause_or_leaving_and_no_sound_goes_by_the_clock() {
    let out = Fake::default();
    let sfx = panel("sfx");
    let mut listening = Listening::default();
    let press = Some(Press::Play(300));
    let wait = |listening: &mut Listening| {
        let drawn = vec![shown(&sfx, at(300, true), &Has::Unknown, press)];
        frame(listening, &out, 0.0, drawn);
    };
    wait(&mut listening);
    let paused = vec![shown(
        &sfx,
        at(300, false),
        &Has::Unknown,
        Some(Press::Stop),
    )];
    frame(&mut listening, &out, 1.0, paused);
    assert_eq!(heard(&listening, &sfx), None);
    wait(&mut listening);
    frame(&mut listening, &out, 1.0, Vec::new());
    frame(
        &mut listening,
        &out,
        2.0,
        vec![shown(&sfx, at(300, true), &jump(), None)],
    );
    assert!(out.take().is_empty(), "the wait went when it was left");
    // A file with no sound: silent, by the clock from where it was
    // pressed.
    wait(&mut listening);
    frame(
        &mut listening,
        &out,
        4.0,
        vec![shown(&sfx, at(300, true), &Has::Silent, None)],
    );
    listening.begin(&out, 4.5);
    assert_eq!(heard(&listening, &sfx), Some(Heard::Playing(800)));
    assert!(out.take().is_empty());
}

#[test]
fn with_no_output_it_says_so_until_the_next_gesture_and_goes_by_the_clock() {
    let out = Fake {
        silent: true,
        ..Fake::default()
    };
    let sfx = panel("sfx");
    let mut listening = Listening::default();
    let play = Some(Press::Play(0));
    frame(
        &mut listening,
        &out,
        0.0,
        vec![shown(&sfx, at(0, true), &jump(), play)],
    );
    assert_eq!(
        listening.here(&sfx).notes["wave"],
        polywright_audio::NO_OUTPUT
    );
    assert!(listening.here(&panel("other")).notes.is_empty());
    listening.begin(&out, 1.0);
    assert_eq!(heard(&listening, &sfx), Some(Heard::Playing(1_000)));
    // Paused: the word goes with the play that raised it.
    let pause = Some(Press::Stop);
    frame(
        &mut listening,
        &out,
        1.0,
        vec![shown(&sfx, at(1_000, false), &jump(), pause)],
    );
    assert!(listening.here(&sfx).notes.is_empty());
    // And when the timeline is no longer drawn.
    frame(
        &mut listening,
        &out,
        2.0,
        vec![shown(&sfx, at(0, true), &jump(), play)],
    );
    frame(&mut listening, &out, 2.0, Vec::new());
    assert!(listening.here(&sfx).notes.is_empty());
}

#[test]
fn a_file_that_fails_rests_where_it_got_to_and_says_why() {
    let out = Fake::default();
    let sfx = panel("sfx");
    let mut listening = playing(&out, 0);
    out.hear(Track::Playing(600));
    frame(
        &mut listening,
        &out,
        1.0,
        vec![shown(&sfx, at(0, true), &jump(), None)],
    );
    out.hear(Track::Failed("It broke.".to_owned()));
    frame(
        &mut listening,
        &out,
        2.0,
        vec![shown(&sfx, at(0, true), &jump(), None)],
    );
    assert_eq!(heard(&listening, &sfx), Some(Heard::Stopped(600)));
    assert_eq!(listening.here(&sfx).notes["wave"], "It broke.");
    // Played again, the word goes.
    let play = Some(Press::Play(600));
    frame(
        &mut listening,
        &out,
        3.0,
        vec![shown(&sfx, at(600, true), &jump(), play)],
    );
    assert!(listening.here(&sfx).notes.is_empty());
    // Stopped from outside, it rests where it was last heard.
    out.hear(Track::Quiet);
    listening.begin(&out, 4.0);
    assert_eq!(heard(&listening, &sfx), Some(Heard::Stopped(600)));
}

#[test]
fn only_what_may_be_drawn_again_is_kept() {
    let out = Fake::default();
    let sfx = panel("sfx");
    let page = Place::File {
        path: "sfx/jump.wav".to_owned(),
        read: 1,
    };
    let mut listening = Listening::default();
    // A file page saved as playing rests; once it is gone, forgotten.
    frame(
        &mut listening,
        &out,
        0.0,
        vec![shown(&page, at(500, true), &jump(), None)],
    );
    assert_eq!(heard(&listening, &page), Some(Heard::Stopped(500)));
    frame(&mut listening, &out, 0.0, Vec::new());
    assert!(listening.stopped.is_empty());
    // A panel going by the clock, left, rests where it got to when it
    // comes back.
    let play = Some(Press::Play(0));
    frame(
        &mut listening,
        &out,
        0.0,
        vec![shown(&sfx, at(0, true), &Has::Silent, play)],
    );
    listening.begin(&out, 1.0);
    listening.finish(&out, Some(Path::new("/p")));
    assert_eq!(heard(&listening, &sfx), Some(Heard::Stopped(1_000)));
    // Another project: nothing of this one is kept, and what plays stops.
    let mut listening = playing(&out, 0);
    listening.begin(&out, 1.0);
    listening.finish(&out, Some(Path::new("/q")));
    assert_eq!(out.take(), ["stop"]);
    assert_eq!(listening.here(&sfx), Here::default());
    listening.finish(&out, None);
    assert!(out.take().is_empty(), "nothing left to stop");
}

#[test]
fn what_the_window_keeps_lives_in_its_memory() {
    let ctx = Context::default();
    let out = Fake::default();
    let sfx = panel("sfx");
    begin(&ctx, &out);
    drawn(&ctx, shown(&sfx, at(0, false), &jump(), None));
    finish(&ctx, &out, None);
    assert_eq!(here(&ctx, &sfx), Here::default());
}

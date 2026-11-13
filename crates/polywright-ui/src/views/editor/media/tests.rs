use super::*;
use crate::model::files::owner::owner_line;

#[test]
fn a_part_is_named_after_its_item_and_its_slot_in_words() {
    assert_eq!(owner_line("Hero", "sheet"), "Hero\u{2019}s sheet");
    assert_eq!(owner_line("Mira", "walk_cycle"), "Mira\u{2019}s walk cycle");
    assert_eq!(
        owner_line("Intro", "voice-over"),
        "Intro\u{2019}s voice over"
    );
}

#[test]
fn a_files_type_is_known_by_its_name() {
    assert_eq!(mime("art/hero.PNG"), "image/png");
    assert_eq!(mime("sfx/jump.wav"), "audio/wav");
    assert_eq!(mime("notes/odd.thing"), UNKNOWN_TYPE);
}

#[test]
fn what_can_not_be_read_says_what_it_is_and_why() {
    assert_eq!(
        unreadable(MediaKind::Video, "It has no frames."),
        "This video couldn't be read. It has no frames."
    );
    // A build that shows no video says so alone: the file may be fine.
    assert_eq!(unreadable(MediaKind::Video, VIDEO_NOT_HERE), VIDEO_NOT_HERE);
    // A picture says why in its own view.
    assert_eq!(unreadable(MediaKind::Picture, "torn"), OPEN_ELSEWHERE);
}

#[test]
fn the_ask_bar_on_media_suggests_a_change() {
    assert_eq!(
        ask_hint("slime.png"),
        "Ask for a change to slime.png\u{2026}"
    );
}

#[test]
fn a_video_gets_room_for_its_poster_and_transport() {
    assert!(least(MediaKind::Video) > least(MediaKind::Picture));
    assert_eq!(least(MediaKind::Sound), least(MediaKind::Picture));
}

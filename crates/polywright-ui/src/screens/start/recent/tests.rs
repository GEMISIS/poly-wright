use std::path::Path;

use super::*;

#[test]
fn every_status_reads_as_a_quiet_cue() {
    assert_eq!(
        card_status(&CardStatus::Ready),
        (Cue::Ready, "Ready", Tone::Success)
    );
    assert_eq!(
        card_status(&CardStatus::NotSetUp),
        (Cue::NotSetUp, "Not set up yet", Tone::Warning)
    );
    assert_eq!(
        card_status(&CardStatus::Missing),
        (Cue::Missing, "Folder missing", Tone::Danger)
    );
    assert_eq!(
        card_status(&CardStatus::Unreadable("why".to_string())),
        (Cue::Unreadable, "Couldn’t read", Tone::Danger)
    );
}

#[test]
fn panels_are_counted_in_words() {
    assert_eq!(panels_text(0), "no panels yet");
    assert_eq!(panels_text(1), "1 project panel");
    assert_eq!(panels_text(6), "6 project panels");
}

#[test]
fn times_read_as_people_say_them() {
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let ago = |secs: u64| relative_time(now - Duration::from_secs(secs), now);
    assert_eq!(ago(5), "just now");
    assert_eq!(ago(5 * 60), "5 min ago");
    assert_eq!(ago(3 * 60 * 60), "today");
    assert_eq!(ago(30 * 60 * 60), "yesterday");
    assert_eq!(ago(3 * 24 * 60 * 60), "3 days ago");
    assert_eq!(ago(30 * 24 * 60 * 60), "Aug 10, 2001");
    assert_eq!(
        relative_time(now + Duration::from_secs(60), now),
        "just now",
        "a clock that moved back"
    );
}

#[test]
fn dates_are_short_and_plain() {
    let day = |days: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(days * 86_400);
    assert_eq!(short_date(day(0)), "Jan 1, 1970");
    assert_eq!(short_date(day(59)), "Mar 1, 1970");
    assert_eq!(short_date(day(11_016)), "Feb 29, 2000");
    assert_eq!(short_date(day(20_744)), "Oct 18, 2026");
    assert_eq!(short_date(day(20_817)), "Dec 30, 2026");
}

#[test]
fn the_file_manager_has_each_platform_s_name() {
    assert_eq!(reveal_label(OperatingSystem::Mac), "Show in Finder");
    assert_eq!(reveal_label(OperatingSystem::IOS), "Show in Finder");
    assert_eq!(reveal_label(OperatingSystem::Windows), "Show in Explorer");
    assert_eq!(reveal_label(OperatingSystem::Nix), "Show in Files");
}

#[test]
fn paths_in_the_home_folder_start_with_a_tilde() {
    assert_eq!(
        home_relative(Path::new("/Users/sam/Projects/x")),
        "~/Projects/x"
    );
    assert_eq!(home_relative(Path::new("/home/sam/code")), "~/code");
    assert_eq!(home_relative(Path::new("/Users/sam")), "/Users/sam");
    assert_eq!(home_relative(Path::new("/opt/x")), "/opt/x");
}

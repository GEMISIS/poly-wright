use super::*;

#[test]
fn times_read_in_milliseconds() {
    assert_eq!(ms(0.0042), "4.2 ms");
    assert_eq!(ms_or_dash(Some(0.0167)), "16.7 ms");
    assert_eq!(ms_or_dash(None), "-");
}

#[test]
fn build_facts_are_constants() {
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    assert_eq!(BUILD_PROFILE, profile);
    assert_eq!(OS, std::env::consts::OS);
    assert_eq!(ARCH, std::env::consts::ARCH);
}

#[test]
fn the_window_starts_closed() {
    assert_eq!(DebugState::default(), DebugState { open: false });
}

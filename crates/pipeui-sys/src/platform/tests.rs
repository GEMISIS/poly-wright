#![forbid(unsafe_code)]

use std::time::Instant;

use super::*;
use crate::tests::{gpu, sink};

#[test]
fn the_launched_pid_is_waited_for_and_a_restart_replaces_it() {
    let app = Arc::new(Launched::default());
    assert_eq!(app.wait(Duration::ZERO), None);
    let later = Arc::clone(&app);
    let noting = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        later.started(41);
    });
    let started = Instant::now();
    assert_eq!(app.wait(LAUNCH_WAIT), Some(41));
    assert!(started.elapsed() < LAUNCH_WAIT);
    noting.join().unwrap();
    app.started(42);
    assert_eq!(app.wait(Duration::ZERO), Some(42));
}

#[cfg(target_os = "macos")]
#[test]
fn on_macos_the_launched_app_and_its_descendants_are_answered() {
    use crate::iosurface::PidCheck;

    let app = Launched::default();
    app.started(std::process::id());
    assert!(app.allowed(i32::try_from(std::process::id()).unwrap()));
    assert!(!app.allowed(1));
}

#[test]
fn this_platforms_backend_is_built_for_its_device() {
    let (sink, _shown) = sink();
    let built = platform_backend(Settings::default(), gpu(), sink, Arc::default()).unwrap();
    let profile = built.as_ref().map(|backend| backend.profile().to_owned());
    #[cfg(target_os = "macos")]
    assert_eq!(profile.as_deref(), Some("iosurface"));
    #[cfg(target_os = "linux")]
    assert_eq!(profile.as_deref(), Some("dmabuf"));
    #[cfg(windows)]
    assert_eq!(profile, None);
}

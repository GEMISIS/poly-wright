use super::*;

use crate::tests::{ECHO_RUN, OK_INIT, component};

#[test]
fn a_cache_needs_an_absolute_directory() {
    assert!(cache(Path::new("relative/cache")).is_none());
    let dir = tempfile::tempdir().unwrap();
    assert!(cache(dir.path()).is_some());
}

#[test]
fn the_same_bytes_compile_once() {
    let dir = tempfile::tempdir().unwrap();
    let shared = Shared::new(2, Some(dir.path())).unwrap();
    let text = component(1, &format!("{OK_INIT}\n{ECHO_RUN}"));
    shared.prepare(text.as_bytes()).unwrap();
    assert_eq!(shared.lock().len(), 1);
    shared.prepare(text.as_bytes()).unwrap();
    assert_eq!(shared.lock().len(), 1);
}

#[test]
fn the_ticker_stops_once_the_engine_is_gone() {
    tick(Weak::new()).join().unwrap();
}

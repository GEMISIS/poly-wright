//! `logging::install` against the real process-global subscriber.
//!
//! Installing is once-per-process, so it is tested in this separate test
//! binary, in a single test that runs the whole sequence in order: a bad
//! filter installs nothing, the first good install succeeds, and a second one
//! fails because a subscriber is already set.

use polywright::logging::{self, DEFAULT_FILTER, LogSource, LogSpec};

#[test]
fn install_succeeds_once_per_process() {
    let invalid = LogSpec {
        filter: "polywright=loud".to_string(),
        source: LogSource::Flag,
    };
    assert!(
        logging::install(&invalid).is_err(),
        "a bad filter installs nothing"
    );

    let spec = logging::resolve(None, None).unwrap();
    assert_eq!(spec.filter, DEFAULT_FILTER);
    logging::install(&spec).unwrap();
    tracing::info!("the subscriber is live");

    let again = logging::install(&spec).unwrap_err();
    assert!(!again.to_string().is_empty());
}

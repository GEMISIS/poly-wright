//! `logging::install` against the real process-global subscriber.
//!
//! Installing is once-per-process, so it is tested in this separate test
//! binary, in a single test that runs the whole sequence in order: flushing
//! before any install does nothing, a bad filter, a log file that cannot be
//! opened or a log thread that cannot start installs nothing, the first good
//! install succeeds and can be flushed, and a second one fails because a
//! subscriber is already set.

use std::io;
use std::time::Instant;

use polywright::logging::{self, DEFAULT_FILTER, FLUSH_TIMEOUT, LogSource, LogSpec, LogTarget};

fn refuse(_job: Box<dyn FnOnce() + Send>) -> io::Result<()> {
    Err(io::Error::other("no threads left"))
}

/// Run `f` and check it finished well before [`FLUSH_TIMEOUT`]: nothing in
/// this test leaves stderr stuck.
fn promptly(f: &dyn Fn()) {
    let started = Instant::now();
    f();
    assert!(started.elapsed() < FLUSH_TIMEOUT, "{:?}", started.elapsed());
}

#[test]
fn install_succeeds_once_per_process() {
    promptly(&logging::flush);

    let invalid = LogSpec {
        filter: "polywright=loud".to_string(),
        source: LogSource::Flag,
    };
    assert!(
        logging::install(&invalid).is_err(),
        "a bad filter installs nothing"
    );
    assert!(logging::install_for(&invalid, &LogTarget::Stderr).is_err());
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("logs").join("polywright.log");
    assert!(
        logging::install_for(&invalid, &LogTarget::File(file.clone())).is_err(),
        "the file opens, but a bad filter still installs nothing"
    );
    assert!(file.is_file(), "the file and its folder were made");
    let blocked = temp
        .path()
        .join("logs")
        .join("polywright.log")
        .join("x.log");
    let refused = logging::install_file(&invalid, &blocked).unwrap_err();
    assert!(
        format!("{refused:#}").starts_with("could not open the log file "),
        "{refused:#}"
    );

    let spec = logging::resolve(None, None).unwrap();
    assert_eq!(spec.filter, DEFAULT_FILTER);
    let refused = logging::install_to(&spec, Box::new(io::sink()), false, &refuse).unwrap_err();
    assert_eq!(
        format!("{refused:#}"),
        "could not start the log thread: no threads left"
    );

    logging::install(&spec).unwrap();
    tracing::info!("the subscriber is live");
    promptly(&logging::flush);
    promptly(&|| drop(logging::FlushOnDrop));

    let again = logging::install(&spec).unwrap_err();
    assert!(!again.to_string().is_empty());
}

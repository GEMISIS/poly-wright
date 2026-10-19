//! Tests for asking `lev rage` for its bundles.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::*;
use crate::mock_tests::{FakeHost, FakeSpawner, error, failed, fast, ok};

fn parts(spawner: &Arc<FakeSpawner>) -> LeviathParts {
    LeviathParts {
        host: Arc::new(FakeHost::plain()),
        spawner: Arc::clone(spawner) as Arc<dyn crate::spawn::Spawner>,
        timings: fast(),
    }
}

const SETUP: &str = "rage --non-interactive --about setup -o /tmp/setup.zip";
const RUN: &str = "rage --non-interactive --run run_7 --no-blobs -o /tmp/run.zip";

#[test]
fn the_setup_bundle_is_written_where_asked() {
    let spawner = Arc::new(FakeSpawner::default());
    spawner.on(SETUP, ok("/tmp/setup.zip\n"));
    let out = PathBuf::from("/tmp/setup.zip");
    assert_eq!(rage_now(&parts(&spawner), &Rage::Setup, &out), Ok(()));
    assert_eq!(spawner.args(), [SETUP]);
    let call = spawner.calls.lock().unwrap()[0].clone();
    assert!(
        call.env
            .iter()
            .any(|(name, value)| name == "NO_COLOR" && value == "1"),
        "{call:?}"
    );
}

#[tokio::test]
async fn a_run_bundle_leaves_its_media_out() {
    let spawner = Arc::new(FakeSpawner::default());
    spawner.on(RUN, ok(""));
    let which = Rage::Run("run_7".to_string());
    let out = Path::new("/tmp/run.zip");
    let lev = Path::new("/opt/lev");
    assert_eq!(rage(Some(lev), &parts(&spawner), &which, out).await, Ok(()));
    assert_eq!(spawner.args(), [RUN]);
}

#[tokio::test]
async fn a_failure_says_what_lev_printed() {
    let spawner = Arc::new(FakeSpawner::default());
    spawner.on(RUN, failed("", "error: no run starts with run_7\n"));
    let which = Rage::Run("run_7".to_string());
    let lev = Path::new("/opt/lev");
    let got = rage(
        Some(lev),
        &parts(&spawner),
        &which,
        Path::new("/tmp/run.zip"),
    )
    .await;
    assert_eq!(
        got,
        Err(
            "the task runner could not pack its diagnostics: error: no run starts with run_7"
                .to_string()
        )
    );
}

#[tokio::test]
async fn a_missing_lev_is_said_plainly() {
    let spawner = Arc::new(FakeSpawner::default());
    spawner.on(SETUP, error(ErrorKind::NotFound));
    let lev = Path::new("/opt/lev");
    let got = rage(
        Some(lev),
        &parts(&spawner),
        &Rage::Setup,
        Path::new("/tmp/setup.zip"),
    )
    .await;
    let message = got.unwrap_err();
    assert!(
        message.starts_with("the task runner could not be started: "),
        "{message}"
    );
}

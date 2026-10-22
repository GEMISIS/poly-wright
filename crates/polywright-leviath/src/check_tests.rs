//! Tests for checking Leviath without a project.

use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::Arc;

use super::*;
use crate::mock_tests::{FakeHost, FakeSpawner, error, fast};
use crate::preflight::INSTALL_HINT;

fn parts(spawner: &Arc<FakeSpawner>) -> LeviathParts {
    LeviathParts {
        host: Arc::new(FakeHost::plain()),
        spawner: Arc::clone(spawner) as Arc<dyn crate::spawn::Spawner>,
        timings: fast(),
    }
}

#[test]
fn a_healthy_leviath_is_ready_and_nothing_is_started() {
    let spawner = Arc::new(FakeSpawner::default());
    spawner.healthy();
    assert_eq!(
        check_now(&parts(&spawner)),
        BackendStatus::Ready {
            version: "lev 0.6.4".to_string()
        }
    );
    assert_eq!(
        spawner.args(),
        [
            "--version",
            "serve --help",
            "daemon status --json",
            "doctor --offline --json"
        ]
    );
}

#[tokio::test]
async fn a_missing_lev_is_not_installed() {
    let spawner = Arc::new(FakeSpawner::default());
    spawner.on("--version", error(ErrorKind::NotFound));
    let status = check(Some(&PathBuf::from("/opt/lev")), &parts(&spawner)).await;
    assert_eq!(
        status,
        BackendStatus::NotInstalled {
            hint: INSTALL_HINT.to_string()
        }
    );
    assert_eq!(spawner.args(), ["--version"]);
}

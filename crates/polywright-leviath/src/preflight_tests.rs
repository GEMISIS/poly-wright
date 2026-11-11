//! Tests for preflight.

use std::io::ErrorKind;
use std::path::PathBuf;

use super::*;
use crate::mock_tests::{
    DOCTOR_OK, FakeHost, FakeSpawner, SERVE_HELP, STATUS, daemon_status as status_json, error,
    failed, ok,
};

const T: Duration = Duration::from_secs(1);

fn lev() -> PathBuf {
    PathBuf::from("/opt/lev")
}

/// What `lev doctor --offline --json` prints with no provider configured
/// against an empty `LEVIATH_HOME`, in the words of the pinned Leviath's
/// doctor, which reports `provider_order` now that `default_provider` is gone.
const DOCTOR_NO_PROVIDER: &str = r#"{
  "checks": [
    {"detail": "provider_order=(empty); registered: meshy (script providers resolve by name)", "name": "config", "status": "ok"},
    {"detail": "BRAVE_API_KEY is not granted", "name": "search", "status": "warn"},
    {"detail": "no configured provider to run on: no provider is set up, `[providers] provider_order` is empty (registered: meshy). Run `lev setup` to add a provider, or list a configured one with `lev providers order <name>`.", "name": "resolve", "status": "fail"}
  ],
  "passed": false
}"#;

#[tokio::test]
async fn a_healthy_machine_passes_preflight() {
    let host = FakeHost::plain();
    let spawner = FakeSpawner::default();
    spawner.healthy();
    let found = run(&lev(), &host, &spawner, T).await.expect("ready");
    assert_eq!(
        found,
        Preflight {
            version: "lev 0.6.4".into(),
            daemon_running: true,
        }
    );
    let calls = spawner.calls.lock().expect("calls").clone();
    assert_eq!(calls.len(), 4);
    for call in &calls {
        assert_eq!(call.program, "/opt/lev");
        assert_eq!(call.cwd, Some(PathBuf::from("/home/u")));
        assert_eq!(
            call.env,
            vec![
                ("LEVIATH_SKIP_DOTENV".into(), "1".into()),
                ("NO_COLOR".into(), "1".into())
            ]
        );
    }
}

#[tokio::test]
async fn a_missing_lev_is_not_installed() {
    let spawner = FakeSpawner::default();
    spawner.on("--version", error(ErrorKind::NotFound));
    let status = run(&lev(), &FakeHost::plain(), &spawner, T).await;
    assert_eq!(
        status,
        Err(BackendStatus::NotInstalled {
            hint: INSTALL_HINT.to_string()
        })
    );
    assert!(INSTALL_HINT.contains("https://leviath.dev/install.sh"));
    assert!(INSTALL_HINT.contains("https://leviath.dev"));
}

#[tokio::test]
async fn a_lev_that_will_not_run_needs_attention() {
    let spawner = FakeSpawner::default();
    spawner.on("--version", error(ErrorKind::PermissionDenied));
    let status = run(&lev(), &FakeHost::plain(), &spawner, T).await;
    assert!(
        format!("{status:?}").contains("could not run `lev`"),
        "{status:?}"
    );
}

#[tokio::test]
async fn an_unrecognised_version_needs_attention() {
    for output in [ok("leviath\n"), failed("lev 0.6.4\n", "broken")] {
        let spawner = FakeSpawner::default();
        spawner.on("--version", output);
        let status = run(&lev(), &FakeHost::plain(), &spawner, T).await;
        assert!(
            format!("{status:?}").contains("does not recognise"),
            "{status:?}"
        );
    }
}

#[test]
fn versions_parse_from_the_first_line() {
    assert_eq!(parse_version("lev 0.6.4\n"), Some("lev 0.6.4".into()));
    assert_eq!(
        parse_version("lev 0.7.0-beta.1 (abc)\n"),
        Some("lev 0.7.0-beta.1".into())
    );
    assert_eq!(parse_version(""), None);
    assert_eq!(parse_version("leviath 0.6.4"), None);
    assert_eq!(parse_version("lev "), None);
    assert_eq!(parse_version("lev 0.6"), None);
    assert_eq!(parse_version("lev 0..4"), None);
    assert_eq!(parse_version("lev 0.6.x"), None);
}

#[tokio::test]
async fn a_lev_whose_server_lacks_a_flag_is_too_old() {
    let spawner = FakeSpawner::default();
    spawner
        .on("--version", ok("lev 0.6.4"))
        .on("serve --help", ok("Usage: lev serve\n  --json\n"));
    let status = run(&lev(), &FakeHost::plain(), &spawner, T).await;
    assert_eq!(
        status,
        Err(BackendStatus::NeedsAttention {
            problem: format!("{OUTDATED} (its `lev serve` takes no --exit-on-stdin-eof, --daemon)"),
            remedy: UPDATE_REMEDY.to_string(),
        })
    );
    assert!(UPDATE_REMEDY.contains("cargo install --path crates/leviath-cli --locked"));
    // Nothing after it ran.
    assert_eq!(spawner.args(), vec!["--version", "serve --help"]);
    // A help that fails says nothing it takes.
    let spawner = FakeSpawner::default();
    spawner
        .on("--version", ok("lev 0.6.4"))
        .on("serve --help", failed(SERVE_HELP, "boom"));
    let status = run(&lev(), &FakeHost::plain(), &spawner, T).await;
    assert!(format!("{status:?}").contains(OUTDATED), "{status:?}");
    let spawner = FakeSpawner::default();
    spawner
        .on("--version", ok("lev 0.6.4"))
        .on("serve --help", error(ErrorKind::PermissionDenied));
    let status = run(&lev(), &FakeHost::plain(), &spawner, T).await;
    assert!(
        format!("{status:?}").contains("could not run"),
        "{status:?}"
    );
}

#[tokio::test]
async fn a_daemon_of_another_build_is_never_replaced() {
    for standing in ["older", "newer"] {
        let spawner = FakeSpawner::default();
        spawner
            .capable()
            .on(STATUS, ok(&status_json(true, Some(standing))));
        let status = run(&lev(), &FakeHost::plain(), &spawner, T).await;
        assert_eq!(
            status,
            Err(BackendStatus::NeedsAttention {
                problem: format!(
                    "The Leviath daemon is another build: 0.6.4 (8729), {standing} than this \
                     lev (93ed)"
                ),
                remedy: BUILD_REMEDY.to_string(),
            }),
        );
        // Nothing after the status check ran: no doctor, no serve.
        assert_eq!(spawner.args(), vec!["--version", "serve --help", STATUS]);
    }
    // A daemon that did not say which build it is still another one.
    let spawner = FakeSpawner::default();
    spawner.capable().on(
        STATUS,
        ok(r#"{"running":true,"standing":"older","cli":{"build":"93ed"}}"#),
    );
    let status = run(&lev(), &FakeHost::plain(), &spawner, T).await;
    assert!(
        format!("{status:?}").contains("unknown version (unknown build), older"),
        "{status:?}"
    );
}

#[tokio::test]
async fn the_same_build_or_an_unordered_one_runs_as_it_is() {
    for standing in ["same", "unordered"] {
        let spawner = FakeSpawner::default();
        spawner
            .capable()
            .on(STATUS, ok(&status_json(true, Some(standing))))
            .on("doctor --offline --json", ok(DOCTOR_OK));
        let found = run(&lev(), &FakeHost::plain(), &spawner, T).await;
        assert_eq!(found.map(|found| found.daemon_running), Ok(true));
    }
}

#[tokio::test]
async fn a_failing_daemon_status_needs_attention() {
    for output in [
        failed("", "cannot resolve a home directory"),
        ok("cannot resolve a home directory"),
    ] {
        let spawner = FakeSpawner::default();
        spawner.capable().on(STATUS, output);
        let status = run(&lev(), &FakeHost::plain(), &spawner, T).await;
        assert!(
            format!("{status:?}").contains("cannot resolve a home"),
            "{status:?}"
        );
    }
    let spawner = FakeSpawner::default();
    spawner.capable().on(STATUS, error(ErrorKind::TimedOut));
    let status = run(&lev(), &FakeHost::plain(), &spawner, T).await;
    assert!(
        format!("{status:?}").contains("could not run"),
        "{status:?}"
    );
}

#[tokio::test]
async fn a_stopped_daemon_is_reported_for_starting() {
    let spawner = FakeSpawner::default();
    spawner
        .capable()
        .on(STATUS, ok(&status_json(false, None)))
        .on("doctor --offline --json", ok(DOCTOR_OK));
    let found = run(&lev(), &FakeHost::plain(), &spawner, T)
        .await
        .expect("ok");
    assert!(!found.daemon_running);
}

#[tokio::test]
async fn doctor_failures_are_summarised() {
    let spawner = FakeSpawner::default();
    spawner
        .capable()
        .on(STATUS, ok(&status_json(true, Some("same"))))
        .on(
            "doctor --offline --json",
            failed(DOCTOR_NO_PROVIDER, "Error: doctor failed at: resolve"),
        );
    let status = run(&lev(), &FakeHost::plain(), &spawner, T).await;
    // Only a provider is missing: Leviath can still serve, so it gets one.
    assert_eq!(
        status,
        Err(BackendStatus::NeedsProvider {
            problem: "Leviath is not ready: resolve: no configured provider to run on: no \
                      provider is set up, `[providers] provider_order` is empty (registered: \
                      meshy). Run `lev setup` to add a provider, or list a configured one \
                      with `lev providers order <name>`."
                .into(),
            remedy: "Run `lev setup` to configure a model provider, then check again.".into(),
        })
    );
    let spawner = FakeSpawner::default();
    spawner
        .capable()
        .on(STATUS, ok(&status_json(true, Some("same"))))
        .on("doctor --offline --json", error(ErrorKind::TimedOut));
    assert!(run(&lev(), &FakeHost::plain(), &spawner, T).await.is_err());
}

#[test]
fn doctor_verdicts() {
    let output = |stdout: &str, success: bool| ProcessOutput {
        success,
        stdout: stdout.into(),
        stderr: "boom".into(),
    };
    assert_eq!(doctor_verdict(&output(DOCTOR_OK, true)), Ok(()));
    // Not the report: only the exit status counts.
    assert_eq!(doctor_verdict(&output("garbage", true)), Ok(()));
    assert!(format!("{:?}", doctor_verdict(&output("garbage", false))).contains("garbage / boom"));
    // Failed without a failing check.
    let odd = r#"{"checks":[{"name":"config","status":"ok"}],"passed":false}"#;
    assert!(format!("{:?}", doctor_verdict(&output(odd, false))).contains("did not pass"));
    // A config failure and an unknown one.
    let config = r#"{"checks":[{"name":"config","status":"fail","detail":"bad toml"},{"name":"x","status":"fail","detail":"y"}],"passed":false}"#;
    assert_eq!(
        doctor_verdict(&output(config, false)),
        Err(BackendStatus::NeedsAttention {
            problem: "Leviath is not ready: config: bad toml; x: y".into(),
            remedy: doctor_remedy("config").into(),
        })
    );
    assert!(doctor_remedy("daemon").contains("lev doctor --offline"));
    // A missing provider beside another failure still needs attention.
    let both = r#"{"checks":[{"name":"resolve","status":"fail","detail":"none"},{"name":"config","status":"fail","detail":"bad"}],"passed":false}"#;
    assert!(matches!(
        doctor_verdict(&output(both, false)),
        Err(BackendStatus::NeedsAttention { .. })
    ));
}

#[tokio::test]
async fn the_daemon_starts_through_lev() {
    let spawner = FakeSpawner::default();
    spawner.on("daemon start", ok("daemon started\n"));
    assert_eq!(
        start_daemon(&lev(), &FakeHost::plain(), &spawner, T).await,
        Ok(())
    );
    let calls = spawner.calls.lock().expect("calls").clone();
    assert!(calls[0].env_remove.is_empty());
    assert_eq!(calls[0].cwd, Some(PathBuf::from("/home/u")));
    let spawner = FakeSpawner::default();
    spawner.on("daemon start", failed("", "socket path too long"));
    let status = start_daemon(&lev(), &FakeHost::plain(), &spawner, T).await;
    assert!(
        format!("{status:?}").contains("socket path too long"),
        "{status:?}"
    );
    let spawner = FakeSpawner::default();
    spawner.on("daemon start", error(ErrorKind::NotFound));
    let status = start_daemon(&lev(), &FakeHost::plain(), &spawner, T).await;
    assert!(
        format!("{status:?}").starts_with("Err(NotInstalled"),
        "{status:?}"
    );
}

#[test]
fn statuses_describe_themselves() {
    assert_eq!(
        describe(&attention("It broke".into(), "Fix it.")),
        "It broke. Fix it."
    );
    assert_eq!(
        describe(&BackendStatus::NotInstalled {
            hint: "Get it.".into()
        }),
        "Leviath is not installed. Get it."
    );
    assert_eq!(describe(&BackendStatus::Unknown), "Leviath is not ready");
}

#[test]
fn tails_keep_the_last_lines() {
    assert_eq!(tail(""), "(it printed nothing)");
    assert_eq!(tail("a\n\n b \n"), "a / b");
    assert_eq!(tail("1\n2\n3\n4\n5\n6\n7"), "3 / 4 / 5 / 6 / 7");
}

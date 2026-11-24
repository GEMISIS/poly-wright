//! An opt-in check against the real `lev`, in an isolated Leviath home.
//!
//! Ignored by default. It starts a daemon and a `lev serve`, so it refuses to
//! run unless `LEVIATH_HOME` names a throwaway directory (`/tmp/pwl.*`):
//! with the user's own home it would replace their daemon. Run it as
//!
//! ```text
//! export LEVIATH_HOME=$(mktemp -d /tmp/pwl.XXXX)   # short: the socket path is capped
//! PWL_LEV=$(command -v lev) cargo test -p polywright-leviath live -- --ignored --nocapture
//! LEVIATH_HOME=$LEVIATH_HOME lev daemon stop       # afterwards, always
//! ```
//!
//! An isolated home has no provider, so `lev doctor --offline` fails there
//! and the full preflight would stop. The test runs each step itself instead,
//! and never configures a key (a dummy key makes `lev` call the provider).
//! It also refuses to run with any `*_API_KEY` in its environment, which
//! `lev serve` would inherit and use: prefix the command with `env -u NAME`
//! for each one it names.
//!
//! With `PWL_HOLD=1` it holds the sidecar up once the catalog is read, so
//! killing the test (`kill -9`) shows `lev serve` stop on its own when its
//! stdin closes.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use polywright_core::{Secret, TaskId};
use serde_json::{Value, json};

use super::*;
use crate::catalog_ops::VALIDATE as VALIDATE_SPAWN;
use crate::host::SystemHost;
use crate::inputs::spawn_request;
use crate::ops::RUN;
use crate::spawn::ProcessSpawner;

/// The isolated home, or a refusal.
fn isolated_home() -> PathBuf {
    let home = std::env::var_os("LEVIATH_HOME").map(PathBuf::from);
    let home = home.expect("set LEVIATH_HOME to a throwaway directory (mktemp -d /tmp/pwl.XXXX)");
    let name = home.to_string_lossy().into_owned();
    assert!(
        name.starts_with("/tmp/pwl.") || name.starts_with("/private/tmp/pwl."),
        "refusing to touch a Leviath home that is not a throwaway /tmp/pwl.* directory: {name}"
    );
    // `lev serve` inherits this environment, and a provider reads its key
    // from it: a real key here would be used (the catalog reads Meshy's with
    // one). Run the test with `env -u NAME` for each of these.
    let keys: Vec<String> = std::env::vars_os()
        .filter_map(|(name, _)| name.into_string().ok())
        .filter(|name| name.ends_with("_API_KEY"))
        .collect();
    assert!(
        keys.is_empty(),
        "refusing to run with provider keys in the environment: unset {keys:?}"
    );
    home
}

#[tokio::test]
#[ignore = "runs the real lev against an isolated LEVIATH_HOME; see the module docs"]
async fn live_sidecar_probe_validate_and_subscribe() {
    let home = isolated_home();
    let lev = PathBuf::from(std::env::var_os("PWL_LEV").expect("set PWL_LEV to the lev to test"));
    let host: Arc<dyn Host> = Arc::new(SystemHost);
    let spawner: Arc<dyn Spawner> = Arc::new(ProcessSpawner::default());
    let t = Duration::from_secs(60);

    // Preflight, step by step.
    let version = preflight::parse_version(
        &spawner
            .output(&lev_command(&lev, host.as_ref(), &["--version"]), t)
            .await
            .expect("lev --version")
            .stdout,
    );
    println!("version: {version:?}");
    assert!(version.is_some());
    let checks = preflight::serve_checks(&lev, host.as_ref(), spawner.as_ref(), t)
        .await
        .expect("this lev is new enough, and its daemon is its own build");
    println!("serve checks: {checks:?}");
    let doctor = preflight::run(&lev, host.as_ref(), spawner.as_ref(), t).await;
    println!("preflight: {doctor:?}");
    if !checks.daemon_running {
        preflight::start_daemon(
            &lev,
            host.as_ref(),
            spawner.as_ref(),
            Duration::from_secs(120),
        )
        .await
        .expect("the isolated daemon starts");
    }

    // The sidecar, exactly as a window starts it.
    let ctx = Ctx {
        workdir_root: std::env::temp_dir(),
        lev: Some(lev.clone()),
        window: "live".into(),
        host: Arc::clone(&host),
        spawner: Arc::clone(&spawner),
        timings: crate::Timings::default(),
    };
    let token = crate::host::new_token(host.as_ref()).expect("token");
    let spec = serve_spec(&lev, &ctx, &token);
    println!("serve: {}", spec.display());
    let spawned = spawner.spawn(&spec).expect("lev serve starts");
    let tail = Tail::default();
    tokio::spawn(drain_stderr(spawned.stderr, tail.clone()));
    let ready = tokio::time::timeout(Duration::from_secs(120), ready(spawned.stdout)).await;
    let (url, rest) = ready
        .expect("ready in time")
        .unwrap_or_else(|why| panic!("serve exited: {why} {}", tail.text()));
    tokio::spawn(drain_stdout(rest));
    println!("listening on {url}");
    let endpoint = Endpoint {
        url,
        token: Secret::new(token),
        subscriptions: false,
    };
    let client = Client::new(endpoint.clone());
    let timings = crate::Timings {
        request: t,
        ..crate::Timings::default()
    };
    let probed = check(&client, &timings).await;
    println!("probe: {probed:?}");
    assert_eq!(probed.map(|probed| probed.subscriptions), Ok(true));

    // validateSpawn with package D's coder graph and every input.
    let graph: Value =
        serde_json::from_str(include_str!("../tests/fixtures/coder-graph.json")).expect("graph");
    let task = TaskId("task_live".into());
    let request = polywright_backend::TaskRequest {
        inputs: Vec::new(),
        task: task.clone(),
        specialist: "coder".into(),
        title: "Add a clear-done button".into(),
        instructions: "Add a button that removes finished todos.".into(),
        constraints: vec!["No new dependencies".into()],
        acceptance: vec!["The button removes done items".into()],
        workdir: std::env::temp_dir(),
        graph,
        context: vec![
            ("project".into(), "name = \"todo\"".into()),
            ("request".into(), "Please add it".into()),
        ],
        metadata: Default::default(),
        unattended: true,
        run_without_asking: false,
        allow: Vec::new(),
        attachments: Vec::new(),
        blueprint: None,
    };
    let variables = json!({ "request": spawn_request(&request, "live", &polywright_core::ids::new_id(&request.task.0)).unwrap() });
    // An unattended task may write files and nothing more: no `unattended`.
    assert_eq!(
        variables["request"]["launch"],
        json!({ "allow": ["write_file", "edit_file"] })
    );
    let answer = client
        .request(VALIDATE_SPAWN, variables, t)
        .await
        .expect("validateSpawn answers");
    println!("validateSpawn: {answer:#}");
    let verdict = &answer["validateSpawn"];
    let typename = verdict["__typename"].as_str().unwrap_or_default();
    assert!(
        typename == "SpawnSummaryOutput" || typename == "SpawnRejectedOutput",
        "{verdict}"
    );
    // Whatever this home cannot serve (it has no provider), the request's own
    // shape is accepted: no unknown key, and no input or launch setting
    // refused.
    for issue in verdict["issues"].as_array().into_iter().flatten() {
        assert_ne!(issue["code"], "UNKNOWN", "{issue}");
        let path = issue["path"].as_str().unwrap_or_default();
        assert!(!path.starts_with("inputs"), "{issue}");
        assert!(!path.starts_with("launch"), "{issue}");
    }

    // The reads PolyWright makes, against the live schema.
    let run = client
        .request(RUN, json!({ "id": "run_does_not_exist" }), t)
        .await;
    println!("run: {run:?}");

    // The capability reads, against the live schema. This home has no key,
    // so whatever `models` lists, every provider this build knows is in
    // `providers`, configured or not.
    let models = crate::catalog::models(&client, t).await;
    println!("models: {models:?}");
    assert!(models.is_ok());
    let priced = models
        .iter()
        .flatten()
        .filter(|m| m.pricing.is_some())
        .count();
    let per_unit = models
        .iter()
        .flatten()
        .filter(|m| m.pricing.as_ref().is_some_and(|p| p.unit.is_some()))
        .count();
    println!("models priced: {priced}, by the unit: {per_unit}");

    // With PWL_HOLD set, hold the sidecar up here: killing the test then
    // shows `lev serve` stopping on its own once its stdin closes.
    if std::env::var_os("PWL_HOLD").is_some() {
        println!("holding the sidecar");
        tokio::time::sleep(Duration::from_secs(600)).await;
    }
    let (providers, order) = crate::catalog::providers(&client, t)
        .await
        .expect("providers");
    println!("providers: {providers:?}\norder: {order:?}");
    assert!(providers.iter().any(|p| p.id == "openai" && !p.configured));
    let coder: Value =
        serde_json::from_str(include_str!("../tests/fixtures/coder-graph.json")).expect("graph");
    let workdir = std::env::temp_dir().to_string_lossy().into_owned();
    let issues = crate::catalog::validate(&client, coder, &workdir, t)
        .await
        .expect("validateSpawn answers");
    println!("coder graph issues: {issues:?}");
    let plan = crate::catalog::plan_web_tools(&client, t).await;
    println!("web tools plan: {:?}", plan.as_ref().map(|p| p.len()));
    assert!(plan.is_ok(), "{plan:?}");

    // The subscription opens with the task filter.
    let endpoint = Endpoint {
        subscriptions: true,
        ..endpoint
    };
    let opened = crate::watch::open(&endpoint, &task, None, None, Duration::from_secs(10)).await;
    println!("subscription: {:?}", opened.as_ref().map(drop));
    assert!(opened.is_ok());

    // Following a run, as `Backend::follow` does after a restart: over the
    // subscription, reading the run first. This home has no runs (it has no
    // provider to run one), so the run is one Leviath does not have, and the
    // task ends at once.
    let sidecar = Sidecar::new(ctx);
    sidecar.phase.send_replace(Phase::Up(Arc::new(Live {
        client: Client::new(endpoint.clone()),
        version: version.clone().unwrap_or_default(),
        blueprints: true,
    })));
    let (sink, events) = crate::mock_tests::sink();
    let watcher = crate::watch::Watcher::new(
        Arc::clone(&sidecar),
        sink,
        task.clone(),
        "run_does_not_exist".into(),
    );
    tokio::time::timeout(Duration::from_secs(30), watcher.run(opened.ok()))
        .await
        .expect("the follow ends");
    let followed = crate::mock_tests::recorded(&events);
    println!("follow: {followed:?}");
    assert_eq!(
        followed,
        vec![crate::events::Tracker::new(task.clone(), "run_does_not_exist".into()).vanished()]
    );

    spawned.child.kill();
    let exit = spawned.child.wait().await;
    println!("serve stopped: {exit}");
    let stopped = spawner
        .output(&lev_command(&lev, host.as_ref(), &["daemon", "stop"]), t)
        .await
        .expect("daemon stop");
    println!(
        "daemon stop ({}): {}",
        home.display(),
        stopped.stdout.trim()
    );
}

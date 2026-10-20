use std::ffi::OsStr;

use super::*;
use crate::Timings;
use crate::mock_tests::{FakeHost, FakeSpawner, SpawnScript, ok, process};

fn isolation() -> Isolation {
    Isolation {
        home: PathBuf::from("/sandbox/leviath"),
        remove: vec!["META_AI_API_KEY".into(), "LEVIATH_API_TOKEN".into()],
        sidecars: PathBuf::from("/sandbox/sidecars"),
    }
}

fn host() -> FakeHost {
    let mut host = FakeHost::plain();
    host.vars.insert("LEVIATH_HOME".into(), "/real/home".into());
    host.vars.insert("PATH".into(), "/bin".into());
    host.files.insert(PathBuf::from("/f"), "text".into());
    host.links.insert(PathBuf::from("/l"), PathBuf::from("/t"));
    host.existing.push(PathBuf::from("/f"));
    host.pid = 42;
    host
}

fn parts(spawner: Arc<FakeSpawner>, isolation: Option<Isolation>) -> LeviathParts {
    LeviathParts {
        host: Arc::new(host()),
        spawner,
        timings: Timings::default(),
    }
    .isolated(isolation)
}

#[test]
fn the_host_reports_the_sandbox_s_leviath_home_and_passes_the_rest_on() {
    let parts = parts(Arc::new(FakeSpawner::default()), Some(isolation()));
    let host = parts.host.as_ref();
    assert_eq!(host.var("LEVIATH_HOME"), Some("/sandbox/leviath".into()));
    assert_eq!(
        crate::host::data_dir(host),
        Some(PathBuf::from("/sandbox/leviath/.leviath"))
    );
    assert_eq!(host.var("PATH"), Some("/bin".into()));
    assert_eq!(host.os(), "windows");
    assert_eq!(host.home_dir(), Some(PathBuf::from("/home/u")));
    assert_eq!(host.read_to_string(Path::new("/f")).unwrap(), "text");
    assert_eq!(
        host.read_link(Path::new("/l")).unwrap(),
        PathBuf::from("/t")
    );
    assert!(host.is_file(Path::new("/f")));
    let mut bytes = [9u8; 3];
    host.random(&mut bytes).unwrap();
    assert_eq!(bytes, [0, 1, 2]);
    assert_eq!(host.pid(), 42);
    assert!(host.make_dir(Path::new("/made")).is_ok());
    assert_eq!(
        crate::registry::dir(host),
        Some(PathBuf::from("/sandbox/sidecars"))
    );
}

#[tokio::test]
async fn every_command_runs_in_the_sandbox_s_leviath_home() {
    let spawner = Arc::new(FakeSpawner::default());
    spawner.on("daemon status", ok("daemon not running\n"));
    let parts = parts(Arc::clone(&spawner), Some(isolation()));
    let mut spec = ProcessSpec::new(OsStr::new("lev"), &["daemon", "status"]);
    spec.env = vec![("LEVIATH_HOME".into(), "/elsewhere".into())];
    spec.env_remove = vec!["OTHER".into()];
    let output = parts
        .spawner
        .output(&spec, Duration::from_secs(1))
        .await
        .unwrap();
    assert_eq!(output.stdout, "daemon not running\n");

    let (script, _handle) = process(&[], &[]);
    spawner.spawn_next(script);
    let mut serve = ProcessSpec::new(OsStr::new("lev"), &["serve"]);
    serve.env = vec![("LEVIATH_API_TOKEN".into(), "t".into())];
    assert!(parts.spawner.spawn(&serve).is_ok());

    let calls = spawner.calls.lock().unwrap().clone();
    assert_eq!(
        calls[0].env,
        vec![("LEVIATH_HOME".into(), "/sandbox/leviath".into())]
    );
    assert_eq!(
        calls[0].env_remove,
        vec![
            OsString::from("OTHER"),
            "META_AI_API_KEY".into(),
            "LEVIATH_API_TOKEN".into()
        ]
    );
    assert_eq!(
        calls[1].env,
        vec![
            ("LEVIATH_API_TOKEN".into(), "t".into()),
            ("LEVIATH_HOME".into(), "/sandbox/leviath".into())
        ]
    );
    assert_eq!(
        calls[1].env_remove,
        vec![OsString::from("META_AI_API_KEY")],
        "the sidecar keeps its own token"
    );
}

#[test]
fn a_failed_spawn_is_passed_on() {
    let spawner = Arc::new(FakeSpawner::default());
    spawner.spawn_next(SpawnScript::Fail(io::ErrorKind::NotFound));
    let parts = parts(Arc::clone(&spawner), Some(isolation()));
    let spec = ProcessSpec::new(OsStr::new("lev"), &["serve"]);
    assert_eq!(
        parts.spawner.spawn(&spec).map(drop).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
}

#[test]
fn the_real_installation_is_left_as_it_is() {
    let parts = parts(Arc::new(FakeSpawner::default()), None);
    assert_eq!(parts.host.var("LEVIATH_HOME"), Some("/real/home".into()));
    assert_eq!(parts.host.sidecars(), None);
}

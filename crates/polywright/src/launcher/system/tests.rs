use std::path::PathBuf;

use polywright_testkit::wait_until;

use super::*;

fn args(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

fn real() -> Profile {
    Profile::real(polywright_core::profile::BaseDirs::default())
}

#[test]
fn a_sandbox_s_windows_stay_in_the_sandbox() {
    let dirs = polywright_core::profile::BaseDirs {
        data: Some(PathBuf::from("/data")),
        ..Default::default()
    };
    let sandbox = Profile::sandbox(dirs).unwrap();
    assert_eq!(
        window_args(&WindowRequest::NewProject, &sandbox),
        args(&["--detached", "--sandbox", "--new-project"])
    );
}

#[test]
fn the_start_page_needs_no_arguments() {
    assert_eq!(
        window_args(&WindowRequest::Start, &real()),
        args(&["--detached"])
    );
}

#[test]
fn a_project_window_is_opened_with_the_open_command() {
    let request = WindowRequest::Project(PathBuf::from("/work/todo-web"));
    assert_eq!(
        window_args(&request, &real()),
        args(&["--detached", "open", "/work/todo-web"])
    );
}

#[test]
fn a_new_project_window_uses_the_new_project_flag() {
    assert_eq!(
        window_args(&WindowRequest::NewProject, &real()),
        args(&["--detached", "--new-project"])
    );
    assert_eq!(NEW_PROJECT_FLAG, "--new-project");
}

#[test]
fn finder_selects_the_folder() {
    let invocation = reveal_invocation("macos", Path::new("/Users/me/todo-web"));
    assert_eq!(invocation.program, "open");
    assert_eq!(invocation.args, args(&["-R", "/Users/me/todo-web"]));
}

#[test]
fn explorer_selects_the_folder_with_one_joined_argument() {
    let invocation = reveal_invocation("windows", Path::new("C:\\Users\\me\\todo-web"));
    assert_eq!(invocation.program, "explorer");
    assert_eq!(invocation.args, args(&["/select,C:\\Users\\me\\todo-web"]));
}

#[test]
fn linux_opens_the_parent_folder() {
    let invocation = reveal_invocation("linux", Path::new("/home/me/todo-web"));
    assert_eq!(invocation.program, "xdg-open");
    assert_eq!(invocation.args, args(&["/home/me"]));
}

#[test]
fn a_folder_with_no_parent_is_opened_itself() {
    let invocation = reveal_invocation("linux", Path::new("/"));
    assert_eq!(invocation.args, args(&["/"]));
}

#[test]
fn an_unknown_system_gets_the_linux_command() {
    let invocation = reveal_invocation("freebsd", Path::new("/home/me/todo-web"));
    assert_eq!(invocation.program, "xdg-open");
    assert_eq!(invocation.args, args(&["/home/me"]));
}

#[test]
fn this_system_has_a_revealer() {
    let path = std::env::temp_dir();
    let invocation = reveal_invocation(std::env::consts::OS, &path);
    assert!(!invocation.program.is_empty());
    assert!(!invocation.args.is_empty());
}

#[test]
fn a_started_program_runs_and_its_exit_is_collected_by_the_next_start() {
    let spawner = SystemSpawner::default();
    spawner
        .spawn(OsStr::new("git"), &args(&["--version"]))
        .unwrap();
    wait_until("the first child to exit", &mut || {
        let mut running = spawner.running.lock().unwrap();
        running[0].try_wait().unwrap().is_some()
    });
    spawner
        .spawn(OsStr::new("git"), &args(&["--version"]))
        .unwrap();
    assert_eq!(
        spawner.running.lock().unwrap().len(),
        1,
        "the finished child was dropped when the next one started"
    );
}

#[test]
fn a_running_program_is_kept_until_it_exits() {
    let spawner = SystemSpawner::default();
    for _ in 0..2 {
        spawner
            .spawn(OsStr::new("git"), &args(&["--version"]))
            .unwrap();
    }
    let kept = spawner.running.lock().unwrap().len();
    assert!((1..=2).contains(&kept), "{kept}");
}

#[test]
fn a_program_that_cannot_start_is_an_error() {
    let spawner = SystemSpawner::default();
    let error = spawner
        .spawn(OsStr::new("polywright-no-such-program"), &[])
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
}

#[test]
fn a_poisoned_list_does_not_stop_new_programs() {
    let spawner = SystemSpawner::default();
    polywright_testkit::with_silenced_panics(|| {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = spawner.running.lock().unwrap();
            panic!("poison the lock");
        }));
    });
    spawner
        .spawn(OsStr::new("git"), &args(&["--version"]))
        .unwrap();
    assert_eq!(
        spawner
            .running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len(),
        1
    );
}

#[test]
fn a_file_opens_in_its_own_app_by_the_system_s_opener() {
    let file = Path::new("/work/todo-web/notes/plan.pdf");
    for (os, program) in [
        ("macos", "open"),
        ("windows", "explorer"),
        ("linux", "xdg-open"),
        ("freebsd", "xdg-open"),
    ] {
        let invocation = open_invocation(os, file);
        assert_eq!(invocation.program, program, "{os}");
        assert_eq!(invocation.args, args(&["/work/todo-web/notes/plan.pdf"]));
    }
}

#[test]
fn a_file_the_system_would_run_is_told_from_one_it_would_show() {
    for shown in [
        "a/plan.pdf",
        "data.CSV",
        "cover.png",
        "book.epub",
        "notes.txt",
    ] {
        assert!(!runs_when_opened(Path::new(shown)), "{shown}");
    }
    for run in [
        "Game.app",
        "setup.EXE",
        "run.command",
        "build.sh",
        "tool.jar",
        "page.webloc",
        "bin/tool",
        "Makefile",
        "",
    ] {
        assert!(runs_when_opened(Path::new(run)), "{run}");
    }
    // The list is kept sorted and in lowercase, so one is easy to find.
    assert!(RUNS.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(RUNS.iter().all(|ending| *ending == ending.to_lowercase()));
}

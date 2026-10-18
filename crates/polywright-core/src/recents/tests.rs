use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use super::*;
use polywright_testkit::{TempProject, tracing_guard, with_silenced_panics};

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + seconds)
}

fn entry(name: &str, seconds: u64) -> RecentEntry {
    RecentEntry {
        path: PathBuf::from("/work").join(name),
        name: name.to_string(),
        last_opened: DateTime::from(at(seconds)),
    }
}

fn names(entries: &[RecentEntry]) -> Vec<&str> {
    entries.iter().map(|e| e.name.as_str()).collect()
}

fn poison<T>(mutex: &Mutex<T>) {
    with_silenced_panics(|| {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let _guard = mutex.lock().unwrap();
            panic!("poison the lock");
        }));
    });
    assert!(mutex.is_poisoned());
}

#[test]
fn an_entry_records_the_project_and_the_time() {
    let temp = TempProject::named("todo-web");
    let project = Project::open(temp.path()).unwrap();
    let entry = RecentEntry::of(&project, at(5));
    assert_eq!(entry.path, project.root);
    assert_eq!(entry.name, "todo-web");
    assert_eq!(SystemTime::from(entry.last_opened), at(5));
}

#[test]
fn touching_puts_the_project_first_and_keeps_it_once() {
    let entries = vec![entry("a", 3), entry("b", 2), entry("c", 1)];
    let entries = touched(entries, entry("c", 9));
    assert_eq!(names(&entries), ["c", "a", "b"]);
    assert_eq!(entries[0].last_opened, DateTime::<Utc>::from(at(9)));
    let entries = touched(entries, entry("d", 10));
    assert_eq!(names(&entries), ["d", "c", "a", "b"]);
}

#[test]
fn touching_keeps_at_most_twenty() {
    let mut entries = Vec::new();
    for n in 0..MAX_RECENTS {
        entries = touched(entries, entry(&format!("p{n}"), n as u64));
    }
    assert_eq!(entries.len(), MAX_RECENTS);
    let entries = touched(entries, entry("newest", 100));
    assert_eq!(entries.len(), MAX_RECENTS);
    assert_eq!(entries[0].name, "newest");
    assert_eq!(
        entries.last().unwrap().name,
        "p1",
        "the oldest, p0, fell off"
    );
}

#[test]
fn normalizing_sorts_newest_first_and_keeps_the_newest_duplicate() {
    let entries = vec![
        entry("old", 1),
        entry("new", 5),
        RecentEntry {
            name: "old-again".to_string(),
            ..entry("old", 9)
        },
        entry("mid", 3),
    ];
    let entries = normalized(entries);
    assert_eq!(names(&entries), ["old-again", "new", "mid"]);
}

#[test]
fn normalizing_caps_the_list_and_keeps_equal_times_in_order() {
    let entries: Vec<_> = (0..30).map(|n| entry(&format!("p{n:02}"), 0)).collect();
    let entries = normalized(entries);
    assert_eq!(entries.len(), MAX_RECENTS);
    assert_eq!(entries[0].name, "p00");
    assert_eq!(entries[19].name, "p19");
}

#[test]
fn the_default_path_is_in_the_os_config_directory() {
    let path = FileRecentsStore::default_path().unwrap();
    assert_eq!(
        path,
        dirs::config_dir()
            .unwrap()
            .join("dev.polywright.app")
            .join("recents.toml")
    );
}

#[test]
fn a_store_reports_its_path() {
    let store = FileRecentsStore::at(PathBuf::from("x/recents.toml"));
    assert_eq!(store.path(), Path::new("x/recents.toml"));
}

#[test]
fn a_missing_file_loads_an_empty_list_without_creating_it() {
    let temp = TempProject::new();
    let store = FileRecentsStore::at(temp.path().join("recents.toml"));
    assert!(store.load().is_empty());
    assert!(!store.path().exists());
}

#[test]
fn saved_recents_load_back_newest_first() {
    let temp = TempProject::new();
    let store = FileRecentsStore::at(temp.path().join("nested").join("recents.toml"));
    store
        .save(&[entry("a", 1), entry("b", 7), entry("a", 4)])
        .unwrap();
    let text = std::fs::read_to_string(store.path()).unwrap();
    assert!(text.contains("[[projects]]"), "{text}");
    assert!(text.contains("name = \"b\""), "{text}");
    let loaded = store.load();
    assert_eq!(names(&loaded), ["b", "a"]);
    assert_eq!(loaded[1].last_opened, DateTime::<Utc>::from(at(4)));
}

#[test]
fn a_file_with_no_projects_loads_an_empty_list() {
    let temp = TempProject::new().with_file("recents.toml", "");
    let store = FileRecentsStore::at(temp.path().join("recents.toml"));
    assert!(store.load().is_empty());
}

#[test]
fn a_damaged_file_loads_an_empty_list_and_is_replaced_by_the_next_save() {
    let _trace = tracing_guard();
    let temp = TempProject::new().with_file("recents.toml", "[[projects]\nthis is not toml");
    let store = FileRecentsStore::at(temp.path().join("recents.toml"));
    assert!(store.load().is_empty());
    store.save(&[entry("a", 1)]).unwrap();
    assert_eq!(names(&store.load()), ["a"]);
}

#[test]
fn a_file_with_an_unreadable_entry_loads_an_empty_list() {
    let _trace = tracing_guard();
    let temp = TempProject::new().with_file(
        "recents.toml",
        "[[projects]]\npath = \"/work/a\"\nname = \"a\"\nlast_opened = \"yesterday\"\n",
    );
    let store = FileRecentsStore::at(temp.path().join("recents.toml"));
    assert!(store.load().is_empty());
}

#[test]
fn a_recents_path_that_is_a_folder_loads_an_empty_list() {
    let _trace = tracing_guard();
    let temp = TempProject::new().with_dir("recents.toml");
    let store = FileRecentsStore::at(temp.path().join("recents.toml"));
    assert!(store.load().is_empty());
}

#[test]
fn a_save_that_cannot_write_reports_the_file() {
    let temp = TempProject::new().with_file("blocker", "");
    let path = temp.path().join("blocker").join("recents.toml");
    let store = FileRecentsStore::at(path.clone());
    let error = store.save(&[entry("a", 1)]).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with(&format!("could not write {}: ", path.display())),
        "{error}"
    );
    assert!(std::error::Error::source(&error).is_some());
}

#[test]
fn touching_through_a_store_records_the_project() {
    let temp = TempProject::named("todo-web");
    let project = Project::open(temp.path()).unwrap();
    let store = MemoryRecentsStore::default();
    touch(&store, &project, at(1)).unwrap();
    touch(&store, &project, at(2)).unwrap();
    let entries = store.load();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].path, project.root);
    assert_eq!(SystemTime::from(entries[0].last_opened), at(2));
}

#[test]
fn a_memory_store_starts_with_what_it_is_given() {
    let store = MemoryRecentsStore::with(vec![entry("a", 1)]);
    assert_eq!(names(&store.load()), ["a"]);
    store.save(&[]).unwrap();
    assert!(store.load().is_empty());
}

#[test]
fn a_memory_store_survives_a_poisoned_lock() {
    let store = MemoryRecentsStore::with(vec![entry("a", 1)]);
    poison(&store.entries);
    assert_eq!(names(&store.load()), ["a"]);
    store.save(&[entry("b", 2)]).unwrap();
    assert_eq!(names(&store.load()), ["b"]);
}

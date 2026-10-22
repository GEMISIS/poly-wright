use std::fs;
use std::path::PathBuf;

use polywright_testkit::TempProject;

use super::*;

/// A workspace folder inside a fresh temporary folder.
fn workspace() -> (TempProject, PathBuf) {
    let temp = TempProject::new();
    let work = temp.path().join("landing").join("work").join("task_1");
    fs::create_dir_all(&work).unwrap();
    (temp, work)
}

fn put(work: &Path, path: &str, bytes: &[u8]) {
    let file = work.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, bytes).unwrap();
}

#[test]
fn a_text_file_holding_the_path_is_bound_and_one_naming_another_is_not() {
    let (_temp, work) = workspace();
    let dir = work.display().to_string();
    put(
        &work,
        "build/CMakeCache.txt",
        format!("HOME={dir}\n").as_bytes(),
    );
    put(&work, "src/main.c", b"#include \"/usr/include/stdio.h\"\n");
    let needles = Needles::of(&[&work]);
    let found = bound(
        &work,
        &["build/CMakeCache.txt", "src/main.c", "gone.txt"],
        &needles,
        CHUNK,
        SCAN_CAP,
    );
    assert_eq!(found, BTreeSet::from(["build/CMakeCache.txt".to_string()]));
}

#[test]
fn a_binary_file_holding_the_path_across_a_chunk_boundary_is_bound() {
    let (_temp, work) = workspace();
    let dir = work.display().to_string();
    let mut bytes = vec![0xff_u8, 0x00, 0xfe, 0x80];
    bytes.extend(std::iter::repeat_n(0x9c, 13 + 3 * dir.len()));
    bytes.extend(dir.as_bytes());
    bytes.extend([0x00, 0xc3, 0x28]);
    put(&work, "bin/app.o", &bytes);
    let needles = Needles::of(&[&work]);
    // Chunks of 16 bytes split the path between them.
    assert!(needles.in_file(&work.join("bin/app.o"), 16));
    put(&work, "bin/other.o", &[0xff, 0x00, 0xfe, 0x80, 0x9c, 0x9c]);
    assert!(!needles.in_file(&work.join("bin/other.o"), 4));
}

#[cfg(unix)]
#[test]
fn the_path_is_found_in_its_canonical_and_escaped_forms() {
    let (temp, work) = workspace();
    // The workspace reached through a link: tools that resolve links write
    // the canonical form, and those that don't write the link's.
    let link = temp.path().join("linked");
    std::os::unix::fs::symlink(temp.path().join("landing"), &link).unwrap();
    let through = link.join("work").join("task_1");
    let canonical = dunce::canonicalize(&work).unwrap().display().to_string();
    let linked = through.display().to_string();
    let needles = Needles::of(&[&through]);
    put(&work, "a.txt", canonical.as_bytes());
    put(&work, "b.txt", linked.as_bytes());
    let escaped = canonical.replace('\\', "/").replace('/', "\\/");
    put(
        &work,
        "c.json",
        format!("{{\"dir\":\"{escaped}\"}}").as_bytes(),
    );
    let url = canonical.replace('\\', "/").replace(' ', "%20");
    put(&work, "d.url", format!("file://{url}").as_bytes());
    for file in ["a.txt", "b.txt", "c.json", "d.url"] {
        assert!(needles.in_file(&work.join(file), CHUNK), "{file}");
    }
}

#[test]
fn a_path_with_spaces_is_found_percent_encoded() {
    let temp = TempProject::new();
    let work = temp.path().join("Application Support").join("task_1");
    fs::create_dir_all(&work).unwrap();
    let forward = work.display().to_string().replace('\\', "/");
    put(&work, "cache.txt", forward.replace(' ', "%20").as_bytes());
    let needles = Needles::of(&[&work]);
    assert!(needles.in_file(&work.join("cache.txt"), CHUNK));
}

#[test]
fn a_large_file_is_bound_only_beside_a_bound_one() {
    let (_temp, work) = workspace();
    let dir = work.display().to_string();
    let cap = dir.len() as u64 + 8;
    let large = vec![0_u8; dir.len() + 9];
    put(&work, "build/CMakeCache.txt", dir.as_bytes());
    // Over the cap, holding nothing: it is told by its neighbours.
    put(&work, "build/bin/game", &large);
    put(&work, "assets/movie.mp4", &large);
    put(&work, "big.bin", &large);
    put(&work, "top.txt", dir.as_bytes());
    let needles = Needles::of(&[&work]);
    let paths = [
        "build/CMakeCache.txt",
        "build/bin/game",
        "assets/movie.mp4",
        "big.bin",
        "top.txt",
    ];
    let found = bound(&work, &paths, &needles, CHUNK, cap);
    let expected = ["build/CMakeCache.txt", "build/bin/game", "top.txt"];
    assert_eq!(found, expected.iter().map(ToString::to_string).collect());
}

#[test]
fn nothing_is_bound_with_no_path_to_find_or_no_file_to_read() {
    let (_temp, work) = workspace();
    put(&work, "a.txt", b"anything");
    let none = Needles::of(&[Path::new("")]);
    assert!(!none.in_file(&work.join("a.txt"), CHUNK));
    let needles = Needles::of(&[&work]);
    assert!(!needles.in_file(&work.join("missing.txt"), CHUNK));
    fs::create_dir_all(work.join("folder")).unwrap();
    assert!(!needles.in_file(&work.join("folder"), CHUNK));
    assert!(bound(&work, &["folder"], &needles, CHUNK, SCAN_CAP).is_empty());
}

#[test]
fn the_note_counts_what_was_left_out_by_its_top_folder() {
    assert_eq!(left_out_note(&[]), None);
    let one = ["build/CMakeCache.txt".to_string()];
    assert_eq!(
        left_out_note(&one).unwrap(),
        "Left out 1 generated file tied to the task's copy (build/CMakeCache.txt)."
    );
    let many: Vec<String> = ["build/a", "build/b/c", "out/d", "compile_commands.json"]
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        left_out_note(&many).unwrap(),
        "Left out 4 generated files tied to the task's copy (build/…, compile_commands.json, \
         out/…)."
    );
}

#[test]
fn a_bound_configure_cache_marks_its_whole_build_tree() {
    let (_temp, work) = workspace();
    let dir = work.display().to_string();
    put(&work, "build/CMakeCache.txt", dir.as_bytes());
    // Generated beside it, holding nothing of the copy's path.
    put(
        &work,
        "build/CMakeFiles/4.2.1/CMakeSystem.cmake",
        b"set(CMAKE_SYSTEM Darwin)",
    );
    put(&work, "build/CMakeFiles/Progress/count.txt", b"6");
    // In the project's top folder, a cache says nothing of its sources.
    put(&work, "CMakeCache.txt", dir.as_bytes());
    put(&work, "src/main.cpp", b"int main() {}");
    // A file named like a cache that isn't bound marks nothing.
    put(&work, "docs/build.ninja", b"rule cc");
    put(&work, "docs/guide.md", b"# Guide");
    let needles = Needles::of(&[&work]);
    let paths = [
        "build/CMakeCache.txt",
        "build/CMakeFiles/4.2.1/CMakeSystem.cmake",
        "build/CMakeFiles/Progress/count.txt",
        "build/removed.txt",
        "CMakeCache.txt",
        "src/main.cpp",
        "docs/build.ninja",
        "docs/guide.md",
    ];
    let found = bound(&work, &paths, &needles, CHUNK, SCAN_CAP);
    let expected = [
        "CMakeCache.txt",
        "build/CMakeCache.txt",
        "build/CMakeFiles/4.2.1/CMakeSystem.cmake",
        "build/CMakeFiles/Progress/count.txt",
    ];
    assert_eq!(found, expected.iter().map(ToString::to_string).collect());
}

//! Tests for the unsafe fence.

use super::*;
use crate::workspace::member;

/// The media-frames member, at its real path.
fn frames() -> Member {
    member(
        "crates/media-frames",
        "[package]\nname = \"media-frames\"\n".to_owned(),
    )
    .unwrap()
}

/// The fence's gaps for `members` over `files` (path, source).
fn gaps(members: &[Member], files: &[(&str, &str)]) -> Vec<String> {
    let paths: Vec<String> = files.iter().map(|(p, _)| (*p).to_owned()).collect();
    let read = |p: &str| {
        files
            .iter()
            .find(|(name, _)| *name == p)
            .map(|(_, body)| (*body).to_owned())
            .ok_or_else(|| anyhow::anyhow!("no such fixture: {p}"))
    };
    unsafe_fence_gaps(members, &paths, &read).unwrap()
}

const FENCED: &str = "//! Docs.\n#![forbid(unsafe_code)]\nfn a() {}\n";

#[test]
fn a_fenced_crate_passes() {
    let files = [
        (
            "crates/media-frames/src/lib.rs",
            "//! The crate allowed `unsafe`.\nmod macos;\n",
        ),
        ("crates/media-frames/src/macos.rs", "unsafe fn f() {}\n"),
        ("crates/media-frames/src/macos/tests.rs", FENCED),
        ("crates/media-frames/src/other.rs", FENCED),
        ("crates/media-frames/tests/it.rs", FENCED),
        ("crates/other/src/lib.rs", "unsafe fn f() {}\n"),
    ];
    assert_eq!(gaps(&[frames()], &files), Vec::<String>::new());
    // Crates not allowed unsafe aren't read at all: the compiler forbids it.
    let other = member("crates/other", "[package]\nname = \"other\"\n".to_owned()).unwrap();
    assert_eq!(gaps(&[other], &files), Vec::<String>::new());
}

#[test]
fn unsafe_outside_the_listed_files_is_reported() {
    let files = [
        (
            "crates/media-frames/src/lib.rs",
            "pub fn f() { unsafe { g() } }\n",
        ),
        ("crates/media-frames/src/macos.rs", "unsafe fn f() {}\n"),
        ("crates/media-frames/src/other.rs", "fn a() {}\n"),
        ("crates/media-frames/tests/it.rs", FENCED),
    ];
    let found = gaps(&[frames()], &files);
    assert_eq!(found.len(), 2, "{found:#?}");
    assert!(found[0].starts_with("crates/media-frames/src/lib.rs has unsafe code"));
    assert!(found[1].starts_with("crates/media-frames/src/other.rs is in media-frames"));
    assert!(found[1].contains(FORBID));
}

#[test]
fn a_listed_file_that_is_gone_is_reported() {
    let files = [("crates/media-frames/src/lib.rs", "//! Docs.\n")];
    let found = gaps(&[frames()], &files);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].starts_with("crates/media-frames/src/macos.rs is listed"));
}

#[test]
fn a_read_failure_is_an_error() {
    let paths = vec!["crates/media-frames/src/lib.rs".to_owned()];
    let read = |_: &str| -> Result<String> { anyhow::bail!("gone") };
    assert!(unsafe_fence_gaps(&[frames()], &paths, &read).is_err());
}

#[test]
fn module_paths_follow_the_file_layout() {
    let path = |file| module_path("crates/m", file);
    let names = |names: &[&str]| Some(names.iter().map(|n| (*n).to_owned()).collect());
    assert_eq!(path("crates/m/src/lib.rs"), names(&[]));
    assert_eq!(path("crates/m/src/main.rs"), names(&[]));
    assert_eq!(path("crates/m/src/a.rs"), names(&["a"]));
    assert_eq!(path("crates/m/src/a/mod.rs"), names(&["a"]));
    assert_eq!(path("crates/m/src/a/b.rs"), names(&["a", "b"]));
    assert_eq!(path("crates/m/tests/it.rs"), None);
    assert_eq!(path("crates/m/src/notes.txt"), None);
    assert_eq!(path("crates/other/src/lib.rs"), None);
}

#[test]
fn a_parent_is_any_module_above_a_listed_one() {
    let listed = ["crates/m/src/a/b.rs"];
    let parents = |file| parents_any("crates/m", file, &listed);
    assert!(parents("crates/m/src/lib.rs"));
    assert!(parents("crates/m/src/a.rs"));
    assert!(parents("crates/m/src/a/mod.rs"));
    assert!(!parents("crates/m/src/a/b/tests.rs"), "below, not above");
    assert!(!parents("crates/m/src/c.rs"), "a sibling");
    assert!(!parents("crates/m/tests/it.rs"), "its own crate");
    assert!(!parents_any(
        "crates/m",
        "crates/m/src/lib.rs",
        &["crates/m/x.rs"]
    ));
}

#[test]
fn unsafe_is_found_in_code_only() {
    for code in [
        "unsafe fn f() {}",
        "fn f() { unsafe { g() } }",
        "x\nunsafe",
        "let s = \"a\"; unsafe {}",
        "let r = r#\"a\"#; unsafe {}",
        "let c = '\\''; unsafe {}",
        "fn f<'a>() { unsafe {} }",
        "/* a /* b */ c */ unsafe {}",
    ] {
        assert!(says_unsafe(code), "{code}");
    }
    for quiet in [
        "// unsafe\nfn f() {}",
        "/// Allowed `unsafe`.\nfn f() {}",
        "/* unsafe /* nested */ unsafe */ fn f() {}",
        "#![forbid(unsafe_code)]",
        "let s = \"unsafe \\\" unsafe\";",
        "let r = r#\"unsafe \" unsafe\"#;",
        "let b = br\"unsafe\";",
        "let c = 'u'; let not_unsafe = 1; let unsafely = 2;",
        "// the rest of the file",
        "",
    ] {
        assert!(!says_unsafe(quiet), "{quiet}");
    }
}

#[test]
fn the_real_crates_are_fenced() {
    let root = crate::workspace::workspace_root();
    let (_, members) = crate::workspace::read_members(&root).unwrap();
    let paths = super::super::walk(&root, super::super::SOURCE_DIRS).unwrap();
    let read = |p: &str| crate::workspace::read(&root, p);
    assert_eq!(
        unsafe_fence_gaps(&members, &paths, &read).unwrap(),
        Vec::<String>::new()
    );
}

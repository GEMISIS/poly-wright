use super::*;

const BASE: &[u8] = b"one\ntwo\nthree\n";

#[test]
fn only_one_side_changing_a_file_takes_that_side() {
    let theirs = b"one\ntwo\nthree\nfour\n";
    assert_eq!(
        reconcile(Some(BASE), Some(BASE), Some(theirs)),
        Outcome::Take(Some(theirs.to_vec()))
    );
    assert_eq!(
        reconcile(Some(BASE), Some(BASE), None),
        Outcome::Take(None),
        "a file only the task removed is removed"
    );
    assert_eq!(
        reconcile(None, None, Some(b"new\n")),
        Outcome::Take(Some(b"new\n".to_vec()))
    );
    assert_eq!(
        reconcile(Some(BASE), Some(b"mine\n"), Some(BASE)),
        Outcome::Unchanged,
        "the other side changed nothing"
    );
    assert_eq!(
        reconcile(Some(BASE), Some(b"same\n"), Some(b"same\n")),
        Outcome::Unchanged,
        "both made the same change"
    );
    assert_eq!(reconcile(Some(BASE), None, None), Outcome::Unchanged);
}

#[test]
fn both_changing_a_text_file_merges_line_by_line() {
    let ours = b"ONE\ntwo\nthree\n";
    let theirs = b"one\ntwo\nTHREE\n";
    assert_eq!(
        reconcile(Some(BASE), Some(ours), Some(theirs)),
        Outcome::Merged(b"ONE\ntwo\nTHREE\n".to_vec())
    );
}

#[test]
fn changes_that_overlap_are_a_conflict_with_markers() {
    let Outcome::Conflict { marked, binary } = reconcile(
        Some(BASE),
        Some(b"one\nmine\nthree\n"),
        Some(b"one\ntheirs\nthree\n"),
    ) else {
        panic!("a conflict");
    };
    assert!(!binary);
    let marked = marked.unwrap();
    assert!(has_markers(&marked), "{marked}");
    assert!(
        marked.contains("mine") && marked.contains("theirs"),
        "{marked}"
    );
}

#[test]
fn a_file_both_added_merges_from_nothing() {
    // The owner's example: two tasks both added the same panel page.
    let Outcome::Conflict { marked, binary } =
        reconcile(None, Some(b"<p>earlier</p>\n"), Some(b"<p>later</p>\n"))
    else {
        panic!("a conflict");
    };
    assert!(!binary);
    assert!(has_markers(&marked.unwrap()));
}

#[test]
fn a_removal_against_an_edit_is_a_conflict_without_markers() {
    assert_eq!(
        reconcile(Some(BASE), Some(b"edited\n"), None),
        Outcome::Conflict {
            marked: None,
            binary: false
        }
    );
    assert_eq!(
        reconcile(Some(BASE), None, Some(b"edited\n")),
        Outcome::Conflict {
            marked: None,
            binary: false
        }
    );
}

#[test]
fn a_binary_file_both_changed_is_a_conflict() {
    let png = b"\x89PNG\r\n\x1a\n\0\0\0";
    assert_eq!(
        reconcile(Some(png), Some(b"\x89PNG\0mine"), Some(b"\x89PNG\0theirs")),
        Outcome::Conflict {
            marked: None,
            binary: true
        }
    );
    // Text that is not UTF-8 is binary too.
    assert_eq!(
        reconcile(Some(b"a\n"), Some(b"\xff mine\n"), Some(b"b\n")),
        Outcome::Conflict {
            marked: None,
            binary: true
        }
    );
}

#[test]
fn binary_means_a_nul_near_the_start_or_not_utf8() {
    assert!(!is_binary(b"plain text\n"));
    assert!(!is_binary("naïve café\n".as_bytes()));
    assert!(is_binary(b"a\0b"));
    assert!(is_binary(b"\xc3\x28"));
    let mut late = vec![b'a'; BINARY_SNIFF];
    late.push(0);
    assert!(!is_binary(&late), "a NUL past where git looks");
    assert_eq!(text(b"a\0"), None);
    assert_eq!(text(b"ok"), Some("ok"));
}

#[test]
fn a_conflict_carries_text_as_it_is_and_binaries_in_base64() {
    let text = conflict(
        "app.js",
        Some(b"base\n"),
        Some(b"ours\n"),
        None,
        Some("<<<<<<<".to_string()),
        false,
    );
    assert_eq!(text.path, "app.js");
    assert_eq!(text.base.as_deref(), Some("base\n"));
    assert_eq!(text.ours.as_deref(), Some("ours\n"));
    assert_eq!(text.theirs, None);
    assert_eq!(text.marked.as_deref(), Some("<<<<<<<"));
    assert!(!text.binary);

    let binary = conflict(
        "logo.png",
        None,
        Some(b"\0\x01\x02"),
        Some(b"\xff"),
        None,
        true,
    );
    assert_eq!(binary.base, None);
    assert_eq!(binary.ours.as_deref(), Some("AAEC"));
    assert_eq!(
        version_bytes(binary.theirs.as_deref(), true),
        Some(b"\xff".to_vec())
    );
    assert_eq!(version_bytes(Some("hi\n"), false), Some(b"hi\n".to_vec()));
    assert_eq!(version_bytes(None, true), None);
    assert_eq!(
        version_bytes(Some("not base64!"), true),
        Some(b"not base64!".to_vec()),
        "a version that is not base64 is taken as it is"
    );
}

#[test]
fn markers_are_a_start_and_an_end() {
    assert!(has_markers(
        "a\n<<<<<<< ours\nb\n=======\nc\n>>>>>>> theirs\n"
    ));
    assert!(!has_markers("a\n<<<<<<< only a start\n"));
    assert!(!has_markers("plain\n"));
}

#[test]
fn a_fingerprint_is_sha256_in_hex() {
    assert_eq!(
        fingerprint(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_ne!(fingerprint(b"a"), fingerprint(b"b"));
}

#[test]
fn a_change_reads_as_git_writes_it() {
    let edit = unified("src/app.js", Some(b"a\nb\n"), Some(b"a\nc\n"));
    assert_eq!(
        edit,
        "diff --git a/src/app.js b/src/app.js\n--- a/src/app.js\n+++ b/src/app.js\n\
         @@ -1,2 +1,2 @@\n a\n-b\n+c\n"
    );
    let added = unified("new.md", None, Some(b"# New\n"));
    assert_eq!(
        added,
        "diff --git a/new.md b/new.md\nnew file mode 100644\n--- /dev/null\n+++ b/new.md\n\
         @@ -0,0 +1 @@\n+# New\n"
    );
    let removed = unified("old.md", Some(b"gone\n"), None);
    assert!(removed.starts_with(
        "diff --git a/old.md b/old.md\ndeleted file mode 100644\n--- a/old.md\n+++ /dev/null\n"
    ));
    assert!(removed.ends_with("-gone\n"), "{removed}");
    let binary = unified("logo.png", Some(b"\0a"), Some(b"\0b"));
    assert_eq!(
        binary,
        "diff --git a/logo.png b/logo.png\nBinary files a/logo.png and b/logo.png differ\n"
    );
}

#[test]
fn base64_round_trips_every_length() {
    for length in 0..10u8 {
        let bytes: Vec<u8> = (0..length).map(|at| at.wrapping_mul(97)).collect();
        let text = encode(&bytes);
        assert_eq!(text.len() % 4, 0, "{text}");
        assert_eq!(decode(&text), Some(bytes), "{text}");
    }
    assert_eq!(encode(b"Man"), "TWFu");
    assert_eq!(encode(b"Ma"), "TWE=");
    assert_eq!(encode(b"M"), "TQ==");
    assert_eq!(
        decode(" TWFu\n"),
        Some(b"Man".to_vec()),
        "around whitespace"
    );
}

#[test]
fn text_that_is_not_base64_does_not_decode() {
    for bad in ["abc", "ab!d", "A===", "====", "AB=C"] {
        assert_eq!(decode(bad), None, "{bad}");
    }
}

use std::sync::atomic::AtomicBool;

use super::*;

/// A one pixel PNG.
fn png() -> Vec<u8> {
    let mut out = Vec::new();
    image::RgbaImage::new(1, 1)
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

/// A tenth of a second of silence, as a WAV file.
fn wav() -> Vec<u8> {
    crate::join::wav(&[0.0; 800], 1, 8_000)
}

/// `bytes`, read as the file a caller reads.
fn reading(bytes: &[u8]) -> Box<dyn FnOnce() -> Option<Vec<u8>> + '_> {
    Box::new(move || Some(bytes.to_vec()))
}

#[test]
fn a_file_is_measured_once_by_its_content_and_type() {
    let kept = Kept::default();
    let bytes = png();
    let sha = sha256_hex(&bytes);
    let first = kept.facts(&sha, "image/png", reading(&bytes)).unwrap();
    assert!(matches!(first, Ok(FileFacts::Image { width: 1, .. })));
    // Asked again, nothing is read or measured.
    assert_eq!(
        kept.facts(&sha, "image/png", Box::new(|| unreachable!())),
        Some(first)
    );
    assert_eq!(kept.measures(), 1);
    // The same read as another type is measured: it fails, and isn't kept.
    assert!(
        kept.facts(&sha, "audio/wav", reading(&bytes))
            .unwrap()
            .is_err()
    );
    assert!(
        kept.facts(&sha, "audio/wav", reading(&bytes))
            .unwrap()
            .is_err()
    );
    assert_eq!(kept.measures(), 3);
    // What can't be read is nothing known.
    assert_eq!(kept.facts("c", "image/png", Box::new(|| None)), None);
}

#[test]
fn a_measuring_that_failed_is_measured_again() {
    let failed = Arc::new(AtomicBool::new(false));
    let once = Arc::clone(&failed);
    let kept = Kept::default().measuring_with(move |bytes, mime| {
        match once.swap(true, Ordering::SeqCst) {
            false => Err("it ran past its time".to_owned()),
            true => super::super::facts(bytes, mime),
        }
    });
    let bytes = wav();
    let sha = sha256_hex(&bytes);
    let first = kept.facts(&sha, "audio/wav", reading(&bytes)).unwrap();
    assert_eq!(first, Err("it ran past its time".to_owned()));
    let second = kept.facts(&sha, "audio/wav", reading(&bytes)).unwrap();
    assert!(matches!(second, Ok(FileFacts::Audio { .. })), "{second:?}");
    assert_eq!(kept.measures(), 2);
    assert!(failed.load(Ordering::SeqCst));
}

#[test]
fn nothing_is_kept_under_a_hash_the_bytes_read_do_not_have() {
    let kept = Kept::default();
    let (old, new) = (png(), wav());
    let sha = sha256_hex(&old);
    // The file was rewritten between the look that hashed it and this read.
    assert_eq!(kept.facts(&sha, "image/png", reading(&new)), None);
    assert_eq!(kept.measures(), 0);
    let facts = kept.facts(&sha, "image/png", reading(&old)).unwrap();
    assert!(matches!(facts, Ok(FileFacts::Image { .. })), "{facts:?}");
}

#[test]
fn the_oldest_is_let_go_to_make_room() {
    let kept = Kept::default().measuring_with(|_, mime| {
        Ok(FileFacts::Other {
            mime: mime.to_owned(),
        })
    });
    let bytes = png();
    let sha = sha256_hex(&bytes);
    for n in 0..MAX_KEPT {
        kept.facts(&sha, &format!("text/t{n}"), reading(&bytes))
            .unwrap()
            .unwrap();
    }
    assert_eq!(kept.lock().facts.len(), MAX_KEPT);
    kept.facts(&sha, "text/one-more", reading(&bytes))
        .unwrap()
        .unwrap();
    let held = kept.lock();
    assert_eq!(held.facts.len(), MAX_KEPT);
    assert!(
        !held
            .facts
            .contains_key(&(sha.clone(), "text/t0".to_owned()))
    );
    assert!(held.facts.contains_key(&(sha, "text/t1".to_owned())));
}

#[test]
fn a_project_s_readers_share_what_it_keeps() {
    let dir = tempfile::tempdir().unwrap();
    let one = Kept::for_root(Some(dir.path()));
    let two = Kept::for_root(Some(dir.path()));
    assert!(Arc::ptr_eq(&one, &two));
    // A project not on disk keeps its own.
    assert!(!Arc::ptr_eq(&Kept::for_root(None), &Kept::for_root(None)));
}

/// A project folder with its `.polywright/`.
fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(crate::MARKER_DIR)).unwrap();
    dir
}

/// The files what took decoding is kept in, in the project at `root`.
fn stored(root: &Path) -> Vec<PathBuf> {
    let dir = root.join(crate::MARKER_DIR).join(MEASURED_DIR);
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    read.map(|entry| entry.unwrap().path()).collect()
}

#[test]
fn what_took_decoding_is_kept_across_launches() {
    let root = project();
    let bytes = wav();
    let sha = sha256_hex(&bytes);
    let first = Kept::on_disk(root.path());
    let measured = first.facts(&sha, "audio/wav", reading(&bytes)).unwrap();
    assert_eq!(first.measures(), 1);
    let kept = stored(root.path());
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert!(
        kept[0].ends_with(format!("{sha}.audio_wav.json")),
        "{kept:?}"
    );
    // A new launch reads it, and decodes nothing.
    let next = Kept::on_disk(root.path());
    let again = next.facts(&sha, "audio/wav", Box::new(|| unreachable!()));
    assert_eq!(again, Some(measured.clone()));
    assert_eq!(next.measures(), 0);
    // A clip too.
    let clip = FileFacts::Video {
        width: 4,
        height: 2,
        seconds: 1.5,
    };
    let stored_clip = Stored::of(&clip).unwrap();
    assert_eq!(stored_clip.facts(), clip);
    // One that doesn't read is measured again, and kept whole.
    std::fs::write(&kept[0], b"{not facts").unwrap();
    let damaged = Kept::on_disk(root.path());
    assert_eq!(
        damaged.facts(&sha, "audio/wav", reading(&bytes)),
        Some(measured)
    );
    assert_eq!(damaged.measures(), 1);
    let text = std::fs::read(&kept[0]).unwrap();
    assert!(serde_json::from_slice::<Stored>(&text).is_ok());
}

#[test]
fn nothing_is_written_for_what_takes_no_decoding_or_where_it_cannot_be() {
    // A picture is read from its header, and JSON is parsed: neither kept.
    let root = project();
    let kept = Kept::on_disk(root.path());
    let picture = png();
    kept.facts(&sha256_hex(&picture), "image/png", reading(&picture))
        .unwrap()
        .unwrap();
    let json = b"{\"a\": 1}".to_vec();
    kept.facts(&sha256_hex(&json), "application/json", reading(&json))
        .unwrap()
        .unwrap();
    assert_eq!(stored(root.path()), Vec::<PathBuf>::new());
    // A project with no `.polywright/` gets none made.
    let bare = tempfile::tempdir().unwrap();
    let sound = wav();
    let sha = sha256_hex(&sound);
    Kept::on_disk(bare.path())
        .facts(&sha, "audio/wav", reading(&sound))
        .unwrap()
        .unwrap();
    assert!(!bare.path().join(crate::MARKER_DIR).exists());
    // One kept in memory only writes nothing.
    Kept::default()
        .facts(&sha, "audio/wav", reading(&sound))
        .unwrap()
        .unwrap();
    // A write that fails is a cache missed, not a failure: the facts are
    // given all the same.
    let blocked = project();
    let dir = blocked.path().join(crate::MARKER_DIR).join("local");
    std::fs::write(&dir, b"a file where the folder goes").unwrap();
    let facts = Kept::on_disk(blocked.path())
        .facts(&sha, "audio/wav", reading(&sound))
        .unwrap();
    assert!(matches!(facts, Ok(FileFacts::Audio { .. })), "{facts:?}");
}

/// The project's `.polywright/.gitignore`, as it is now.
fn ignore_file(root: &Path) -> PathBuf {
    root.join(crate::MARKER_DIR)
        .join(crate::backend::GITIGNORE_FILE)
}

/// What measuring a sound in the project at `root` keeps on disk.
fn measure_a_sound(root: &Path) -> Kept {
    let kept = Kept::on_disk(root);
    let sound = wav();
    let facts = kept.facts(&sha256_hex(&sound), "audio/wav", reading(&sound));
    assert!(
        matches!(facts, Some(Ok(FileFacts::Audio { .. }))),
        "{facts:?}"
    );
    kept
}

#[test]
fn the_ignore_rule_is_written_before_the_first_facts_kept_on_disk() {
    let root = project();
    measure_a_sound(root.path());
    let ignore = std::fs::read_to_string(ignore_file(root.path())).unwrap();
    assert!(ignore.lines().any(|line| line == "local/"), "{ignore}");
    assert_eq!(stored(root.path()).len(), 1);
}

#[test]
fn an_ignore_file_without_the_rule_keeps_its_lines_and_gets_it() {
    let root = project();
    std::fs::write(ignore_file(root.path()), "conversations/\nnotes.txt").unwrap();
    measure_a_sound(root.path());
    let ignore = std::fs::read_to_string(ignore_file(root.path())).unwrap();
    assert_eq!(ignore, "conversations/\nnotes.txt\nlocal/\n");
}

#[test]
fn an_ignore_file_with_the_rule_is_left_as_it_is() {
    let root = project();
    let text = "/local\n# ours\ntasks/";
    std::fs::write(ignore_file(root.path()), text).unwrap();
    measure_a_sound(root.path());
    assert_eq!(
        std::fs::read_to_string(ignore_file(root.path())).unwrap(),
        text
    );
    assert_eq!(stored(root.path()).len(), 1);
}

#[test]
fn facts_whose_ignore_rule_cannot_be_written_stay_in_memory_only() {
    let root = project();
    std::fs::create_dir_all(ignore_file(root.path())).unwrap();
    let kept = measure_a_sound(root.path());
    assert_eq!(stored(root.path()), Vec::<PathBuf>::new());
    // Asked again, it is answered from memory: nothing measured again.
    let sound = wav();
    let again = kept.facts(
        &sha256_hex(&sound),
        "audio/wav",
        Box::new(|| unreachable!()),
    );
    assert!(
        matches!(again, Some(Ok(FileFacts::Audio { .. }))),
        "{again:?}"
    );
    assert_eq!(kept.measures(), 1);
}

#[test]
fn a_project_only_looked_at_keeps_what_is_measured_in_memory() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(crate::MARKER_DIR)).unwrap();
    Kept::only_in_memory(dir.path());
    let kept = Kept::for_root(Some(dir.path()));
    let bytes = wav();
    let sha = sha256_hex(&bytes);
    assert!(
        kept.facts(&sha, "audio/wav", reading(&bytes))
            .unwrap()
            .is_ok()
    );
    // Measured and held, with nothing written under the project.
    assert_eq!(kept.measures(), 1);
    assert!(
        !dir.path()
            .join(crate::MARKER_DIR)
            .join(MEASURED_DIR)
            .exists()
    );
    assert!(Arc::ptr_eq(&kept, &Kept::for_root(Some(dir.path()))));
}

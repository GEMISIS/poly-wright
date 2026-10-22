use super::*;

fn stamp(name: &str) -> Stamp {
    (PathBuf::from(name), 1, None, String::new())
}

fn blob(text: &str) -> BlobRef {
    let path = ProjectPath::new("a.txt").unwrap();
    let bytes = text.as_bytes().to_vec();
    PartRef::detect("text", path, bytes, &MimeRegistry::builtin()).blob
}

#[test]
fn remembered_hashes_are_all_forgotten_once_the_limit_is_reached() {
    let mut hashes = HashMap::new();
    remember(&mut hashes, 2, stamp("a"), blob("a"));
    remember(&mut hashes, 2, stamp("b"), blob("b"));
    assert_eq!(hashes.len(), 2);
    // A third file finds the memory full: it starts over with that one.
    remember(&mut hashes, 2, stamp("c"), blob("c"));
    assert_eq!(hashes.len(), 1);
    assert_eq!(hashes.get(&stamp("c")), Some(&blob("c")));
    // A file seen again replaces what was remembered of it.
    remember(&mut hashes, 2, stamp("c"), blob("d"));
    assert_eq!(hashes.get(&stamp("c")), Some(&blob("d")));
}

#[test]
fn a_path_that_cannot_be_read_as_a_file_is_no_part() {
    let dir = tempfile::tempdir().unwrap();
    // Small, and there, but a folder: its size is read and its bytes are not.
    std::fs::create_dir(dir.path().join("looks-like-a-file.rs")).unwrap();
    let kind: KindDef = toml::from_str("id = \"crate\"\nname = \"Crate\"\n").unwrap();
    let adopting = Adopting {
        root: dir.path().to_path_buf(),
        kind,
        layout: Layout::new("crates", "{id}/{slot}.{ext}"),
        registry: MimeRegistry::builtin(),
        rows: String::new(),
    };
    let folder = ProjectPath::new("looks-like-a-file.rs").unwrap();
    assert_eq!(adopting.part("source", folder), None);
    let missing = ProjectPath::new("missing.rs").unwrap();
    assert_eq!(adopting.part("source", missing), None);
}
